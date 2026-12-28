use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Weak};
use std::time::{Duration, SystemTime};

use gmod::fswatch::{self, Reader, Watcher};
use parking_lot::Mutex;

use crate::game::TABLE_CLIENT_LUA_FILES;
use crate::server::Server;

type Manifest = (Arc<vfs::Vfs>, Vec<String>, Weak<Mutex<Watcher>>);

pub struct ClientRefresh {
    tx: Sender<Manifest>,
    rx: Receiver<String>,
    known: usize,
    pub bundle_stale: bool,
}

fn mtime(p: &PathBuf) -> Option<SystemTime> {
    std::fs::metadata(p).ok().and_then(|m| m.modified().ok())
}

struct File {
    path: String,
    disk: PathBuf,
    /// Name of the file in the changes of the watcher.
    key: String,
    /// The watcher sees the folder of a link, not the file behind it.
    link: bool,
    /// Read again each time, because the watcher cannot tell when it changes.
    polled: bool,
}

/// The Lua files that clients have, and when each was last written.
#[derive(Default)]
struct Files {
    list: Vec<File>,
    stamp: HashMap<String, Option<SystemTime>>,
    /// Belongs to the Lua state, which goes away with the map.
    watcher: Weak<Mutex<Watcher>>,
}

impl Files {
    fn set(&mut self, (vfs, paths, watcher): Manifest) {
        self.list.clear();
        for path in paths {
            let Some(disk) = vfs.disk_path(&path, vfs::PathId::Game).map(fswatch::absolute) else { continue };
            if !self.stamp.contains_key(&path) {
                self.stamp.insert(path.clone(), mtime(&disk));
            }
            let link = std::fs::symlink_metadata(&disk).is_ok_and(|m| m.is_symlink());
            self.list.push(File { path, key: fswatch::norm(&disk), disk, link, polled: true });
        }
        self.watcher = watcher;
        self.watch();
    }

    fn watch(&mut self) {
        let Some(w) = self.watcher.upgrade() else { return };
        for f in &mut self.list {
            f.polled = f.link || !fswatch::mount_root(&f.path, &f.disk).is_some_and(|r| w.lock().watch(&r));
        }
    }

    fn changed(&mut self) -> Vec<String> {
        let Some(w) = self.watcher.upgrade() else { return Vec::new() };
        if w.lock().take_refail(Reader::Client) {
            self.watch();
        }
        let changes = w.lock().take_changes(Reader::Client);
        let all = matches!(changes, Some(None));
        let named: HashSet<String> = changes.flatten().into_iter().flatten().collect();
        let mut out = Vec::new();
        for f in self.list.iter().filter(|f| all || f.polled || named.contains(&f.key)) {
            let now = mtime(&f.disk);
            let prev = self.stamp.get(&f.path).copied().flatten();
            if now.is_some() && now != prev {
                self.stamp.insert(f.path.clone(), now);
                if prev.is_some() {
                    out.push(f.path.clone());
                }
            }
        }
        out
    }
}

impl ClientRefresh {
    pub fn start() -> Self {
        let (tx, wrx) = std::sync::mpsc::channel::<Manifest>();
        let (wtx, rx) = std::sync::mpsc::channel::<String>();
        let _ = std::thread::Builder::new().name("lua-refresh".into()).spawn(move || {
            let mut files = Files::default();
            loop {
                while let Ok(m) = wrx.try_recv() {
                    files.set(m);
                }
                for p in files.changed() {
                    if wtx.send(p).is_err() {
                        return;
                    }
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        });
        Self { tx, rx, known: 0, bundle_stale: false }
    }

    pub fn reset_manifest(&mut self) {
        self.known = 0;
        self.bundle_stale = false;
        while self.rx.try_recv().is_ok() {}
    }
}

fn is_real(path: &str) -> bool {
    !path.starts_with("lua/lemni_bundle/") && path != crate::luabundle::LOADER_HOST && path.ends_with(".lua")
}

impl Server {
    pub fn client_lua_refresh(&mut self) {
        if !self.cfg.lua_refresh {
            return;
        }
        let paths: Option<Vec<String>> = {
            let g = self.game.lock();
            let t = g.lua_plain.as_ref().or_else(|| g.tables.tables.get(TABLE_CLIENT_LUA_FILES));
            t.filter(|t| t.len() != self.clrefresh.known).map(|t| (0..t.len()).filter_map(|i| t.get(i).map(|e| e.string.clone())).collect())
        };
        if let (Some(paths), Some(rt)) = (paths, &self.lua) {
            self.clrefresh.known = paths.len();
            let list: Vec<String> = paths.into_iter().filter(|p| is_real(p)).collect();
            let _ = self.clrefresh.tx.send((self.vfs.clone(), list, Arc::downgrade(&rt.shared.lock().watch)));
        }
        let mut changed: Vec<String> = Vec::new();
        while let Ok(p) = self.clrefresh.rx.try_recv() {
            if !changed.contains(&p) {
                changed.push(p);
            }
        }
        self.push_client_files(changed);
    }

    pub fn refresh_file_command(&mut self, arg: &str) {
        let path = format!("lua/{}", vfs::normalize(arg.trim().trim_matches('"')));
        crate::conln!("Trying to auto refresh file '{path}'");
        let found = self.lua.as_ref().is_some_and(|rt| rt.refresh_file(&path));
        if !found {
            crate::conln!("lua_refresh_file: Failed to find the file");
            return;
        }
        let client = {
            let g = self.game.lock();
            let t = g.lua_plain.as_ref().or_else(|| g.tables.tables.get(TABLE_CLIENT_LUA_FILES));
            t.is_some_and(|t| t.find(&path).is_some())
        };
        if client {
            self.push_client_files(vec![path]);
        }
    }

    fn push_client_files(&mut self, changed: Vec<String>) {
        if changed.is_empty() {
            return;
        }
        let hashes = self.luasend.register_files(&self.vfs, &self.cvars, &changed);
        {
            let mut g = self.game.lock();
            let tick = g.next_stamp();
            for (p, h) in changed.iter().zip(&hashes) {
                let Some(h) = h else { continue };
                if let Some(t) = g.tables.tables.get_mut(TABLE_CLIENT_LUA_FILES) {
                    if let Some(i) = t.find(p) {
                        let _ = t.set_userdata(i, Some(h.to_vec()), tick);
                    }
                }
                if let Some(t) = g.lua_plain.as_mut() {
                    if let Some(i) = t.find(p) {
                        if t.get(i).and_then(|e| e.userdata.as_deref()) != Some(h.as_slice()) {
                            self.clrefresh.bundle_stale = true;
                        }
                        let _ = t.set_userdata(i, Some(h.to_vec()), tick);
                    }
                }
            }
        }
        let packed = self.game.lock().lua_plain.is_some();
        let bundled: Vec<i64> = self.clients.iter().enumerate().filter_map(|(s, c)| c.as_ref().filter(|c| packed && !c.nopack).map(|_| s as i64 + 1)).collect();
        let plain: Vec<i64> = self.clients.iter().enumerate().filter_map(|(s, c)| c.as_ref().filter(|c| !packed || c.nopack).map(|_| s as i64 + 1)).collect();
        let Some(rt) = self.lua.as_ref().filter(|_| !bundled.is_empty() || !plain.is_empty()) else { return };
        for (p, h) in changed.iter().zip(&hashes) {
            // What new players get, not the file on disk: `sv_lua_rename_locals` may have changed it.
            let Some(mut src) = h.and_then(|h| self.luasend.data_of(&h)) else { continue };
            src.pop();
            let sent = rt.lua.create_string(&src).and_then(|s| rt.call_global("__lemni_cl_refresh", (p.as_str(), s, bundled.clone(), plain.clone())));
            if let Err(e) = sent {
                rt.report_error(&e);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Checks until something changed, as the thread does, for 5 seconds at most.
    fn wait(files: &mut Files) -> Vec<String> {
        for _ in 0..100 {
            std::thread::sleep(Duration::from_millis(50));
            let mut c = files.changed();
            if !c.is_empty() {
                // Let the events of the same change arrive.
                std::thread::sleep(Duration::from_millis(100));
                c.extend(files.changed());
                c.sort();
                c.dedup();
                return c;
            }
        }
        Vec::new()
    }

    #[test]
    fn sees_each_changed_file_once() {
        let dir = std::env::temp_dir().join(format!("lemni-clrefresh-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("game");
        std::fs::create_dir_all(root.join("lua/menu")).unwrap();
        for f in ["lua/a.lua", "lua/b.lua", "lua/menu/c.lua"] {
            std::fs::write(root.join(f), "x = 1").unwrap();
        }
        std::fs::write(dir.join("target.lua"), "x = 1").unwrap();
        let mut names: Vec<String> = ["lua/a.lua", "lua/b.lua", "lua/menu/c.lua"].map(String::from).to_vec();
        if cfg!(unix) {
            #[cfg(unix)]
            std::os::unix::fs::symlink(dir.join("target.lua"), root.join("lua/link.lua")).unwrap();
            names.push("lua/link.lua".into());
        }
        let v = Arc::new(vfs::Vfs::new());
        v.mount_dir("test", vfs::Tag::Base, &root).unwrap();
        let watcher = Arc::new(Mutex::new(Watcher::default()));
        let mut files = Files::default();
        files.set((v.clone(), names.clone(), Arc::downgrade(&watcher)));
        assert_eq!(files.list.len(), names.len());
        assert!(files.list.iter().all(|f| f.polled == f.link), "only the link is read again each time");

        // The clock of the file system may be as coarse as 10 ms.
        std::thread::sleep(Duration::from_millis(50));
        // Written before the watch is in place, or after: seen in both cases.
        std::fs::write(root.join("lua/a.lua"), "x = 2").unwrap();
        assert_eq!(wait(&mut files), ["lua/a.lua"]);
        std::thread::sleep(Duration::from_millis(300));
        assert!(files.changed().is_empty());
        std::fs::write(root.join("lua/b.lua"), "x = 2").unwrap();
        assert_eq!(wait(&mut files), ["lua/b.lua"]);

        // Reading a file is not a change.
        std::fs::read(root.join("lua/b.lua")).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        assert!(files.changed().is_empty());

        // An editor that writes a new file and renames it.
        std::fs::write(root.join("lua/b.lua.tmp"), "x = 3").unwrap();
        std::fs::rename(root.join("lua/b.lua.tmp"), root.join("lua/b.lua")).unwrap();
        assert_eq!(wait(&mut files), ["lua/b.lua"]);

        // A whole folder replaced by another.
        std::fs::create_dir_all(dir.join("new")).unwrap();
        std::fs::write(dir.join("new/c.lua"), "x = 2").unwrap();
        std::fs::remove_dir_all(root.join("lua/menu")).unwrap();
        std::fs::rename(dir.join("new"), root.join("lua/menu")).unwrap();
        assert_eq!(wait(&mut files), ["lua/menu/c.lua"]);

        if cfg!(unix) {
            std::fs::write(dir.join("target.lua"), "x = 2").unwrap();
            assert_eq!(wait(&mut files), ["lua/link.lua"]);
        }

        // Another map: a new Lua state, thus a new watcher. A change made in between is not lost.
        drop(watcher);
        std::fs::write(root.join("lua/a.lua"), "x = 3").unwrap();
        assert!(files.changed().is_empty());
        let watcher = Arc::new(Mutex::new(Watcher::default()));
        files.set((v, names, Arc::downgrade(&watcher)));
        assert_eq!(wait(&mut files), ["lua/a.lua"]);

        // A folder that cannot be watched: its files are read again each time.
        watcher.lock().watch(&dir.join("missing"));
        std::thread::sleep(Duration::from_millis(200));
        assert!(watcher.lock().take_refail(Reader::Server));
        assert!(!watcher.lock().watch(&dir.join("missing")));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
