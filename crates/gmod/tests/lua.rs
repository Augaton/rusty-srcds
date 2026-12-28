//! Lua functions that reach outside of the script: console, files, database. No game content is needed.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

/// The runtime keeps its database in a global, as a server has one Lua state at a time: so do the tests.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

struct Env {
    rt: gmod::Runtime,
    root: PathBuf,
}

fn alone() -> MutexGuard<'static, ()> {
    ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner())
}

fn env(name: &str, cvars: cvar::Registry) -> Env {
    env_with(name, cvars, Arc::new(vfs::Vfs::new()))
}

fn env_with(name: &str, cvars: cvar::Registry, vfs: Arc<vfs::Vfs>) -> Env {
    let root = std::env::temp_dir().join(format!("lemni_lua_test_{}_{name}", std::process::id()));
    let game = root.join("garrysmod");
    std::fs::create_dir_all(game.join("data")).unwrap();
    std::fs::create_dir_all(game.join("cfg")).unwrap();
    let rt = gmod::Runtime::new(vfs, cvars, Arc::new(|_: &str| {}), game.join("data")).unwrap();
    Env { rt, root }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Env {
    fn run<R: mlua::FromLuaMulti>(&self, src: &str) -> R {
        self.rt.lua.load(src).eval().unwrap()
    }
}

#[test]
fn run_console_command_is_one_command() {
    let _alone = alone();
    let e = env("rcc", cvar::Registry::new());
    e.run::<()>(r#"RunConsoleCommand("say", 'a" ; quit ; "b', "c\nquit")"#);
    e.run::<()>(r#"RunConsoleCommand("say; quit")  RunConsoleCommand("say\nquit")  RunConsoleCommand("  ")"#);
    let q = e.rt.take_console_queue();
    assert_eq!(q.len(), 1, "{q:?}");
    assert_eq!(cvar::split_statements(&q[0]).len(), 1, "{q:?}");
    assert_eq!(cvar::tokenize(&q[0]), ["say", "a ; quit ; b", "cquit"]);
}

#[test]
fn console_commands_follow_the_lua_state() {
    let _alone = alone();
    let cvars = cvar::Registry::new();
    let call = |e: &Env| {
        cvars.execute("lemni_test_cmd arg", &cvar::CommandContext::default());
        e.rt.take_console_queue().len()
    };
    let first = env("cc1", cvars.clone());
    first.run::<()>(r#"AddConsoleCommand("lemni_test_cmd")"#);
    assert_eq!(call(&first), 1);
    let second = env("cc2", cvars.clone());
    second.run::<()>(r#"AddConsoleCommand("lemni_test_cmd")"#);
    assert_eq!(call(&second), 1, "the command must reach the state of the new map");
    assert_eq!(first.rt.take_console_queue().len(), 0);
}

#[test]
fn files_stay_in_the_data_folder() {
    let _alone = alone();
    let e = env("file", cvar::Registry::new());
    let cfg = e.root.join("garrysmod/cfg/server.cfg");
    std::fs::write(&cfg, "rcon_password secret").unwrap();
    std::fs::write(e.root.join("garrysmod/gameinfo.txt"), "hello").unwrap();
    let g = &e.rt.lua.globals();
    g.set("CFG", cfg.to_str().unwrap()).unwrap();
    g.set("TXT", e.root.join("garrysmod/data/../evil.txt").to_str().unwrap()).unwrap();
    e.run::<()>(
        r#"
        for _, target in ipairs({ CFG, TXT }) do
            local f = file.Open("ok.txt", "wb", "DATA")
            f:Write("start")
            rawset(f, "_w", target)
            f:Write("rcon_password stolen")
            f:Close()
        end
        file.Rename("ok.txt", "ok.lua")
        local f = file.Open("real.txt", "wb", "DATA") f:Write("kept") f:Close()
        "#,
    );
    assert_eq!(std::fs::read_to_string(&cfg).unwrap(), "rcon_password secret");
    assert!(!e.root.join("garrysmod/evil.txt").exists());
    assert!(!e.root.join("garrysmod/data/ok.lua").exists());
    assert_eq!(std::fs::read_to_string(e.root.join("garrysmod/data/real.txt")).unwrap(), "kept");
    assert_eq!(e.run::<i64>(r#"return file.Size("garrysmod/gameinfo.txt", "BASE_PATH")"#), 5);
    for p in ["garrysmod/cfg/server.cfg", "garrysmod//cfg/./server.cfg", "GarrysMod\\\\cfg\\\\SERVER.cfg"] {
        assert_eq!(e.run::<i64>(&format!(r#"return file.Size("{p}", "BASE_PATH")"#)), 0, "{p}");
    }
}

#[test]
fn sql_cannot_leave_its_file() {
    let _alone = alone();
    let e = env("sql", cvar::Registry::new());
    let out = e.root.join("stolen.txt");
    e.rt.lua.globals().set("OUT", out.to_str().unwrap()).unwrap();
    let r: (mlua::Value, mlua::Value) = e.run(r#"return sql.Query("ATTACH '" .. OUT .. "' AS x"), sql.Query("VACUUM INTO '" .. OUT .. "'")"#);
    assert_eq!((r.0.as_boolean(), r.1.as_boolean()), (Some(false), Some(false)));
    assert!(!out.exists());
    let cols: i64 = e.run(
        r#"
        sql.Query("CREATE TABLE t (a INTEGER)") sql.Query("INSERT INTO t VALUES (1)")
        sql.Query("SELECT * FROM t")
        sql.Query("ALTER TABLE t ADD COLUMN b INTEGER DEFAULT 2")
        assert(sql.Query("VACUUM") ~= false, "a plain VACUUM is allowed")
        local n = 0 for _ in pairs(sql.Query("SELECT * FROM t")[1]) do n = n + 1 end
        return n"#,
    );
    assert_eq!(cols, 2);
}

#[test]
fn tables_that_contain_themselves() {
    let _alone = alone();
    let e = env("json", cvar::Registry::new());
    let s: String = e.run(r#"local t = { a = 1 } t.x, t.y, t.z = t, { t, t }, { t = t } return util.TableToJSON(t)"#);
    assert!(s.len() < 200 && s.contains("\"a\":1"), "{s}");
    let s: String = e.run(r#"local t = { a = 1 } t.x, t.y, t.z = t, { t, t }, { t = t } return util.TableToKeyValues(t)"#);
    assert!(s.len() < 400, "{s}");
    assert_eq!(e.run::<String>(r#"local s = { 1, 2 } return util.TableToJSON({ s, s })"#), "[[1,2],[1,2]]");
}

/// `lua/includes` of GMod keeps the lists until the engine calls `InvalidateInternalEntityCache`, which this server never does.
#[test]
fn iterators_follow_the_entity_list() {
    let _alone = alone();
    let vfs = Arc::new(vfs::Vfs::new());
    let e = env_with("iter", cvar::Registry::new(), vfs.clone());
    let game = e.root.join("garrysmod");
    std::fs::create_dir_all(game.join("lua/includes")).unwrap();
    std::fs::write(
        game.join("lua/includes/init.lua"),
        r#"
        LIST = { "a" }
        for _, lib in ipairs({ ents, player }) do
            local cache
            lib.GetAll = function() return { unpack(LIST) } end
            lib.Iterator = function() cache = cache or lib.GetAll() return ipairs(cache) end
        end"#,
    )
    .unwrap();
    vfs.mount_dir("test", vfs::Tag::Base, &game).unwrap();
    let engine: mlua::Table = gmod::ienv(&e.rt.lua).get::<mlua::Table>("__lemni_int").unwrap().get("E").unwrap();
    let set_gen = |g: i64| engine.set("ents_gen", e.rt.lua.create_function(move |_, ()| Ok(g)).unwrap()).unwrap();
    set_gen(1);
    // There is no gamemode to load, so the boot stops after it has replaced the iterators.
    e.rt.boot_server("none");
    let seen = || e.run::<(String, String)>(r#"local function all(f) local t = {} for _, v in f() do t[#t + 1] = v end return table.concat(t) end return all(ents.Iterator), all(player.Iterator)"#);
    assert_eq!(seen(), ("a".into(), "a".into()));
    e.run::<()>(r#"LIST = { "a", "b" }"#);
    set_gen(2);
    assert_eq!(seen(), ("ab".into(), "ab".into()), "after a connection");
    e.run::<()>(r#"LIST = { "b" }"#);
    set_gen(3);
    assert_eq!(seen(), ("b".into(), "b".into()), "after a disconnection");
}

/// Helix loads its database this way: `include("../libs/sv_database.lua")` from `core/meta`.
#[test]
fn parent_folders_start_from_the_calling_file() {
    let _alone = alone();
    let vfs = Arc::new(vfs::Vfs::new());
    let e = env_with("parent", cvar::Registry::new(), vfs.clone());
    let game = e.root.join("garrysmod");
    let write = |path: &str, src: &str| {
        let p = game.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, src).unwrap();
    };
    write("lua/t/target.lua", "GOT = 'parent'");
    // Files of the same name, where the path leads once its ".." is lost.
    write("lua/t/sub/target.lua", "GOT = 'own folder'");
    write("lua/target.lua", "GOT = 'lua folder'");
    write("lua/t/sub/caller.lua", r#"AddCSLuaFile("../target.lua") include("../target.lua")"#);
    write("lua/t/sub/backslash.lua", r#"include("..\\target.lua")"#);
    // An entity of a gamemode also sees the files of `lua/entities`.
    write("lua/entities/shared_part.lua", "GOT = 'shared part'");
    write("gamemodes/g/entities/entities/thing/init.lua", r#"AddCSLuaFile("../shared_part.lua") include("../shared_part.lua")"#);
    write("../outside.lua", "GOT = 'outside'");
    write("lua/t/sub/escape.lua", r#"include("../../../../outside.lua") include("../../../../../outside.lua")"#);
    vfs.mount_dir("test", vfs::Tag::Base, &game).unwrap();
    let got = |path: &str| {
        e.run::<()>("GOT = nil");
        e.rt.include(path).unwrap();
        e.run::<Option<String>>("return GOT")
    };
    assert_eq!(got("t/sub/caller.lua").as_deref(), Some("parent"));
    assert_eq!(got("t/sub/backslash.lua").as_deref(), Some("parent"));
    assert_eq!(got("g/entities/entities/thing/init.lua").as_deref(), Some("shared part"));
    assert_eq!(got("t/sub/escape.lua"), None, "a path must not leave the game folder");
    assert_eq!(e.rt.shared.lock().cs_files, ["lua/t/target.lua", "lua/entities/shared_part.lua"]);
}

#[test]
fn timers_count_their_runs_and_survive_errors() {
    let _alone = alone();
    let e = env("timers", cvar::Registry::new());
    e.run::<()>(
        r#"
        N = {}
        local function count(k) return function() N[k] = (N[k] or 0) + 1 end end
        timer.Create("twice", 1, 2, count("twice"))
        timer.Create("forever", 1, 0, count("forever"))
        timer.Simple(1, count("simple"))
        local function again() count("again")() if N.again < 3 then timer.Create("again", 1, 1, again) end end
        timer.Create("again", 1, 1, again)
        timer.Create("fails", 1, 0, function() count("fails")() error("on purpose") end)
        timer.Create("gone", 1, 0, function() count("gone")() timer.Remove("gone") error("on purpose") end)
        timer.Create("adjusted", 1, 0, count("before"))
        timer.Adjust("adjusted", 1, 3, count("after"))
        timer.Create("paused", 1, 0, count("paused"))
        timer.Pause("paused")
        "#,
    );
    for t in 1..=5 {
        e.rt.think_at(t as f64, 1.0, t);
        e.rt.run_timers(t as f64);
    }
    let n: std::collections::BTreeMap<String, i64> = e.run("return N");
    let want = [("adjusted", 0), ("after", 3), ("again", 3), ("before", 0), ("fails", 5), ("forever", 5), ("gone", 1), ("paused", 0), ("simple", 1), ("twice", 2)];
    for (k, v) in want {
        assert_eq!(n.get(k).copied().unwrap_or(0), v, "{k}: {n:?}");
    }
    assert_eq!(e.rt.shared.lock().errors, 6);
    assert!(e.run::<bool>(r#"return timer.Exists("forever") and not timer.Exists("twice") and not timer.Exists("gone") and not timer.Exists("adjusted")"#));
}

/// As on stock: a removed entity is equal to NULL and to any other removed one, but a removed weapon is not.
#[test]
fn removed_entities_equal_null() {
    let _alone = alone();
    let e = env("null", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    let engine: mlua::Table = ienv.get::<mlua::Table>("__lemni_int").unwrap().get("E").unwrap();
    let set_serial = |s: i64| engine.set("serial", e.rt.lua.create_function(move |_, i: i64| Ok(if i == 0 { 1 } else { s })).unwrap()).unwrap();
    let wrap: mlua::Function = ienv.get("__lemni_ent").unwrap();
    for (name, idx, class) in [("W", 0, "worldspawn"), ("A", 5, "info_target"), ("B", 6, "prop_physics"), ("GUN", 7, "weapon_pistol")] {
        e.rt.lua.globals().set(name, wrap.call::<mlua::Value>((idx, 1, class)).unwrap()).unwrap();
    }
    let same = || e.run::<Vec<bool>>("return { A == NULL, NULL == A, A == B, GUN == NULL, W == NULL, W == A, A == A }");
    set_serial(1);
    assert_eq!(same(), [false, false, false, false, false, false, true], "alive");
    set_serial(2);
    assert_eq!(same(), [true, true, true, false, false, false, true], "removed, and their places taken by others");
}

/// What each heavy Combine unit loses to a hit: measured on the stock server.
#[test]
fn heavy_units_resist_like_stock() {
    let _alone = alone();
    let e = env("heavy", cvar::Registry::new());
    // These two come from the Lua files of the game.
    e.run::<()>("function IsValid(e) return e ~= nil and e.IsValid ~= nil and e:IsValid() end function GetConVar() end");
    let g = e.rt.lua.globals();
    g.set("DEFS", gmod::ienv(&e.rt.lua).get::<mlua::Table>("__lemni_npc").unwrap().get::<mlua::Table>("DEFS").unwrap()).unwrap();
    let taken = |class: &str, mode: &str, types: &str, amount: i64| -> f64 {
        e.run(&format!(
            r#"
            local d = DamageInfo() d:SetDamage({amount}) d:SetMaxDamage({amount}) d:SetDamageType({types})
            local st = {{ mode = "{mode}", e = {{ GetMaxHealth = function() return 100 end }} }}
            return DEFS.{class}.resist(st, d, {amount})"#
        ))
    };
    for (class, types, amount, lost) in [
        ("npc_strider", "DMG_BULLET", 100, 0.0),
        ("npc_strider", "DMG_DISSOLVE", 100, 0.0),
        ("npc_strider", "DMG_BLAST", 40, 0.0),
        ("npc_strider", "DMG_BLAST", 150, 50.0),
        ("npc_strider", "DMG_GENERIC", 10, 10.0),
        ("npc_helicopter", "DMG_BULLET", 100, 0.0),
        ("npc_helicopter", "DMG_BLAST", 150, 0.0), // only a rocket counts
        ("npc_helicopter", "DMG_AIRBOAT", 10, 10.0),
        ("npc_combinegunship", "DMG_BULLET", 100, 0.0),
        ("npc_combinegunship", "DMG_BLAST", 40, 0.0),
        ("npc_combinegunship", "DMG_BLAST", 150, 21.0),
        ("npc_combinegunship", "DMG_BLAST", 1000, 21.0),
    ] {
        assert_eq!(taken(class, "", types, amount), lost, "{class} {types} {amount}");
    }
    assert_eq!(taken("npc_turret_ceiling", "closed", "DMG_BULLET", 10), 1.0);
    assert_eq!(taken("npc_turret_ceiling", "active", "DMG_BULLET", 10), 10.0);
}

/// A host that accepts connections and never answers holds back its own requests only.
#[test]
fn a_silent_host_does_not_block_the_others() {
    use std::io::{Read, Write};
    let _alone = alone();
    let e = env("http", cvar::Registry::new());
    gmod::LOCAL_HTTP.store(true, std::sync::atomic::Ordering::Relaxed);
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    // Another address rather than "localhost": Windows tries that name on IPv6 first, and takes 2 s to give up.
    let answers = std::net::TcpListener::bind("127.0.0.2:0").unwrap();
    let globals = e.rt.lua.globals();
    globals.set("SILENT", format!("http://127.0.0.1:{}/", silent.local_addr().unwrap().port())).unwrap();
    globals.set("ANSWERS", format!("http://127.0.0.2:{}/", answers.local_addr().unwrap().port())).unwrap();
    std::thread::spawn(move || {
        for s in answers.incoming() {
            let mut s = s.unwrap();
            let _ = s.read(&mut [0; 4096]);
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
        }
    });
    e.run::<()>(
        r#"
        OK, FAILED = 0, 0
        for i = 1, 6 do HTTP({ url = SILENT, timeout = 2, failed = function() FAILED = FAILED + 1 end }) end
        for i = 1, 6 do HTTP({ url = ANSWERS, success = function(code, body) if code == 200 and body == "ok" then OK = OK + 1 end end }) end
        "#,
    );
    let start = std::time::Instant::now();
    let wait = |name: &str, want: i64| {
        while e.run::<i64>(&format!("return {name}")) < want {
            assert!(start.elapsed().as_secs() < 30, "{name} stays under {want}");
            std::thread::sleep(std::time::Duration::from_millis(5));
            e.rt.think_at(1.0, 0.0, 1);
        }
        start.elapsed().as_secs_f32()
    };
    let t = wait("OK", 6);
    assert!(t < 1.5, "the other host was served after {t} s");
    // Four at a time, so the last two start once the first four have given up.
    let t = wait("FAILED", 6);
    assert!((3.5..15.0).contains(&t), "the silent host was given up after {t} s");
    assert_eq!(e.rt.http_pending(), 0);
    gmod::LOCAL_HTTP.store(false, std::sync::atomic::Ordering::Relaxed);
}

/// An addon that loads the address a player gives it must not reach the services of the machine.
#[test]
fn local_addresses_get_no_web_request() {
    let _alone = alone();
    let e = env("http_local", cvar::Registry::new());
    let service = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    service.set_nonblocking(true).unwrap();
    e.rt.lua.globals().set("PORT", service.local_addr().unwrap().port()).unwrap();
    e.run::<()>(
        r#"
        OK, FAILED = 0, 0
        for _, host in ipairs({ "10.0.0.1", "192.168.1.1", "172.16.0.1", "169.254.169.254", "100.64.0.1" }) do
            HTTP({ url = "http://" .. host .. "/", timeout = 2, success = function() OK = OK + 1 end, failed = function() FAILED = FAILED + 1 end })
        end
        "#,
    );
    let wait = |want: i64| {
        let start = std::time::Instant::now();
        while e.run::<i64>("return FAILED") < want && start.elapsed().as_secs() < 20 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            e.rt.think_at(1.0, 0.0, 1);
        }
        assert_eq!(e.run::<Vec<i64>>("return { OK, FAILED }"), [0, want]);
        start.elapsed()
    };
    // Refused before any connection, so without waiting for the timeout.
    let t = wait(5);
    assert!(t.as_secs_f32() < 1.9, "{t:?}");
    // Not timed: Windows looks some of these up as names, which can take until the timeout.
    e.run::<()>(
        r#"
        for _, host in ipairs({ "127.0.0.1", "localhost", "[::1]", "[::ffff:127.0.0.1]", "2130706433", "0.0.0.0", "user@127.0.0.1", "127.1" }) do
            HTTP({ url = "http://" .. host .. ":" .. PORT .. "/", timeout = 2, success = function() OK = OK + 1 end, failed = function() FAILED = FAILED + 1 end })
        end
        "#,
    );
    wait(13);
    assert!(service.accept().is_err(), "the service was reached");
}
