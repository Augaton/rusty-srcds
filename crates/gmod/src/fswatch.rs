use notify::{RecursiveMode, Watcher as _};
use parking_lot::Mutex;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub fn norm(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/").to_ascii_lowercase()
}

/// The watcher names files from the folder it was given: two readers must build that folder the same way.
pub fn absolute(p: PathBuf) -> PathBuf {
    if p.is_relative() {
        std::env::current_dir().map(|c| c.join(&p)).unwrap_or(p)
    } else {
        p
    }
}

/// The mounted folder that holds the game file `path`, found on the disk at `disk`.
pub fn mount_root(path: &str, disk: &Path) -> Option<PathBuf> {
    let depth = path.split('/').filter(|c| !c.is_empty()).count();
    disk.ancestors().nth(depth).map(|r| r.to_path_buf())
}

fn content_path(p: &str) -> bool {
    !(["/data/", "/cache/", "/download/", "/logs/", "/cfg/", "/settings/"].iter().any(|d| p.contains(d)) || [".db", "-journal", "-wal", "-shm", ".log", ".tmp"].iter().any(|e| p.ends_with(e)))
}

/// Each reader gets every change.
#[derive(Clone, Copy)]
pub enum Reader {
    Server,
    Client,
}

/// What a reader has not taken yet.
#[derive(Default)]
struct Pending {
    changed: HashSet<String>,
    rescan: bool,
    refail: bool,
}

#[derive(Default)]
pub struct Watcher {
    pending: Arc<Mutex<[Pending; 2]>>,
    tx: Option<std::sync::mpsc::Sender<PathBuf>>,
    roots: HashSet<PathBuf>,
    failed: Arc<Mutex<HashSet<PathBuf>>>,
}

impl Watcher {
    fn start(&mut self) -> Option<std::sync::mpsc::Sender<PathBuf>> {
        let pending = self.pending.clone();
        let failed = self.failed.clone();
        let (tx, rx) = std::sync::mpsc::channel::<PathBuf>();
        std::thread::Builder::new()
            .name("lemni-fswatch".into())
            .spawn(move || {
                let events = pending.clone();
                let w = notify::recommended_watcher(move |res: notify::Result<notify::Event>| match res {
                    Ok(ev) => {
                        let structural = matches!(ev.kind, notify::EventKind::Create(_) | notify::EventKind::Remove(_) | notify::EventKind::Modify(notify::event::ModifyKind::Name(_)));
                        if ev.need_rescan() || (structural && ev.paths.iter().any(|p| content_path(&norm(p)))) {
                            vfs::bump_generation();
                        }
                        let lua: Vec<String> = ev.paths.iter().filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lua"))).map(|p| norm(p)).collect();
                        // A folder moved into place says nothing of the files it holds.
                        let folder = structural && ev.paths.iter().any(|p| p.is_dir());
                        if lua.is_empty() && !folder && !ev.need_rescan() {
                            return;
                        }
                        let mut q = events.lock();
                        for r in q.iter_mut() {
                            r.changed.extend(lua.iter().cloned());
                            r.rescan |= ev.need_rescan();
                        }
                        q[Reader::Client as usize].rescan |= folder;
                    }
                    Err(_) => {
                        vfs::bump_generation();
                        events.lock().iter_mut().for_each(|r| r.rescan = true);
                    }
                });
                let mut w = w.ok();
                while let Ok(root) = rx.recv() {
                    let ok = w.as_mut().is_some_and(|w| w.watch(&root, RecursiveMode::Recursive).is_ok());
                    if ok {
                        // For what changed before the watch was in place. The client files are checked off the main thread.
                        pending.lock()[Reader::Client as usize].rescan = true;
                    } else {
                        failed.lock().insert(root);
                        pending.lock().iter_mut().for_each(|r| r.refail = true);
                    }
                }
            })
            .ok()?;
        Some(tx)
    }

    pub fn watch(&mut self, root: &Path) -> bool {
        if self.failed.lock().contains(root) {
            return false;
        }
        if self.roots.contains(root) {
            return true;
        }
        if self.tx.is_none() {
            self.tx = self.start();
        }
        let sent = self.tx.as_ref().is_some_and(|tx| tx.send(root.to_path_buf()).is_ok());
        if !sent {
            self.failed.lock().insert(root.to_path_buf());
            return false;
        }
        self.roots.insert(root.to_path_buf());
        true
    }

    /// Whether a folder could not be watched since the last call.
    pub fn take_refail(&self, reader: Reader) -> bool {
        std::mem::take(&mut self.pending.lock()[reader as usize].refail)
    }

    /// `None`: nothing changed. `Some(None)`: anything may have changed.
    pub fn take_changes(&self, reader: Reader) -> Option<Option<Vec<String>>> {
        let mut q = self.pending.lock();
        let p = &mut q[reader as usize];
        let changed = std::mem::take(&mut p.changed);
        if std::mem::take(&mut p.rescan) {
            return Some(None);
        }
        (!changed.is_empty()).then(|| Some(changed.into_iter().collect()))
    }
}
