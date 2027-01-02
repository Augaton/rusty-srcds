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
    env_printing(name, cvars, vfs, Arc::new(|_: &str| {}))
}

fn env_printing(name: &str, cvars: cvar::Registry, vfs: Arc<vfs::Vfs>, print: gmod::Output) -> Env {
    let root = std::env::temp_dir().join(format!("lemni_lua_test_{}_{name}", std::process::id()));
    let game = root.join("garrysmod");
    std::fs::create_dir_all(game.join("data")).unwrap();
    std::fs::create_dir_all(game.join("cfg")).unwrap();
    let rt = gmod::Runtime::new(vfs, cvars, print, game.join("data")).unwrap();
    // A table that stands for an entity: our own code calls some methods by another name, see kept.rs.
    rt.lua.load("function FAKE(t) return setmetatable(t, { __index = function(t, k) return rawget(t, type(k) == 'string' and k:match('^__lemni_(.+)') or k) end }) end").exec().unwrap();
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

/// `hook.Call` takes any number of arguments and the server calls it through `xpcall`. The compiler used to give up on a
/// function with "..." that returns to `pcall`, and with it on everything around the call.
#[test]
fn functions_with_any_number_of_arguments_return_through_pcall_when_compiled() {
    // Straight from LuaJIT: the server hides what its compiler does, as stock does.
    let lua = unsafe { mlua::Lua::unsafe_new() };
    let (plain, compiled, loops): (String, String, i32) = lua.load(
        r##"
        local util = require("jit.util")
        local function nothing(...) end
        local function some(v, ...) if v % 3 == 0 then return end if v % 3 == 1 then return v, ... end return (...) end
        local function fails(v, ...) if v % 7 == 0 then error("seven", 0) end return nil, v, ... end
        local function inside(...) local ok, a, b = pcall(some, ...) return b, ok, a end
        local function last(...) return some(...) end
        local function handler(err) return "caught " .. tostring(err) end
        local function code(v)
            if v == nil then return 1 elseif v == true then return 2 elseif v == false then return 3 end
            return type(v) == "string" and #v + 10 or v
        end
        local function add(sum, ...)
            local a, b, c, d, e = ...
            sum = sum * 31 + select("#", ...)
            sum = (sum * 7 + code(a)) * 7 + code(b)
            sum = ((sum * 7 + code(c)) * 7 + code(d)) * 7 + code(e)
            return sum % 1000003
        end
        local function run()
            local out = {}
            for n, f in ipairs({ nothing, some, fails, inside, last }) do
                local loop = loadstring([[local f, add, handler = ...
                    local sum = 0
                    for i = 1, 3000 do
                        local x = i * 2
                        sum = add(sum, pcall(f, i, x, "s"))
                        local ok, a, b = xpcall(f, handler, i, x)
                        sum = add(sum, ok, a, b, x)
                        if pcall(f, i) then sum = sum + 1 end
                    end
                    return sum]])
                local ok, sum = pcall(loop, f, add, handler)
                out[n] = ok and sum or "error"
            end
            return table.concat(out, " ")
        end
        jit.off() jit.flush()
        local plain = run()
        jit.on() jit.flush()
        local compiled = run()
        local loops = 0
        for i = 1, 200 do
            local t = util.traceinfo(i)
            if t and t.linktype == "loop" then loops = loops + 1 end
        end
        return plain, compiled, loops
        "##,
    ).eval().unwrap();
    assert_eq!(plain, compiled);
    assert!(loops >= 5, "only {loops} loops were compiled");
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

/// Addons made before 1.3.12 use the `lemni` library, and the variables that began with "lemni_".
#[test]
fn addons_with_the_old_names_go_on() {
    let _alone = alone();
    let cvars = cvar::Registry::new();
    for (name, value) in [("rusty_perf", "0"), ("rusty_acoustics", "1")] {
        cvars.register(name, value, 0, "");
    }
    let e = env("old_names", cvars.clone());
    let (same, read, listed, unknown): (bool, String, String, bool) = e.run(
        r#"
        CHANGED = {}
        cvars = { OnConVarChanged = function(name, _, new) CHANGED[#CHANGED + 1] = name .. "=" .. new end }
        local all = lemni.Settings()
        return lemni == rusty, lemni.GetSetting("lemni_acoustics") .. rusty.GetSetting("rusty_acoustics"), all.lemni_acoustics .. all.rusty_acoustics, lemni.GetSetting("lemni_nothing") == nil and lemni.GetSetting() == nil
        "#,
    );
    assert!(same && unknown);
    assert_eq!((read.as_str(), listed.as_str()), ("11", "11"));
    e.run::<()>(r#"lemni.SetSetting("lemni_perf", 1)"#);
    for line in e.rt.take_console_queue() {
        cvars.execute(&line, &cvar::CommandContext::default());
    }
    assert_eq!(cvars.int("rusty_perf"), 1);
    assert_eq!(e.run::<f64>(r#"return GetConVarNumber("lemni_perf")"#), 1.0);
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

/// `file.Write` of the game opens the file, writes and closes. A full disk must not cost the text that was there.
#[test]
#[cfg(unix)]
fn a_file_that_cannot_be_written_keeps_its_text() {
    let _alone = alone();
    let e = env("full_disk", cvar::Registry::new());
    let save = e.root.join("garrysmod/data/save.txt");
    let text = || std::fs::read_to_string(&save).unwrap();
    std::fs::write(&save, "old").unwrap();
    // /dev/full answers like a full disk. The attempt removes the link, so the next one works.
    std::os::unix::fs::symlink("/dev/full", e.root.join("garrysmod/data/save.txt.tmp")).unwrap();
    e.run::<()>(r#"F = file.Open("save.txt", "wb", "DATA") F:Write("new ") F:Flush()"#);
    assert_eq!(text(), "old");
    e.run::<()>(r#"F:Write("text") F:Flush() F:Write(", more") F:Close()"#);
    assert_eq!(text(), "new text, more");
    e.run::<()>(r#"local f = file.Open("save.txt", "ab", "DATA") f:Write("!") f:Close()"#);
    assert_eq!(text(), "new text, more!");
    e.run::<()>(r#"file.Open("save.txt", "w", "DATA"):Close()"#);
    assert_eq!(text(), "");
}

#[test]
fn rename_treats_an_existing_target_as_stock_does() {
    let _alone = alone();
    let e = env("rename", cvar::Registry::new());
    let (renamed, new, old): (bool, Option<String>, Option<String>) = e.run(
        r#"
        file.Write("save.json", "old")
        file.Read("save.json", "DATA")
        file.Write("save_tmp.json", "new")
        return file.Rename("save_tmp.json", "save.json"), file.Read("save.json", "DATA"), file.Read("save_tmp.json", "DATA")
        "#,
    );
    if cfg!(unix) {
        assert_eq!((renamed, new.as_deref(), old.as_deref()), (true, Some("new"), None));
    } else {
        assert_eq!((renamed, new.as_deref(), old.as_deref()), (false, Some("old"), Some("new")));
    }
    let missing: (bool, Option<String>) = e.run(r#"return file.Rename("missing.json", "save.json"), file.Read("save.json", "DATA")"#);
    assert_eq!(missing, (false, new), "a missing source leaves the target alone");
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

/// The server collects garbage in the time that is left between two ticks, and the scripts do it only when there is none.
#[test]
fn garbage_is_collected_between_ticks() {
    use std::time::Duration;
    let _alone = alone();
    let e = env("gc", cvar::Registry::new());
    e.run::<()>(
        r#"
        KEEP, FREED, GONE = {}, 0, setmetatable({}, { __mode = "k" })
        for i = 1, 20000 do KEEP[i] = { i, tostring(i) } end
        function TICK()
            local all = {} for i = 1, 3000 do all[i] = { i, {} } end
            local p = newproxy(true) getmetatable(p).__gc = function() FREED = FREED + 1 end
            GONE[{}] = true
        end
        -- How many of the ticks have seen the collector at work, by what it clears.
        function SEEN() local a, n = FREED, 0 for _ in pairs(GONE) do n = n + 1 end TICK() local m = 0 for _ in pairs(GONE) do m = m + 1 end return (FREED ~= a or m <= n) and 1 or 0 end
        collectgarbage() collectgarbage()"#,
    );
    let count = || e.run::<f64>("return collectgarbage('count')");
    let start = count();
    for free in [Duration::from_millis(20), Duration::ZERO] {
        let (mut most, mut seen) = (0f64, 0);
        for _ in 0..1000 {
            seen += e.run::<i32>("return SEEN()");
            most = most.max(count());
            e.rt.collect(free);
        }
        assert!(most < start * 2.0 + 8192.0, "{most} KB from {start} KB with {free:?}");
        assert!(e.run::<i32>("local n = FREED FREED = 0 return n") > 500, "finalizers run with {free:?}");
        // About 80 without time. On a busy machine the time can pass while this program does not run, so a few are let through.
        assert_eq!(seen < 20, !free.is_zero(), "{seen} ticks did the work of the collector with {free:?}");
    }
    // A script that stops the collector is obeyed.
    e.run::<()>("collectgarbage('stop')");
    for _ in 0..50 {
        e.run::<()>("TICK()");
        e.rt.collect(Duration::from_millis(20));
    }
    assert_eq!(e.run::<i32>("return FREED"), 0);
}

#[test]
fn what_was_written_is_saved_when_the_lua_state_ends() {
    let _alone = alone();
    let e = env("sql_end", cvar::Registry::new());
    let game = e.root.join("second");
    std::fs::create_dir_all(game.join("data")).unwrap();
    let rt = gmod::Runtime::new(Arc::new(vfs::Vfs::new()), cvar::Registry::new(), Arc::new(|_: &str| {}), game.join("data")).unwrap();
    rt.lua.load(r#"sql.Query("CREATE TABLE t (a INTEGER)") for i = 1, 5 do sql.Query("INSERT INTO t VALUES (" .. i .. ")") end"#).exec().unwrap();
    let file = rusqlite::Connection::open(game.join("sv.db")).unwrap();
    let count = || file.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(count(), 0);
    drop(rt);
    assert_eq!(count(), 5);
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
    assert_eq!(e.run::<String>(r#"local t = {} t[3] = "c" t[1] = "a" t[2] = "b" return util.TableToJSON(t)"#), r#"["a","b","c"]"#);
    assert_eq!(e.run::<String>(r#"return util.TableToJSON({ [1] = "a", [3] = "c" })"#), r#"{"1":"a","3":"c"}"#);
    let back: Vec<String> = e.run(
        r#"local t = util.JSONToTable('{"1":"x","v":"[1 2 3]","a":"{4 5 6}","s":"[1 2]","+2":"y"}')
        return { t[1], tostring(isvector(t.v) and t.v == Vector(1, 2, 3)), tostring(isangle(t.a) and t.a == Angle(4, 5, 6)), t.s, t[2], util.JSONToTable('["[1 2 3]"]', false, true)[1] }"#,
    );
    assert_eq!(back, ["x", "true", "true", "[1 2]", "y", "[1 2 3]"]);
}

/// Large and small numbers are written like on stock: a 64-bit Steam ID keeps its digits.
#[test]
fn numbers_in_json() {
    let _alone = alone();
    let e = env("json", cvar::Registry::new());
    assert_eq!(e.run::<String>("return util.TableToJSON({ 76561198000000000, 3, 0.1, 0.00001, 1e30 })"), "[76561198000000000.0,3,0.1,0.00001,1e30]");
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

/// Measured on stock: a timer made by its own function or under its own name waits for the next tick, any other new
/// timer without delay runs in the same one. Addons count on it to spread their work.
#[test]
fn a_timer_that_makes_itself_again_waits_for_the_next_tick() {
    let _alone = alone();
    let e = env("timers_again", cvar::Registry::new());
    e.run::<()>(
        r#"
        N, TICK, LOG = {}, 0, {}
        local function log(k) N[k] = (N[k] or 0) + 1 LOG[k] = (LOG[k] or "") .. TICK end
        for i = 1, 3 do local function f() log("chain") timer.Simple(0, f) end timer.Simple(0, f) end
        local function slow() log("text delay") timer.Simple("0", slow) end timer.Simple("0", slow)
        local function negative() log("negative") timer.Simple(-1, negative) end timer.Simple(-1, negative)
        local function named() log("named") timer.Create("named", 0, 1, named) end timer.Create("named", 0, 1, named)
        local function deep(n) log("deep") if n < 30 then timer.Simple(0, function() deep(n + 1) end) end end timer.Simple(0, function() deep(1) end)
        local f, g function f() log("turn") if N.turn < 10 then timer.Simple(0, g) end end function g() log("turn") if N.turn < 10 then timer.Simple(0, f) end end timer.Simple(0, f)
        local function twice() log("twice") if N.twice < 7 then timer.Simple(0, twice) timer.Simple(0, twice) end end timer.Simple(0, twice)
        "#,
    );
    for t in 1..=4 {
        e.run::<()>("TICK = TICK + 1");
        e.rt.think_at(t as f64, 1.0, t);
        e.rt.run_timers(t as f64);
    }
    let log: std::collections::BTreeMap<String, String> = e.run("return LOG");
    let (deep, turn) = ("1".repeat(30), "1".repeat(10));
    for (k, want) in [("chain", "111222333444"), ("text delay", "1234"), ("negative", "1234"), ("named", "1234"), ("deep", deep.as_str()), ("turn", turn.as_str())] {
        assert_eq!(log[k], want, "{k}");
    }
    assert!(log["twice"].starts_with("1223333"), "{}", log["twice"]);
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

/// `set_hibernation` of the native API calls this function, which did not exist.
#[test]
fn modules_set_the_hibernation_of_an_entity() {
    let _alone = alone();
    let e = env("hibernation", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    let engine: mlua::Table = ienv.get::<mlua::Table>("__lemni_int").unwrap().get("E").unwrap();
    engine.set("serial", e.rt.lua.create_function(|_, _: i64| Ok(1)).unwrap()).unwrap();
    let ent = ienv.get::<mlua::Function>("__lemni_ent").unwrap().call::<mlua::Value>((5, 1, "info_target")).unwrap();
    e.rt.lua.globals().set("A", ent).unwrap();
    e.run::<()>("function IsValid(e) return e:IsValid() end  function math.Clamp(x, lo, hi) return math.min(math.max(x, lo), hi) end");
    let set: mlua::Function = ienv.get("__lemni_set_hibernation").unwrap();
    for mode in [2, 1, 0] {
        assert!(set.call::<bool>((5, mode)).unwrap());
        assert_eq!(e.run::<i64>("return rusty.GetHibernation(A)"), mode);
    }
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
    let taken_at = |class: &str, mode: &str, types: &str, amount: i64, x: i64| -> f64 {
        e.run(&format!(
            r#"
            local d = DamageInfo() d:SetDamage({amount}) d:SetMaxDamage({amount}) d:SetDamageType({types}) d:SetDamagePosition(Vector({x}, 0, 0))
            local st = {{ mode = "{mode}", e = FAKE({{ GetMaxHealth = function() return 100 end, LookupBone = function() return 0 end, GetBonePosition = function() return Vector() end }}) }}
            return DEFS.{class}.resist(st, d, {amount})"#
        ))
    };
    let taken = |class: &str, mode: &str, types: &str, amount: i64| taken_at(class, mode, types, amount, 0);
    // Too far from the head of a strider, an explosion does nothing.
    assert_eq!((taken_at("npc_strider", "", "DMG_BLAST", 150, 237), taken_at("npc_strider", "", "DMG_BLAST", 150, -239)), (50.0, 0.0));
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

/// Two members of a squad shoot at the same enemy, and two others at another one. The names of the schedules and of
/// the conditions exist although their constants are registered after the NPC code has run.
#[test]
fn squads_share_their_slots_for_each_enemy() {
    let _alone = alone();
    let e = env("squad", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    let engine: mlua::Table = ienv.get::<mlua::Table>("__lemni_int").unwrap().get("E").unwrap();
    engine.set("serial", e.rt.lua.create_function(|_, _: i64| Ok(1)).unwrap()).unwrap();
    let wrap: mlua::Function = ienv.get("__lemni_ent").unwrap();
    for (name, idx) in [("A", 5), ("B", 6), ("C", 7), ("D", 8), ("X", 9), ("Y", 10)] {
        e.rt.lua.globals().set(name, wrap.call::<mlua::Value>((idx, 1, "info_target")).unwrap()).unwrap();
    }
    e.rt.lua.globals().set("AI", ienv.get::<mlua::Table>("__lemni_npc_ai").unwrap()).unwrap();
    let taken = e.run::<Vec<bool>>(
        r#"
        function IsValid(e) return e ~= nil and e.IsValid ~= nil and e:IsValid() end
        local function npc(e, enemy) return { e = e, squad = "s", enemy = enemy } end
        local a, b, c, d = npc(A, X), npc(B, X), npc(C, X), npc(D, Y)
        local function take(st) return AI.occupy_range(st, 0, 1) end
        local r = { take(a), take(b), take(c), take(d), take(a) }
        a.enemy = Y
        r[6] = take(c)
        AI.vacate(b)
        a.enemy = X
        r[7] = take(a)
        return r"#,
    );
    assert_eq!(taken, [true, true, false, true, true, true, true]);
}

/// An NPC that sees its enemy from too far goes where its weapon reaches it, and a wide one comes close enough to strike.
#[test]
fn npcs_come_within_range() {
    let _alone = alone();
    let e = env("npc_range", cvar::Registry::new());
    let g = e.rt.lua.globals();
    let ienv = gmod::ienv(&e.rt.lua);
    g.set("N", ienv.get::<mlua::Table>("__lemni_npc").unwrap()).unwrap();
    g.set("AI", ienv.get::<mlua::Table>("__lemni_npc_ai").unwrap()).unwrap();
    e.run::<()>(
        r#"
        function IsValid(e) return e ~= nil and e.IsValid ~= nil and e:IsValid() end
        local function body(x)
            return FAKE({ IsValid = function() return true end, GetPos = function() return Vector(x, 0, 0) end, EyePos = function() return Vector(x, 0, 64) end })
        end
        local here = body(0)
        function AI.find_lateral_los() return here:GetPos() end
        function AI.find_los_node() return Vector(500, 0, 0) end
        function N.move_to(st, pos, run, gap) GOAL, GAP = pos, gap return true end
        function SHOOTER(dist) AI.T.TASK_GET_PATH_TO_ENEMY_LOS({ e = here, enemy = body(dist), mem = {}, wdef = { range = 1000 }, mins = Vector(-16, -16, 0), maxs = Vector(16, 16, 72) }) return GOAL.x end
        function STRIKER(half, range) AI.T.TASK_GET_PATH_TO_ENEMY({ e = here, enemy = body(900), mem = {}, melee = { range = range }, radius = half, mins = Vector(-half, -half, 0), maxs = Vector(half, half, 72) }) return GAP end
        "#,
    );
    assert_eq!(e.run::<f64>("return SHOOTER(900)"), 0.0, "in range, it shoots from where it is");
    assert_eq!(e.run::<f64>("return SHOOTER(1700)"), 500.0, "out of range, it moves");
    assert_eq!(e.run::<f64>("return STRIKER(13, 50)"), 52.0, "a human keeps the usual distance");
    assert!(e.run::<bool>("return STRIKER(40, 40) < 40 + 40 + 16"), "a wide one comes within reach");
}

/// A soldier fires its next rocket as soon as the last one is gone, the others rest for 4 seconds, and none of them reloads.
#[test]
fn npcs_fire_rockets_at_the_rhythm_of_stock() {
    let _alone = alone();
    let e = env("npc_rockets", cvar::Registry::new());
    let g = e.rt.lua.globals();
    let ienv = gmod::ienv(&e.rt.lua);
    g.set("N", ienv.get::<mlua::Table>("__lemni_npc").unwrap()).unwrap();
    g.set("AI", ienv.get::<mlua::Table>("__lemni_npc_ai").unwrap()).unwrap();
    e.run::<()>(
        r#"
        function IsValid(e) return e ~= nil and e ~= NULL and e.gone == nil end
        local function body(x, z)
            return FAKE({ GetPos = function() return Vector(x, 0, z or 0) end, GetForward = function() return Vector(1, 0, 0) end, EyePos = function() return Vector(x, 0, 64) end, Health = function() return 50 end, GetMaxHealth = function() return 50 end, IsPlayer = function() return false end, IsNPC = function() return false end, IsNextBot = function() return false end, GetLifeState = function() return 0 end, OBBMaxs = function() return Vector(16, 16, 72) end })
        end
        function N.alive() return true end
        function N.disp() return D_HT end
        function N.body_target(e) return e:GetPos() end
        function N.nearest_player() end
        function AI.test_shoot() return true end
        -- Fires at 100 s. Returns whether it can fire while the rocket flies and after, the rest it takes, and whether it wants to reload.
        function FIRE(class)
            local foe, rocket = body(900), {}
            local gun = setmetatable({ shoot = function(st) st.missile = rocket end }, { __index = N.NW.weapon_rpg })
            local st = { e = body(0), maxs = Vector(13, 13, 72), class = class, brain = "sched", caps = class == "npc_combine_s" and 0 or 16777216, enemy = foe, firetarget = foe, mem = { [foe] = { last = 100 } }, def = {}, fovdot = 0.5, yaw = 0, wdef = gun, clip = gun.clip, burst_left = 1, firing = true }
            N.fire_tick(st, 100)
            assert(st.missile == rocket and not st.firing, "it did not fire")
            local flying = AI.gather(st, 100.1).COND_CAN_RANGE_ATTACK1 == true
            rocket.gone = true
            local C = AI.gather(st, 100.2)
            return flying, C.COND_CAN_RANGE_ATTACK1 == true, st.next_fire - 100, st.need_reload == true or C.COND_NO_PRIMARY_AMMO == true or C.COND_LOW_PRIMARY_AMMO == true
        end
        function REACH(x, z)
            local foe = body(x, z)
            local C = AI.gather({ e = body(0), maxs = Vector(13, 13, 72), class = "npc_citizen", enemy = foe, mem = { [foe] = { last = 100 } }, def = {}, fovdot = 0.5, wdef = N.NW.weapon_rpg }, 100)
            return C.COND_TOO_CLOSE_TO_ATTACK == true, C.COND_CAN_RANGE_ATTACK1 == true
        end
        function CLOSE(class)
            local foe = body(300)
            local st = { e = body(0), maxs = Vector(13, 13, 72), class = class, enemy = foe, prev_enemy = foe, npcstate = 3, mem = { [foe] = { last = 100, first = 0 } }, memory = {}, def = {}, fovdot = 0.5, wdef = N.NW.weapon_rpg }
            AI.gather(st, 100)
            return AI.CLASS[class].select(st)
        end
        "#,
    );
    // The distance on the ground and the height of the enemy, and whether it is too close.
    for (x, z, close) in [(476, 0, true), (484, 0, false), (300, 500, true), (500, 300, false)] {
        assert_eq!(e.run::<(bool, bool)>(&format!("return REACH({x}, {z})")), (close, !close), "an enemy at {x} units, {z} higher");
    }
    assert_eq!(e.run::<String>("return CLOSE('npc_metropolice')"), "SCHED_BACK_AWAY_FROM_ENEMY");
    assert_eq!(e.run::<String>("return CLOSE('npc_combine_s')"), "SCHED_COMBINE_ASSAULT");
    let (flying, after, rest, reload): (bool, bool, f64, bool) = e.run("return FIRE('npc_combine_s')");
    assert_eq!((flying, after, rest, reload), (false, true, 0.0, false), "a soldier waits for the end of its rocket only");
    let (_, after, rest, reload): (bool, bool, f64, bool) = e.run("return FIRE('npc_metropolice')");
    assert!(after && !reload && (4.0..=4.1).contains(&rest), "the police rests: {rest}");
}

/// Addons ask for a condition by the number of the COND table. The answers are those of the stock server.
#[test]
fn npc_conditions_answer_by_number() {
    let _alone = alone();
    let e = env("npc_conditions", cvar::Registry::new());
    let g = e.rt.lua.globals();
    let ienv = gmod::ienv(&e.rt.lua);
    g.set("N", ienv.get::<mlua::Table>("__lemni_npc").unwrap()).unwrap();
    g.set("AI", ienv.get::<mlua::Table>("__lemni_npc_ai").unwrap()).unwrap();
    let wrap: mlua::Function = ienv.get("__lemni_ent").unwrap();
    g.set("NPC", wrap.call::<mlua::Value>((5, 1, "npc_test")).unwrap()).unwrap();
    e.run::<()>(
        r#"
        NOW, GATHERED = 100, 0
        function CurTime() return NOW end
        FOE = setmetatable({}, { __index = { IsPlayer = function() return false end } })
        function IsValid(e) return e == FOE end
        function N.disp() return D_HT, PRIORITY end
        N.candidates = function() return {} end
        ST = { e = NPC, brain = "sched", conds = { COND_SEE_ENEMY = true }, mem = { [FOE] = { last = 100 } } }
        N.NPCS[NPC:EntIndex()] = ST
        function HAS(...) local o = {} for i, name in ipairs({ ... }) do o[i] = NPC:HasCondition(COND[name]) end return unpack(o) end
        "#,
    );
    assert_eq!(e.run::<(bool, bool)>("return HAS('SEE_ENEMY', 'NEW_ENEMY')"), (true, false));
    assert!(e.run::<bool>("return NPC:HasCondition('10') and NPC:HasCondition(1000000010) and not NPC:HasCondition(-1) and not NPC:HasCondition(300)"));
    assert!(e.run::<bool>("return not pcall(NPC.HasCondition, NPC, 'COND_SEE_ENEMY')"), "a name is not a number");
    assert!(e.run::<bool>("NPC:SetCondition(COND.HEAR_DANGER) local set = HAS('HEAR_DANGER') NPC:ClearCondition(COND.HEAR_DANGER) return set and not HAS('HEAR_DANGER')"));
    assert_eq!(e.run::<(String, String, f64, f64)>("return NPC:ConditionName(COND.SEE_ENEMY), NPC:ConditionName(200), NPC:ConditionID('COND_SEE_ENEMY'), NPC:ConditionID('SEE_ENEMY')"), ("COND_SEE_ENEMY".into(), "<<null>>".into(), 1000000010.0, -1.0));
    // The priority of the relationship decides how a hated enemy counts, and the answer holds until the next think.
    for (priority, want) in [(-1, (true, false, false)), (0, (false, true, false)), (10, (false, true, false)), (11, (false, false, true))] {
        assert_eq!(e.run::<(bool, bool, bool)>(&format!("PRIORITY = {priority} ST.conds = {{}} return HAS('SEE_DISLIKE', 'SEE_HATE', 'SEE_NEMESIS')")), want, "priority {priority}");
    }
    assert!(e.run::<bool>("NPC:ClearCondition(COND.SEE_NEMESIS) return not HAS('SEE_NEMESIS')"));
    // A brain without schedules gathers its conditions when an addon asks, at most every 0.1 seconds.
    e.run::<()>("function AI.gather(st) GATHERED = GATHERED + 1 st.conds = { COND_SEE_ENEMY = true } end ST.brain, ST.conds = 'turret', {}");
    assert_eq!(e.run::<(bool, f64)>("local a, b = HAS('SEE_ENEMY', 'SEE_ENEMY') return a and b, GATHERED"), (true, 1.0));
    assert_eq!(e.run::<f64>("NOW = 100.2 HAS('SEE_ENEMY') return GATHERED"), 2.0);
}

/// The numbers of schedules are those of the stock server, where a class has its own version of some of them.
#[test]
fn npc_schedules_answer_by_number() {
    let _alone = alone();
    let e = env("npc_schedules", cvar::Registry::new());
    let g = e.rt.lua.globals();
    let ienv = gmod::ienv(&e.rt.lua);
    g.set("N", ienv.get::<mlua::Table>("__lemni_npc").unwrap()).unwrap();
    g.set("AI", ienv.get::<mlua::Table>("__lemni_npc_ai").unwrap()).unwrap();
    let wrap: mlua::Function = ienv.get("__lemni_ent").unwrap();
    g.set("NPC", wrap.call::<mlua::Value>((5, 1, "npc_test")).unwrap()).unwrap();
    assert_eq!(e.run::<(f64, f64, f64)>("return ai.GetScheduleID('SCHED_FORCED_GO_RUN'), ai.GetScheduleID('SCHED_ESTABLISH_LINE_OF_FIRE_FALLBACK'), ai.GetScheduleID('FORCED_GO_RUN')"), (1000000072.0, 1000000036.0, -1.0));
    assert!(e.run::<bool>("for name in pairs(AI.defs) do if AI.sched_name[AI.sched_id[name]] ~= name then return false end end return true"), "each schedule has a number of its own");
    e.run::<()>(
        r#"
        function IsValid(e) return e ~= nil and e ~= NULL end
        function math.NormalizeAngle(a) return (a + 180) % 360 - 180 end
        N.NPCS[NPC:EntIndex()] = { e = NPC, idx = NPC:EntIndex(), class = "npc_zombie", brain = "sched", def = {}, conds = {}, mem = {}, memory = {}, entrel = {}, classrel = {}, enemy = NULL, yaw = 0 }
        function SET(id) NPC:SetSchedule(id) return NPC:GetCurrentSchedule() end
        "#,
    );
    // What is asked, and what runs.
    for (id, want) in [("SCHED_FORCED_GO_RUN", 72.0), ("'72'", 72.0), ("ai.GetScheduleID('SCHED_FORCED_GO_RUN')", 72.0), ("0", 1.0), ("-1", 1.0), ("100000", 1.0)] {
        assert_eq!(e.run::<f64>(&format!("return SET({id})")), want, "SetSchedule({id})");
    }
    let (chase, same, again): (f64, bool, f64) = e.run("local own = SET(SCHED_CHASE_ENEMY) return own, NPC:IsCurrentSchedule(SCHED_CHASE_ENEMY), SET(own)");
    assert!(chase > 87.0 && !same && again == chase, "a zombie chases with its own schedule, which can be given back to it");
    assert!(e.run::<bool>("local id = ai.GetScheduleID('SCHED_ZOMBIE_CHASE_ENEMY') return SET(id) == id - 1000000000 and NPC:IsCurrentSchedule(id) and NPC:IsCurrentSchedule(id - 1000000000)"));
    assert_eq!(e.run::<(f64, bool)>("SET(SCHED_FORCED_GO) local before = NPC:IsCurrentSchedule(SCHED_FORCED_GO) NPC:ClearSchedule() return NPC:GetCurrentSchedule(), before"), (-1.0, true));
    // Frozen by a condition, it stays so until the other one. Without a schedule, it then leaves the state of scripts (4).
    e.run::<()>("local st = N.NPCS[NPC:EntIndex()] st.npcstate = 4 function THINK() AI.maintain(st, 1) return NPC:GetCurrentSchedule() end");
    assert_eq!(e.run::<(f64, f64, f64)>("NPC:SetCondition(COND.NPC_FREEZE) local a, b = THINK(), THINK() NPC:SetCondition(COND.NPC_UNFREEZE) return a, b, THINK()"), (73.0, 73.0, 9.0), "SCHED_ALERT_STAND");
    assert!(e.run::<f64>("return N.NPCS[NPC:EntIndex()].npcstate") != 4.0);
}

/// The Lua state with the two NPC tables, `N` and `AI`, and three entities: `NPC`, `A` and `B`.
fn npc_env(name: &str) -> Env {
    let e = env(name, cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    let g = e.rt.lua.globals();
    for (name, from) in [("N", "__lemni_npc"), ("AI", "__lemni_npc_ai"), ("I", "__lemni_int"), ("__lemni_metas", "__lemni_metas"), ("__lemni_mapapi_test", "__lemni_mapapi"), ("AINET", "__lemni_ainet"), ("HIDDEN_API", "__lemni_ehidden")] {
        g.set(name, ienv.get::<mlua::Value>(from).unwrap()).unwrap();
    }
    let wrap: mlua::Function = ienv.get("__lemni_ent").unwrap();
    for (name, idx) in [("NPC", 205), ("A", 206), ("B", 207)] {
        g.set(name, wrap.call::<mlua::Value>((idx, 1, "npc_test")).unwrap()).unwrap();
    }
    e.run::<()>(
        r#"
        local EM = __lemni_metas.Entity
        I.E.serial, I.E.setint = function() return 1 end, function() end
        function IsValid(e) return e ~= nil and e ~= NULL end
        function GetConVar() end
        POS, YAW = {}, {}
        EM.GetPos = function(e) return POS[e] or Vector(0, 0, 0) end
        EM.GetForward, EM.GetRight = function() return Vector(1, 0, 0) end, function() return Vector(0, -1, 0) end
        EM.GetVelocity, EM.Health, EM.OBBMaxs = function() return Vector(0, 0, 0) end, function() return 100 end, function() return Vector(13, 13, 72) end
        EM.WorldSpaceCenter = function(e) return e:GetPos() + Vector(0, 0, 36) end
        EM.EyePos = function(e) return e:GetPos() + Vector(0, 0, 64) end
        -- Puts an NPC of a class on the ground, and returns its state.
        function PUT(e, class, x, y, more)
            POS[e] = Vector(x, y or 0, 0)
            local st = { e = e, idx = e:EntIndex(), class = class, brain = "sched", def = N.DEFS[class] or {}, cls = 0, yaw = 0, caps = (class == "npc_combine_s" or class == "npc_monk") and 0 or 16777216, conds = {}, mem = {}, entrel = {}, classrel = {}, ignore = {}, memory = {}, npcstate = 3, eye = 64, enemy = NULL, mins = Vector(-13, -13, 0), maxs = Vector(13, 13, 72), lookdist = 2048, fovdot = 0.2, onground = true }
            for k, v in pairs(more or {}) do st[k] = v end
            N.NPCS[st.idx], N.ANIM[st.idx] = st, st
            return st
        end
        "#,
    );
    e
}

/// An NPC covers each of its steps in several ticks. It only arrives at the end, and stops at once when it is told to or put elsewhere.
#[test]
fn an_npc_covers_its_step_tick_by_tick() {
    let _alone = alone();
    let e = npc_env("npc_glide");
    e.run::<()>(
        r#"
        I.E.setvec = function(i, key, x, y, z) if i == NPC:EntIndex() and key == "origin" then POS[NPC] = Vector(x, y, z) end end
        function STEP()
            ST = PUT(NPC, "npc_citizen", 0, 0, { moving = true, route = {} })
            I.E.glide(ST, Vector(0, 0, 0), Vector(21, 0, 7), 7, true)
        end
        function AFTER(n)
            for _ = 1, n do if ST.glide then I.E.glide_tick(ST) end end
            return POS[NPC].x, POS[NPC].z, ST.glide ~= nil, ST.arrived == true
        end
        STEP()
        "#,
    );
    let after = |n: u32| e.run::<(f64, f64, bool, bool)>(&format!("return AFTER({n})"));
    assert_eq!(after(0), (3.0, 1.0, true, false), "it leaves at once");
    assert_eq!(after(5), (18.0, 6.0, true, false));
    assert_eq!(after(1), (21.0, 7.0, false, true));
    e.run::<()>("STEP() POS[NPC] = Vector(500, 0, 0)");
    assert_eq!(after(3), (500.0, 0.0, false, false), "it was put elsewhere");
    e.run::<()>("STEP() ST.moving = false");
    assert_eq!(after(3), (3.0, 1.0, false, false), "it was stopped");
}

/// An NPC shoots past the other enemies, but not when a wall, a friend or a member of its squad stands near the line.
#[test]
fn npcs_hold_their_fire_behind_a_friend() {
    let _alone = alone();
    let e = npc_env("npc_line_of_fire");
    e.run::<()>(
        r#"
        FRIENDS = {}
        function N.disp(_, c) return FRIENDS[c] and D_LI or D_HT end
        function N.shot_block() return MET end
        function N.candidates() return { n = 0, idx = {} } end
        function Entity(i) return i == 206 and A or i == 207 and B or nil end
        -- What keeps a soldier from shooting at an enemy 900 units ahead, when its shot meets `met` and a soldier of its squad stands there.
        function LINE(met, x, y)
            local en = PUT(A, "npc_citizen", 900)
            local mate = PUT(B, "npc_combine_s", x, y)
            local st = PUT(NPC, "npc_combine_s", 0, 0, { enemy = A, squad = "s", caps = 1822956609, prof = 2 })
            N.SQUADS.s = { [NPC] = true, [B] = true }
            MET = met
            local C = {}
            return AI.test_shoot(st, POS[NPC], A:EyePos(), C), next(C) or ""
        end
        "#,
    );
    let line = |code: &str| e.run::<(bool, String)>(&format!("return LINE({code})"));
    assert_eq!(line("nil, -300, 0"), (true, String::new()), "nothing in the way");
    assert_eq!(line("0, -300, 0"), (false, "COND_WEAPON_SIGHT_OCCLUDED".into()), "a wall");
    assert_eq!(line("207, -300, 0"), (true, String::new()), "another enemy");
    e.run::<()>("FRIENDS[B] = true");
    let friend = || (false, "COND_WEAPON_BLOCKED_BY_FRIEND".to_string());
    assert_eq!(line("207, -300, 0"), friend());
    // Where the soldier of the squad stands: in the cone of the shot, next to the shooter, beside the cone, behind the enemy.
    for (x, y, clear) in [(400, 40, false), (100, 30, false), (400, 90, true), (1000, 0, true)] {
        assert_eq!(line(&format!("nil, {x}, {y}")).0, clear, "a soldier of the squad at {x}, {y}");
    }
}

/// An NPC shoots at an enemy that shows only its head, on a roof, or only its body.
#[test]
fn npcs_shoot_at_the_part_of_an_enemy_they_can_reach() {
    let _alone = alone();
    let e = npc_env("npc_parts");
    e.run::<()>(
        r#"
        function N.disp() return D_HT end
        function N.nearest_player() end
        -- Only the shots that end between two heights go through. The eyes of the enemy are at 64.
        function N.shot_block(_, _, to) return (to.z < LOW or to.z > HIGH) and 0 or nil end
        function SHOOTS(class, low, high)
            LOW, HIGH = low, high
            PUT(A, "npc_citizen", 900)
            local C = AI.gather(PUT(NPC, class, 0, 0, { enemy = A, mem = { [A] = { last = 100, first = 0 } }, wdef = N.NW.weapon_smg1 }), 100)
            return C.COND_CAN_RANGE_ATTACK1 == true, C.COND_WEAPON_SIGHT_OCCLUDED == true
        end
        "#,
    );
    for class in ["npc_alyx", "npc_barney", "npc_citizen", "npc_combine_s", "npc_metropolice"] {
        for (part, low, high, shoots) in [("the head", 64.0, 99.0, true), ("the body", 0.0, 63.99, true), ("nothing", 65.0, 99.0, false)] {
            assert_eq!(e.run::<(bool, bool)>(&format!("return SHOOTS('{class}', {low}, {high})")), (shoots, !shoots), "{class} reaches {part}");
        }
    }
}

/// The heights at which a stock server aims, and those from which its NPCs shoot.
#[test]
fn npcs_aim_and_shoot_from_the_heights_of_stock() {
    let _alone = alone();
    let e = npc_env("npc_heights");
    for (class, tall, eye, want) in [("npc_combine_s", 72, 66, 46.5), ("npc_zombie", 72, 64, 45.5), ("npc_antlion", 64, 24, 24.0), ("npc_headcrab", 24, 16, 6.0), ("npc_antlionguard", 100, 90, 63.75)] {
        let z: f64 = e.run(&format!("PUT(NPC, '{class}', 0, 0, {{ eye = {eye}, maxs = Vector(13, 13, {tall}) }}) return NPC:BodyTarget(Vector(0, 0, 0)).z"));
        assert!((z - want).abs() < 0.1, "{class}: {z}");
    }
    // At random between the bottom of the chest and the eyes.
    let (low, high): (f64, f64) = e.run("PUT(NPC, 'npc_zombie', 0) local a, b = 99, 0 for _ = 1, 500 do local z = NPC:BodyTarget(Vector(0, 0, 0), true).z a, b = math.min(a, z), math.max(b, z) end return a, b");
    assert!(low >= 27.0 && low < 35.0 && high <= 64.0 && high > 56.0, "{low} to {high}");
    for (class, weapon, want) in [("npc_combine_s", "smg", (57.0, 8.0)), ("npc_combine_s", "shotgun", (36.0, 8.0)), ("npc_citizen", "smg", (55.0, 0.0)), ("npc_vortigaunt", "smg", (48.0, 0.0))] {
        assert_eq!(e.run::<(f64, f64)>(&format!("return N.gun_at({{ class = '{class}', wdef = {{ t = '{weapon}' }} }})")), want, "{class} {weapon}");
    }
}

/// The eyes of people follow the attachment of their model, turned and scaled with them; those of zombies stay above their feet.
#[test]
fn npcs_see_from_the_eyes_of_their_model() {
    let _alone = alone();
    let e = npc_env("npc_eyes");
    e.run::<()>(
        r#"
        local EM = __lemni_metas.Entity
        EM.LookupAttachment = function(_, name) return name == "eyes" and 1 or 0 end
        EM.GetAttachment = function(e) return { Pos = e:GetPos() + Vector(-1, 5, 64) } end
        EM.GetAngles, EM.GetModelScale = function() return Angle(0, 90, 0) end, function() return 1 end
        function EYES(class) PUT(NPC, class, 100, 0, { m = {} }) return I.E.npc_eye(NPC, NPC:EntIndex()) end
        "#,
    );
    let eye = |yaw: i32| e.run::<(f64, f64, f64)>(&format!("local a = EYES('npc_citizen') __lemni_metas.Entity.GetAngles = function() return Angle(0, {yaw}, 0) end a = I.E.npc_eye(NPC, NPC:EntIndex()) return a.x, a.y, a.z"));
    let near = |a: (f64, f64, f64), b: (f64, f64, f64)| (a.0 - b.0).abs() + (a.1 - b.1).abs() + (a.2 - b.2).abs() < 0.01;
    let at = eye(90);
    assert!(near(at, (99.0, 5.0, 64.0)), "{at:?}");
    assert!(e.run::<bool>("return EYES('npc_zombie') == nil and EYES('npc_combine_s') == nil"), "fixed heights");
    let cycle: f64 = e.run("EYES('npc_citizen') NPC:SetCycle(0 / 0) return NPC:GetCycle()");
    assert_eq!(cycle, 0.0, "a cycle that is no number would break what is kept per cycle");
}

/// The search for a point in the cone of fire never ends when the bias is out of its range.
#[test]
fn an_absurd_shot_bias_does_not_hang_the_server() {
    let _alone = alone();
    let e = npc_env("npc_bias");
    e.run::<()>("function math.Rand(a, b) return a + (b - a) * math.random() end");
    e.run::<()>("function GetConVar(name) return name:find('^ai_shot_bias_m') and { GetFloat = function() return BIAS end } or nil end");
    for bias in ["65535", "-1e30", "0 / 0", "1 / 0"] {
        let off: f64 = e.run(&format!("BIAS = {bias} local d = I.E.apply_spread(Vector(1, 0, 0), 0.1, 0.5) return d:Distance(Vector(1, 0, 0))"));
        assert!(off <= 0.1001, "{bias}: {off}");
    }
}

/// The dupe of a player may hold any number: as the index of a bone or of a slot, NaN is out of range, not an error.
#[test]
fn an_index_that_is_no_number_is_out_of_range() {
    let _alone = alone();
    let e = npc_env("npc_nan");
    e.run::<()>(
        r#"
        local nan = 0 / 0
        assert(NPC:GetPhysicsObjectNum(nan) == nil)
        NPC:ManipulateBoneScale(nan, Vector(1, 1, 1))
        NPC:ManipulateBonePosition(nan, Vector(1, 1, 1))
        NPC:SetFlexWeight(nan, 1)
        NPC:SetLayerWeight(nan, 1)
        assert(not IsValid(Entity(nan)))
        "#,
    );
}

/// Stock raises an error in a method of an entity that is gone, and addons count on it to stop there. Our own code calls
/// these methods without looking, and a few methods answer for any entity.
#[test]
fn a_method_of_an_entity_that_is_gone_raises_an_error() {
    let _alone = alone();
    let e = env("gone", cvar::Registry::new());
    let wrap: mlua::Function = gmod::ienv(&e.rt.lua).get("__lemni_ent").unwrap();
    e.rt.lua.globals().set("ENT", wrap.call::<mlua::Value>((300, 1, "prop_physics")).unwrap()).unwrap();
    e.rt.lua.globals().set("NEXT", wrap.call::<mlua::Value>((300, 2, "prop_physics")).unwrap()).unwrap();
    gmod::iload(&e.rt.lua, "function FROM_OURS(e) local p = e:GetPos() return p end function ENDS_WITH(e) return e:GetPos() end", "=lemni_test").exec().unwrap();
    e.run::<()>(
        r#"
        local function fails(f, why)
            local ok, err = pcall(f)
            assert(not ok and err:find(why, 1, true), tostring(err))
        end
        for _, e in ipairs({ NULL, ENT }) do
            assert(e:EntIndex() == 0 and not e:IsValid() and not e:IsPlayer() and e == NULL)
            fails(function() e:GetPos() end, "Tried to use a NULL entity!")
            fails(function() e:SetAngles(5) end, "Tried to use a NULL entity!")
            fails(function() local get = FindMetaTable("Entity").GetPos get(e) end, "Tried to use a NULL entity!")
            fails(function() local function last() return e:GetPos() end local p = last() end, "Tried to use a NULL entity!")
        end
        -- The entity that took the number is another one.
        assert(NEXT:EntIndex() == 300 and tostring(ENT) == "[NULL Entity]")
        fails(function() FindMetaTable("PhysObj").Wake(NULL) end, "PhysObj expected")
        local E = FindMetaTable("Entity")
        assert(E.IsValid(nil) == false and E.EntIndex(nil) == 0 and E.IsWorld(nil) == false)
        assert(FROM_OURS(NULL) == Vector(0, 0, 0))
        util.ENDS_WITH = ENDS_WITH
        local p = util.ENDS_WITH(NULL)
        assert(p == Vector(0, 0, 0))
        "#,
    );
}

/// On stock the engine never calls what an addon puts in place of a function of the game: nor does our own code.
#[test]
fn what_an_addon_replaces_does_not_reach_our_own_code() {
    let _alone = alone();
    let e = env("kept", cvar::Registry::new());
    let wrap: mlua::Function = gmod::ienv(&e.rt.lua).get("__lemni_ent").unwrap();
    for (name, class) in [("PROP", "prop_physics"), ("NPC", "npc_citizen"), ("PLY", "player")] {
        e.rt.lua.globals().set(name, wrap.call::<mlua::Value>((if class == "player" { 1 } else { 300 }, 1, class)).unwrap()).unwrap();
    }
    gmod::iload(&e.rt.lua, "function OURS(e, v) e:SetHealth(7) e:EmitSound('a') return e:GetClass(), e:IsPlayer(), util.CRC('a'), math.floor(1.5), pcall(type, 1) end function NOTHING(e) return e.SetHealthy end", "=lemni_test").exec().unwrap();
    let before: (String, bool, String, i32, bool, String) = e.run("return OURS(PROP)");
    // Until then, our libraries and the tests may still change these functions.
    e.run::<()>("OLD = FindMetaTable('Entity').GetClass FindMetaTable('Entity').GetClass = function() return 'changed' end assert(OURS(PROP) == 'changed') FindMetaTable('Entity').GetClass = OLD");
    e.rt.keep_own_functions().unwrap();
    e.run::<()>(
        r#"
        SEEN = {}
        local function replace(t, name) local old = t[name] t[name] = function(...) SEEN[#SEEN + 1] = name return old(...) end end
        for _, class in ipairs({ "Entity", "Player", "NPC" }) do local m = FindMetaTable(class) for _, n in ipairs({ "SetHealth", "EmitSound", "GetClass", "IsPlayer" }) do if rawget(m, n) then replace(m, n) end end end
        replace(util, "CRC") replace(math, "floor") replace(_G, "pcall") replace(_G, "type")
        "#,
    );
    assert_eq!(e.run::<(String, bool, String, i32, bool, String)>("return OURS(PROP)"), before);
    e.run::<()>(
        r#"
        OURS(NPC) OURS(PLY)
        assert(#SEEN == 0, table.concat(SEEN, " "))
        assert(PLY:IsPlayer() and PROP:GetClass() == "prop_physics" and math.floor(2.5) == 2)
        assert(#SEEN == 3, "addons still see what they replace: " .. table.concat(SEEN, " "))
        assert(NOTHING(PROP) == nil)
        -- The files of the game and some addons look for the methods themselves.
        for _, class in ipairs({ "Entity", "Player", "NPC" }) do
            local meta, entity = FindMetaTable(class), FindMetaTable("Entity")
            meta.__index = function(e, k) local v = meta[k] if v == nil then v = entity[k] end if v == nil then v = entity.GetTable(e)[k] end return v end
        end
        SEEN = {}
        OURS(NPC) OURS(PLY) OURS(PROP)
        assert(#SEEN == 0, table.concat(SEEN, " "))
        -- An addon that replaces `pcall` and asks who calls it does not go round in circles.
        local function who() return debug.getinfo(2, "S").short_src end
        local old = pcall function pcall(...) who() return old(...) end
        assert(pcall(function() end) and debug.getinfo(1, "S").what ~= "C")
        pcall = old
        "#,
    );
    // The other objects with methods of the same name answer to our code too.
    let missing: String = gmod::iload(
        &e.rt.lua,
        r#"
        local out = ""
        for class, meta in pairs(__lemni_metas) do
            if rawget(meta, "MetaID") ~= 9 or class == "PhysObj" then
                for ours, name in pairs(__lemni_own) do
                    if rawget(meta, name) and (type(rawget(meta, "__index")) ~= "table" or meta.__index[ours] ~= rawget(meta, name)) then out = out .. class .. ":" .. name .. " " end
                end
            end
        end
        return out
        "#,
        "=lemni_test",
    )
    .eval()
    .unwrap();
    assert_eq!(missing, "");
}

/// A NextBot of an addon (DrGBase) writes methods that the game gives to NPCs and players only: our code calls those of the bot.
#[test]
fn our_code_calls_the_methods_that_a_script_adds() {
    let _alone = alone();
    let e = env("kept_own", cvar::Registry::new());
    let wrap: mlua::Function = gmod::ienv(&e.rt.lua).get("__lemni_ent").unwrap();
    e.rt.lua.globals().set("BOT", wrap.call::<mlua::Value>((300, 1, "drgbase_nextbot")).unwrap()).unwrap();
    gmod::iload(&e.rt.lua, "function OURS(e) return e.GetEnemy and e:GetEnemy(), e.GetActiveWeapon and e:GetActiveWeapon(), e:GetClass() end", "=lemni_test").exec().unwrap();
    e.run::<()>(
        r#"
        function CHECK(what)
            local t = FindMetaTable("Entity").GetTable(BOT)
            t.GetEnemy, t.GetActiveWeapon = nil, nil
            assert(OURS(BOT) == nil, what)
            t.GetEnemy, t.GetActiveWeapon = function(e) return e == BOT and "enemy" end, function() return "weapon" end
            t.GetClass = function() return "never called, as on stock" end
            local enemy, weapon, class = OURS(BOT)
            assert(enemy == "enemy" and weapon == "weapon" and class == "drgbase_nextbot", what)
        end
        CHECK("before the first addon")
        "#,
    );
    e.rt.keep_own_functions().unwrap();
    e.run::<()>(
        r#"
        CHECK("with our __index")
        local entity = FindMetaTable("Entity")
        function entity:__index(k) local v = entity[k] if v ~= nil then return v end local t = entity.GetTable(self) return t and t[k] end
        CHECK("with the __index of the game")
        "#,
    );
}

/// `game.AddAmmoType` and `game.BuildAmmoTypes` are scripts of the game, which replace ours after we kept a copy of the library.
#[test]
fn ammo_types_of_addons_exist() {
    let _alone = alone();
    let e = env("ammo", cvar::Registry::new());
    e.rt.keep_own_functions().unwrap();
    e.run::<()>(
        r#"
        local types = {}
        function game.AddAmmoType(t) types[#types + 1] = t end
        function game.BuildAmmoTypes() return types end
        game.AddAmmoType({ name = "Nuclear_Warhead", dmgtype = DMG_BLAST })
        game.AddAmmoType({ name = "Few", dmgtype = 2, maxcarry = 7, plydmg = 12 })
        "#,
    );
    gmod::ienv(&e.rt.lua).get::<mlua::Function>("__lemni_build_ammo").unwrap().call::<()>(()).unwrap();
    e.run::<()>(
        r#"
        local a, b = game.GetAmmoID("nuclear_warhead"), game.GetAmmoID("Few")
        assert(a > 0 and b == a + 1 and game.GetAmmoID("none") == -1, a)
        assert(game.GetAmmoName(a) == "Nuclear_Warhead" and game.GetAmmoMax(a) == 9999 and game.GetAmmoMax(b) == 7 and game.GetAmmoPlayerDamage(b) == 12)
        -- What an addon leaves out, as the stock server fills it in.
        local d = game.GetAmmoData(a)
        assert(d.plydmg == 10 and d.npcdmg == 10 and d.maxcarry == 9999 and d.force == 1000 and d.tracer == 0 and d.minsplash == 0 and d.maxsplash == 0)
        "#,
    );
}

/// A variable number of values, returned or passed on by a function that may also make a closure, all arrive once compiled.
/// They were lost when some other function kept a closure open: the chat of DarkRP stopped, and this test crashed.
#[test]
fn compiled_code_keeps_a_variable_number_of_results() {
    let _alone = alone();
    let e = env("multres", cvar::Registry::new());
    e.run::<()>(
        r#"
        function MULTI(...) return ... end
        function TAIL(make, ...) if make then local v = ... return function() return v end end return MULTI(pcall(MULTI, ...)) end
        function RETURNS(make, ...) if make then local v = ... return function() return v end end return 0, pcall(MULTI, ...) end
        function LOOP(f, want) local bad = 0 for i = 1, 2000 do if select('#', f(false, i, 2, 3)) ~= want then bad = bad + 1 end end return bad end
        "#,
    );
    e.run::<()>("assert(LOOP(TAIL, 4) == 0) assert(LOOP(RETURNS, 5) == 0)");
    e.run::<()>("local open = 0 function KEEP() return open end assert(LOOP(TAIL, 4) == 0) assert(LOOP(RETURNS, 5) == 0)");
}

/// The ball of a player that bounces towards another player does not follow that player, and goes on.
#[test]
fn the_ball_of_a_player_does_not_seek_players() {
    let _alone = alone();
    let e = npc_env("npc_ball");
    let out: String = gmod::iload(
        &e.rt.lua,
        r#"
        local I, EM = __lemni_int, __lemni_metas.Entity
        EM.Health, EM.IsEffectActive = function() return 100 end, function() return false end
        EM.WorldSpaceCenter = function() return Vector(100, 0, 0) end
        ents.FindInSphere = function() return FOUND end
        util.TraceLine = function() return { Fraction = 1 } end
        local function seek(found)
            FOUND = { found }
            local p = { vel = Vector(995, 100, 0), e = NPC }
            I.ball_seeks(p, Vector(0, 0, 0))
            return p.vel.y < 1 and "follows" or "straight on"
        end
        EM.IsPlayer, EM.IsNPC = function() return true end, function() return false end
        __lemni_metas.NPC.IsPlayer, __lemni_metas.NPC.IsNPC = EM.IsPlayer, EM.IsNPC
        local player = seek(NPC)
        EM.IsPlayer, EM.IsNPC = EM.IsNPC, EM.IsPlayer
        __lemni_metas.NPC.IsPlayer, __lemni_metas.NPC.IsNPC = EM.IsPlayer, EM.IsNPC
        __lemni_metas.NPC.Classify = function() return 9 end
        return player .. ", " .. seek(NPC)
        "#,
        "=lemni_test",
    )
    .eval()
    .unwrap();
    assert_eq!(out, "straight on, follows");
}

/// Addons that send the errors of a server elsewhere listen to this hook.
#[test]
fn errors_reach_the_hook_on_lua_error() {
    let _alone = alone();
    let e = env("on_lua_error", cvar::Registry::new());
    e.run::<()>(
        r##"
        hook = { GetTable = function() return { OnLuaError = { x = true } } end }
        function hook.Call(name, gm, ...) GOT = { name, n = select("#", ...), ... } if BAD then BAD = BAD + 1 error("bad hook") end end
        "##,
    );
    e.rt.run_chunk("addons/some_addon/lua/a.lua", "local function f() error('oops') end f()");
    e.run::<()>(
        r##"
        assert(GOT[1] == "OnLuaError" and GOT.n == 5 and GOT[3] == "server" and GOT[5] == "some_addon" and GOT[6] == "0")
        assert(GOT[2] == "addons/some_addon/lua/a.lua:1: oops", GOT[2])
        local s = GOT[4]
        assert(s[1].Function == "error" and s[1].File == "[C]" and s[1].Line == -1)
        assert(s[2].Function == "f" and s[2].File == "addons/some_addon/lua/a.lua" and s[2].Line == 1)
        ErrorNoHalt("a", 5, "\n")
        assert(GOT[2] == "a5\n" and GOT.n == 3)
        GOT, BAD = nil, 0
        ErrorNoHaltWithStack("b")
        assert(GOT[2] == "b" and BAD == 1)
        umsg.Start("x") umsg.Start("y")
        assert(GOT[2] == "umsg.Start: Starting new message without ending the old one!")
        umsg.End()
        "##,
    );
}

/// A player who types "nan" where an addon expects an amount would pass its checks: NaN is neither too small nor too big.
#[test]
fn nan_and_inf_are_words_not_numbers() {
    let _alone = alone();
    let e = env("words", cvar::Registry::new());
    e.run::<()>(
        r#"
        for _, s in ipairs({ "nan", "-nan", "NaN", "inf", "+inf", "-INF", "infinity" }) do
            assert(tonumber(s) == nil, s)
            assert(not pcall(function() return s + 1 end), s)
        end
        assert(tonumber("1e400") == 1 / 0 and tonumber(" 0x10 ") == 16 and tonumber("-5.5") == -5.5)
        "#,
    );
}

/// Read on the stock server.
#[test]
fn texts_become_numbers_as_on_stock() {
    let _alone = alone();
    let e = env("texts", cvar::Registry::new());
    e.run::<()>(
        r#"
        for s, n in pairs({ ["0x10"] = 16, [" 5"] = 5, ["+5"] = 5, [".5"] = 0.5, ["5."] = 5, ["00012"] = 12, ["-inf"] = -1 / 0, ["1e400"] = 1 / 0 }) do
            assert(util.JSONToTable('{"' .. s .. '":"a"}')[n] == "a", s)
            local t = util.KeyValuesToTable('"a" { "' .. s .. '" "b" "x" "' .. s .. '" }')
            assert(t[n] == "b" and t.x == (s ~= "0x10" and n or s), s)
        end
        for _, s in ipairs({ "nan", "5 ", "5x", "1,5", "0x", "0x+5" }) do
            assert(util.JSONToTable('{"' .. s .. '":"a"}')[s] == "a", s)
            assert(util.KeyValuesToTable('"a" { "' .. s .. '" "b" }')[s] == "b", s)
        end
        for s, v in pairs({ ["1 2 3"] = Vector(1, 2, 3), [" -1 .5 3x"] = Vector(-1, 0.5, 3), ["5x 1 2"] = Vector(), ["1 2"] = Vector(), [""] = Vector(), ["1-2+3"] = Vector(1, -2, 3), ["0x10 1e1 1e"] = Vector(16, 10, 1), ["1 2 0xg"] = Vector(), ["0b1 2 3"] = Vector(), ["-inf 1 2"] = Vector(-1 / 0, 1, 2), ["1"] = Vector(1, 0, 0), ["x"] = Vector() }) do
            assert(Vector(s) == v, s)
        end
        assert(Vector("nan 1 2").x ~= Vector("nan 1 2").x and Vector("nan 1 2").z == 2)
        assert(Vector("4", "5", "6") == Vector(4, 5, 6) and Vector("x", 5) == Vector(0, 5, 0) and Vector("1 2 3", 5, 6) == Vector(1, 2, 3))
        assert(Angle("4", "5", "6") == Angle(4, 5, 6) and Angle("1 2 3") == Angle(1, 2, 3))
        local c = CreateConVar("t_int", "1e400")
        for s, n in pairs({ ["1e400"] = -2147483648, ["-1e20"] = -2147483648, ["2147483648"] = -2147483648, ["-5.7"] = -5, ["12.9"] = 12 }) do
            c:SetString(s)
            assert(c:GetInt() == n, s)
        end
        "#,
    );
}

/// The patterns that stock refuses. Addons test the answer with `if files then`.
#[test]
fn file_find_returns_nothing_for_a_pattern_out_of_the_game() {
    let _alone = alone();
    let e = env("find", cvar::Registry::new());
    e.run::<()>(
        r##"
        for _, p in ipairs({ "../*", "a/../b/*", "/etc/*", "c:/*", "a\nb*", "./*", "a?", 'a"*', string.rep("a", 260) }) do
            for _, id in ipairs({ "GAME", "LUA", "DATA" }) do assert(file.Find(p, id) == nil, p) end
        end
        for _, p in ipairs({ "nope/*", "nope/", "é*", string.rep("a", 259) }) do assert(#file.Find(p, "GAME") == 0, p) end
        assert(Material("") == nil)
        "##,
    );
}

/// With `rusty_entity_hibernation`, an NPC far from the players thinks once per interval, but only while nothing happens
/// to it: an enemy wakes it up at once.
#[test]
fn npcs_far_from_players_rest_until_something_happens() {
    let _alone = alone();
    let e = npc_env("npc_rest");
    let think: mlua::Function = gmod::ienv(&e.rt.lua).get("__lemni_ent_think").unwrap();
    e.rt.lua.globals().set("__lemni_ent_think", think).unwrap();
    e.run::<()>(
        r#"
        local now, human = 100, Vector(0, 0, 0)
        player.GetHumans = function() return { A } end
        I.E.layers_think = function() end
        -- How many times an NPC thinks in two seconds.
        function THINKS(far, more, on)
            local st = PUT(NPC, "npc_combine_s", far, 0, more)
            st.npc, st.next_think, POS[A] = true, 0, human
            -- The console variables are read again when this gets to 66.
            I.E.hib_d2, I.E.hib_iv, I.E.sweep_n = on ~= false and 1500 * 1500 or nil, 1, -200
            local n, last = 0, nil
            for _ = 1, 132 do
                now = now + 0.015
                st.enemy, st.moving, st.onground = more and more.enemy or NULL, more and more.moving, true
                __lemni_ent_think(now)
                if st.last_think ~= last then n, last = n + 1, st.last_think end
            end
            return n
        end
        -- Ticks before an NPC that has just started to rest thinks again, once something happened to it.
        function WAKES(what)
            THINKS(5000)
            local st = N.NPCS[NPC:EntIndex()]
            local function ticks()
                local last = st.last_think
                for i = 1, 100 do
                    now = now + 0.015
                    __lemni_ent_think(now)
                    if st.last_think ~= last then return i end
                end
            end
            ticks()
            what(st)
            return ticks()
        end
        "#,
    );
    let thinks = |code: &str| e.run::<i32>(&format!("return THINKS({code})"));
    let (near, off, far) = (thinks("500"), thinks("5000, nil, false"), thinks("5000"));
    assert!((15..=21).contains(&near) && (15..=21).contains(&off), "{near} near, {off} without the setting");
    assert!((2..=3).contains(&far), "{far} far away");
    assert!(thinks("5000, { enemy = B }") >= 15, "it has an enemy");
    assert!(thinks("5000, { moving = true }") >= 15, "it goes somewhere");
    for what in ["st.enemy = B", "NPC:SetSchedule(1)", "local d = DamageInfo() d:SetDamage(1) NPC:TakeDamageInfo(d)"] {
        let wakes = e.run::<i32>(&format!("return WAKES(function(st) {what} end)"));
        assert!(wakes <= 7, "{wakes} ticks to wake up after {what}");
    }
    assert!(e.run::<i32>("return WAKES(function() end)") > 60, "nothing happened");
    e.run::<()>("I.E.hib_policy[NPC] = 1 -- rusty.SetHibernation(NPC, 1)");
    assert!(thinks("5000") >= 15, "never hibernates");
    e.run::<()>("I.E.hib_policy[NPC] = 2");
    let always = thinks("500, nil, false");
    assert!((2..=3).contains(&always), "{always} when it always hibernates");
}

/// An NPC gains and loses its full speed + 50 per second: at the start, before a corner, at the end of the route and behind
/// somebody. A headcrab goes at once at full speed.
#[test]
fn npcs_speed_up_and_slow_down_like_stock() {
    let _alone = alone();
    let e = npc_env("npc_pace");
    e.run::<()>(
        r#"
        I.E.trace_fill, I.E.trace_run = nil, nil
        -- Walks a route on the floor. Returns the time, the best speed, and the speed at the first corner.
        function WALK(class, route, wall)
            local st = PUT(NPC, class, 0, 0, { si = { speed = 200 }, route = {}, step = 18, rate = 1 })
            for _, w in ipairs(route) do st.route[#st.route + 1] = { x = w[1], y = w[2], z = 0, nav = 0 } end
            I.E.slow_run = function()
                local T = I.E.SLOWT
                for k = 16, 32 do T[k] = 0 end
                local f = wall and wall < T[3] and (wall - T[0]) / (T[3] - T[0]) or 1
                return f, f < 1 and A:EntIndex() or -1
            end
            local now, dt, best, corner = 100, 0.015, 0, nil
            while st.route[1] and now < 130 do
                local pos, w = POS[NPC], st.route[1]
                local to = Vector(w.x, w.y, 0) - pos
                local dist = to:Length()
                local go = math.min(I.E.pace(st, pos, to / dist, dist, dt, now), dist)
                if wall and pos.x + go >= wall then break end
                POS[NPC] = pos + to / dist * go
                best = math.max(best, go / dt)
                if go >= dist - 0.01 then corner = corner or go / dt table.remove(st.route, 1) end
                now = now + dt
            end
            return now - 100, best, corner or 0, st.pace or 0
        end
        "#,
    );
    let walk = |code: &str| e.run::<(f64, f64, f64, f64)>(&format!("return WALK({code})"));
    // The way at full speed, and what the start and the end add: 500 / 200 + 200 / 250.
    let (time, best, ..) = walk("'npc_citizen', { { 500, 0 } }");
    assert!((time - 3.3).abs() < 0.1 && (best - 200.0).abs() < 1.0, "{time} s, {best}");
    let (_, best, corner, _) = walk("'npc_citizen', { { 250, 0 }, { 250, 250 } }");
    assert!(best > 199.0 && corner < 50.0, "{corner} in the corner");
    let (_, _, corner, _) = walk("'npc_citizen', { { 250, 0 }, { 500, 20 } }");
    assert!(corner > 190.0, "{corner} where the route is almost straight");
    let (_, best, _, last) = walk("'npc_citizen', { { 500, 0 } }, 300");
    assert!(best > 199.0 && last < 100.0, "{last} behind somebody");
    let (time, ..) = walk("'npc_headcrab', { { 500, 0 } }");
    assert!((time - 2.5).abs() < 0.05, "{time} s");
}

/// The pause after a burst and the length of the next one: none for a soldier or Grigori who stand, short after a long one for a companion
/// next to its enemy, long for the pistol of the police.
#[test]
fn npcs_rest_between_bursts_like_stock() {
    let _alone = alone();
    let e = npc_env("npc_bursts");
    e.run::<()>(
        r#"
        function N.alive() return true end
        EPISODIC = 0
        function GetConVar(name) return name == "hl2_episodic" and { GetFloat = function() return EPISODIC end } or nil end
        function GUN(class, weapon, dist, more)
            PUT(A, "npc_zombie", dist)
            local gun = setmetatable({ shoot = function() end }, { __index = N.NW[weapon] })
            if class == "npc_metropolice" then gun = N.NW[weapon] gun.shoot = function() end end
            local st = PUT(NPC, class, 0, 0, { wdef = gun, conds = { COND_CAN_RANGE_ATTACK1 = true }, caps = class == "npc_citizen" and 2141199425 or nil, npcstate = 4, last_think = 99 })
            for k, v in pairs(more or {}) do st[k] = v end
            return st
        end
        -- Bursts that end at 100 s: the shots of the next ones and the rests, the least and the most of each.
        function REST(class, weapon, dist, run)
            local st = GUN(class, weapon, dist)
            local lo, hi, from, to, odd = 99, 0, 99, 0, false
            for i = 1, 300 do
                st.firing, st.firetarget, st.burst_left, st.movefire, st.next_shot, st.clip = true, A, 1, run, 0, 30
                N.fire_tick(st, 100)
                local rest = st.next_fire - 100
                N.start_burst(st, A, 100, run)
                if i > 1 then lo, hi, from, to, odd = math.min(lo, st.burst_left), math.max(hi, st.burst_left), math.min(from, rest), math.max(to, rest), odd or st.burst_left % 2 == 1 end
            end
            return lo, hi, from, to, odd
        end
        "#,
    );
    let rest = |code: &str| e.run::<(i32, i32, f64, f64, bool)>(&format!("return REST({code})"));
    let check = |code: &str, shots: (i32, i32), (least, most): (f64, f64), odd: bool| {
        let (lo, hi, from, to, o) = rest(code);
        assert_eq!((lo, hi, o), (shots.0, shots.1, odd), "shots of {code}");
        assert!(from >= least - 1e-9 && to <= most + 1e-9 && to - from >= (most - least) * 0.8, "{code} rests from {from} to {to}");
    };
    check("'npc_combine_s', 'weapon_smg1', 400", (2, 5), (0.0, 0.0), true);
    check("'npc_combine_s', 'weapon_smg1', 400, true", (2, 5), (0.3, 0.6), true);
    check("'npc_monk', 'weapon_smg1', 400", (1, 1), (0.0, 0.0), true);
    check("'npc_monk', 'weapon_smg1', 400, true", (2, 5), (0.3, 0.6), true);
    check("'npc_citizen', 'weapon_smg1', 400", (2, 5), (0.3, 0.6), true);
    check("'npc_citizen', 'weapon_smg1', 100", (4, 10), (0.18, 0.36), false);
    check("'npc_metropolice', 'weapon_pistol', 100", (4, 8), (0.6, 1.2), true);
    check("'npc_metropolice', 'weapon_pistol', 1800", (2, 5), (1.2, 2.0), true);
    e.run::<()>("EPISODIC = 1");
    check("'npc_citizen', 'weapon_smg1', 100", (10, 15), (0.1, 0.2), true);
    // The last shot of a burst that has just begun or resumed: the companion does not know yet that its enemy is so near.
    let next: (i32, bool) = e.run("local st = GUN('npc_citizen', 'weapon_smg1', 100, { burst_left = 1, clip = 30, last_think = 100 }) N.start_burst(st, A, 100) N.fire_tick(st, 100) return st.burst_left, st.reg == nil");
    assert!((2..=5).contains(&next.0) && next.1, "{next:?}");
}

/// What stops a burst in the middle does not begin a new one: the NPC goes on with the shots it has left. A reload and the loss
/// of the line of fire on the run end it, and a rest comes first.
#[test]
fn npcs_go_on_with_the_burst_they_were_firing() {
    let _alone = alone();
    let e = npc_env("npc_cut_bursts");
    e.run::<()>(
        r#"
        function N.alive() return true end
        function N.face() end
        function N.has_act() return true end
        function N.path_time() return 5 end
        function AI.vacate() end
        function AI.occupy_range() return true end
        __lemni_metas.Entity.SetClip1, __lemni_metas.Entity.GetClass = function() end, function() return "gun" end
        local gun = setmetatable({ burst = { 9, 9 }, shoot = function() end }, { __index = N.NW.weapon_smg1 })
        function BEGIN(class)
            PUT(A, "npc_zombie", 400)
            ST = PUT(NPC, class, 0, 0, { enemy = A, wdef = gun, weapon = B, clip = 30, npcstate = 4, conds = { COND_CAN_RANGE_ATTACK1 = true }, caps = 64 + (class == "npc_combine_s" and 0 or 16777216) })
        end
        function ATTACK(now) return AI.T.TASK_RANGE_ATTACK1(ST, 0, now) == nil end
        -- Fires three shots of nine, is hit, and attacks again.
        function CUT(class)
            BEGIN(class)
            ATTACK(100)
            for i = 0, 2 do N.fire_tick(ST, 100 + i / 10) end
            ST.firing, ST.ts = false, nil
            return ATTACK(100.3) and ST.burst_left or 0
        end
        function RELOAD(class)
            CUT(class)
            ST.firing, ST.ts = false, { until_t = 103, reload = true, reloading = true }
            assert(AI.run_task(ST, "TASK_RELOAD", 0, 103) == true)
            return ST.burst_left, ST.next_fire - 103, ATTACK(103.1)
        end
        UP = nil
        function N.transition() return UP end
        -- Loses sight of its enemy while it runs and fires.
        function LOSE(class)
            BEGIN(class)
            ST.moving, ST.aimmove = true, true
            AI.move_shoot(ST, 100)
            assert(ST.movefire and ST.firing, "it does not fire on the run")
            for i = 0, 2 do N.fire_tick(ST, 100 + i / 10) end
            ST.conds = { COND_ENEMY_OCCLUDED = true }
            AI.move_shoot(ST, 100.3)
            return ST.burst_left, ST.next_fire - 100.3, ST.firing
        end
        "#,
    );
    for class in ["npc_citizen", "npc_metropolice"] {
        assert_eq!(e.run::<i32>(&format!("return CUT('{class}')")), 6, "{class}");
        let (left, rest, attacks): (i32, f64, bool) = e.run(&format!("return RELOAD('{class}')"));
        assert!(left == 9 && (0.3..=0.6001).contains(&rest) && !attacks, "{class} after a reload: {left} shots, {rest} s");
    }
    let (_, rest, _): (i32, f64, bool) = e.run("UP = 0.7 return RELOAD('npc_citizen')");
    assert!((rest - 0.7).abs() < 1e-6, "it raises its weapon first: {rest} s");
    assert_eq!(e.run::<i32>("UP = nil return CUT('npc_combine_s')"), 9, "a soldier that stands begins again");
    assert!(e.run::<(i32, f64, bool)>("return RELOAD('npc_combine_s')").2, "and does not rest after a reload");
    let (left, rest, firing): (i32, f64, bool) = e.run("return LOSE('npc_combine_s')");
    assert!(left == 9 && (0.3..=0.6001).contains(&rest) && !firing, "on the run: {left} shots, {rest} s");
}

/// A soldier warns a player that looks away and waits 2 seconds, but only when it has not fired for 3 seconds. The shots it
/// fires on the run do not count.
#[test]
fn soldiers_do_not_stop_firing_to_announce_their_attack() {
    let _alone = alone();
    let e = npc_env("npc_announce");
    e.run::<()>(
        r#"
        function N.alive() return true end
        __lemni_metas.Entity.IsPlayer, __lemni_metas.Entity.Alive = function(e) return e == A end, function() return true end
        LOOKS = false
        function AI.looks_at() return LOOKS end
        ST = PUT(NPC, "npc_combine_s", 0, 0, { enemy = A, wdef = setmetatable({ shoot = function() end }, { __index = N.NW.weapon_smg1 }), npcstate = 4 })
        PUT(A, "player", 400)
        function FIRE(now, run) ST.firing, ST.firetarget, ST.burst_left, ST.movefire, ST.next_shot, ST.clip = true, A, 1, run, 0, 30 N.fire_tick(ST, now) end
        -- Whether it goes on to its burst at once.
        function READY(now) ST.ts = nil return AI.T.TASK_ANNOUNCE_ATTACK(ST, "1", now) == true end
        "#,
    );
    let ready = |code: &str| e.run::<bool>(code);
    assert!(!ready("return READY(100)"), "its first attack");
    assert!(ready("return READY(102)"), "it has just warned");
    assert!(ready("FIRE(102) return READY(104)") && ready("FIRE(104) return READY(106.9)"), "it has just fired");
    assert!(!ready("return READY(107.1)"), "3 seconds without a shot");
    assert!(!ready("FIRE(110, true) return READY(110.5)"), "a shot on the run");
    assert!(ready("LOOKS = true return READY(200)"), "a player that looks at it");
}

/// A soldier that stands lets the animation of a shot end before the next one: a shotgun shoots every 1.3 seconds, an SMG each
/// time the soldier thinks. It stays in place until the end of the last one, 0.9 seconds at least with a rocket launcher.
#[test]
fn soldiers_let_their_animation_end_between_two_shots() {
    let _alone = alone();
    let e = npc_env("npc_shots");
    e.run::<()>(
        r#"
        function N.alive() return true end
        function N.face() end
        __lemni_metas.Entity.SetClip1, __lemni_metas.Entity.GetClass = function() end, function() return "gun" end
        -- Some shots from 100 s on, thinking every 0.1 s: the time from the first to the last, and from there to the end of the task.
        function BURST(class, weapon, duration, shots)
            PUT(A, "npc_zombie", 400)
            local fired, last = 0, nil
            local gun = setmetatable({ burst = { shots, shots }, shoot = function() fired, last = fired + 1, NOW end }, { __index = N.NW[weapon] })
            local model = { seqbyact = setmetatable({}, { __index = function() return { 0 } end }), sequences = { { duration = duration, fadeout = 0.2, looping = false } } }
            local st = PUT(NPC, class, 0, 0, { enemy = A, wdef = gun, weapon = B, clip = 30, m = model, seq = -1, cycle = 0, par = 0, rate = 1 })
            NOW = 100
            assert(AI.T.TASK_RANGE_ATTACK1(st, 0, NOW) == nil and st.firing, "it does not shoot")
            for i = 1, 100 do
                if st.firing then N.fire_tick(st, NOW) end
                if AI.run_task(st, "TASK_RANGE_ATTACK1", 0, NOW) then return fired, last - 100, NOW - last end
                NOW = 100 + i / 10
            end
        end
        "#,
    );
    let burst = |code: &str| {
        let (fired, shots, end): (u32, f64, f64) = e.run(&format!("return BURST({code})"));
        (fired, (shots * 10.0).round() as i32, (end * 10.0).round() as i32)
    };
    assert_eq!(burst("'npc_combine_s', 'weapon_smg1', 0.133, 3"), (3, 2, 0));
    assert_eq!(burst("'npc_combine_s', 'weapon_shotgun', 1.5, 3"), (3, 26, 13));
    assert_eq!(burst("'npc_combine_s', 'weapon_shotgun', 1.5, 6"), (6, 65, 13), "a burst of more than 5 seconds");
    assert_eq!(burst("'npc_combine_s', 'weapon_rpg', 0.133, 1"), (1, 0, 9));
    assert_eq!(burst("'npc_combine_s', 'weapon_357', 0.133, 1"), (1, 0, 0), "a .357 has no delay of its own");
    assert_eq!(burst("'npc_citizen', 'weapon_shotgun', 1.5, 3"), (3, 26, 13), "anyone does with a shotgun");
    assert_eq!(burst("'npc_citizen', 'weapon_ar2', 1.5, 3"), (3, 2, 0), "the others only wait for their weapon");
    assert_eq!(burst("'npc_monk', 'weapon_smg1', 1.5, 3"), (1, 0, 13), "Grigori shoots once per animation");
    assert_eq!(burst("'npc_monk', 'weapon_annabelle', 1.2, 1"), (1, 0, 10), "and does not wait for his weapon");
    // The others rest for 1 to 2 seconds after each shot of a .357.
    let (least, most): (f64, f64) = e.run(
        r#"
        local st, least, most = PUT(NPC, "npc_citizen", 0, 0, { wdef = N.NW.weapon_357, weapon = B }), 99, 0
        for _ = 1, 500 do
            I.E.rest(st, 100)
            assert(st.burst_left == 1)
            least, most = math.min(least, st.next_fire - 100), math.max(most, st.next_fire - 100)
        end
        return least, most
        "#,
    );
    assert!((1.0..1.1).contains(&least) && (1.9..=2.0).contains(&most), "{least} {most}");
}

/// Grigori empties his clip in a fight. The others reload with a quarter of it left.
#[test]
fn grigori_empties_his_clip() {
    let _alone = alone();
    let e = npc_env("npc_clip");
    e.run::<()>(
        r#"
        function N.sync_clip() end
        function AMMO(class, clip, state)
            local C = AI.gather(PUT(NPC, class, 0, 0, { wdef = N.NW.weapon_smg1, weapon = B, clip = clip, npcstate = state }), 100)
            return C.COND_NO_PRIMARY_AMMO and "none" or C.COND_LOW_PRIMARY_AMMO and "low" or "enough"
        end
        "#,
    );
    for (code, want) in [("'npc_citizen', 12, 3", "enough"), ("'npc_citizen', 11, 3", "low"), ("'npc_monk', 1, 3", "enough"), ("'npc_monk', 1, 2", "low"), ("'npc_monk', 0, 3", "none")] {
        assert_eq!(e.run::<String>(&format!("return AMMO({code})")), want, "{code}");
    }
    let cut: bool = e.run("return AI.defs[AI.CLASS.npc_monk.translate({ e = NPC, class = 'npc_monk' }, 'SCHED_RANGE_ATTACK1')].ints.COND_NO_PRIMARY_AMMO == true");
    assert!(!cut, "his last shot lets its animation end");
}

/// Grigori backs away from an enemy within 180 units, unless he stands 24 units above it, and ends one run before the next.
#[test]
fn grigori_backs_away_from_an_enemy() {
    let _alone = alone();
    let e = npc_env("npc_back_away");
    e.run::<()>(
        r#"
        function PICK(name, dist, up, more)
            PUT(A, "npc_zombie", dist)
            local st = PUT(NPC, "npc_monk", 0, 0, { enemy = A })
            POS[NPC] = Vector(0, 0, up)
            for k, v in pairs(more or {}) do st[k] = v end
            return AI.CLASS.npc_monk.translate(st, name)
        end
        -- The end of a run lasts 0.7 seconds, and nothing leads from another pose to the one that he stands in.
        function N.transition(st) return st.si.speed > 5 and 0.7 or nil end
        STILL, RAN = { si = { speed = 0 } }, { si = { speed = 200 } }
        "#,
    );
    let shoot = "SCHED_RANGE_ATTACK1";
    for (code, want) in [
        (format!("'{shoot}', 170, 0, STILL"), "SCHED_MOVE_AWAY"),
        (format!("'{shoot}', 190, 0, STILL"), "SCHED_MONK_RANGE_ATTACK1"),
        (format!("'{shoot}', 100, 23, STILL"), "SCHED_MOVE_AWAY"),
        (format!("'{shoot}', 100, 24, STILL"), "SCHED_MONK_RANGE_ATTACK1"),
        (format!("'{shoot}', 170, 0, RAN"), "SCHED_COMBAT_FACE"),
        ("'SCHED_HIDE_AND_RELOAD', 170, 0".into(), "SCHED_MONK_BACK_AWAY_AND_RELOAD"),
        ("'SCHED_HIDE_AND_RELOAD', 190, 0".into(), "SCHED_RELOAD"),
        ("'SCHED_MOVE_AWAY_FAIL', 170, 0".into(), "SCHED_MONK_BACK_AWAY_FROM_ENEMY"),
    ] {
        assert_eq!(e.run::<String>(&format!("return PICK({code})")), want, "{code}");
    }
    // With nowhere to go, he shoots from where he is. He never reloads a weapon that still has ammunition.
    let stuck = "return AI.CLASS.npc_monk.fail({ conds = { COND_CAN_RANGE_ATTACK1 = SEEN } }, 'SCHED_MONK_BACK_AWAY_FROM_ENEMY')";
    assert_eq!(e.run::<Option<String>>(&stuck.replace("SEEN", "true")).as_deref(), Some("SCHED_MONK_RANGE_ATTACK1"));
    assert_eq!(e.run::<Option<String>>(&stuck.replace("SEEN", "false")), None);
    assert!(e.run::<bool>("return AI.T.TASK_RELOAD({ class = 'npc_monk', clip = 1, wdef = { clip = 45 } }, 0, 100)"));
}

/// An NPC runs straight away from a danger, on a way that is never longer than the longest one that a path takes. It may shoot as it
/// flees, and on its next runs.
#[test]
fn npcs_flee_straight_from_a_danger() {
    let _alone = alone();
    let e = npc_env("npc_flee");
    e.run::<()>(
        r#"
        function AINET.move_limit(_, _, x, y, z, tx, ty) return { ok = true, x = tx, y = ty, z = z, obstructed = 0 } end
        function N.move_to(st, pos) st.goal = pos return true end
        function FLEE(yaw)
            local st = PUT(NPC, "npc_metropolice", 0, 0, { sound = { x = 50 * math.cos(math.rad(yaw)), y = 50 * math.sin(math.rad(yaw)), z = 0, type = 8, volume = 400 } })
            local found, far = AI.T.TASK_GET_PATH_AWAY_FROM_BEST_SOUND(st, 600, 100), st.goal:Length2D()
            -- How far from the opposite side of the danger it goes.
            local aside = math.abs(math.sin(math.rad(yaw)) * st.goal.x - math.cos(math.rad(yaw)) * st.goal.y)
            return found and AI.T.TASK_RUN_PATH_FLEE(st, 100, 100) == nil and not st.flee, far, aside
        end
        function SHORT(x) return AI.T.TASK_RUN_PATH_FLEE(PUT(NPC, "npc_metropolice", 0, 0, { goal = Vector(x, 0, 0) }), 100, 100) end
        "#,
    );
    for yaw in (0..360).step_by(7) {
        let (runs, far, aside): (bool, f64, f64) = e.run(&format!("return FLEE({yaw})"));
        assert!(runs && far > 599.0 && far < 600.0 && aside < 0.1, "{yaw}: {runs} {far} {aside}");
    }
    assert_eq!((e.run::<Option<bool>>("return SHORT(-100)"), e.run::<Option<bool>>("return SHORT(-101)")), (Some(false), None), "too short a flight fails");
}

/// An NPC that backs into a wall goes on along it, and stays where it is when that leads nowhere.
#[test]
fn npcs_back_away_along_a_wall() {
    let _alone = alone();
    let e = npc_env("npc_back_wall");
    e.run::<()>(
        r#"
        -- A wall 55 units behind the NPC, that turns a little to one side, with FREE units of floor along it.
        function AINET.move_limit(_, _, x, y, z, tx, ty)
            local total = math.sqrt((tx - x) ^ 2 + (ty - y) ^ 2)
            if x > -50 then return { ok = false, x = -55, y = 0, z = z, nx = 0.995, ny = 0.0995, total = total, obstructed = total - 55 } end
            local go = math.min(FREE, total)
            return { ok = go == total, x = x + (tx - x) * go / total, y = y + (ty - y) * go / total, z = z, nx = 0, ny = 0, total = total, obstructed = total - go }
        end
        function BACK(free, least, slide)
            FREE = free
            local to = AI.vector_goal(PUT(NPC, "npc_citizen", 0), Vector(-1, 0, 0), 120, least, slide)
            return to and math.floor(to.x + 0.5), to and math.floor(to.y + 0.5)
        end
        "#,
    );
    let back = |code: &str| e.run::<(Option<f64>, Option<f64>)>(&format!("return BACK({code})"));
    assert_eq!(back("500, 36, true"), (Some(-61.0), Some(65.0)), "along the wall, for the rest of the way");
    assert_eq!(back("500, 36, false"), (Some(-55.0), Some(0.0)), "up to the wall");
    assert_eq!(back("500, 60, false"), (None, None), "too near");
    assert_eq!(back("20, 120, true"), (None, None), "a corner");
}

/// A model without bones: its nodes, its sequences with their entry and exit nodes, the way from each node to the others, and the
/// model that it includes.
fn model_of_nodes(nodes: &[&str], sequences: &[(&str, i32, i32)], ways: &[u8], include: &str) -> Vec<u8> {
    let (seqs, names) = (408, 408 + sequences.len() * 212);
    let (table, inc) = (names + nodes.len() * 4, names + nodes.len() * 4 + ways.len());
    let mut d = vec![0u8; inc + 8];
    let text = |d: &mut Vec<u8>, s: &str| {
        let at = d.len() as i32;
        d.extend(s.bytes().chain([0]));
        at
    };
    let put = |d: &mut Vec<u8>, at: usize, v: i32| d[at..at + 4].copy_from_slice(&v.to_le_bytes());
    d[table..inc].copy_from_slice(ways);
    for (at, v) in [(0, 0x5453_4449), (4, 48), (188, sequences.len()), (192, seqs), (248, nodes.len()), (252, table), (256, names), (336, !include.is_empty() as usize), (340, inc)] {
        put(&mut d, at, v as i32);
    }
    for (i, (name, entry, exit)) in sequences.iter().enumerate() {
        let (s, at) = (seqs + i * 212, text(&mut d, name));
        for (o, v) in [(4, at - s as i32), (112, *entry), (116, *exit)] {
            put(&mut d, s + o, v);
        }
    }
    for (i, name) in nodes.iter().enumerate() {
        let at = text(&mut d, name);
        put(&mut d, names + i * 4, at);
    }
    let at = text(&mut d, include);
    put(&mut d, inc + 4, at - inc as i32);
    d
}

/// A model and the one that it includes number their poses each on its own: those of the same name are the same. Grigori went
/// through a crouched pose between his aim and his shot.
#[test]
fn poses_of_an_included_model_go_by_their_name() {
    let _alone = alone();
    let vfs = Arc::new(vfs::Vfs::new());
    let e = env_with("mdl_nodes", cvar::Registry::new(), vfs.clone());
    let game = e.root.join("garrysmod");
    std::fs::create_dir_all(game.join("models")).unwrap();
    let write = |name: &str, d: Vec<u8>| std::fs::write(game.join("models").join(name), d).unwrap();
    write("a.mdl", model_of_nodes(&["idle", "aim"], &[("idle", 1, 1), ("aim", 2, 2), ("raise", 1, 2)], &[0, 2, 1, 0], "models/b.mdl"));
    write("b.mdl", model_of_nodes(&["crouch", "run", "AIM"], &[("low", 1, 1), ("shoot", 3, 3), ("rise", 1, 3)], &[0, 3, 3, 3, 0, 3, 1, 2, 0], ""));
    write("c.mdl", model_of_nodes(&["1", "2", "3"], &[("one", 1, 1), ("three", 3, 3), ("first", 1, 2), ("then", 2, 3)], &[1, 2, 2, 0, 2, 3, 0, 0, 3], ""));
    vfs.mount_dir("test", vfs::Tag::Base, &game).unwrap();
    let inner = gmod::ienv(&e.rt.lua);
    let load: mlua::Function = inner.get("__lemni_mdl").unwrap();
    let find: mlua::Function = inner.get::<mlua::Table>("__lemni_int").unwrap().get::<mlua::Table>("E").unwrap().get("find_transition").unwrap();
    let way = |model: &str, from: usize, to: usize| {
        let m: mlua::Table = load.call(model).unwrap();
        let names: Vec<String> = m.get("seqnames").unwrap();
        let k: usize = find.call((m, from, to)).unwrap();
        names[k].clone()
    };
    // idle, aim, raise, then low, shoot and rise of the included model.
    assert_eq!(way("models/a.mdl", 1, 4), "shoot", "from the aim to the shot at once");
    assert_eq!(way("models/a.mdl", 0, 4), "raise");
    assert_eq!(way("models/a.mdl", 3, 1), "rise");
    assert_eq!(way("models/a.mdl", 1, 3), "low", "nothing leads there");
    // A model on its own can say to go through another pose first.
    assert_eq!(way("models/c.mdl", 0, 1), "first");
    assert_eq!(way("models/c.mdl", 2, 1), "then");
    assert_eq!(way("models/c.mdl", 1, 0), "one");
}

/// An NPC takes the enemy of the highest priority, then the nearest, unless its schedule does not stop for a new enemy. It
/// needs a moment to react to one that it sees for the first time, unless it is a zombie or a headcrab.
#[test]
fn npcs_fight_the_nearest_enemy() {
    let _alone = alone();
    let e = npc_env("npc_nearest");
    e.run::<()>(
        r#"
        I.E.sight_block = function() end
        NOW = 100
        function CurTime() return NOW end
        -- Which of the two it fights, when it fought A.
        function FIGHTS(a, b, priority, ints, begins)
            NOW = NOW + 1
            PUT(A, "npc_zombie", a) PUT(B, "npc_zombie", b)
            local st = PUT(NPC, "npc_citizen", 0, 0, { enemy = A, mem = { [A] = { first = 0, last = NOW }, [B] = { first = 0, last = NOW } }, entrel = { [A] = { D_HT, 0 }, [B] = { D_HT, priority } }, cur = { chosen = not begins, def = { ints = ints } } })
            N.sense(st, NOW)
            return st.enemy == A and "A" or st.enemy == B and "B" or "none"
        end
        -- How long after it first sees an enemy it has it as such.
        function REACTS(cls, state)
            PUT(A, "npc_zombie", 400) PUT(B, "npc_zombie", -1e5)
            local st = PUT(NPC, "npc_citizen", 0, 0, { cls = cls, npcstate = state, entrel = { [A] = { D_HT, 0 }, [B] = { D_LI, 0 } } })
            for i = 0, 10 do
                NOW, st.next_sense = 200 + i / 20 + i / 1e6, 0
                N.sense(st, NOW)
                if st.enemy == A then return i * 5 end
            end
        end
        "#,
    );
    for (code, want) in [("2, 1", 30), ("2, 2", 10), ("9, 3", 10), ("19, 1", 0), ("12, 1", 0)] {
        assert_eq!(e.run::<i64>(&format!("return REACTS({code})")), want, "hundredths of a second for {code}");
    }
    let fights = |code: &str| e.run::<String>(&format!("return FIGHTS({code})"));
    assert_eq!(fights("400, 380, 0, { COND_NEW_ENEMY = true }"), "B", "a little nearer is enough");
    assert_eq!(fights("380, 400, 0, { COND_NEW_ENEMY = true }"), "A");
    assert_eq!(fights("100, 1500, 1, { COND_NEW_ENEMY = true }"), "B", "the priority comes first");
    assert_eq!(fights("400, 380, 0, {}"), "A", "nothing distracts it from its schedule");
    assert_eq!(fights("400, 380, 0, {}, true"), "B", "it chooses again as a schedule begins");
}

/// What hides a target from an NPC: anything between their eyes, the vehicle of its enemy aside when it takes cover from it.
#[test]
fn npcs_do_not_see_through_things() {
    let _alone = alone();
    let e = npc_env("npc_sight");
    e.run::<()>(
        r#"
        -- `met` stands between the two points. The flag 4 of the trace skips what hides nobody.
        I.E.TRB = { [24] = 0 }
        I.E.trace_fill = function(x, y, z, ex, ey, ez, _, _, _, _, _, _, mask, filter, flags)
            TARGET, MASK, FLAGS = Vector(ex, ey, ez), mask, flags
            if not MET or filter[1] == MET or filter[2] == MET then return 1, -1 end
            return 0.5, MET
        end
        I.E.eye = function(e) return e:GetPos() + Vector(0, 0, 60) end
        __lemni_metas.Entity.GetFlags = function() return 0 end
        ST = PUT(NPC, "npc_combine_s", 0, 0, { enemy = A }) PUT(A, "npc_citizen", 500)
        EYE = Vector(0, 0, 66)
        "#,
    );
    let sees = |met: &str| e.run::<bool>(&format!("MET = {met} return N.visible_from(ST, EYE, A)"));
    assert!(sees("nil") && sees("205") && sees("206"), "nothing, itself or its target");
    assert!(!sees("0") && !sees("207"), "a wall or a thing");
    assert_eq!(e.run::<(f64, f64, f64)>("return TARGET.z, MASK, FLAGS"), (60.0, 33570881.0, 4.0), "it looks at the eyes");
    assert!(e.run::<bool>("MET = 206 return not AI.is_cover(ST, A:GetPos() + Vector(0, 0, 60), EYE)"), "the enemy does not hide the NPC from its own eyes");
    assert!(e.run::<bool>("return AI.is_cover(ST, A:GetPos() + Vector(0, 0, 10), EYE)"), "it does from any other point");
    // Told to the traces of the server when the flag of the entity changes.
    assert_eq!(
        e.run::<(f64, f64)>("I.E.setint = function(i, k, v) if i == 207 and k == 'hides' then HIDES = v end end B:AddEFlags(33554432) local a = HIDES B:RemoveEFlags(33554432) return a, HIDES"),
        (0.0, 1.0)
    );
}

/// Soldiers, the police and the people run from a grenade, not the others, nor anybody in a script; the people have to see it.
/// The nearest hint counts, within its radius, as long as its owner exists.
#[test]
fn npcs_run_from_what_explodes() {
    let _alone = alone();
    let e = npc_env("npc_danger");
    e.run::<()>(
        r#"
        NOW = 100
        function CurTime() return NOW end
        HINTS = select(2, I.hints())
        function N.nearest_player() end
        HIDDEN = nil
        function CLEAR() for k = #HINTS, 1, -1 do HINTS[k] = nil end end
        I.E.sight_block = function(_, _, _, but) return HIDDEN and but ~= HIDDEN and HIDDEN or nil end
        function HEARS(class, dist, more)
            CLEAR()
            I.add_hint(8, Vector(dist, 0, 0), 400, 1.5, B)
            local st = PUT(NPC, class, 0, 0, more)
            return AI.gather(st, 100).COND_HEAR_DANGER == true
        end
        "#,
    );
    for (code, want) in [
        ("'npc_combine_s', 100", true), ("'npc_metropolice', 100", true), ("'npc_citizen', 100", true), ("'npc_kleiner', 100", false), ("'npc_zombie', 100", false),
        ("'npc_combine_s', 500", false), ("'npc_combine_s', 100, { npcstate = 4 }", false),
    ] {
        assert_eq!(e.run::<bool>(&format!("return HEARS({code})")), want, "{code}");
    }
    assert_eq!(e.run::<(bool, bool, bool)>("HIDDEN = 0 local a, b = HEARS('npc_citizen', 100), HEARS('npc_combine_s', 100) HIDDEN = 207 return a, b, HEARS('npc_citizen', 100)"), (false, true, true), "behind a wall, then behind the grenade itself");
    e.run::<()>("HIDDEN = nil HEARS('npc_combine_s', 100)");
    assert_eq!(e.run::<(String, String)>("local st = N.NPCS[205] local pick = AI.flee_or(function() return 'other' end) local a = pick(st) st.conds = {} return a, pick(st)"), ("SCHED_TAKE_COVER_FROM_BEST_SOUND".into(), "other".into()));
    let hint = |code: &str| e.run::<Option<f64>>(&format!("local h = sound.GetLoudestSoundHint({code}) return h and h.origin.x"));
    e.run::<()>("CLEAR() sound.EmitHint(8, Vector(300, 0, 0), 400, 1, A) sound.EmitHint(8, Vector(50, 0, 0), 100, 1, B) sound.EmitHint(1, Vector(1, 0, 0), 900, 1, B)");
    assert_eq!((hint("8, Vector(0, 0, 0)"), hint("8, Vector(160, 0, 0)"), hint("8, Vector(-200, 0, 0)")), (Some(50.0), Some(300.0), None));
    assert_eq!(e.run::<Option<f64>>("local valid = IsValid function IsValid(e) return e ~= B and valid(e) end NOW = 100.2 local h = I.nearest_hint(8, Vector(0, 0, 0)) IsValid = valid return h and h.x"), Some(300.0), "without its owner, a hint is gone");
}

/// Each class listens to its own types of sounds. A fight wakes an idle NPC up, which turns to where the shot came from.
#[test]
fn npcs_hear_like_stock() {
    let _alone = alone();
    let e = npc_env("npc_hearing");
    e.run::<()>(
        r#"
        NOW = 100
        function CurTime() return NOW end
        HINTS = select(2, I.hints())
        function N.nearest_player() end
        I.E.sight_block = function(_, _, _, but) return HIDDEN and but ~= HIDDEN and HIDDEN or nil end
        function CLEAR() for k = #HINTS, 1, -1 do HINTS[k] = nil end end
        -- What an idle NPC becomes and does when it hears this, 100 units ahead of it.
        function HEARS(class, kind, more, owner, channel)
            CLEAR()
            local st = PUT(NPC, class, 0, 0, { npcstate = 1 })
            for k, v in pairs(more or {}) do st[k] = v end
            I.add_hint(kind, Vector(100, 0, 0), 400, 1, owner, channel)
            st.conds = AI.gather(st, NOW)
            AI.wake(st, NOW)
            return st.npcstate, AI.heard(st) and AI.select_base(st) or ""
        end
        "#,
    );
    let hears = |code: &str| e.run::<(i64, String)>(&format!("return HEARS({code})"));
    let face = "SCHED_ALERT_FACE_BESTSOUND";
    for (code, state, does) in [
        // A fight, an explosion, a shot and the impact of a bullet; what a map makes heard and a vehicle do not alarm.
        ("'npc_zombie', 1", 2, face), ("'npc_zombie', 0x2000001", 2, face), ("'npc_combine_s', 0x200001", 2, face), ("'npc_citizen', 16", 2, face),
        ("'npc_zombie', 2", 1, face), ("'npc_zombie', 4", 1, face), ("'npc_zombie', 8192", 1, face),
        // Not every class minds every sound.
        ("'npc_combine_s', 8192", 1, ""), ("'npc_monk', 16", 1, ""), ("'npc_monk', 1", 2, face), ("'npc_kleiner', 1", 1, ""), ("'npc_zombie', 8", 1, ""), ("'npc_antlion', 8", 2, face),
        // An alert headcrab does not turn to the impacts of bullets.
        ("'npc_headcrab', 16", 2, ""), ("'npc_headcrab', 1", 2, face),
        // Its own noise, the steps of its kind and a sound of a script leave it alone; those of another kind do not.
        ("'npc_zombie', 1, nil, NPC", 1, ""), ("'npc_test', 1, nil, B, 7", 1, ""), ("'npc_zombie', 1, nil, B, 7", 2, face), ("'npc_zombie', 1, { npcstate = 4 }", 4, ""),
        // For the soldiers only, and for all but them.
        ("'npc_zombie', 0x800001", 1, ""), ("'npc_combine_s', 0x800001", 2, face), ("'npc_combine_s', 0x4000001", 1, ""), ("'npc_zombie', 0x4000001", 2, face),
    ] {
        assert_eq!(hears(code), (state, does.into()), "{code}");
    }
    e.run::<()>("HIDDEN = 0");
    assert_eq!((hears("'npc_zombie', 4"), hears("'npc_zombie', 4, { npcstate = 2 }").1, hears("'npc_zombie', 1").0), ((1, String::new()), face.into(), 2), "through a wall, an idle NPC hears a fight but not the steps of a player");
    e.run::<()>("HIDDEN = nil");
    // A danger comes before an explosion, which comes before a fight; then the nearest counts.
    let best = |ears: &str| e.run::<Option<f64>>(&format!("local h = NPC:GetBestSoundHint({ears}) return h and h.origin.x"));
    e.run::<()>("CLEAR() PUT(NPC, 'npc_combine_s', 0, 0) for _, h in ipairs({ { 8, 90 }, { 0x2000001, 60 }, { 1, 50 }, { 1, 40 }, { 16, 10 } }) do I.add_hint(h[1], Vector(h[2], 0, 0), 400, 1) end");
    assert_eq!((best("8 + 1 + 16"), best("1 + 16"), best("16"), best("2")), (Some(90.0), Some(60.0), Some(10.0), None));
    // It turns to the shooter, not to the hole of the bullet.
    e.run::<()>("CLEAR() POS[B] = Vector(0, 700, 0) I.add_hint(16, Vector(100, 0, 0), 200, 1, B) local st = PUT(NPC, 'npc_citizen', 0, 0, { npcstate = 1 }) AI.gather(st, NOW)");
    assert_eq!(e.run::<(f64, f64)>("local p = AI.sound_source(N.NPCS[205].sound) return p.x, p.y"), (0.0, 700.0));
}

/// A noise only wakes an idle NPC up when it interrupts its schedule: a forced move goes on to its end, and an NPC that has just
/// finished turns to the noise without being alert.
#[test]
fn a_noise_does_not_stop_a_forced_move() {
    let _alone = alone();
    let e = npc_env("npc_forced_move_noise");
    e.run::<()>(
        r#"
        function CurTime() return 100 end
        function N.nearest_player() end
        I.E.sight_block = function() end
        for name in pairs(AI.T) do AI.T[name] = function() end end
        function AI.run_task() end -- every task goes on
        function DOES(sched, task, kind)
            local st = PUT(NPC, "npc_citizen", 0, 0, { npcstate = 1, squad = nil })
            local list = select(2, I.hints())
            for k = #list, 1, -1 do list[k] = nil end
            AI.set_sched(st, sched, 100)
            st.cur.ti, st.cur.started = task, true
            I.add_hint(kind, Vector(100, 0, 0), 400, 1)
            st.conds = AI.gather(st, 100)
            AI.maintain(st, 100)
            return st.cur.name, st.npcstate
        end
        "#,
    );
    for (code, name, state) in [
        ("'SCHED_FORCED_GO_RUN', 5, 1", "SCHED_FORCED_GO_RUN", 1), ("'SCHED_FORCED_GO_RUN', 5, 8", "SCHED_FORCED_GO_RUN", 1), ("'SCHED_FORCED_GO', 5, 16", "SCHED_FORCED_GO", 1),
        ("'SCHED_FORCED_GO_RUN', 6, 1", "SCHED_ALERT_FACE_BESTSOUND", 1), // it has just arrived
        ("'SCHED_IDLE_STAND', 3, 1", "SCHED_ALERT_FACE_BESTSOUND", 2), ("'SCHED_IDLE_STAND', 3, 4", "SCHED_ALERT_FACE_BESTSOUND", 1),
    ] {
        assert_eq!(e.run::<(String, i64)>(&format!("return DOES({code})")), (name.into(), state), "{code}");
    }
}

/// A soldier that only heard something stays where it is; in a squad, the nearest to a fight goes and looks, once.
#[test]
fn one_soldier_of_a_squad_looks_for_the_fight() {
    let _alone = alone();
    let e = npc_env("npc_investigate");
    e.run::<()>(
        r#"
        function CurTime() return 100 end
        local HINTS = select(2, I.hints())
        function N.nearest_player() end
        I.E.sight_block = function() end
        function LOOKS(class, x, mate)
            for k = #HINTS, 1, -1 do HINTS[k] = nil end
            local squad = class .. x -- each time a new one, with all its slots free
            N.SQUADS[squad] = { [NPC] = true, [B] = true }
            local other = PUT(B, class, mate, 0, { npcstate = 1, squad = squad })
            local st = PUT(NPC, class, x, 0, { npcstate = 1, squad = squad })
            I.add_hint(1, Vector(500, 0, 0), 900, 1)
            local out = {}
            for k, s in ipairs({ st, other }) do
                s.conds = AI.gather(s, 100)
                AI.wake(s, 100)
                out[k] = (class == "npc_metropolice" and AI.select_police or AI.select_combine)(s)
            end
            return out[1], out[2]
        end
        "#,
    );
    let looks = |code: &str| e.run::<(String, String)>(&format!("return LOOKS({code})"));
    let (go, face) = ("SCHED_INVESTIGATE_SOUND".to_string(), "SCHED_ALERT_FACE_BESTSOUND".to_string());
    assert_eq!(looks("'npc_combine_s', 300, 0"), (go.clone(), face.clone()));
    assert_eq!(looks("'npc_combine_s', 0, 300"), (face.clone(), go));
    assert_eq!(looks("'npc_metropolice', 0, 300"), ("SCHED_METROPOLICE_INVESTIGATE_SOUND".into(), face), "the first one of the police");
    let patrol = |by_ear: bool| e.run::<Option<String>>(&format!("local st = PUT(NPC, 'npc_combine_s', 0, 0, {{ npcstate = 2, by_ear = {by_ear} or nil }}) st.conds = {{}} return AI.translate_combine(st, 'SCHED_ALERT_STAND')"));
    assert_ne!(patrol(true).as_deref(), Some("SCHED_COMBINE_PATROL"));
    assert_eq!(patrol(false).as_deref(), Some("SCHED_COMBINE_PATROL"));
}

/// The list holds 32 sounds, a channel holds one sound of an owner, and the noise of a player fades by 250 units a second.
#[test]
fn the_list_of_sounds_is_that_of_stock() {
    let _alone = alone();
    let e = npc_env("sound_list");
    e.run::<()>(
        r#"
        NOW = 100
        function CurTime() return NOW end
        HINTS = select(2, I.hints())
        function X(h) return h and h.x or nil end
        "#,
    );
    let near = |code: &str| e.run::<Option<f64>>(&format!("return X(I.nearest_hint({code}, Vector(0, 0, 0)))"));
    e.run::<()>("I.add_hint(1, Vector(10, 0, 0), 100, 1, A, 4) I.add_hint(1, Vector(20, 0, 0), 100, 1, A, 4) I.add_hint(1, Vector(30, 0, 0), 100, 1, B, 4)");
    assert_eq!((e.run::<i64>("return #HINTS"), near("1"), near("0x200001"), near("3")), (2, Some(20.0), None, None), "one on a channel, and exactly this type");
    e.run::<()>("for k = 1, 40 do I.add_hint(16, Vector(k, 0, 0), 100, 0.5) end");
    assert_eq!(e.run::<i64>("return #HINTS"), 32);
    e.run::<()>("NOW = 100.6 I.add_hint(2, Vector(5, 0, 0), 100, 1)");
    assert_eq!((e.run::<i64>("return #HINTS"), near("16"), near("2"), near("1")), (3, None, Some(5.0), Some(20.0)), "what ended makes room");
    // A player that runs, then stands, jumps, or is not a target.
    e.run::<()>(
        r#"
        SPEED, KEYS, FLAGS = 300, 0, 0
        local P = FAKE({})
        function P:IsFlagSet(f) return bit.band(FLAGS, f) ~= 0 end
        function P:KeyDown(k) return bit.band(KEYS, k) ~= 0 end
        function P:Alive() return true end
        function P:InVehicle() return false end
        function P:IsOnGround() return true end
        function P:GetVelocity() return Vector(SPEED, 0, 0) end
        function P:GetPos() return Vector(7, 0, 0) end
        player.GetAll = function() return { P } end
        function LOUD(after) NOW = NOW + after local feet = I.hints() return feet[1].volume end
        "#,
    );
    assert_eq!(e.run::<(i64, i64, i64)>("NOW = 110 local a = LOUD(1) SPEED = 0 local b = LOUD(0.5) KEYS = 2 return a, b, LOUD(4)"), (300, 175, 100));
    assert_eq!(e.run::<(i64, i64)>("KEYS, SPEED = 0, 900 local a = LOUD(1) FLAGS = 65536 return a, LOUD(1)"), (512, 0));
}

/// A plain zombie that finds no way walks straight at its enemy one time out of two, else it looks for cover and wanders. The
/// other zombies do neither.
#[test]
fn zombies_that_find_no_way_charge_or_wander() {
    let _alone = alone();
    let e = npc_env("zombie_no_way");
    e.run::<()>(
        r#"
        function CurTime() return 100 end
        function AFTER(class, failed, task)
            local st = PUT(NPC, class, 0, 0, { fail_sched = "own" })
            local f = AI.CLASS[class].fail
            local seen = {}
            for _ = 1, 200 do seen[f(st, failed, task) or "own"] = true end
            local names = {}
            for name in pairs(seen) do names[#names + 1] = name end
            table.sort(names)
            return table.concat(names, " ")
        end
        "#,
    );
    let after = |code: &str| e.run::<String>(&format!("return AFTER({code})"));
    let charge = "SCHED_ZOMBIE_CHARGE_ENEMY";
    for (code, want) in [
        ("'npc_zombie', 'SCHED_ZOMBIE_CHASE_ENEMY', 'TASK_GET_CHASE_PATH_TO_ENEMY'", format!("{charge} own")),
        ("'npc_zombie_torso', 'SCHED_ZOMBIE_CHASE_ENEMY', 'TASK_WAIT_FOR_MOVEMENT'", format!("{charge} own")),
        ("'npc_zombie', 'SCHED_CHASE_ENEMY_FAILED', 'TASK_FIND_COVER_FROM_ENEMY'", "SCHED_ZOMBIE_WANDER_ANGRILY".into()),
        ("'npc_zombie', 'SCHED_CHASE_ENEMY_FAILED', 'TASK_WAIT_FOR_MOVEMENT'", format!("{charge} SCHED_ZOMBIE_WANDER_ANGRILY")),
        ("'npc_zombie', 'SCHED_ZOMBIE_CHARGE_ENEMY', 'TASK_WAIT_FOR_MOVEMENT'", "own".into()),
        ("'npc_zombie', 'SCHED_ZOMBIE_WANDER_ANGRILY', 'TASK_WANDER'", "own".into()),
        ("'npc_zombine', 'SCHED_ZOMBIE_CHASE_ENEMY', 'TASK_GET_CHASE_PATH_TO_ENEMY'", "own".into()),
        ("'npc_zombine', 'SCHED_ZOMBIE_WANDER_MEDIUM', 'TASK_WANDER'", "SCHED_ZOMBIE_WANDER_FAIL".into()),
    ] {
        assert_eq!(after(code), want, "{code}");
    }
    // It goes up to what stands in the way, and gives up once its enemy has moved by more than 60 units.
    e.run::<()>(
        r#"
        function N.nearest_player() end
        I.E.sight_block = function() end
        function AINET.move_limit(_, _, x, _, _, tx) return { ok = false, x = CLEAR, y = 0, z = 0, total = tx - x, obstructed = tx - x - CLEAR, blocker = 206 } end
        N.move_to = function(_, pos) GOAL = pos.x return true end
        function CHARGE(clear)
            CLEAR, GOAL = clear, nil
            PUT(A, "npc_citizen", 500)
            ST = PUT(NPC, "npc_zombie", 0, 0, { enemy = A, moving = true, cur = { name = "SCHED_ZOMBIE_CHARGE_ENEMY" } })
            return AI.T.TASK_ZOMBIE_CHARGE_ENEMY(ST), GOAL
        end
        function MOVED(x) POS[A] = Vector(x, 0, 0) ST.mem = {} return AI.gather(ST, 100).COND_ZOMBIE_CHARGE_TARGET_MOVED end
        "#,
    );
    assert_eq!((e.run::<(bool, Option<f64>)>("return CHARGE(0)"), e.run::<(bool, Option<f64>)>("return CHARGE(120)")), ((false, None), (true, Some(120.0))));
    assert_eq!(e.run::<(bool, bool)>("return MOVED(550), MOVED(570)"), (false, true));
}

/// A frag grenade only counts what blows or burns, and is its own attacker unless somebody threw it; grenades and makers are not NPCs.
#[test]
fn grenades_answer_to_blasts() {
    let _alone = alone();
    let e = npc_env("npc_grenades");
    e.run::<()>(
        r#"
        local EM = __lemni_metas.Entity
        TAKE, HP, THROWER = 2, 1, NULL
        function GetConVar() end
        EM.GetInternalVariable = function(_, k) if k == "m_hThrower" then return THROWER end return k == "m_takedamage" and TAKE or 75 end
        EM.SetSaveValue, EM.Remove = function() end, function(e) GONE = e end
        EM.SetHealth, EM.Health = function(_, h) HP = h end, function() return HP end
        EM.GetPhysicsObject, EM.GetOwner = function() return NULL end, function() return A end
        I.explode = function(_, who, with, dmg) BLAST = { who, with, dmg } end
        function HURT(kind, amount) HP, BLAST = 1, nil
            local s = I.state(B) s.itself, s.radius = true, "sk_fraggrenade_radius"
            local d = DamageInfo() d:SetDamageType(kind) d:SetDamage(amount)
            __lemni_mapapi_test.MC.npc_grenade_frag.damage(B, s, d)
            return BLAST ~= nil and BLAST[1] == B and BLAST[2] == B
        end
        "#,
    );
    for (kind, amount, want) in [(2, 50, false), (128, 50, false), (64, 5, true), (8, 5, true)] {
        assert_eq!(e.run::<bool>(&format!("return HURT({kind}, {amount})")), want, "type {kind}");
    }
    assert!(e.run::<bool>("THROWER = A HURT(64, 5) return BLAST[1] == A and BLAST[2] == B"), "the one that threw it attacks");
    let wrap: mlua::Function = gmod::ienv(&e.rt.lua).get("__lemni_ent").unwrap();
    e.rt.lua.globals().set("WRAP", wrap).unwrap();
    for (k, (class, want)) in [("npc_grenade_frag", false), ("npc_satchel", false), ("npc_maker", false), ("npc_heli_avoidsphere", false), ("npc_zombie", true), ("npc_custom", true)].into_iter().enumerate() {
        assert_eq!(e.run::<bool>(&format!("return WRAP({}, 1, '{class}'):IsNPC()", 300 + k)), want, "{class}");
    }
}

/// A step aside comes before the nodes, and a full clip ends the wish to reload.
#[test]
fn npcs_hide_and_reload_like_stock() {
    let _alone = alone();
    let e = npc_env("npc_cover");
    e.run::<()>(
        r#"
        ST = PUT(NPC, "npc_combine_s", 0, 0, { enemy = A, wdef = N.NW.weapon_smg1, clip = 0 })
        PUT(A, "npc_citizen", 500)
        SIDE, NODE = Vector(0, 48, 0), Vector(300, 0, 0)
        function AI.find_lateral_cover() return SIDE end
        function AI.find_cover_node(_, _, _, _, _, max) RADIUS = max return NODE end
        function N.move_to(_, pos) GOAL = pos return true end
        "#,
    );
    assert_eq!(e.run::<f64>("AI.T.TASK_FIND_COVER_FROM_ENEMY(ST, 0) return GOAL.y"), 48.0);
    assert_eq!(e.run::<(f64, f64)>("SIDE = nil AI.T.TASK_FIND_COVER_FROM_ENEMY(ST, 0) return GOAL.x, RADIUS"), (300.0, 1024.0));
    let (full, low, none): (bool, bool, bool) = e.run(
        "ST.conds = { COND_LOW_PRIMARY_AMMO = true, COND_NO_PRIMARY_AMMO = true } ST.ts = { until_t = 101, reload = true } AI.run_task(ST, 'TASK_RELOAD', 0, 101) return ST.clip == ST.wdef.clip, ST.conds.COND_LOW_PRIMARY_AMMO, ST.conds.COND_NO_PRIMARY_AMMO",
    );
    assert_eq!((full, low, none), (true, false, false));
    // The animation usually fills the clip before its end. A soldier has an event of its own, which is a step for the others.
    let clip = |code: &str| e.run::<f64>(&format!("ST.clip = 0 local c = ST.class ST.class = 'npc_combine_s' {code} ST.class = c return ST.clip"));
    assert_eq!(clip("I.E.reload_event(ST, { event = 3015, type = 0 })"), 45.0);
    assert_eq!(clip("I.E.reload_event(ST, { event = 3017, type = 0 })"), 0.0, "only the sound");
    assert_eq!(clip("I.E.reload_event(ST, { event = 2, type = 0 })"), 45.0);
    assert_eq!(clip("I.E.reload_event(ST, { event = 2, type = 1024 })"), 0.0, "a step");
    assert_eq!(clip("ST.class = 'npc_citizen' I.E.reload_event(ST, { event = 2, type = 0 })"), 0.0);
}

/// A citizen that is afraid reloads before it runs, shoots when it has nowhere to run, and stays on its guard for 5 seconds.
#[test]
fn a_frightened_citizen_still_uses_its_gun() {
    let _alone = alone();
    let e = npc_env("npc_afraid");
    e.run::<()>(
        r#"
        function CurTime() return 100 end
        function N.disp() return D_FR end
        PUT(A, "npc_zombie", 500)
        local C = AI.CLASS.npc_citizen
        -- What it does with these conditions, when it last saw its enemy `ago` seconds ago; then what becomes of `turned`.
        function DOES(conds, ago, ahead)
            local st = PUT(NPC, "npc_citizen", 0, 0, { enemy = A, npcstate = 3, wdef = N.NW.weapon_smg1, clip = 45, conds = {}, mem = { [A] = { first = 0, last = 100 - (ago or 0) } } })
            for _, c in ipairs(conds) do st.conds["COND_" .. c] = true end
            AI.in_aim_cone = function() return ahead end
            return C.select(st)
        end
        function TURNS(name, conds, more)
            local st = PUT(NPC, "npc_citizen", 0, 0, { enemy = A, npcstate = 3, wdef = N.NW.weapon_smg1, clip = 45, conds = {}, mem = {} })
            for _, c in ipairs(conds) do st.conds["COND_" .. c] = true end
            for k, v in pairs(more or {}) do st[k] = v end
            return C.translate(st, name)
        end
        "#,
    );
    let does = |code: &str| e.run::<String>(&format!("return DOES({code})"));
    assert_eq!(does("{ 'SEE_ENEMY' }"), "SCHED_RUN_FROM_ENEMY");
    assert_eq!(does("{ 'SEE_ENEMY', 'LOW_PRIMARY_AMMO' }"), "SCHED_HIDE_AND_RELOAD");
    assert_eq!(does("{ 'ENEMY_OCCLUDED' }, 1, false"), "SCHED_FEAR_FACE");
    assert_eq!(does("{ 'ENEMY_OCCLUDED' }, 1, true"), "SCHED_COMBAT_STAND");
    assert_eq!(does("{ 'ENEMY_OCCLUDED' }, 6, true"), "SCHED_ESTABLISH_LINE_OF_FIRE");
    let turns = |code: &str| e.run::<String>(&format!("return TURNS({code})"));
    assert_eq!(turns("'SCHED_RUN_FROM_ENEMY_FALLBACK', { 'CAN_RANGE_ATTACK1' }"), "SCHED_RANGE_ATTACK1");
    assert_eq!(turns("'SCHED_RUN_FROM_ENEMY_FALLBACK', {}"), "SCHED_RUN_FROM_ENEMY_FALLBACK");
    assert_eq!(turns("'SCHED_RANGE_ATTACK1', {}, { next_fire = 101 }"), "SCHED_STANDOFF", "between two bursts");
    assert_eq!(turns("'SCHED_ALERT_STAND', {}, { clip = 20 }"), "SCHED_RELOAD", "less than half a clip");
    assert_eq!(turns("'SCHED_ALERT_STAND', {}, { clip = 30 }"), "SCHED_ALERT_STAND");
}

/// A soldier throws a grenade when others of its squad shoot already or when its enemy has just hidden, but not on its own
/// squad. An elite shoots an energy ball instead, and its whole squad then waits.
#[test]
fn soldiers_throw_their_grenades_like_stock() {
    let _alone = alone();
    let e = npc_env("npc_grenades");
    e.run::<()>(
        r#"
        NOW = 100
        function CurTime() return NOW end
        function N.disp() return D_HT end
        function N.eye_of(st) return POS[st.e] + Vector(0, 0, 64) end
        function N.muzzle_pos(st) return N.eye_of(st) end
        function N.has_act() return true end
        function N.play() return true end
        function util.TraceLine(t) return { Fraction = 1, HitPos = t.endpos } end
        util.TraceHull = util.TraceLine
        function I.add_hint(kind) HINT = kind end
        function I.throw_grenade(by, _, vel, _, fuse) THROWN = { by = by, vel = vel, fuse = fuse } end
        function I.launch_ball(by, _, vel) BALL = { by = by, vel = vel } end
        function VectorRand() return Vector(0, 0, 0) end
        __lemni_metas.NPC.IsInViewCone = function() return true end
        __lemni_metas.Entity.LookupAttachment = function() return 0 end
        __lemni_metas.Entity.EmitSound = function() end
        function AI.slot_owner(_, s) return TAKEN[s] end
        -- What a soldier does with these conditions while B, of its squad, holds the slots `taken` and stands at `x`.
        function DOES(cond, more, taken, x)
            local mem = { [A] = { first = 90, last = 100, pos = Vector(800, 0, 0), seen = Vector(800, 0, 0) } }
            PUT(A, "npc_citizen", 800)
            MATE = PUT(B, "npc_combine_s", x or 0, 40, { squad = "s", enemy = A, elite = more.elite })
            ST = PUT(NPC, "npc_combine_s", 0, 0, { enemy = A, squad = "s", grenades = 5, wdef = N.NW.weapon_smg1, weapon = B, clip = 45, mem = mem })
            for k, v in pairs(more) do ST[k] = v end
            ST.conds[cond] = true
            N.SQUADS.s, AI.SLOTS.s, HINT, TAKEN = { [NPC] = true, [B] = true }, nil, nil, {}
            for _, s in ipairs(taken or {}) do TAKEN[s] = MATE end
            local C = AI.CLASS.npc_combine_s
            return C.translate(ST, C.select(ST))
        end
        "#,
    );
    let does = |code: &str| e.run::<String>(&format!("return DOES({code})"));
    let sees = "'COND_CAN_RANGE_ATTACK1'";
    assert_eq!(does(&format!("{sees}, {{}}")), "SCHED_COMBINE_RANGE_ATTACK1", "nobody shoots yet");
    assert_eq!(does(&format!("{sees}, {{}}, {{ 0, 1 }}")), "SCHED_COMBINE_RANGE_ATTACK2");
    // 800 units at 650 per second, and up by half of the gravity over that time.
    let vel: Vec<f64> = e.run("return { ST.toss.x, ST.toss.z }");
    assert!((vel[0] - 648.0).abs() < 2.0 && (vel[1] - (600.0 * 0.5 * 800.0 / 650.0 - 52.0)).abs() < 2.0, "{vel:?}");
    let cover = "SCHED_COMBINE_TAKE_COVER1";
    assert_eq!(does(&format!("{sees}, {{ grenades = 0 }}, {{ 0, 1 }}")), cover);
    assert_eq!(does(&format!("{sees}, {{ next_gren = 101 }}, {{ 0, 1 }}")), cover, "too soon");
    assert_eq!(does(&format!("{sees}, {{}}, {{ 0, 1, 10 }}")), cover, "another one throws");
    assert_eq!(does(&format!("{sees}, {{}}, {{ 0, 1 }}, 700")), cover, "its squad is there");
    assert_eq!(e.run::<f64>("return HINT"), 8392704.0, "and is told to make room");
    assert_eq!(does("'COND_ENEMY_OCCLUDED', {}"), "SCHED_COMBINE_RANGE_ATTACK2", "it has just hidden");
    assert_ne!(does("'COND_ENEMY_OCCLUDED', { mem = { [A] = { first = 90, last = 96, pos = Vector(800, 0, 0), seen = Vector(800, 0, 0) } } }"), "SCHED_COMBINE_RANGE_ATTACK2");
    // Its animation throws the grenade.
    assert_eq!(e.run::<(f64, f64, f64)>("ST.toss = Vector(1, 2, 3) I.E.soldier_event(ST, { event = 7, type = 0 }) return ST.grenades, ST.next_gren, THROWN.fuse"), (4.0, 106.0, 3.5));
    // An elite only shoots its ball at the player and those on their side.
    let ally = "N.DEFS.npc_citizen = { ally = true }";
    assert_eq!(e.run::<String>(&format!("{ally} return DOES({sees}, {{ elite = true }})")), "SCHED_COMBINE_AR2_ALTFIRE");
    let wait: (f64, f64, f64) = e.run("I.E.soldier_event(ST, { name = 'COMBINE_AE_ALTFIRE', event = 0, type = 1024 }) return ST.next_alt, MATE.next_alt, BALL.vel:Length()");
    assert_eq!((wait.0, wait.1, wait.2.round()), (110.0, 110.0, 1000.0));
    assert_eq!(does(&format!("{sees}, {{ elite = true, next_alt = 110 }}")), "SCHED_COMBINE_RANGE_ATTACK1");
    // A companion makes room while it stands, but keeps running when it already does.
    let room = |class: &str, sched: &str| e.run::<bool>(&format!("return AI.gives_room({{ class = '{class}', conds = {{ COND_HEAR_MOVE_AWAY = true }} }}, {{ name = '{sched}', def = AI.defs['{sched}'] }})"));
    assert!(room("npc_citizen", "SCHED_COMBAT_FACE") && room("npc_citizen", "SCHED_IDLE_STAND"));
    assert!(!room("npc_citizen", "SCHED_MOVE_AWAY") && !room("npc_kleiner", "SCHED_COMBAT_FACE"));
}

/// What each class loses to 40 damage, as measured on stock, and the head shot of a player it never saw.
#[test]
fn npcs_resist_like_stock() {
    let _alone = alone();
    let e = npc_env("npc_resist");
    e.run::<()>(
        r#"
        NOW = 100
        function CurTime() return NOW end
        local M = __lemni_metas.Entity
        M.IsOnFire = function(e) return FIRE == e end
        M.Ignite = function(e) FIRE = e end
        M.IsPlayerHolding = function() return false end
        M.GetPhysicsObject = function() return NULL end
        M.GetMaxHealth = function() return 1000 end
        M.Health = function() return 1000 end
        M.EmitSound = function() end
        M.SetHealth = function(_, hp) HP = hp end
        I.E.physics_attacker = function(o) return o == B and A or nil end
        -- What is left of 40 damage.
        function LOSES(class, kind, by, more)
            local st = PUT(NPC, class, 0)
            for k, v in pairs(more or {}) do st[k] = v end
            local d = DamageInfo()
            d:SetDamage(40) d:SetDamageType(kind) d:SetInflictor(by or NPC) d:SetAttacker(by or NPC)
            return (N.DEFS[class].resist(st, d, more and more.amt or 40))
        end
        "#,
    );
    for (code, left) in [
        ("'npc_zombie', 2", 20.0), ("'npc_zombie', 2, nil, { headshot = true }", 40.0), ("'npc_zombie', 536870914", 40.0), ("'npc_zombie', 128", 40.0),
        ("'npc_headcrab', 128", 1000.0), ("'npc_headcrab', 1048576", 0.0), ("'npc_barnacle', 128", 1000.0), ("'npc_manhack', 128", 60.0), ("'npc_manhack', 8388608", 1.0),
        ("'npc_alyx', 1", 0.0), ("'npc_alyx', 2, nil, { amt = 900 }", 250.0), ("'npc_vortigaunt', 8", 0.0),
        ("'npc_hunter', 1, A", 0.0), ("'npc_hunter', 1, B", 40.0), ("'npc_hunter', 17, A", 88.0), ("'npc_antlionguard', 1, A", 0.0), ("'npc_antlionguard', 1, B, { amt = 300 }", 100.0),
        ("'npc_turret_floor', 0", 0.0),
    ] {
        assert_eq!(e.run::<f64>(&format!("FIRE = nil return LOSES({code})")), left, "{code}");
    }
    // Fire: a quarter of the damage for a headcrab, which burns from then on; a zombie that burns only suffers from its own flames.
    assert!(e.run::<bool>("FIRE = nil return LOSES('npc_headcrab', 8) == 10 and FIRE == NPC"));
    assert_eq!(e.run::<(f64, f64)>("FIRE = NPC return LOSES('npc_zombie', 8), LOSES('npc_zombie', 268435464)"), (0.0, 40.0));
    assert!(e.run::<bool>("FIRE = nil PUT(NPC, 'npc_zombie', 0) return I.E.npc_ignites(NPC) and HP >= 40 and HP <= 60"));
    assert!(e.run::<bool>("PUT(NPC, 'npc_manhack', 0) return not I.E.npc_ignites(NPC)"));
    e.run::<()>(
        r#"
        function N.disp() return HATES and D_HT or D_LI end
        __lemni_metas.Entity.IsPlayer = function(e) return e == A end
        function SNEAK(class, group, x, hates, mem)
            HATES = hates
            local st = PUT(NPC, class, 0)
            PUT(A, "npc_citizen", x)
            st.mem, st.enemy = mem and { [A] = {} } or {}, nil
            local d = DamageInfo()
            d:SetDamage(40) d:SetDamageType(2) d:SetAttacker(A)
            I.E.npc_traced(NPC, d, group)
            return d:GetDamage()
        end
        "#,
    );
    for (code, damage) in [
        ("'npc_combine_s', 1, 300, true", 1000.0), ("'npc_combine_s', 2, 300, true", 40.0), ("'npc_combine_s', 1, 400, true", 40.0),
        ("'npc_combine_s', 1, 300, true, true", 40.0), ("'npc_citizen', 1, 300, false", 40.0), ("'npc_stalker', 1, 300, true", 40.0),
    ] {
        assert_eq!(e.run::<f64>(&format!("return SNEAK({code})")), damage, "{code}");
    }
}

/// A claw strikes at each event of its animation, which counts as over when it starts to fade out. Zombies strike from the
/// distances of stock, and a fast one only leaps on the run.
#[test]
fn claws_strike_when_their_animation_does() {
    let _alone = alone();
    let e = npc_env("npc_claws");
    assert_eq!(
        e.run::<Vec<f64>>("return N.blows({ events = { { name = 'AE_FASTZOMBIE_CLAW_RIGHT', cycle = 0.1 }, { name = 'AE_ZOMBIE_ATTACK_LEFT', cycle = 0.67 }, { name = 'AE_ZOMBIE_ATTACK_RIGHT', cycle = 0.22 }, { cycle = 0.5 } } })"),
        [0.22, 0.67]
    );
    assert!(e.run::<bool>("return N.blows({ events = {} }) == false"));
    let over: Vec<f64> = e.run("local function over(looping) return N.act_dur({ rate = 1, si = { duration = 1.5, fadeout = 0.2, looping = looping } }) end return { over(false), over(true) }");
    assert!((over[0] - 1.3).abs() < 1e-6 && (over[1] - 1.5).abs() < 1e-6, "{over:?}");
    e.run::<()>(
        r#"
        function N.alive() return true end
        function N.disp() return D_HT end
        function N.nearest_player() end
        function util.TraceHull(t) return { Hit = false, Entity = t.start:Distance(t.endpos) <= 60 and A or NULL } end
        function AI.leap_clear() return true end
        -- What a zombie can do at a distance from an enemy that faces it or not.
        function CAN(class, dist, moving, back)
            __lemni_metas.Entity.GetForward = function(e) return Vector(e == A and not back and -1 or 1, 0, 0) end
            PUT(A, "npc_citizen", dist)
            local st = PUT(NPC, class, 0, 0, { enemy = A, prev_enemy = A, mem = { [A] = { last = 0 } }, melee = N.DEFS[class].melee, moving = moving, radius = 13 })
            local C = AI.gather(st, 0)
            return (C.COND_CAN_MELEE_ATTACK1 and "claw " or "") .. (C.COND_CAN_RANGE_ATTACK1 and "leap" or "")
        end
        "#,
    );
    for (code, want) in [
        ("'npc_zombie', 54", "claw "), ("'npc_zombie', 56", ""), ("'npc_fastzombie', 49, true", "claw "), ("'npc_fastzombie', 60, true", ""),
        ("'npc_fastzombie', 250, true", "leap"), ("'npc_fastzombie', 250, false", ""), ("'npc_fastzombie', 250, true, true", ""),
    ] {
        assert_eq!(e.run::<String>(&format!("return CAN({code})")), want, "{code}");
    }
    e.run::<()>(
        r#"
        __lemni_metas.Entity.IsPlayer = function(e) return e == A and PLAYER end
        __lemni_metas.Entity.TakeDamageInfo = function(_, d) TOOK[#TOOK + 1] = d:GetDamage() end
        __lemni_metas.Entity.EmitSound = function() end
        function N.play() return true end
        __lemni_metas.Entity.Crouching = function() return false end
        function I.E.shove(_, _, hand) TOOK[#TOOK + 1] = hand end
        function I.E.claw_victims() return { A } end
        -- What the blows of an animation with these events do to A, a player or not.
        function BLOWS(class, player, ...)
            PLAYER, TOOK = player, {}
            PUT(A, "npc_citizen", 40)
            local events, md = {}, N.DEFS[class].melee or N.NW.weapon_stunstick.melee
            for i, name in ipairs({ ... }) do events[i] = { name = name, cycle = i / 10 } end
            local a = { kind = "melee", target = A, md = md, t0 = 0, dur = 1, hit = 0, blow = 1, blows = N.blows({ events = events }) or nil }
            local st = PUT(NPC, class, 0, 0, { enemy = A, melee = md })
            for _ = 1, math.max(#events, 1) do N.do_melee_hit(st, a) end
            return table.concat(TOOK, " ")
        end
        "#,
    );
    for (code, want) in [
        ("'npc_zombie', true, 'AE_ZOMBIE_ATTACK_LEFT', 'AE_ZOMBIE_ATTACK_RIGHT'", "10 LEFT 10 RIGHT"), ("'npc_zombie', true, 'AE_ZOMBIE_ATTACK_BOTH'", "25 BOTH"),
        ("'npc_poisonzombie', false, 'AE_ZOMBIE_ATTACK_BOTH'", "25"), ("'npc_metropolice', true", "10"), ("'npc_metropolice', false", "40"),
    ] {
        assert_eq!(e.run::<String>(&format!("return BLOWS({code})")), want, "{code}");
    }
    // Nothing keeps a zombie from striking again as soon as its animation is over. A hunter waits for two seconds.
    e.run::<()>(
        r#"
        function util.TraceHull() return { Hit = true, Entity = A } end
        function AGAIN(class, after)
            BLOWS(class, false)
            local st = PUT(NPC, class, 0, 0, { enemy = A, prev_enemy = A, mem = { [A] = { last = after } }, melee = N.DEFS[class].melee, radius = 13 })
            __lemni_metas.Entity.GetForward = function(e) return Vector(e == A and -1 or 1, 0, 0) end
            N.do_melee_hit(st, { kind = "melee", target = A, md = st.melee, t0 = 0, dur = 1, hit = 0 })
            return AI.gather(st, after).COND_CAN_MELEE_ATTACK1
        end
        "#,
    );
    for (class, want) in [("npc_zombie", true), ("npc_zombie_torso", true), ("npc_zombine", true), ("npc_poisonzombie", true), ("npc_hunter", false)] {
        assert_eq!(e.run::<(bool, bool)>(&format!("return AGAIN('{class}', 0.01), AGAIN('{class}', 2.01)")), (want, true), "{class}");
    }
}

/// A headcrab outlives its zombie when a bullet kills it elsewhere than in the head. Its body falls when a shot in the head, a
/// blast or a strong bullet does.
#[test]
fn zombies_release_their_headcrab() {
    let _alone = alone();
    let e = npc_env("npc_crabs");
    e.run::<()>(
        r#"
        local M = __lemni_metas.Entity
        function CurTime() return 100 end
        for _, name in ipairs({ "SetBodygroup", "SetModel", "SetOwner", "SetPos", "SetAngles", "Spawn", "Activate", "SetKeyValue", "SetColor" }) do M[name] = function() end end
        M.LookupAttachment, M.GetSpawnFlags, M.GetColor, M.GetAngles, M.IsOnFire = function() return 0 end, function() return 0 end, function() end, function() return Angle(0, 0, 0) end, function() return false end
        function HIDDEN_API.BecomeRagdollOnClient() BODY = true end
        function util.TraceHull() return { Hit = false } end
        -- What the dead zombie leaves.
        function LEAVES(class, kind, head, part)
            MADE, BODY = nil, false
            function ents.Create(name) MADE = name if name ~= "raggib" then PUT(B, name, 0) end return B end
            local st = PUT(NPC, class, 0, 0, { wound_head = head, wound_part = part })
            local d = DamageInfo()
            d:SetDamageType(kind)
            N.DEFS[class].died(st, d)
            return (MADE or "nothing") .. (BODY and " falls" or "")
        end
        "#,
    );
    for (code, want) in [
        ("'npc_zombie', 2", "npc_headcrab"), ("'npc_fastzombie', 2", "npc_headcrab_fast"), ("'npc_poisonzombie', 2", "npc_headcrab_poison"), ("'npc_zombine', 2, false, 0.5", "npc_headcrab"),
        ("'npc_zombie', 2, true, 0.5", "raggib falls"), ("'npc_zombie', 2, true, 0.1", "nothing"), ("'npc_zombie', 64", "raggib falls"), ("'npc_zombie', 1073741826", "raggib falls"),
        ("'npc_zombie', 128", "nothing"), ("'npc_zombie', 4194306", "nothing"),
    ] {
        assert_eq!(e.run::<String>(&format!("return LEAVES({code})")), want, "{code}");
    }
}

/// A blast that takes half of its health cuts a zombie in two: a slow one that lives, or whose crab had no room to fall, always
/// loses its legs. One dead zombie out of three falls in two halves. Nothing else cuts it.
#[test]
fn blasts_cut_zombies_in_two() {
    let _alone = alone();
    let e = npc_env("npc_halves");
    e.run::<()>(
        r#"
        local M = __lemni_metas.Entity
        function CurTime() return 100 end
        for _, name in ipairs({ "SetBodygroup", "SetOwner", "SetPos", "SetAngles", "Spawn", "Ignite", "SetMaxHealth", "SetHealth" }) do M[name] = function() end end
        M.LookupAttachment, M.GetBodygroup, M.GetMaxHealth, M.GetAngles, M.IsOnFire = function() return 0 end, function() return 1 end, function() return 50 end, function() return Angle(0, 0, 0) end, function() return false end
        M.SetModel, M.Remove = function(e, m) if e == NPC then TORSO = true end end, function(e) if e == NPC then GONE = true end end
        function HIDDEN_API.BecomeRagdollOnClient() PARTS = PARTS + 1 end
        function util.TraceHull() return { Hit = NARROW } end
        function ents.Create() return B end
        N.stop_move, N.apply_hull = function() end, function() end
        local function blast(class, kind, part, f)
            TORSO, GONE, PARTS = false, false, 0
            local st, d = PUT(NPC, class, 0, 0, { wound_part = part }), DamageInfo()
            d:SetDamageType(kind)
            f(N.DEFS[class], st, d)
            return st
        end
        -- Of 4000 dead: how many hundreds end as a torso, and how many as two halves.
        function SHARES(class, kind, part, narrow)
            NARROW = narrow or false
            local torsos, cut = 0, 0
            for _ = 1, 4000 do
                blast(class, kind, part, function(def, st, d) st.dead = true def.died(st, d) end)
                if TORSO then torsos = torsos + 1 elseif GONE and PARTS >= 2 then cut = cut + 1 end
            end
            return math.floor(torsos / 100 + 0.5), math.floor(cut / 100 + 0.5)
        end
        function LIVES(kind, part) return blast("npc_zombie", kind, part, function(def, st, d) def.hurt(st, d) end).class end
        "#,
    );
    for (code, want) in [
        ("'npc_zombie', 64, 0.5", (0, 13)), ("'npc_zombie', 64, 0.5, true", (40, 0)), ("'npc_fastzombie', 64, 1", (0, 13)), ("'npc_fastzombie', 64, 1, true", (0, 13)), ("'npc_zombie', 64, 0.4", (0, 0)), ("'npc_zombie', 2, 1", (0, 0)), ("'npc_zombine', 64, 1", (0, 0)),
        ("'npc_zombie', 4194368, 1", (0, 0)),
    ] {
        let got: (i64, i64) = e.run(&format!("return SHARES({code})"));
        assert!((got.0 - want.0).abs() <= 1 && (got.1 - want.1).abs() <= 1 && (got.0 == 0) == (want.0 == 0) && (got.1 == 0) == (want.1 == 0), "{code}: {got:?} instead of {want:?}");
    }
    assert_eq!(e.run::<(String, String, String)>("return LIVES(64, 0.5), LIVES(64, 0.4), LIVES(2, 1)"), ("npc_zombie_torso".into(), "npc_zombie".into(), "npc_zombie".into()));
}

/// Who bursts when it dies, and who leaves a body. A worker always does, an antlion when a blast or far too much damage kills it,
/// a manhack half of the time. What dissolves stays whole.
#[test]
fn some_npcs_burst_when_they_die() {
    let _alone = alone();
    let e = npc_env("npc_bursts");
    e.run::<()>(
        r#"
        local M = __lemni_metas.Entity
        for _, name in ipairs({ "Remove", "GibBreakClient" }) do M[name] = function() end end
        function VectorRand() return Vector(1, 0, 0) end
        M.WaterLevel, M.GetAngles, M.HasSpawnFlags, M.Health = function() return 0 end, function() return Angle(0, 0, 0) end, function() return true end, function() return HP end
        function I.break_server() return {} end
        function ents.Create() return NULL end
        function I.E.blast(d, _, radius, spared) POISON = d:GetDamage() .. " at " .. radius .. (spared == NPC and " but itself" or "") end
        -- How many of 200 burst.
        function BURSTS(class, kind, hp)
            HP = hp
            local n = 0
            for _ = 1, 200 do
                local d = DamageInfo()
                d:SetDamageType(kind)
                if N.DEFS[class].died(PUT(NPC, class), d) then n = n + 1 end
            end
            return n
        end
        "#,
    );
    for (code, low, high) in [
        ("'npc_antlion', 2, -5", 0, 0), ("'npc_antlion', 2, -25", 200, 200), ("'npc_antlion', 64, 0", 200, 200), ("'npc_antlion', 8192, 0", 200, 200), ("'npc_antlion', 4160, -100", 0, 0),
        ("'npc_antlion', 67108864, -100", 0, 0), ("'npc_antlion_worker', 2, 0", 200, 200), ("'npc_antlion_worker', 67108864, -100", 0, 0), ("'npc_manhack', 128, 0", 200, 200),
        ("'npc_manhack', 64, 0", 200, 200), ("'npc_manhack', 2, 0", 60, 140), ("'npc_cscanner', 67108864, 0", 200, 200), ("'npc_barnacle', 2, 0", 0, 0),
    ] {
        let n: i64 = e.run(&format!("return BURSTS({code})"));
        assert!((low..=high).contains(&n), "{code}: {n}");
    }
    assert_eq!(e.run::<String>("return POISON"), "50 at 160 but itself");
}

/// What dies of DMG_DISSOLVE dissolves with its weapon, by electricity (type 1) when the damage has DMG_SHOCK too. Workers and
/// guards do not.
#[test]
fn npcs_dissolve_when_they_die_of_it() {
    let _alone = alone();
    let e = npc_env("npc_dissolve");
    e.run::<()>(
        r#"
        local M = __lemni_metas.Entity
        function CurTime() return 100 end
        for _, name in ipairs({ "SetOwner", "SetPos", "SetAngles", "SetCollisionGroup", "SetSolid", "RemoveSolidFlags", "SetMoveType" }) do M[name] = function() end end
        M.HasSpawnFlags, M.GetPhysicsObject, M.GetModel = function() return false end, function() return NULL end, function() return "models/x.mdl" end
        M.Remove = function(e) if e == NPC then OUT = OUT .. "removed " end end
        M.BecomeRagdollOnClient = function() OUT = OUT .. "client " end
        M.Dissolve = function(e, kind) OUT = OUT .. (e == NPC and "body" or e == A and "weapon" or "corpse") .. kind .. " " end
        HIDDEN_API.BecomeRagdollOnClient = M.BecomeRagdollOnClient
        HIDDEN_API.Dissolve = M.Dissolve
        function DIES(class, kind, server)
            OUT = ""
            I.state(NPC).serverrag = server
            local d = DamageInfo()
            d:SetDamageType(kind)
            N.die(PUT(NPC, class, 0, 0, { weapon = class == "npc_combine_s" and A or nil, vel = Vector(0, 0, 0) }), d)
            return OUT
        end
        "#,
    );
    for (code, want) in [
        ("'npc_combine_s', 2", "client "), ("'npc_combine_s', 67108864", "weapon0 client body0 "), ("'npc_antlionguard', 67108864", "client "), ("'npc_citizen', 4194306", "removed "),
    ] {
        assert_eq!(e.run::<String>(&format!("return DIES({code})")), want, "{code}");
    }
}

/// The pieces of a model come from the whole text of its .phy file, of which scripts only get the first 4096 bytes.
#[test]
fn the_text_of_a_collision_file_is_read_to_its_end() {
    let _alone = alone();
    let dir = std::env::temp_dir().join(format!("lemni_phy_text_{}", std::process::id()));
    std::fs::create_dir_all(dir.join("models")).unwrap();
    let mut phy: Vec<u8> = [16i32, 0, 1, 0, 4].iter().flat_map(|v| v.to_le_bytes()).collect();
    phy.extend([0; 4]);
    phy.extend(b"solid { \"index\" \"0\" }\n".repeat(400));
    phy.extend(b"break { \"ragdoll\" \"Gibs\\Last\" \"fadetime\" \"7\" }\0rest");
    std::fs::write(dir.join("models/pieces.phy"), phy).unwrap();
    let files = vfs::Vfs::new();
    files.mount_dir("pieces", vfs::Tag::Base, &dir).unwrap();
    let e = env_with("phy_text", cvar::Registry::new(), Arc::new(files));
    let text: mlua::Function = gmod::ienv(&e.rt.lua).get("__lemni_phy_text").unwrap();
    let got: String = text.call("models/Pieces.mdl").unwrap();
    assert!(got.len() > 4096 && got.ends_with("\"7\" }"), "{}", &got[got.len() - 40..]);
    assert!(text.call::<Option<String>>("models/none.mdl").unwrap().is_none());
    let _ = std::fs::remove_dir_all(dir);
}

/// A poison zombie lets a headcrab leap off its back at an enemy next to it and throws it farther away, up to 800 units, as long
/// as it has one. A zombine pulls its grenade next to its enemy, once.
#[test]
fn zombies_have_attacks_of_their_own() {
    let _alone = alone();
    let e = npc_env("npc_nest");
    e.run::<()>(
        r#"
        NOW = 100
        function CurTime() return NOW end
        function NEST(dist, dot, wait)
            local C, st = {}, { next_crab = wait and 101 or 99 }
            AI.nest_conditions(st, C, NOW, dist, dot)
            return (C.COND_CAN_RANGE_ATTACK1 and "leaps " or "") .. (C.COND_CAN_RANGE_ATTACK2 and "throws " or "") .. (C.COND_TOO_FAR_TO_ATTACK and "far" or "")
        end
        FIRE = false
        __lemni_metas.Entity.IsOnFire = function() return FIRE end
        __lemni_metas.Entity.VisibleVec = function() return true end
        function N.nearest_player(_, r) return A end
        -- Whether a zombine that thinks for `time` seconds in front of its enemy pulls its grenade, and does it again.
        function PULLS(dist, more)
            NOW = NOW + 100
            PUT(A, "npc_citizen", dist)
            local st, C, n = PUT(NPC, "npc_zombine", 0, 0, { enemy = A }), AI.CLASS.npc_zombine, 0
            for k, v in pairs(more or {}) do st[k] = v end
            for _ = 1, 400 do
                NOW = NOW + 0.1
                st.conds = { COND_HAVE_ENEMY_LOS = true }
                C.before(st, NOW)
                if st.conds.COND_ZOMBINE_GRENADE then n = n + 1 if C.select(st) ~= "SCHED_ZOMBINE_PULL_GRENADE" then return -1 end end
            end
            return n
        end
        "#,
    );
    for (code, want) in [("200, 1", "leaps "), ("253, 1", "leaps throws "), ("500, 1", "throws "), ("900, 1", "far"), ("200, 0.5", ""), ("200, 1, true", "")] {
        assert_eq!(e.run::<String>(&format!("return NEST({code})")), want, "{code}");
    }
    assert!(e.run::<bool>("return I.E.nest_left({ nest = { n = 1 } }) and not I.E.nest_left({ nest = { n = 0 } }) and not I.E.nest_left({})"));
    assert!(e.run::<i64>("return PULLS(20)") >= 3, "every ten seconds, until its animation does pull it");
    assert_eq!(e.run::<i64>("return PULLS(300)"), 0, "too far");
    assert_eq!(e.run::<i64>("return PULLS(20, { has_pulled = true })"), 0, "it has only one");
    assert_eq!(e.run::<i64>("FIRE = true return PULLS(20)"), 0, "it burns");
}

/// A hunter claws, rams its enemy a quarter of the time, fires a volley or moves. It neither claws nor rams the heroes of a story.
#[test]
fn hunters_choose_their_attack_like_stock() {
    let _alone = alone();
    let e = npc_env("npc_hunters");
    e.run::<()>(
        r#"
        NOW = 100
        function CurTime() return NOW end
        function N.disp() return D_HT end
        CLEAR = true
        function AINET.move_limit() return { ok = CLEAR, obstructed = 500, z = 0 } end
        -- How often it takes each schedule out of 1000 choices.
        function PICKS(dist, conds, more, cls)
            local out = {}
            for i = 1, 1000 do
                PUT(A, "npc_citizen", dist, 0, { cls = cls or 2 })
                local st = PUT(NPC, "npc_hunter", 0, 0, { enemy = A })
                for k, v in pairs(more or {}) do st[k] = v end
                st.conds = { COND_SEE_ENEMY = true }
                for _, c in ipairs(conds) do st.conds[c] = true end
                local s = AI.select_hunter(st):gsub("SCHED_HUNTER_", "")
                out[s] = (out[s] or 0) + 1
            end
            local list = {}
            for s, n in pairs(out) do list[#list + 1] = s .. (n == 1000 and "" or n > 180 and n < 300 and " sometimes" or " often") end
            table.sort(list)
            return table.concat(list, ", ")
        end
        "#,
    );
    let fires = "{ 'COND_CAN_RANGE_ATTACK1' }";
    for (code, want) in [
        ("60, { 'COND_CAN_MELEE_ATTACK1', 'COND_CAN_RANGE_ATTACK1' }".to_string(), "MELEE_ATTACK1"),
        (format!("500, {fires}"), "CHARGE_ENEMY sometimes, RANGE_ATTACK2 often"),
        (format!("200, {fires}"), "RANGE_ATTACK2"),
        (format!("1100, {fires}"), "RANGE_ATTACK2"),
        (format!("500, {fires}, {{ next_charge = 101 }}"), "RANGE_ATTACK2"),
        (format!("500, {fires}, nil, 3"), "RANGE_ATTACK2"),
        ("500, { 'COND_CAN_RANGE_ATTACK1', 'COND_NEW_ENEMY' }".to_string(), "RANGE_ATTACK2"),
        ("500, {}".to_string(), "CHARGE_ENEMY"),
        ("200, {}".to_string(), "CHANGE_POSITION"),
        ("200, { 'COND_ENEMY_OCCLUDED' }".to_string(), "CHASE_ENEMY"),
    ] {
        assert_eq!(e.run::<String>(&format!("return PICKS({code})")), want, "{code}");
    }
    assert_eq!(e.run::<String>(&format!("CLEAR = false return PICKS(500, {fires})")), "RANGE_ATTACK2", "something stands in between");
}

/// What a player loses to poison comes back, 10 points every 2 seconds, and a new dose adds to the first one.
#[test]
fn poison_wears_off() {
    let _alone = alone();
    let e = npc_env("npc_poison");
    e.run::<()>(
        r#"
        local M = __lemni_metas.Entity
        HP, LATER = 100, nil
        M.Health, M.SetHealth, M.GetMaxHealth, M.IsValid = function() return HP end, function(_, hp) HP = hp end, function() return 100 end, function() return true end
        M.Alive = function() return HP > 0 end
        function timer.Simple(_, f) LATER = f end
        function BITE(n) HP = HP - n I.E.poisoned(A, n) end
        function STEP() local f = LATER LATER = nil if f then f() end return HP end
        "#,
    );
    assert_eq!(e.run::<Vec<f64>>("BITE(25) return { STEP(), STEP(), STEP(), STEP() }"), [85.0, 95.0, 100.0, 100.0]);
    assert_eq!(e.run::<Vec<f64>>("BITE(25) STEP() BITE(25) return { HP, STEP(), STEP(), STEP(), STEP(), STEP() }"), [60.0, 70.0, 80.0, 90.0, 100.0, 100.0]);
    assert!(e.run::<bool>("HP = 100 BITE(100) return STEP() == 0 and LATER == nil"), "not after its death");
}

/// How near each class has to be to strike, and between which distances a headcrab jumps.
#[test]
fn blows_have_the_reach_of_stock() {
    let _alone = alone();
    let e = npc_env("npc_reach");
    e.run::<()>(
        r#"
        function util.TraceLine() return { Entity = A, Hit = true } end
        -- A headcrab asks for a line first, to the box of its enemy.
        function util.TraceHull(t) return { Hit = false, Entity = t.maxs == Vector(0, 0, 0) and t.mask == MASK_SOLID and MET or NULL } end
        MET = A
        -- What an NPC can do at a distance from its enemy, in front of it or beside it.
        function CAN(class, dist, dot, weapon)
            PUT(A, "npc_citizen", dist)
            local wd = weapon and N.NW[weapon]
            local st = PUT(NPC, class, 0, 0, { enemy = A, onground = true, wdef = wd, melee = wd and wd.melee or N.DEFS[class].melee })
            local C, crab = {}, N.DEFS[class].leap
            if crab then AI.crab_conditions(st, C, A, 10, dist, dot or 1) else AI.swing_conditions(st, C, A, 10, dist, dot or 1, 0) end
            return next(C) or ""
        end
        "#,
    );
    let (strike, jump, far, turn, near) = ("COND_CAN_MELEE_ATTACK1", "COND_CAN_RANGE_ATTACK1", "COND_TOO_FAR_TO_ATTACK", "COND_NOT_FACING_ATTACK", "COND_TOO_CLOSE_TO_ATTACK");
    for (code, want) in [
        ("'npc_citizen', 63, 1, 'weapon_crowbar'", strike), ("'npc_citizen', 65, 1, 'weapon_crowbar'", far), ("'npc_metropolice', 47, 1, 'weapon_stunstick'", strike),
        ("'npc_metropolice', 49, 1, 'weapon_stunstick'", far), ("'npc_combine_s', 63", strike), ("'npc_combine_s', 65", far), ("'npc_antlionguard', 155", strike),
        ("'npc_antlionguard', 157", far), ("'npc_antlionguard', 100, 0.6", turn), ("'npc_headcrab', 47", near), ("'npc_headcrab', 49", jump), ("'npc_headcrab', 255", jump),
        ("'npc_headcrab', 257", far), ("'npc_headcrab', 100, 0.6", turn),
    ] {
        assert_eq!(e.run::<String>(&format!("return CAN({code})")), want, "{code}");
    }
    assert_eq!(e.run::<String>("MET = B return CAN('npc_headcrab', 100)"), "", "somebody in the way");
}

/// A headcrab that bites from an angle slides along its enemy and lands beside it. It only waits before its next jump when
/// something else stopped it in the air. With no room to back away, it jumps from where it is.
#[test]
fn headcrabs_slide_along_what_they_hit() {
    let _alone = alone();
    let e = npc_env("npc_slide");
    e.run::<()>(
        r#"
        I.E.trace_fill, I.E.trace_run = nil, nil
        I.E.setvec = function(_, _, x, y, z) POS[NPC] = Vector(x, y, z) end
        I.E.bite, I.E.make_dmg, N.disp = function() BITES = BITES + 1 end, function() end, function() return D_LI end
        __lemni_metas.Entity.EmitSound = function() end
        __lemni_newdmg = function() return DamageInfo() end
        -- A wide front at x = 28, up to y = 40, and the floor.
        I.E.slow_run = function()
            local T = I.E.SLOWT
            local ax, ay, az, bx, by, bz = T[0], T[1], T[2], T[3], T[4], T[5]
            for k = 16, 32 do T[k] = 0 end
            local f, on, n = 1, -1, 0
            if ax >= 28 and bx < 28 and ay < 40 then f, on, n = (ax - 28) / (ax - bx), FRONT, 20
            elseif bz < 0 then f, on, n = az / (az - bz), 0, 22 end
            T[17], T[18], T[19] = ax + (bx - ax) * f, ay + (by - ay) * f, az + (bz - az) * f
            if n > 0 then T[n] = 1 end
            return f, on
        end
        -- Where an NPC that leaps from (60, 0) lands, how often it bites, and whether it has to wait.
        function LEAP(class, front, vx, vy, vz)
            FRONT, BITES = front, 0
            PUT(A, "npc_citizen", 0)
            local st = PUT(NPC, class, 60, 0, { enemy = A, onground = false, entrel = { [A] = { D_HT, 0 } }, attack = { md = { crab = N.DEFS[class].leap.crab } } })
            st.leap = { vel = Vector(vx, vy, vz), t0 = 0, hit = not N.DEFS[class].leap.crab }
            local now = 0
            while st.leap and now < 3 do now = now + 0.015 I.E.leap_tick(st, now, 0.015) end
            return math.floor(POS[NPC].x + 0.5), math.floor(POS[NPC].y / 10 + 0.5) * 10, BITES, st.attack.failed == true
        end
        function AFTER(failed, task, sees)
            local st = PUT(NPC, "npc_headcrab", 40, 0, { enemy = A, conds = { COND_SEE_ENEMY = sees } })
            return AI.CLASS.npc_headcrab.fail(st, failed, task) or ""
        end
        "#,
    );
    // (what it meets, its speed) and (where it lands, bites, wait). The first two: from the front, then from an angle.
    for (code, want) in [
        ("'npc_headcrab', 206, -300, 0, 250", (28, 0, 1, false)),
        ("'npc_headcrab', 206, -300, 40, 250", (28, 30, 1, false)),
        ("'npc_headcrab', 0, -300, 40, 250", (28, 30, 0, true)),
        ("'npc_headcrab', 206, 300, 0, 250", (314, 0, 0, false)),
        ("'npc_fastzombie', 206, -300, 40, 250", (28, 0, 0, false)),
    ] {
        assert_eq!(e.run::<(i64, i64, i64, bool)>(&format!("return LEAP({code})")), want, "{code}");
    }
    for (code, want) in [
        ("'SCHED_BACK_AWAY_FROM_ENEMY', 'TASK_FIND_BACKAWAY_FROM_SAVEPOSITION', true", "SCHED_RANGE_ATTACK1"),
        ("'SCHED_BACK_AWAY_FROM_ENEMY', 'TASK_FIND_BACKAWAY_FROM_SAVEPOSITION', false", ""),
        ("'SCHED_BACK_AWAY_FROM_ENEMY', 'TASK_WAIT_FOR_MOVEMENT', true", ""),
        ("'SCHED_CHASE_ENEMY', 'TASK_GET_CHASE_PATH_TO_ENEMY', true", ""),
    ] {
        assert_eq!(e.run::<String>(&format!("return AFTER({code})")), want, "{code}");
    }
}

/// The flight of a manhack gives a speed to its body, and brakes what anything else gave it, as fast as on the stock server.
#[test]
fn flying_npcs_brake_what_pushes_them() {
    let _alone = alone();
    let e = npc_env("npc_flight");
    e.run::<()>(
        r#"
        local EM = __lemni_metas.Entity
        EM.GetAngles, EM.GetUp = function() return Angle(0, 0, 0) end, function() return Vector(0, 0, 1) end
        EM.GetParent = function() return PARENT end
        PARENT = NULL
        local BODY = {
            IsValid = function() return true end, IsMotionEnabled = function() return not FROZEN end,
            GetVelocity = function() return SPEED end, SetVelocity = function(_, v) SPEED = v end,
            GetAngleVelocity = function() return SPIN end, AddAngleVelocity = function(_, v) SPIN = SPIN + v end,
            WorldToLocalVector = function(_, v) return v end,
        }
        setmetatable(BODY, { __index = function(t, k) return rawget(t, (k:gsub("^__lemni_", ""))) end })
        -- The speed that is left `time` seconds after a push, while its brain wants to go at `own`.
        function PUSHED(class, push, time, own, stall)
            SPEED, SPIN = Vector(0, 0, 0), Vector(0, 0, 0)
            local st = PUT(NPC, class, 0, 0, { body = BODY, fly = true, stall = stall })
            local steer = own and function(st, _, dt) st.fly_to = NPC:GetPos() + Vector(0, own, 0) * dt end
            I.E.fly_body(st, 0, 0.01, steer)
            SPEED = SPEED + push
            for k = 1, math.floor(time * 100 + 0.5) do I.E.fly_body(st, k * 0.01, 0.01, steer) end
            return math.floor(SPEED.x + 0.5), math.floor(SPEED.y + 0.5)
        end
        "#,
    );
    for (code, want) in [
        ("'npc_manhack', Vector(600, 0, 0), 0.2", (290, 0)),
        ("'npc_manhack', Vector(600, 0, 0), 0.5", (0, 0)),
        ("'npc_manhack', Vector(600, 0, 0), 0.2, 100", (290, 100)),
        ("'npc_manhack', Vector(600, 0, 0), 0.2, nil, 0.105", (451, 0)),
        ("'npc_cscanner', Vector(600, 0, 0), 0.5", (280, 0)),
    ] {
        assert_eq!(e.run::<(i64, i64)>(&format!("return PUSHED({code})")), want, "{code}");
    }
    // Frozen, held or attached, it does nothing.
    for state in ["FROZEN = true", "FROZEN = false I.E.NPC_HELD[NPC] = true", "I.E.NPC_HELD[NPC] = nil PARENT = A"] {
        assert_eq!(e.run::<(i64, i64)>(&format!("{state} return PUSHED('npc_manhack', Vector(600, 0, 0), 0.2, 100)")), (600, 0), "{state}");
    }
}

/// Read on the stock server: what SetVelocity gives replaces what an earlier call gave and counts at the next tick, SetLocalVelocity
/// counts at once. An NPC that walks stops for it. The gravity gun gives 1000 to a headcrab, and throws an antlion.
#[test]
fn walking_npcs_take_the_speed_they_are_given() {
    let _alone = alone();
    let e = npc_env("npc_kick");
    e.run::<()>(
        r#"
        function WALKS(class) return PUT(NPC, class, 0, 0, { npc = true, moving = true, vel = Vector(45, 0, 0), glide = {} }) end
        function SHOWN(v) return v and string.format("%.0f %.0f %.0f", v.x, v.y, v.z) or "nothing" end
        function PUNT(class)
            local st, d = WALKS(class), DamageInfo()
            d:SetDamage(1) d:SetDamageType(8388609) d:SetDamageForce(Vector(1, 0, 0))
            I.E.npc_traced(NPC, d, 0)
            return st
        end
        "#,
    );
    let got = |src: &str| e.run::<(String, String, bool)>(src);
    assert_eq!(got("local st = WALKS('npc_zombie') NPC:SetVelocity(Vector(0, 0, 150)) NPC:SetVelocity(Vector(0, 0, 250)) return SHOWN(st.given), SHOWN(st.vel), st.kick == true"), ("0 0 250".into(), "45 0 0".into(), false));
    assert_eq!(got("local st = WALKS('npc_zombie') NPC:SetLocalVelocity(Vector(300, 0, 250)) return SHOWN(st.given), SHOWN(st.vel), st.kick and not st.glide"), ("nothing".into(), "300 0 250".into(), true));
    assert_eq!(got("local st = WALKS('npc_manhack') st.fly = true NPC:SetVelocity(Vector(0, 0, 250)) return SHOWN(st.given), SHOWN(st.vel), st.kick == true"), ("nothing".into(), "45 0 0".into(), false), "it flies");
    assert_eq!(got("local st = PUNT('npc_headcrab') return '', SHOWN(st.vel), st.kick"), (String::new(), "1000 0 0".into(), true));
    assert_eq!(got("local st = PUNT('npc_zombie') return '', SHOWN(st.vel), st.kick == true"), (String::new(), "45 0 0".into(), false));
    let (_, thrown, kicked) = got("local st = PUNT('npc_antlion') return '', SHOWN(st.vel), st.kick and not st.onground");
    let speed: f64 = thrown.split(' ').next().unwrap().parse().unwrap();
    assert!(kicked && (500.0..=1000.0).contains(&speed) && thrown.ends_with(" 0 64"), "{thrown}");
}

/// The speed that a script gives to an NPC that has never walked moves it. SetGroundEntity(NULL) takes its feet off the ground, FL_FLY
/// keeps it in the air, and a scripted NPC moves each time it thinks.
#[test]
fn an_npc_goes_at_the_speed_it_is_given() {
    let _alone = alone();
    let e = npc_env("npc_given_speed");
    e.rt.lua.globals().set("THINK", gmod::ienv(&e.rt.lua).get::<mlua::Function>("__lemni_ent_think").unwrap()).unwrap();
    e.run::<()>(
        r#"
        local EM, E = __lemni_metas.Entity, I.E
        function ErrorNoHalt(m) FAILED = m end
        EM.IsValid, EM.GetFriction, EM.GetFlags = function() return true end, function() return 1 end, function() return FLAGS end
        EM.AddFlags, EM.RemoveFlags, EM.GetParent = function() end, function() end, function() return NULL end
        util.PointContents = function() return 0 end
        -- The ground is at a height of 0.
        util.TraceLine = function(q) return { StartSolid = q.start.z < 0 } end
        E.setvec = function(_, key, x, y, z) if key == "origin" then POS[NPC] = Vector(x, y, z) end end
        E.trace_run, E.TRB = function() return 1 end, {}
        E.hull_result = function(_, _, T)
            local f = T[5] < 0 and T[2] / (T[2] - T[5]) or 1
            return { Fraction = f, HitPos = Vector(T[0] + (T[3] - T[0]) * f, T[1], T[2] + (T[5] - T[2]) * f), HitNormal = Vector(0, 0, 1) }
        end
        -- Where an NPC is a second after `act`, with a think that asks for the next one `wait` ticks later.
        function GOES(act, flags, wait)
            FAILED, FLAGS = nil, flags or 0
            local st = PUT(NPC, "npc_test", 0, 0, { npc = true, moving = false, scripted = wait ~= nil, next_think = math.huge, ideal_yaw = 0 })
            local dt = engine.TickInterval()
            for tick = 1, math.floor(1 / dt + 0.5) + 2 do
                -- It is given its speed between two of its thoughts.
                if wait then I.THINK_NEXT[st.idx] = (math.floor((tick + 3) / wait) + 1) * wait - 3 end
                if tick == 2 then act(NPC) end
                THINK(tick * dt)
            end
            return FAILED or string.format("%.0f %.0f", POS[NPC].x, POS[NPC].z)
        end
        "#,
    );
    let goes = |code: &str| e.run::<String>(&format!("return GOES({code})"));
    let of = |s: String| -> (f64, f64) { let (x, z) = s.split_once(' ').unwrap(); (x.parse().unwrap_or_else(|_| panic!("{s}")), z.parse().unwrap_or_else(|_| panic!("{s}"))) };
    let (braked, _) = of(goes("function(e) e:SetVelocity(Vector(200, 0, 0)) end"));
    assert!((1.0..60.0).contains(&braked), "pushed on the ground: {braked}");
    let (x, z) = of(goes("function(e) e:SetGroundEntity(NULL) e:SetLocalVelocity(Vector(200, 0, 300)) end"));
    assert!((180.0..205.0).contains(&x) && z < 30.0, "a leap: {x} {z}");
    let (x, z) = of(goes("function(e) e:SetGroundEntity(NULL) e:SetLocalVelocity(Vector(100, 0, 20)) end, 2048"));
    assert!((90.0..105.0).contains(&x) && (18.0..21.0).contains(&z), "a flight: {x} {z}");
    let (slow, _) = of(goes("function(e) e:SetLocalVelocity(Vector(300, 0, 0)) end, 0, 7"));
    let (fast, _) = of(goes("function(e) e:SetLocalVelocity(Vector(300, 0, 0)) end, 0, 1"));
    assert!(fast > slow + 20.0 && slow < 12.0, "a slide goes {fast} when it thinks at each tick, {slow} otherwise");
}

/// Read on the stock server: an energy ball drives a lighter object before it and keeps its way, and bounces on a heavier one.
#[test]
fn energy_balls_strike_objects_like_stock() {
    let _alone = alone();
    let e = npc_env("ball_strikes");
    e.run::<()>(
        r#"
        local EM = __lemni_metas.Entity
        EM.GetPhysicsObject = function(e) return e == B and OBJECT or NULL end
        EM.IsEFlagSet, EM.GetClass = function() return false end, function() return CLASS end
        EM.TakeDamageInfo = function(_, d) HURT = d:GetDamage() .. " " .. d:GetDamageType() end
        __lemni_newdmg = function() return DamageInfo() end
        -- The speed of a ball and of an object, before and after, with the ball of a player or of a script.
        function STRIKE(player, mass, frozen, speed, own, class)
            CLASS = class or "prop_physics"
            local own, hurt = Vector(own or 0, 0, 0)
            HURT = "nothing"
            OBJECT = setmetatable({
                IsValid = function() return true end, IsMotionEnabled = function() return not frozen end,
                GetMass = function() return mass end, GetVelocity = function() return own end,
                ApplyForceOffset = function(_, f) own = own + f * (1 / mass) end,
            }, { __index = function(t, k) return rawget(t, (k:gsub("^__lemni_", ""))) end })
            local p = { e = A, vel = Vector(speed, 0, 0), ply = player and NPC or nil }
            local moved = I.ball_strikes(p, B, { HitNormal = Vector(-1, 0, 0), HitPos = Vector(0, 0, 0) })
            return math.floor(p.vel.x + 0.5), math.floor(own.x + 0.5), moved == nil and "goes away" or moved and "moves" or "stays", HURT
        end
        "#,
    );
    for (code, want) in [
        ("false, 30, false, 500", (500, 962, "moves", "1000 67108865")),
        ("false, 200, false, 500", (500, 789, "moves", "1000 67108865")),
        ("false, 30, true, 500", (-500, 0, "stays", "1000 67108865")),
        ("true, 30, false, 1000", (1000, 1667, "moves", "1000 67108865")),
        ("true, 200, false, 1000", (-1000, 857, "moves", "1000 67108865")),
        ("false, 30, false, 500, 900", (500, 900, "goes away", "nothing")),
        ("false, 30, false, 500, 0, 'a_printer'", (500, 962, "moves", "nothing")),
    ] {
        let (ball, object, moved, hurt) = e.run::<(i64, i64, String, String)>(&format!("return STRIKE({code})"));
        assert_eq!((ball, object, moved.as_str(), hurt.as_str()), want, "{code}");
    }
}

/// A scanner with nothing to do drifts on the spot, where it climbed without end. It comes down from high up.
#[test]
fn idle_scanners_stay_where_they_are() {
    let _alone = alone();
    let e = npc_env("npc_scanner_drift");
    e.run::<()>(
        r#"
        I.E.trace_fill, I.E.trace_run = nil, nil
        I.E.slow_run = function()
            local T = I.E.SLOWT
            local az, bz = T[2], T[5]
            for k = 16, 32 do T[k] = 0 end
            local f = bz < 0 and az / (az - bz) or 1
            T[17], T[18], T[19], T[22] = T[0], T[1], az + (bz - az) * f, 1
            return f, f < 1 and 0 or -1
        end
        function DRIFT(z)
            local st = PUT(NPC, "npc_cscanner", 0, 0, { fly = true, next_wander = 1e9 })
            POS[NPC] = Vector(0, 0, z)
            N.BRAINS.scanner(st, 1)
            return st.fvel.z, st.fvel:Length2D() < 31
        end
        "#,
    );
    let drift = |z: u32| e.run::<(f64, bool)>(&format!("return DRIFT({z})"));
    let (level, slow) = drift(200);
    assert!(level.abs() <= 10.0 && slow, "{level}");
    assert_eq!(drift(600), (-110.0, true), "too high");
    assert_eq!(drift(50), (30.0, true), "too low");
}

/// An NPC stands and turns to an enemy that is near but out of its sight, and the police first take their pistol out.
#[test]
fn npcs_turn_before_they_walk() {
    let _alone = alone();
    let e = npc_env("npc_turn");
    e.run::<()>(
        r#"
        function N.disp() return D_HT end
        __lemni_metas.Entity.GetMaxHealth = function() return 100 end
        function CHOOSE(class, conds, more)
            local st = PUT(NPC, class, 0, 0, { enemy = A, conds = conds, melee = N.DEFS[class].melee })
            for k, v in pairs(more or {}) do st[k] = v end
            return AI.CLASS[class].select(st)
        end
        "#,
    );
    for (code, want) in [
        ("'npc_zombie', {}", "SCHED_COMBAT_FACE"), ("'npc_zombie', { COND_SEE_ENEMY = true }", "SCHED_CHASE_ENEMY"), ("'npc_zombie', { COND_ENEMY_OCCLUDED = true }", "SCHED_CHASE_ENEMY"),
        ("'npc_zombie', { COND_SEE_ENEMY = true, COND_CAN_MELEE_ATTACK1 = true }", "SCHED_MELEE_ATTACK1"), ("'npc_metropolice', {}, { undrawn = B, weapon = B }", "SCHED_METROPOLICE_DRAW_PISTOL"),
        ("'npc_metropolice', {}, { undrawn = B, weapon = A }", "SCHED_CHASE_ENEMY"),
        ("'npc_metropolice', {}", "SCHED_CHASE_ENEMY"), ("'npc_hunter', { COND_SEE_ENEMY = true }", "SCHED_HUNTER_CHANGE_POSITION"),
        ("'npc_headcrab', { COND_SEE_ENEMY = true }", "SCHED_TAKE_COVER_FROM_ENEMY"), ("'npc_headcrab', { COND_SEE_ENEMY = true, COND_TOO_FAR_TO_ATTACK = true }", "SCHED_MOVE_TO_WEAPON_RANGE"),
        ("'npc_headcrab', { COND_SEE_ENEMY = true, COND_TOO_CLOSE_TO_ATTACK = true }", "SCHED_BACK_AWAY_FROM_ENEMY"),
        ("'npc_hunter', { COND_SEE_ENEMY = true, COND_CAN_RANGE_ATTACK1 = true }", "SCHED_HUNTER_RANGE_ATTACK2"), ("'npc_hunter', { COND_SEE_ENEMY = true, COND_TOO_FAR_TO_ATTACK = true }", "SCHED_HUNTER_CHASE_ENEMY"),
    ] {
        assert_eq!(e.run::<String>(&format!("return CHOOSE({code})")), want, "{code}");
    }
    // Standing, running, walking: in tenths of a second.
    let speed = |class: &str, more: &str| e.run::<f64>(&format!("return I.E.yaw_speed(PUT(NPC, '{class}', 0, 0, {{ {more} }}))"));
    for (class, want) in [("npc_combine_s", [35.0, 15.0, 25.0]), ("npc_zombie", [45.0, 15.0, 15.0]), ("npc_headcrab", [30.0, 20.0, 20.0])] {
        assert_eq!([speed(class, ""), speed(class, "moving = true, run = true"), speed(class, "moving = true")], want, "{class}");
    }
}

/// A soldier that stops aiming on the run looks at its enemy for 0.8 seconds more. Antlions look at an enemy nearer than 512 units.
#[test]
fn npcs_face_their_enemy_on_the_run() {
    let _alone = alone();
    let e = npc_env("npc_look");
    e.run::<()>(
        r#"
        function LOOKS(class, dist, legs) ST = PUT(NPC, class, 0, 0, { enemy = A, run = true, si = { moveyaw = legs ~= false }, mem = { [A] = { pos = Vector(dist, 0, 0) } } }) end
        function LOOK(now, aim) return I.E.looks_at_enemy(ST, Vector(0, 0, 0), now, aim) end
        "#,
    );
    assert_eq!(e.run::<Vec<bool>>("LOOKS('npc_combine_s', 100) return { LOOK(1, false), LOOK(2, true), LOOK(2.7, false), LOOK(2.9, false) }"), [false, true, true, false]);
    assert_eq!(e.run::<Vec<bool>>("LOOKS('npc_combine_s', 100) LOOK(2, true) ST.moveshoot_off = 9 return { LOOK(2.7, true), LOOK(2.9, true) }"), [true, false]);
    assert_eq!(e.run::<Vec<bool>>("LOOKS('npc_antlion', 500) local a = LOOK(1) LOOKS('npc_antlion', 520) return { a, LOOK(1) }"), [true, false]);
    assert!(!e.run::<bool>("LOOKS('npc_combine_s', 100, false) return LOOK(1, true)"), "legs that only go forward");
}

/// A squad holds 16 members. The one that has to leave is in no squad any more.
#[test]
fn a_full_squad_lets_its_last_member_go() {
    let _alone = alone();
    let e = npc_env("npc_squad_full");
    e.rt.lua.globals().set("WRAP", gmod::ienv(&e.rt.lua).get::<mlua::Value>("__lemni_ent").unwrap()).unwrap();
    let squads: Vec<String> = e.run(
        r#"
        function N.disp() return D_LI end
        local L, o = {}, {}
        for i = 1, 18 do L[i] = WRAP(300 + i, 1, "npc_test") PUT(L[i], "npc_combine_s", i * 50) L[i]:SetSquad("s") end
        for i = 1, 18 do o[i] = L[i]:GetSquad() or "none" end
        return o
        "#,
    );
    assert_eq!(squads.iter().enumerate().filter(|(_, s)| *s == "none").map(|(i, _)| i + 1).collect::<Vec<_>>(), [16, 17]);
}

/// Any wound counts as light damage and one of more than 20 as heavy, whatever the health, until the think that follows.
#[test]
fn a_wound_sets_the_damage_conditions() {
    let _alone = alone();
    let e = env("npc_wounds", cvar::Registry::new());
    let g = e.rt.lua.globals();
    let ienv = gmod::ienv(&e.rt.lua);
    g.set("N", ienv.get::<mlua::Table>("__lemni_npc").unwrap()).unwrap();
    g.set("AI", ienv.get::<mlua::Table>("__lemni_npc_ai").unwrap()).unwrap();
    let wrap: mlua::Function = ienv.get("__lemni_ent").unwrap();
    g.set("NPC", wrap.call::<mlua::Value>((5, 1, "npc_test")).unwrap()).unwrap();
    g.set("I", ienv.get::<mlua::Value>("__lemni_int").unwrap()).unwrap();
    g.set("__lemni_metas", ienv.get::<mlua::Value>("__lemni_metas").unwrap()).unwrap();
    e.run::<()>(
        r#"
        local E, EM = I.E, __lemni_metas.Entity
        E.serial, E.setint = function() return 1 end, function() end
        EM.Health, EM.GetPos = function() return 1000 end, function() return Vector(0, 0, 0) end
        function IsValid(e) return e ~= nil and e ~= NULL end
        function GetConVar() end
        function N.nearest_player() end
        -- Returns light and heavy right after the wounds, at the next think, and at the one after.
        function WOUND(class, ...)
            local st = { e = NPC, npc = true, class = class, brain = "sched", def = N.DEFS[class], cls = 0, blood = -1, idx = NPC:EntIndex(), conds = {}, mem = {}, entrel = {}, classrel = {}, enemy = NULL, next_pain = math.huge }
            N.NPCS[st.idx], N.ANIM[st.idx] = st, st
            for _, w in ipairs({ ... }) do
                local d, amount, ammo = DamageInfo(), w, nil
                if type(w) == "table" then amount, ammo = w[1], w[2] end
                d:SetDamage(amount)
                if ammo then d:SetAmmoType(game.GetAmmoID(ammo)) d:SetDamageType(DMG_BULLET) end
                NPC:TakeDamageInfo(d)
            end
            local o = {}
            for i = 1, 3 do
                o[i] = (NPC:HasCondition(COND.LIGHT_DAMAGE) and "L" or "-") .. (NPC:HasCondition(COND.HEAVY_DAMAGE) and "H" or "-")
                AI.gather(st, CurTime() + i)
            end
            return table.concat(o, " ")
        end
        "#,
    );
    for (class, wounds, want) in [("npc_zombie", "1", "L- L- --"), ("npc_zombie", "20", "L- L- --"), ("npc_zombie", "21", "LH LH --"), ("npc_zombie", "30, 5", "LH LH --"), ("npc_hunter", "40", "L- L- --"), ("npc_hunter", "60", "LH LH --"),
        ("npc_antlion", "3", "-- -- --"), ("npc_antlionguard", "50", "-- -- --"),
        // To a soldier, any round of an AR2 or of a .357 is a heavy wound; to the police, any bullet.
        ("npc_combine_s", "{ 3, 'AR2' }", "LH LH --"), ("npc_combine_s", "{ 3, '357' }", "LH LH --"), ("npc_combine_s", "{ 3, 'SMG1' }", "L- L- --"), ("npc_combine_s", "{ 21, 'SMG1' }", "LH LH --"),
        ("npc_metropolice", "{ 3, 'SMG1' }", "LH LH --"), ("npc_citizen", "{ 3, 'AR2' }", "L- L- --")] {
        assert_eq!(e.run::<String>(&format!("return WOUND('{class}', {wounds})")), want, "{class}: {wounds}");
    }
}

/// A zombie finishes the blow it began, whatever happens to it, and an antlion does not. A light wound only shows as a
/// gesture; a heavy one stops the NPC once, then not again for a few seconds.
#[test]
fn a_wound_does_not_stop_a_zombie_that_strikes() {
    let _alone = alone();
    let e = npc_env("npc_unshaken");
    e.run::<()>(
        r#"
        function N.disp() return D_HT end
        __lemni_metas.Entity.GetMaxHealth = function() return 100 end
        local ACTS
        function N.has_act(st, name) return ACTS[name] == true end
        function HAS(...) ACTS = {} for _, a in ipairs({ ... }) do ACTS[a] = true end end
        local EM = __lemni_metas.Entity
        PLAYED = {}
        EM.RestartGesture = function(_, act) PLAYED[#PLAYED + 1] = act end
        EM.SelectWeightedSequence, EM.SequenceDuration = function() return 3 end, function() return 1 end
        -- Is the schedule cut short by a wound, at the task number `ti`?
        function CUT(class, sched, ti, cond)
            HAS()
            local def = AI.defs[sched]
            local st = PUT(NPC, class, 0, 0, { enemy = A, conds = { [cond] = true }, cur = { name = sched, def = def, ti = ti, started = true } })
            return not AI.unshaken(st, st.cur) and def.ints[cond] == true
        end
        function STRIKE(sched) for k, t in ipairs(AI.defs[sched].tasks) do if t.name == "TASK_MELEE_ATTACK1" then return k end end end
        -- What a wound does at the time `now`: the gesture, and the schedule that follows.
        function WOUND_AT(st, now, heavy)
            PLAYED = {}
            function CurTime() return now end
            st.conds = { COND_LIGHT_DAMAGE = true, COND_HEAVY_DAMAGE = heavy or nil, COND_SEE_ENEMY = true }
            AI.check_flinches(st, now)
            return #PLAYED, AI.flinch(st) or "none"
        end
        "#,
    );
    for (code, want) in [
        ("'npc_zombie', 'SCHED_ZOMBIE_MELEE_ATTACK1', STRIKE('SCHED_ZOMBIE_MELEE_ATTACK1'), 'COND_LIGHT_DAMAGE'", false),
        ("'npc_zombie', 'SCHED_ZOMBIE_MELEE_ATTACK1', STRIKE('SCHED_ZOMBIE_MELEE_ATTACK1'), 'COND_HEAVY_DAMAGE'", false),
        ("'npc_zombie', 'SCHED_ZOMBIE_MELEE_ATTACK1', 1, 'COND_LIGHT_DAMAGE'", true),
        ("'npc_antlion', 'SCHED_MELEE_ATTACK1', STRIKE('SCHED_MELEE_ATTACK1'), 'COND_LIGHT_DAMAGE'", true),
    ] {
        assert_eq!(e.run::<bool>(&format!("return CUT({code})")), want, "{code}");
    }
    let wounds: Vec<String> = e.run(
        r#"
        HAS("ACT_GESTURE_BIG_FLINCH", "ACT_GESTURE_SMALL_FLINCH", "ACT_BIG_FLINCH")
        local o, st = {}, PUT(NPC, "npc_combine_s", 0, 0, { enemy = A, npcstate = 3 })
        local function at(now, heavy) local n, s = WOUND_AT(st, now, heavy) o[#o + 1] = n .. " " .. s end
        at(10) at(10.5) at(12.6) at(12.7, true)
        st = PUT(NPC, "npc_combine_s", 0, 0, { enemy = A, npcstate = 3, cur = { name = "SCHED_COMBAT_STAND", def = AI.defs.SCHED_COMBAT_STAND, ti = 1 } })
        at(10, true)
        return o
        "#,
    );
    // A gesture, none while it plays, another one after it, no second heavy flinch; then a heavy wound that interrupts.
    assert_eq!(wounds, ["1 none", "0 none", "1 none", "0 none", "0 SCHED_BIG_FLINCH"]);
}

/// A soldier burns first, then flinches from a heavy wound, then runs from a grenade, and only then fights.
#[test]
fn soldiers_flinch_before_they_fight() {
    let _alone = alone();
    let e = npc_env("npc_soldier_flinch");
    e.run::<()>(
        r#"
        function CurTime() return 100 end
        function N.disp() return D_HT end
        function N.alive() return true end
        function N.has_act(_, name) return name == "ACT_BIG_FLINCH" end
        __lemni_metas.Entity.IsOnFire = function() return true end
        PUT(A, "npc_citizen", 400)
        -- What a soldier in a fight does next, under these conditions.
        function NEXT(conds, more)
            local st = PUT(NPC, "npc_combine_s", 0, 0, { enemy = A, npcstate = 3 })
            for k, v in pairs(more or {}) do st[k] = v end
            st.conds = { COND_SEE_ENEMY = true, COND_CAN_RANGE_ATTACK1 = true }
            for _, c in ipairs(conds) do st.conds["COND_" .. c] = true end
            return AI.CLASS.npc_combine_s.select(st)
        end
        "#,
    );
    for (code, want) in [
        ("{}", "SCHED_RANGE_ATTACK1"),
        ("{ 'LIGHT_DAMAGE', 'HEAVY_DAMAGE' }", "SCHED_BIG_FLINCH"),
        ("{ 'HEAVY_DAMAGE', 'HEAR_DANGER', 'NO_PRIMARY_AMMO' }", "SCHED_BIG_FLINCH"),
        ("{ 'HEAVY_DAMAGE', 'HEAR_DANGER' }, { flinched = true }", "SCHED_TAKE_COVER_FROM_BEST_SOUND"),
        ("{ 'HEAVY_DAMAGE' }, { next_flinch = 101, crouching = true }", "SCHED_RANGE_ATTACK1"),
        ("{ 'HEAVY_DAMAGE', 'HEAR_DANGER' }, { lit = true }", "SCHED_COMBINE_BURNING_STAND"),
    ] {
        assert_eq!(e.run::<String>(&format!("return NEXT({code})")), want, "{code}");
    }
}

/// The events that a model names get the numbers of the server: the known ones keep theirs, the others follow.
#[test]
fn named_animation_events_have_a_number() {
    let e = env("anim_events", cvar::Registry::new());
    let known: Vec<String> = e.run("return { tostring(util.GetAnimEventIDByName('AE_MUZZLEFLASH')), util.GetAnimEventNameByID(45), tostring(util.GetAnimEventIDByName('AE_TEST_NEVER')) }");
    assert_eq!(known, ["21", "CL_EVENT_EJECTBRASS1", "-1"]);
}

/// A soldier only charges an enemy that can shoot. It keeps its distance from the others, and stays in place for the
/// time of its launcher after a rocket.
#[test]
fn soldiers_keep_their_distance() {
    let _alone = alone();
    let e = env("npc_retreat", cvar::Registry::new());
    let g = e.rt.lua.globals();
    let ienv = gmod::ienv(&e.rt.lua);
    g.set("N", ienv.get::<mlua::Table>("__lemni_npc").unwrap()).unwrap();
    g.set("AI", ienv.get::<mlua::Table>("__lemni_npc_ai").unwrap()).unwrap();
    let wrap: mlua::Function = ienv.get("__lemni_ent").unwrap();
    g.set("ZOMBIE", wrap.call::<mlua::Value>((5, 1, "npc_zombie")).unwrap()).unwrap();
    g.set("CITIZEN", wrap.call::<mlua::Value>((6, 1, "npc_citizen")).unwrap()).unwrap();
    e.run::<()>(
        r#"
        function IsValid(e) return e ~= nil and e ~= NULL end
        N.NPCS[ZOMBIE:EntIndex()] = { e = ZOMBIE, class = "npc_zombie", melee = {}, conds = {} }
        N.NPCS[CITIZEN:EntIndex()] = { e = CITIZEN, class = "npc_citizen", weapon = CITIZEN, wdef = { t = "ar2" }, conds = {} }
        function AI.shoots_low() return false end
        function PICK(name, enemy, conds) return AI.translate_combine({ class = "npc_combine_s", enemy = enemy, conds = conds or {}, npcstate = 3 }, name) end
        "#,
    );
    for (name, enemy, want) in [
        ("SCHED_COMBINE_ASSAULT", "ZOMBIE", "SCHED_COMBINE_ESTABLISH_LINE_OF_FIRE"),
        ("SCHED_COMBINE_ASSAULT", "CITIZEN", "SCHED_COMBINE_ASSAULT"),
        ("SCHED_FAIL", "ZOMBIE", "SCHED_COMBINE_COMBAT_FAIL"),
        ("SCHED_FAIL", "NULL", "SCHED_FAIL"),
        ("SCHED_FAIL_ESTABLISH_LINE_OF_FIRE", "ZOMBIE", "SCHED_COMBINE_PATROL"),
    ] {
        let alive = "function N.alive() return false end ";
        assert_eq!(e.run::<String>(&format!("{alive} return PICK('{name}', {enemy})")), want, "{name} against {enemy}");
    }
}

/// A soldier crouches when it is hit, one time out of two, or when others of its squad take the places to shoot, and only
/// where it can still shoot. It then sees and shoots from lower, plays low animations, and stands up to run.
#[test]
fn soldiers_crouch_like_stock() {
    let _alone = alone();
    let e = npc_env("npc_crouch");
    e.run::<()>(
        r#"
        local E = I.E
        VIEW = nil
        E.setnum = function(_, k, v) if k == "prop:m_vecViewOffset[2]" then VIEW = v end end
        function N.alive() return true end
        function N.disp() return D_HT end
        function N.body_target(e) return e:GetPos() end
        FREE = true
        function AI.test_shoot(st) return FREE and (not st.crouching or FREE == true) end
        PUT(A, "npc_citizen", 400)
        CAP_LOW = 134217728
        function SOLDIER(conds, more)
            local st = PUT(NPC, "npc_combine_s", 0, 0, { enemy = A, npcstate = 3, caps = CAP_LOW, eye = 66 })
            for _, c in ipairs(conds or {}) do st.conds["COND_" .. c] = true end
            for k, v in pairs(more or {}) do st[k] = v end
            return st
        end
        -- How many times out of 400 a soldier under these conditions crouches, and how many times it runs to cover.
        function OUT_OF_400(...)
            local low, cover = 0, 0
            for _ = 1, 400 do
                local st = SOLDIER({ ... })
                local sched = AI.select_combine(st)
                if st.crouching then low = low + 1 end
                if sched == "SCHED_TAKE_COVER_FROM_ENEMY" then cover = cover + 1 end
            end
            return low, cover
        end
        -- What becomes of an attack: the posture, and whether it still wants to crouch.
        function ATTACK(dist, conds, more, low)
            POS[A] = Vector(dist, 0, 0)
            local st = SOLDIER(conds, more)
            if low then E.posture(st, true) end
            assert(AI.translate_combine(st, "SCHED_RANGE_ATTACK1") == "SCHED_COMBINE_RANGE_ATTACK1")
            POS[A] = Vector(400, 0, 0)
            return (st.crouching and "low" or "high") .. (st.want_low and " wants" or "")
        end
        "#,
    );
    let heights = |code: &str| e.run::<(bool, f64, f64, f64)>(&format!("local st = SOLDIER() {code} return NPC:IsCrouching(), st.eye, VIEW or 0, (I.E.gun_at(st))"));
    assert_eq!(heights(""), (false, 66.0, 0.0, 57.0));
    assert_eq!(heights("I.E.posture(st, true)"), (true, 40.0, 40.0, 36.0));
    assert_eq!(heights("I.E.posture(st, true) I.E.posture(st, true) I.E.posture(st, false)"), (false, 66.0, 66.0, 57.0));
    assert_eq!(heights("st.caps = 0 I.E.posture(st, true)").0, false, "legs that do not bend");
    assert_eq!(heights("NPC:SetForceCrouch(true) I.E.posture(st, false)").0, true, "an addon holds it down");
    assert_eq!(heights("NPC:SetForceCrouch(true) NPC:SetForceCrouch(false)"), (false, 66.0, 66.0, 57.0));

    let (low, cover): (i32, i32) = e.run("return OUT_OF_400('SEE_ENEMY', 'CAN_RANGE_ATTACK1', 'LIGHT_DAMAGE')");
    assert!((140..260).contains(&low) && low + cover == 400, "{low} times low and {cover} to cover");
    assert_eq!(e.run::<(i32, i32)>("FREE = 1 local a, b = OUT_OF_400('SEE_ENEMY', 'CAN_RANGE_ATTACK1', 'LIGHT_DAMAGE') FREE = true return a, b"), (0, 400), "a low wall in front of it");
    assert_eq!(e.run::<bool>("local st = SOLDIER({ 'ENEMY_OCCLUDED' }) I.E.posture(st, true) AI.select_combine(st) return NPC:IsCrouching()"), false, "its enemy is hidden");

    for (code, want) in [
        ("400, {}", "high"),
        ("400, {}, { want_low = true }", "low wants"),
        ("400, { 'HEAVY_DAMAGE' }, { want_low = true }", "high"),
        ("200, {}, { want_low = true }", "high wants"),
        ("400, {}, nil, true", "low"),
    ] {
        assert_eq!(e.run::<String>(&format!("return ATTACK({code})")), want, "{code}");
    }
    assert_eq!(e.run::<(String, String)>("FREE = 1 local a, b = ATTACK(400, {}, nil, true), ATTACK(200, {}, nil, true) FREE = true return a, b"), ("high".into(), "low".into()), "it stands up behind a low wall, but not for a near enemy");

    // Without a place to shoot from, it crouches first, then takes cover; where it cannot, it goes on its way.
    let lost = "AI.translate_combine(st, 'SCHED_FAIL_ESTABLISH_LINE_OF_FIRE')";
    assert_eq!(e.run::<(String, String)>(&format!("local st = SOLDIER({{ 'SEE_ENEMY' }}) return {lost}, {lost}")), ("SCHED_COMBAT_FACE".into(), "SCHED_COMBINE_TAKE_COVER1".into()));
    assert_eq!(e.run::<String>(&format!("FREE = false local st = SOLDIER() local s = {lost} FREE = true return s")), "SCHED_COMBINE_PATROL_ENEMY");

    let played: Vec<String> = e.run(
        r#"
        local seqs, by = {}, {}
        for i, a in ipairs({ "ACT_IDLE_ANGRY_SMG1", "ACT_CROUCHIDLE", "ACT_RANGE_ATTACK_SMG1", "ACT_RANGE_ATTACK_SMG1_LOW", "ACT_RELOAD", "ACT_RELOAD_LOW", "ACT_RUN_RIFLE", "ACT_MELEE_ATTACK1" }) do seqs[i] = { looping = true } by[a:lower()] = { i - 1 } end
        local st = SOLDIER({}, { wtype = "smg", m = { sequences = seqs, seqbyact = by }, seq = -1, cycle = 0, par = 0, rate = 1 })
        local o = {}
        local function play(key) N.play(st, key) o[#o + 1] = st.actname .. (st.crouching and " low" or "") end
        play("angry") play("attack") play("reload")
        I.E.posture(st, true)
        play("reload") play("angry") play("attack") play("melee") play("run") play("angry")
        return o
        "#,
    );
    assert_eq!(
        played,
        ["ACT_IDLE_ANGRY_SMG1", "ACT_RANGE_ATTACK_SMG1", "ACT_RELOAD", "ACT_RELOAD_LOW low", "ACT_CROUCHIDLE low", "ACT_RANGE_ATTACK_SMG1_LOW low", "ACT_MELEE_ATTACK1 low", "ACT_RUN_RIFLE", "ACT_IDLE_ANGRY_SMG1"]
    );
}

/// The model of a soldier has no animation for a pistol. As on stock, it then shoots with the one of any weapon, else with the
/// one of the AR2, never with the one of the SMG.
#[test]
fn an_npc_whose_model_has_no_pistol_shoots_as_with_an_ar2() {
    let _alone = alone();
    let e = npc_env("npc_pistol");
    e.run::<()>(
        r#"
        function SHOOTS(low, ...)
            local seqs, by = {}, {}
            for i, a in ipairs({ ... }) do seqs[i] = { looping = true } by[a:lower()] = { i - 1 } end
            local st = PUT(NPC, "npc_combine_s", 0, 0, { wtype = "pistol", crouching = low, m = { sequences = seqs, seqbyact = by }, seq = -1, cycle = 0, par = 0, rate = 1 })
            N.play(st, "attack")
            return st.actname
        end
        "#,
    );
    for (low, has, want) in [
        (false, "'ACT_RANGE_ATTACK_SMG1', 'ACT_RANGE_ATTACK_AR2', 'ACT_RANGE_ATTACK1', 'ACT_RANGE_ATTACK_PISTOL'", "ACT_RANGE_ATTACK_PISTOL"),
        (false, "'ACT_RANGE_ATTACK_SMG1', 'ACT_RANGE_ATTACK_AR2', 'ACT_RANGE_ATTACK1'", "ACT_RANGE_ATTACK1"),
        (false, "'ACT_RANGE_ATTACK_SMG1', 'ACT_RANGE_ATTACK_AR2'", "ACT_RANGE_ATTACK_AR2"),
        (true, "'ACT_RANGE_ATTACK_AR2', 'ACT_RANGE_ATTACK_SMG1_LOW', 'ACT_RANGE_ATTACK_AR2_LOW'", "ACT_RANGE_ATTACK_AR2_LOW"),
    ] {
        assert_eq!(e.run::<String>(&format!("return SHOOTS({low}, {has})")), want, "{has}");
    }
}

/// Beyond the range of its weapon, an NPC knows it, with one condition below 1024 units and another above. The spawn flag
/// SF_NPC_LONG_RANGE takes the limit away, that of the police sets it to 3500, but not for the weapon of another NPC. The
/// height only counts when one stands above the other.
#[test]
fn weapons_have_a_maximum_range() {
    let _alone = alone();
    let e = env("npc_range", cvar::Registry::new());
    let g = e.rt.lua.globals();
    let ienv = gmod::ienv(&e.rt.lua);
    g.set("N", ienv.get::<mlua::Table>("__lemni_npc").unwrap()).unwrap();
    g.set("AI", ienv.get::<mlua::Table>("__lemni_npc_ai").unwrap()).unwrap();
    g.set("E", ienv.get::<mlua::Table>("__lemni_int").unwrap().get::<mlua::Table>("E").unwrap()).unwrap();
    let wrap: mlua::Function = ienv.get("__lemni_ent").unwrap();
    g.set("GUN", wrap.call::<mlua::Value>((7, 1, "weapon_shotgun")).unwrap()).unwrap();
    e.run::<()>(
        r#"
        function IsValid(e) return e ~= nil and e ~= NULL end
        local function body(x, z) return FAKE({ GetPos = function() return Vector(x, 0, z or 0) end, EyePos = function() return Vector(x, 0, (z or 0) + 64) end, GetForward = function() return Vector(1, 0, 0) end, OBBMaxs = function() return Vector(16, 16, 72) end }) end
        function N.alive() return true end
        function N.disp() return 1 end
        function N.nearest_player() end
        function N.sync_clip() end
        function N.target_pos(e) return e:GetPos() end
        function AI.test_shoot() return true end
        E.setint = function() end
        function GUN:RemoveEffects() end
        function GUN:Clip1() return 6 end
        SHOTGUN = { t = "shotgun", range = 500 }
        function CONDS(dist, maxrange, height)
            local en = body(dist, height)
            local st = { e = body(0), maxs = Vector(16, 16, 72), idx = 5, class = "npc_combine_s", enemy = en, prev_enemy = en, mem = { [en] = { last = 0 } }, def = {}, fovdot = 0.5, maxrange = maxrange, prof_forced = true }
            E.npc_hold(st, GUN, SHOTGUN)
            AI.gather(st, 0)
            for _, c in ipairs({ "CAN_RANGE_ATTACK1", "TOO_FAR_TO_ATTACK", "ENEMY_TOO_FAR" }) do if st.conds["COND_" .. c] then return c end end
        end
        function FAIL(name, conds)
            local seen = {}
            for _ = 1, 60 do seen[AI.CLASS.npc_citizen.fail({ wdef = SHOTGUN, conds = conds }, name) or "none"] = true end
            local o = {} for k in pairs(seen) do o[#o + 1] = k end table.sort(o) return table.concat(o, " ")
        end
        "#,
    );
    for (dist, maxrange, want) in [
        (400, "nil", "CAN_RANGE_ATTACK1"),
        (600, "nil", "TOO_FAR_TO_ATTACK"),
        (1100, "nil", "ENEMY_TOO_FAR"),
        (5000, "1e9", "CAN_RANGE_ATTACK1"),
        (3400, "3500", "CAN_RANGE_ATTACK1"),
        (3600, "3500", "ENEMY_TOO_FAR"),
        (600, "nil", "TOO_FAR_TO_ATTACK"),
    ] {
        assert_eq!(e.run::<String>(&format!("return CONDS({dist}, {maxrange})")), want, "{dist} units, range of the flag: {maxrange}");
    }
    for (dist, height, want) in [(500, 30, "CAN_RANGE_ATTACK1"), (500, -30, "CAN_RANGE_ATTACK1"), (490, 222, "TOO_FAR_TO_ATTACK"), (490, -222, "TOO_FAR_TO_ATTACK")] {
        assert_eq!(e.run::<String>(&format!("return CONDS({dist}, nil, {height})")), want, "{dist} units, {height} above");
    }
    // A citizen that finds no way there shoots from where it is, sometimes.
    assert_eq!(e.run::<String>("return FAIL('SCHED_MOVE_TO_WEAPON_RANGE', { COND_SEE_ENEMY = true })"), "SCHED_RANGE_ATTACK1 SCHED_STANDOFF");
    assert_eq!(e.run::<String>("return FAIL('SCHED_MOVE_TO_WEAPON_RANGE', {})"), "SCHED_STANDOFF");
    assert_eq!(e.run::<String>("return FAIL('SCHED_CHASE_ENEMY', { COND_SEE_ENEMY = true })"), "none");
}

/// An NPC sees its enemy when it is inside the field of view of its class. Behind it, nothing hides the enemy either: the
/// NPC turns around instead of shooting.
#[test]
fn npcs_see_in_front_of_them() {
    let _alone = alone();
    let e = env("npc_view", cvar::Registry::new());
    let g = e.rt.lua.globals();
    let ienv = gmod::ienv(&e.rt.lua);
    g.set("N", ienv.get::<mlua::Table>("__lemni_npc").unwrap()).unwrap();
    g.set("AI", ienv.get::<mlua::Table>("__lemni_npc_ai").unwrap()).unwrap();
    g.set("E", ienv.get::<mlua::Table>("__lemni_int").unwrap().get::<mlua::Table>("E").unwrap()).unwrap();
    e.run::<()>(
        r#"
        function IsValid(e) return e ~= nil and e ~= NULL end
        function N.alive() return true end
        function N.disp() return 1 end
        function N.nearest_player() end
        function N.sync_clip() end
        function N.has_act() return false end
        function N.target_pos(e) return e:GetPos() end
        function AI.test_shoot() return true end
        -- What an NPC knows of an enemy at this angle, last in line of sight `ago` seconds before, and what it does.
        function LOOK(class, angle, ago)
            local a = math.rad(angle)
            local en = FAKE({ GetPos = function() return Vector(700 * math.cos(a), 700 * math.sin(a), 0) end, EyePos = function() return Vector(700 * math.cos(a), 700 * math.sin(a), 64) end, GetForward = function() return Vector(1, 0, 0) end, OBBMaxs = function() return Vector(16, 16, 72) end })
            local e = FAKE({ GetPos = function() return Vector(0, 0, 0) end, GetForward = function() return Vector(1, 0, 0) end })
            local st = { e = e, idx = 5, class = class, fovdot = E.FOV[class] or 0.5, enemy = en, prev_enemy = en, mem = { [en] = { first = 0, last = -ago } }, def = {}, wdef = { t = "rpg", range = 6000 }, npcstate = 3 }
            local C = AI.gather(st, 0)
            local o = {} for _, c in ipairs({ "SEE_ENEMY", "HAVE_ENEMY_LOS", "ENEMY_OCCLUDED", "CAN_RANGE_ATTACK1" }) do if C["COND_" .. c] then o[#o + 1] = c end end
            return table.concat(o, " "), AI.select_base(st)
        end
        "#,
    );
    let front = "SEE_ENEMY HAVE_ENEMY_LOS CAN_RANGE_ATTACK1";
    for (class, angle, ago, conds, sched) in [
        ("npc_combine_s", 0, 0, front, "SCHED_RANGE_ATTACK1"),
        ("npc_combine_s", 95, 0, "SEE_ENEMY HAVE_ENEMY_LOS", "SCHED_COMBAT_FACE"),
        ("npc_combine_s", 105, 0, "HAVE_ENEMY_LOS", "SCHED_COMBAT_FACE"),
        ("npc_zombie", 80, 0, "HAVE_ENEMY_LOS", "SCHED_COMBAT_FACE"),
        ("npc_rollermine", 180, 0, "SEE_ENEMY HAVE_ENEMY_LOS", "SCHED_COMBAT_FACE"),
        ("npc_combine_s", 180, 1, "ENEMY_OCCLUDED", "SCHED_ESTABLISH_LINE_OF_FIRE"),
    ] {
        let got = e.run::<(String, String)>(&format!("return LOOK('{class}', {angle}, {ago})"));
        assert_eq!(got, (conds.to_string(), sched.to_string()), "{class} at {angle} degrees, {ago} s ago");
    }
}

/// The police has its own schedules: it goes to its enemy or waits for it, and never patrols like a soldier.
#[test]
fn the_police_chooses_its_own_schedules() {
    let _alone = alone();
    let e = env("npc_police", cvar::Registry::new());
    let g = e.rt.lua.globals();
    let ienv = gmod::ienv(&e.rt.lua);
    g.set("N", ienv.get::<mlua::Table>("__lemni_npc").unwrap()).unwrap();
    g.set("AI", ienv.get::<mlua::Table>("__lemni_npc_ai").unwrap()).unwrap();
    e.run::<()>(
        r#"
        NOW = 100
        function CurTime() return NOW end
        function IsValid(e) return e ~= nil and e ~= NULL end
        function N.alive() return true end
        function N.disp() return D_HT end
        function N.has_act() return false end
        FOE = FAKE({ GetPos = function() return Vector(700, 0, 0) end, IsNPC = function() return false end })
        -- One of the police with this weapon, the conditions it is given and what differs from full health and a full clip.
        function COP(weapon, more)
            local st = { class = "npc_metropolice", enemy = FOE, npcstate = 3, mem = {}, memory = {}, def = {}, hp = 40, wdef = N.NW[weapon], clip = N.NW[weapon].clip, conds = {} }
            st.weapon = FAKE({ GetClass = function() return weapon end })
            st.e = FAKE({ GetPos = function() return Vector(0, 0, 0) end, Health = function() return st.hp end, GetMaxHealth = function() return 40 end })
            for k, v in pairs(more or {}) do st[k] = v end
            return st
        end
        function NEXT(st, ...)
            st.conds = {} for _, c in ipairs({ ... }) do st.conds["COND_" .. c] = true end
            return (AI.get_sched(st, AI.CLASS[st.class].select(st)).name:gsub("SCHED_", ""))
        end
        "#,
    );
    for (cop, conds, sched) in [
        ("'weapon_smg1', { npcstate = 2, enemy = NULL, alert_until = 200 }", "", "ALERT_STAND"),
        ("'weapon_smg1'", "'SEE_ENEMY', 'ENEMY_TOO_FAR'", "METROPOLICE_CHASE_ENEMY"),
        ("'weapon_smg1'", "'ENEMY_OCCLUDED'", "METROPOLICE_ESTABLISH_LINE_OF_FIRE"),
        ("'weapon_smg1'", "'SEE_ENEMY', 'CAN_RANGE_ATTACK1'", "METROPOLICE_SMG_NORMAL_ATTACK"),
        ("'weapon_pistol'", "'SEE_ENEMY', 'CAN_RANGE_ATTACK1'", "RANGE_ATTACK1"),
        ("'weapon_smg1', { next_fire = 101 }", "'SEE_ENEMY', 'CAN_RANGE_ATTACK1'", "METROPOLICE_ADVANCE"),
        ("'weapon_pistol', { next_fire = 101 }", "'SEE_ENEMY', 'CAN_RANGE_ATTACK1'", "METROPOLICE_CHARGE"),
        ("'weapon_pistol', { next_fire = 101, next_charge = 101 }", "'SEE_ENEMY', 'CAN_RANGE_ATTACK1'", "METROPOLICE_ADVANCE"),
        ("'weapon_rpg'", "'SEE_ENEMY', 'TOO_CLOSE_TO_ATTACK'", "BACK_AWAY_FROM_ENEMY"),
        ("'weapon_rpg'", "'HAVE_ENEMY_LOS'", "METROPOLICE_ESTABLISH_LINE_OF_FIRE"),
        ("'weapon_smg1', { clip = 0 }", "'SEE_ENEMY', 'NO_PRIMARY_AMMO'", "RELOAD"),
        ("'weapon_smg1', { clip = 5, hp = 30 }", "'SEE_ENEMY', 'CAN_RANGE_ATTACK1'", "HIDE_AND_RELOAD"),
        ("'weapon_smg1', { hp = 30, enemy_dmg = 9, enemy_dmg_t = 98 }", "'SEE_ENEMY', 'CAN_RANGE_ATTACK1'", "TAKE_COVER_FROM_ENEMY"),
        ("'weapon_smg1', { hp = 30, enemy_dmg = 9, enemy_dmg_t = 96 }", "'SEE_ENEMY', 'CAN_RANGE_ATTACK1'", "METROPOLICE_SMG_NORMAL_ATTACK"),
    ] {
        assert_eq!(e.run::<String>(&format!("return NEXT(COP({cop}), {})", if conds.is_empty() { "nil" } else { conds })), sched, "{cop} {conds}");
    }
    // Without a way, it waits where it is, and in a squad only two shoot at the same enemy.
    assert_eq!(e.run::<String>("return AI.get_sched(COP('weapon_smg1'), 'SCHED_FAIL_ESTABLISH_LINE_OF_FIRE').name"), "SCHED_FAIL");
    assert_eq!(
        e.run::<String>("local o = {} for i = 1, 3 do o[i] = NEXT(COP('weapon_smg1', { squad = 'cops' }), 'SEE_ENEMY', 'CAN_RANGE_ATTACK1') end return table.concat(o, ' ')"),
        "METROPOLICE_SMG_NORMAL_ATTACK METROPOLICE_SMG_NORMAL_ATTACK METROPOLICE_ADVANCE"
    );
}

/// An NPC remembers an enemy for 60 seconds, knows where it is for a moment after it lost sight of it, and gives up once it
/// stands where it last knew it to be.
#[test]
fn npcs_remember_their_enemies_like_stock() {
    let _alone = alone();
    let e = env("npc_memory", cvar::Registry::new());
    let g = e.rt.lua.globals();
    let ienv = gmod::ienv(&e.rt.lua);
    g.set("E", ienv.get::<mlua::Table>("__lemni_int").unwrap().get::<mlua::Table>("E").unwrap()).unwrap();
    e.run::<()>(
        r#"
        function IsValid(e) return e ~= nil and e ~= NULL and not e.gone end
        -- The NPC stands at 0 and last saw its enemy at 500, at time 0. The enemy is now at 900. What it knows after `ago` seconds.
        function RECALL(class, ago, more)
            local foe = FAKE({ GetPos = function() return Vector(900, 0, 0) end, IsFlagSet = function() return more and more.notarget or false end, gone = more and more.gone })
            local m = { first = 0, last = 0, pos = Vector(500, 0, 0), unforgettable = more and more.unforgettable }
            local st = { class = class, enemy = foe, mem = { [foe] = m }, unreachable = more and more.unreachable and { [foe] = { t = ago + 1, pos = Vector(900, 0, 0) } }, nav_target = more and more.tol and foe, goal_tol = more and more.tol }
            st.e = FAKE({ GetPos = function() return Vector(more and more.at or 0, 0, 0) end, VisibleVec = function() return more and more.sees or false end })
            E.recall(st, ago)
            if not st.mem[foe] then return "forgotten" end
            return (m.eluded and "gone from " or "at ") .. m.pos.x
        end
        "#,
    );
    for (npc, want) in [
        ("'npc_combine_s', 1.7", "at 900"),
        ("'npc_combine_s', 1.8", "at 500"),
        ("'npc_combine_s', 1.7, { notarget = true }", "at 500"),
        ("'npc_combine_s', 59.9", "at 500"),
        ("'npc_combine_s', 60.1", "forgotten"),
        ("'npc_combine_s', 60.1, { unforgettable = true }", "at 500"),
        ("'npc_combine_s', 1, { gone = true }", "forgotten"),
        ("'npc_combine_s', 8.1, { at = 460 }", "gone from 500"),
        ("'npc_combine_s', 7.9, { at = 460 }", "at 500"),
        ("'npc_combine_s', 8.1, { at = 410 }", "at 500"),
        ("'npc_antlion', 8.1, { at = 410, tol = 100 }", "gone from 500"),
        ("'npc_combine_s', 8.1, { unreachable = true }", "gone from 500"),
        ("'npc_combine_s', 8.1, { unreachable = true, sees = true }", "at 500"),
        ("'npc_metropolice', 5.9", "at 900"),
        ("'npc_antlionguard', 59.9", "at 900"),
        ("'npc_antlionguard', 119.9", "at 500"),
        ("'npc_antlionguard', 120.1", "forgotten"),
    ] {
        assert_eq!(e.run::<String>(&format!("return RECALL({npc})")), want, "{npc}");
    }
}

/// Read on the stock server with a soldier that hates each of them: an NPC looks at players, at NPCs, and at what had FL_OBJECT
/// when it spawned. A relation with a class does not reach what is no character.
#[test]
fn npcs_look_at_what_asks_for_it() {
    let _alone = alone();
    let e = npc_env("npc_objects");
    e.run::<()>(
        r#"
        local EM, next_index, now = __lemni_metas.Entity, 300, 0
        local flags, life = {}, {}
        function CurTime() return now end
        EM.GetFlags, EM.GetLifeState = function(e) return flags[e] or 0 end, function(e) return life[e] or 0 end
        EM.IsFlagSet = function(e, f) return bit.band(e:GetFlags(), f) ~= 0 end
        EM.IsPlayer, EM.IsNPC, EM.IsNextBot = function() return false end, function() return false end, function() return false end
        player.GetAll = function() return {} end
        function SEEN(at_spawn, later, dead)
            next_index, now = next_index + 1, now + 1
            local e = I.wrap(next_index, 1, "ask_thing")
            flags[e] = at_spawn
            e:Spawn()
            flags[e], life[e] = later or at_spawn, dead
            for _, c in ipairs(N.candidates(now)) do if c == e then return true end end
            return false
        end
        function HATES(how)
            local st = PUT(NPC, "npc_combine_s", 0, 0, { cls = 9 })
            if how == "class" then st.classrel.npc_test = { D_HT, 99 } else st.entrel[A] = { D_HT, 99 } end
            return N.disp(st, A) == D_HT
        end
        "#,
    );
    for (thing, seen) in [("0", false), ("67108864", true), ("16384 + 256", false), ("0, 67108864", false), ("67108864, 0", false), ("67108864, nil, 1", false)] {
        assert_eq!(e.run::<bool>(&format!("return SEEN({thing})")), seen, "flags at its spawn, later, life state: {thing}");
    }
    assert!(e.run::<bool>("return HATES('itself')"));
    assert!(!e.run::<bool>("return HATES('class')"));
}

/// Recorded on the stock server with weapons and a scripted NPC that tell what they are told.
#[test]
fn npcs_take_and_change_weapons_as_on_stock() {
    let _alone = alone();
    let e = npc_env("npc_weapons");
    e.run::<()>(
        r#"
        local EM, NPCM, seen, next_index, gone = __lemni_metas.Entity, __lemni_metas.NPC, {}, 400, {}
        local owner, hidden = {}, {}
        local function log(name) return function(s, a) seen[#seen + 1] = (I.CLASSES[s] or "?") .. ":" .. name .. (a ~= nil and " " .. (IsValid(a) and a:GetClass() or "nothing") or "") end end
        ACCEPTS = true
        weapons = { Get = function(class) return (class == "gun" or class == "knife") and {
            Primary = {}, Equip = log("Equip"), Deploy = log("Deploy"), OnNPCEquip = log("OnNPCEquip"),
            Holster = function(s, w) log("Holster")(s, w) return ACCEPTS end,
        } or nil end }
        I.E.create = function() next_index = next_index + 1 return next_index, 1 end
        I.E.drop_weapon, I.E.first_ammo = function() end, function() end
        for _, name in ipairs({ "SetModel", "SetMoveType", "SetSolid", "SetSolidFlags", "SetCollisionGroup", "SetClip1", "AddEffects", "RemoveEffects", "SetPos", "SetAngles", "Spawn" }) do EM[name] = function() end end
        __lemni_metas.Weapon.SetClip1, __lemni_metas.Weapon.Clip1, __lemni_metas.Weapon.GetMaxClip1 = function() end, function() return 5 end, function() return 5 end
        EM.SetOwner, EM.GetOwner = function(w, o) owner[w] = o end, function(w) return owner[w] or NULL end
        EM.IsWeapon = function(w) return w:GetClass() == "gun" or w:GetClass() == "knife" end
        EM.GetHoldType, EM.GetParent = function() return "smg" end, function() return NULL end
        I.SCRIPTED[NPC:EntIndex()] = NPC
        scripted_ents = { IsBasedOn = function() return false end }
        I.TABLES[NPC] = { OnActiveWeaponChanged = function(_, a, b) seen[#seen + 1] = (IsValid(a) and a:GetClass() or "nothing") .. " to " .. (IsValid(b) and b:GetClass() or "nothing") end }
        local st
        -- An NPC that has spawned, or not yet.
        function NEW(spawned)
            st, I.E.EARLY[NPC], owner, ACCEPTS = nil, nil, {}, true
            N.NPCS[NPC:EntIndex()] = nil
            if spawned then SPAWN() end
            seen = {}
        end
        function SPAWN() st = PUT(NPC, "ask_npc", 0, 0, { npc = true, scripted = true }) I.E.npc_early(st) end
        function LOOSE(class) return ents.Create(class) end
        function TOLD()
            local has = {}
            for _, w in ipairs(NPCM.GetWeapons(NPC)) do has[#has + 1] = w:GetClass() end
            local hand = NPCM.GetActiveWeapon(NPC)
            local s = table.concat(seen, ", ") .. " | " .. table.concat(has, " ") .. " | " .. (IsValid(hand) and hand:GetClass() or "nothing")
            seen = {}
            return s
        end
        GIVE = function(class) return NPCM.Give(NPC, class) end
        SELECT = function(class) return NPCM.SelectWeapon(NPC, class) end
        PICK = function(w) return NPCM.PickupWeapon(NPC, w) end
        "#,
    );
    let told = |code: &str| e.run::<String>(&format!("{code} return TOLD()"));
    assert_eq!(told("NEW(true) GIVE('gun')"), "gun:Equip npc_test, nothing to gun | gun | gun");
    assert_eq!(told("GIVE('knife')"), "knife:Equip npc_test, gun:Holster nothing, gun to knife | gun knife | knife");
    assert_eq!(told("GIVE('knife')"), "knife:Deploy | gun knife | knife", "one that it holds");
    assert_eq!(told("SELECT('gun')"), "knife:Holster gun, knife to gun, gun:Deploy | gun knife | gun");
    assert_eq!(told("ACCEPTS = nil SELECT('knife')"), "gun:Holster knife | gun knife | gun", "the gun refuses");
    assert_eq!(told("ACCEPTS = true SELECT('weapon_smg1')"), " | gun knife | gun", "one that it has not");
    assert_eq!(told("assert(PICK(LOOSE('knife')) == false)"), " | gun knife | gun", "it has one already");
    assert_eq!(told("NEW(false) assert(IsValid(GIVE('gun')))"), "gun:Equip npc_test, nothing to gun | gun | gun", "before its spawn");
    assert_eq!(told("SPAWN()"), " | gun | gun", "nothing is told twice");
}

/// VJ Base reads where its NPC was hit, and ZBase the last position and the field of view, through `GetInternalVariable`.
#[test]
fn npcs_answer_the_internal_variables_of_addons() {
    let _alone = alone();
    let e = npc_env("npc_variables");
    e.run::<()>("ST = PUT(NPC, 'npc_combine_s', 0, 0) function VAR(k) local v = NPC:GetInternalVariable(k) return isvector(v) and v.x .. ' ' .. v.y .. ' ' .. v.z or tostring(v) end");
    for (before, name, value) in [
        ("", "m_vecLastPosition", "0 0 0"),
        ("NPC:SetLastPosition(Vector(1, 2, 3))", "m_vecLastPosition", "1 2 3"),
        ("NPC:SetSaveValue('m_vecLastPosition', Vector(4, 5, 6))", "m_vecLastPosition", "4 5 6"),
        ("", "m_LastHitGroup", "0"),
        ("I.E.npc_traced(NPC, DamageInfo(), 4)", "m_LastHitGroup", "4"),
        ("", "m_flFieldOfView", "0.2"),
        ("NPC:SetSaveValue('m_flFieldOfView', -0.5) assert(ST.fovdot == -0.5)", "m_flFieldOfView", "-0.5"),
    ] {
        assert_eq!(e.run::<String>(&format!("{before} return VAR('{name}')")), value, "{name} after {before}");
    }
}

/// A straight way that ends short of the goal, because somebody stands on it, is not a way for the NPCs of stock.
#[test]
fn npcs_want_a_way_to_the_very_goal() {
    let _alone = alone();
    let e = npc_env("npc_way");
    e.run::<()>(
        r#"
        function AINET.route(p) SHORT = p.closeok return nil end
        function STOPS_SHORT(more)
            SHORT = nil
            N.NAV.build(PUT(NPC, "npc_combine_s", 0, 0, more), Vector(500, 0, 0), 72)
            return SHORT == true
        end
        "#,
    );
    for (more, want) in [("{}", false), ("{ brain = 'base', scripted = true }", false), ("{ brain = 'manhack' }", true)] {
        assert_eq!(e.run::<bool>(&format!("return STOPS_SHORT({more})")), want, "{more}");
    }
}

/// An NPC against somebody who stands in its way steps to one side, two widths of its body, if it can go on from there. It
/// looks for a way round as soon as it sees them, and stops at its goal only once it is against them.
#[test]
fn npcs_go_round_somebody_in_their_way() {
    let _alone = alone();
    let e = npc_env("npc_go_round");
    e.run::<()>(
        r#"
        NOW = 100
        function CurTime() return NOW end
        function Entity(i) return i == 206 and A or NULL end
        -- Flat ground between two walls, and somebody at (AT, 0) that only the second trace of a sidestep goes through.
        function AINET.move_limit(_, _, x, y, _, tx, ty, _, mask)
            local total = math.sqrt((tx - x) ^ 2 + (ty - y) ^ 2)
            for d = 1, total do
                local px, py = x + (tx - x) * d / total, y + (ty - y) * d / total
                local met = mask ~= 147467 and math.abs(px - AT) < 29 and math.abs(py) < 29
                if met or py < LOW or py > HIGH then
                    return { ok = false, x = px, y = py, z = 0, total = total, obstructed = total - d + 1, blocker = met and 206 or 0, nx = met and -1 or 0, ny = 0 }
                end
            end
            return { ok = true, x = tx, y = ty, z = 0, total = total, obstructed = 0, blocker = 0, nx = 0, ny = 0 }
        end
        function AINET.triangulate(_, x, _, _, tx) FAR = tx - x end
        function BLOCKED(goal, at, low, high, ahead)
            AT, LOW, HIGH, FAR = at, low, high, nil
            ST = PUT(NPC, "npc_combine_s", 0, 0, { route = { { x = goal, y = 0, z = 0, nav = 0, flags = 8 } }, goal = Vector(goal, 0, 0), goal_tol = 24, moving = true })
            return AGAIN(ahead)
        end
        function AGAIN(ahead)
            local on = N.NAV.avoid(ST, ST.route and ST.route[1] or {}, POS[NPC], ahead)
            local w = ST.route and ST.route[1]
            return (on and "goes on" or "stuck") .. (ST.arrived and ", arrived" or w and ", to " .. w.x .. " " .. w.y or "") .. (FAR and ", looks " .. FAR or "")
        end
        "#,
    );
    for (what, want) in [
        ("600, 30, -200, 200", "goes on, to 0 -52, looks 256"),
        ("600, 30, -40, 200", "goes on, to 0 52, looks 256"),
        ("600, 30, -40, 40", "stuck, to 600 0, looks 256"),
        ("200, 30, -40, 40", "stuck, to 200 0, looks 226"),
        ("600, 130, -200, 200, true", "stuck, to 600 0, looks 256"),
        ("40, 60, -200, 200, true", "goes on, to 40 0"),
        ("40, 60, -200, 200", "goes on, arrived"),
    ] {
        assert_eq!(e.run::<String>(&format!("return BLOCKED({what})")), want, "{what}");
    }
    // One sidestep every five seconds.
    e.run::<()>("BLOCKED(600, 30, -200, 200) table.remove(ST.route, 1) FAR = nil");
    for (after, want) in [(1, "stuck, to 600 0, looks 256"), (5, "goes on, to 0 -52, looks 256")] {
        assert_eq!(e.run::<String>(&format!("NOW = NOW + {after} return AGAIN()")), want, "{after} seconds later");
    }
}

/// With no way to its enemy and no place to shoot it from, an NPC that does not see it gives it up. Until then, it looks
/// for a way every three seconds only.
#[test]
fn npcs_give_up_enemies_they_cannot_reach() {
    let _alone = alone();
    let e = env("npc_unreachable", cvar::Registry::new());
    let g = e.rt.lua.globals();
    let ienv = gmod::ienv(&e.rt.lua);
    g.set("E", ienv.get::<mlua::Table>("__lemni_int").unwrap().get::<mlua::Table>("E").unwrap()).unwrap();
    g.set("N", ienv.get::<mlua::Table>("__lemni_npc").unwrap()).unwrap();
    g.set("AI", ienv.get::<mlua::Table>("__lemni_npc_ai").unwrap()).unwrap();
    e.run::<()>(
        r#"
        NOW = 0
        function CurTime() return NOW end
        function IsValid(e) return e ~= nil and e ~= NULL end
        function N.alive() return true end
        function N.disp() return D_HT end
        function N.has_act() return false end
        function N.play() end
        function N.stop_move() end
        function N.facing() return true end
        function N.face() end
        function math.NormalizeAngle(a) return a end
        TRIES = 0
        function N.move_to(_, _, _, _, target) if target == FOE then TRIES = TRIES + 1 end return false end
        for _, f in ipairs({ "find_lateral_los", "find_los_node", "find_cover_node", "find_lateral_cover" }) do AI[f] = function() end end
        FOE = FAKE({ at = Vector(700, 0, 0) })
        function FOE:GetPos() return self.at end
        FOE.EyePos = FOE.GetPos
        -- What an NPC of this class has as an enemy after 6 seconds, thinking ten times a second.
        function AFTER(class, sees, nest)
            NOW, TRIES = 0, 0
            local st = { class = class, enemy = FOE, npcstate = 3, yaw = 0, mem = { [FOE] = { first = -9, last = 0, pos = FOE.at } }, memory = {}, def = { zap = class == "npc_vortigaunt" and {} or nil }, melee = { range = 50 }, radius = 16, mins = Vector(-16, -16, 0), maxs = Vector(16, 16, 72) }
            if class == "npc_alyx" then st.wdef = N.NW.weapon_pistol st.clip = 18 end
            if nest then st.nest = { n = nest } end
            st.e = FAKE({ GetPos = function() return Vector(0, 0, 0) end, Health = function() return 40 end, GetMaxHealth = function() return 40 end })
            for _ = 1, 60 do
                NOW = NOW + 0.1
                st.conds = { COND_SEE_ENEMY = sees, COND_ENEMY_OCCLUDED = not sees, COND_ENEMY_UNREACHABLE = IsValid(st.enemy) and N.unreachable(st, FOE, NOW) }
                AI.maintain(st, NOW)
            end
            return (st.enemy == FOE and "keeps it" or "gives it up") .. ", state " .. st.npcstate
        end
        "#,
    );
    for (npc, want) in [
        ("'npc_alyx', false", "gives it up, state 2"),
        ("'npc_alyx', true", "keeps it, state 3"),
        ("'npc_vortigaunt', false", "gives it up, state 2"),
        ("'npc_poisonzombie', false, 3", "gives it up, state 2"),
        ("'npc_poisonzombie', false, 0", "keeps it, state 3"),
        ("'npc_fastzombie', false", "gives it up, state 2"),
        ("'npc_zombie', false", "keeps it, state 3"),
    ] {
        assert_eq!(e.run::<String>(&format!("return AFTER({npc})")), want, "{npc}");
    }
    // A zombie that does not see it wanders until something happens. One that sees it looks again, every three seconds.
    e.run::<()>("function TRIED(sees) local low, high = 99, 0 for _ = 1, 50 do AFTER('npc_zombie', sees) low, high = math.min(low, TRIES), math.max(high, TRIES) end return low, high end");
    assert_eq!(e.run::<(i64, i64)>("return TRIED(false)"), (1, 1), "searches in 6 seconds of a zombie that does not see its enemy");
    assert_eq!(e.run::<(i64, i64)>("return TRIED(true)"), (2, 2), "searches in 6 seconds of a zombie that sees its enemy");
    // It looks at once when the enemy has moved.
    e.run::<()>("ST = { unreachable = nil } NOW = 10 N.no_way(ST, FOE)");
    assert!(e.run::<bool>("return N.unreachable(ST, FOE, 12.9)"));
    assert!(!e.run::<bool>("return N.unreachable(ST, FOE, 13.1)"));
    assert!(!e.run::<bool>("FOE.at = Vector(700, 130, 0) return N.unreachable(ST, FOE, 11)"));
}

/// Between the reach of its claws and its shortest leap, a fast zombie runs on: nothing there interrupts the chase.
#[test]
fn fast_zombies_chase_below_their_shortest_leap() {
    let _alone = alone();
    let e = env("npc_leap", cvar::Registry::new());
    let g = e.rt.lua.globals();
    let ienv = gmod::ienv(&e.rt.lua);
    g.set("N", ienv.get::<mlua::Table>("__lemni_npc").unwrap()).unwrap();
    g.set("AI", ienv.get::<mlua::Table>("__lemni_npc_ai").unwrap()).unwrap();
    e.run::<()>(
        r#"
        function IsValid(e) return e ~= nil and e.IsValid ~= nil and e:IsValid() end
        local function body(x)
            return FAKE({ IsValid = function() return true end, GetPos = function() return Vector(x, 0, 0) end, GetForward = function() return Vector(1, 0, 0) end, EyePos = function() return Vector(x, 0, 64) end, Health = function() return 50 end, OBBMaxs = function() return Vector(16, 16, 72) end })
        end
        function N.alive() return true end
        function N.disp() return 1 end
        function N.nearest_player() end
        function CONDS(dist)
            local en = body(dist)
            local st = { e = body(0), enemy = en, prev_enemy = en, mem = { [en] = { last = 0 } }, onground = true, fovdot = 0.2, melee = { range = 50 }, radius = 16, def = { leap = { min = 200, max = 300 } } }
            AI.gather(st, 0)
            local why = {}
            for c in pairs(AI.defs.SCHED_ZOMBIE_CHASE_ENEMY.ints) do if st.conds[c] then why[#why + 1] = c end end
            return table.concat(why, " ")
        end
        "#,
    );
    assert_eq!(e.run::<String>("return CONDS(150)"), "", "too near to leap, it keeps running");
    assert_eq!(e.run::<String>("return CONDS(250)"), "COND_CAN_RANGE_ATTACK1", "it leaps");
    assert_eq!(e.run::<String>("return CONDS(60)"), "COND_CAN_MELEE_ATTACK1", "it strikes");
}

/// The fields of an NPC based on rusty_npc become a definition for the brain of the HL2 NPCs, and its events reach it.
#[test]
fn npc_base_reads_its_fields() {
    let _alone = alone();
    let e = env("npc_base", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    let engine: mlua::Table = ienv.get::<mlua::Table>("__lemni_int").unwrap().get("E").unwrap();
    engine.set("serial", e.rt.lua.create_function(|_, _: i64| Ok(1)).unwrap()).unwrap();
    let wrap: mlua::Function = ienv.get("__lemni_ent").unwrap();
    let g = e.rt.lua.globals();
    g.set("DEF", engine.get::<mlua::Function>("npc_def").unwrap()).unwrap();
    g.set("NPC", wrap.call::<mlua::Value>((5, 1, "npc_test")).unwrap()).unwrap();
    g.set("OTHER", wrap.call::<mlua::Value>((6, 1, "npc_other")).unwrap()).unwrap();
    let base = include_str!("../../../data/lua/entities/rusty_npc.lua");
    g.set("BASE", e.rt.lua.load(base).into_function().unwrap()).unwrap();
    e.run::<()>(
        r#"
        scripted_ents = { IsBasedOn = function(class, base) return class == "npc_test" and base == "rusty_npc" end, GetStored = function() end }
        -- What scripted_ents does: the fields of the base, then those of the NPC.
        ENT, SERVER, AddCSLuaFile = {}, true, function() end
        BASE()
        for _, npc in ipairs({ NPC, OTHER }) do for k, v in pairs(ENT) do npc[k] = v end end
        "#,
    );
    assert!(e.run::<bool>("return DEF(OTHER) == nil"), "another NPC keeps its own code");
    assert!(e.run::<bool>("local d = DEF(NPC) return d.hp == 100 and d.melee == nil and d.gun == nil and d.found == nil and d.snd.idle == nil"), "the defaults");
    e.run::<()>(
        r#"
        NPC.HP, NPC.Melee, NPC.Sounds = 200, { Damage = 20, Act = "ACT_MELEE_ATTACK2", HitSound = {} }, { Idle = { "a.wav", "b.wav" } }
        NPC.Ranged = { Class = "hunter_flechette", Burst = 8 }
        TAKEN = {}
        function NPC:OnTakeDamage(dmg) TAKEN[#TAKEN + 1] = dmg:GetDamage() if dmg:GetDamage() > 50 then return true end dmg:ScaleDamage(0.5) end
        D = DEF(NPC)
        function HURT(amount) local d = DamageInfo() d:SetDamage(amount) return D.resist({ e = NPC }, d, amount) end
        "#,
    );
    assert!(e.run::<bool>("local m = D.melee return D.hp == 200 and m.dmg == 20 and m.range == 50 and m.act == 'ACT_MELEE_ATTACK2' and m.hit == nil"));
    assert!(e.run::<bool>("local r = D.gun return r.class == 'hunter_flechette' and r.burst[1] == 8 and r.act == 'attack' and #D.snd.idle == 2"));
    assert!(e.run::<bool>("NPC.Melee = { Range = 5 } return DEF(NPC).melee.range == 25"), "two bodies that touch are within reach");
    assert_eq!(e.run::<Vec<f64>>("return { HURT(40), HURT(60), unpack(TAKEN) }"), [20.0, 0.0, 40.0, 60.0]);
}

/// The positions are those of a rocket of the stock server: the arc before it lights up, then a laser that moves aside
/// during the flight.
#[test]
fn a_rocket_flies_like_stock() {
    let _alone = alone();
    let e = env("rocket", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    let g = e.rt.lua.globals();
    g.set("I", ienv.get::<mlua::Table>("__lemni_int").unwrap()).unwrap();
    g.set("THINK", ienv.get::<mlua::Function>("__lemni_players_think").unwrap()).unwrap();
    e.run::<()>(
        r#"
        TICK, BLASTS = 0, {}
        function CurTime() return TICK * 0.015 end
        function IsValid(e) return e ~= nil and e ~= NULL end
        player.GetAll = function() return {} end
        engine.TickInterval = function() return 0.015 end
        util.TraceHull = function(q) return { Hit = WALL ~= nil and q.endpos.x > WALL, HitPos = q.endpos } end
        util.BlastDamage = function(inflictor, attacker, pos, radius, damage) BLASTS = { inflictor == ROCKET, attacker == OWNER, pos == ROCKET.pos, radius, damage } end
        util.Effect, util.Decal, sound.Play = function() end, function() end, function() end
        ROCKET = FAKE({ SetPos = function(e, pos) e.pos = pos end, GetPos = function(e) return e.pos end, Remove = function() end })
        for _, name in ipairs({ "SetModel", "SetAngles", "SetOwner", "Spawn", "EmitSound" }) do ROCKET[name] = function() end end
        SMOKE = FAKE({ SetKeyValue = function(e, k, v) e[k] = v end, SetParent = function(e, parent) e.parent = parent end })
        for _, name in ipairs({ "SetPos", "Spawn", "AddEffects" }) do SMOKE[name] = function() end end
        I.IDX[SMOKE] = 8000 -- No entity has this index: its network fields go nowhere.
        ents.Create = function(class)
            if class == "rpg_missile" then return ROCKET end
            assert(class == "env_rockettrail" and not SMOKED, class)
            SMOKED = TICK
            return SMOKE
        end
        OWNER = FAKE({ WorldSpaceCenter = function() return Vector(-2000, 3800, -12764) end })
        local function laser() return TICK < 60 and Vector(15360, 3800, -10910.4) or Vector(15360, 7490, -10869.7), false end
        -- The commands of a player run about four ticks ahead of the clock of the server.
        TICK = 3.9
        I.fire_missile(OWNER, Vector(-1987.75, 3794, -12736.77), Vector(0.994522, 0, 0.104528), 70, true, laser)
        TICK = 0
        function fly(tick)
            while TICK < tick do TICK = TICK + 1 THINK() end
            return { ROCKET.pos.x, ROCKET.pos.y, ROCKET.pos.z }
        end
        "#,
    );
    for (tick, stock) in [
        (19, [-1902.7, 3794.0, -12715.7]),
        (55, [-1166.2, 3800.4, -12676.4]),
        (80, [-671.7, 4027.8, -12619.6]),
        (200, [1935.8, 4636.1, -12334.0]),
        (300, [4124.3, 5101.0, -12095.5]),
    ] {
        let at = e.run::<Vec<f64>>(&format!("return fly({tick})"));
        let apart = at.iter().zip(stock).map(|(a, b)| (a - b).powi(2)).sum::<f64>().sqrt();
        // A tick at 1500 units per second is 22.5 units.
        assert!(apart < 25.0, "tick {tick}: {at:?} instead of {stock:?}");
    }
    let smoke: (bool, bool, f64) = e.run("return SMOKED >= 20 and SMOKED <= 25, SMOKE.parent == ROCKET, SMOKE.opacity");
    assert_eq!(smoke, (true, true, 0.2), "it smokes once it lights up, after 0.3 s");
    e.run::<()>("WALL = ROCKET.pos.x + 100 fly(TICK + 10)");
    let blast: (bool, bool, bool, f64, f64) = e.run("return unpack(BLASTS)");
    assert_eq!(blast, (true, true, true, 140.0, 70.0), "it explodes where it hits, within twice its damage");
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

/// Bases like DrGBase count their seconds from the first Think: bots that start together do their heavy work together.
#[test]
fn nextbots_that_spawn_together_do_not_think_together() {
    let _alone = alone();
    let e = env("think_turn", cvar::Registry::new());
    e.rt.lua.globals().set("I", gmod::ienv(&e.rt.lua).get::<mlua::Table>("__lemni_int").unwrap()).unwrap();
    e.run::<()>("engine.TickCount = function() return TICK end function turns(tick, n) TICK = tick local t = {} for k = 1, n do t[k] = I.E.think_turn() end return t end");
    assert_eq!(e.run::<Vec<i64>>("return turns(10, 4)"), [0, 1, 2, 3]);
    assert_eq!(e.run::<Vec<i64>>("return turns(11, 2)"), [0, 1], "a bot that spawns alone does not wait");
    let (second, turns) = (e.run::<f64>("return 1 / engine.TickInterval()").round() as i64, e.run::<Vec<i64>>("return turns(12, 200)"));
    for turn in 0..second {
        let n = turns.iter().filter(|t| **t == turn).count() as i64;
        assert!((200 / second..=200 / second + 1).contains(&n), "{n} bots at turn {turn} of {second}");
    }
}

/// The state closes at each change of map. The finalizer of a `Path` frees it in the engine, and closed the state a second time.
#[test]
fn finalizers_that_call_the_engine_do_not_crash_when_the_state_closes() {
    let _alone = alone();
    let e = env("finalizers", cvar::Registry::new());
    e.run::<()>("ran = 0 for _ = 1, 3 do local p = newproxy(true) getmetatable(p).__gc = function() ran = ran + 1 file.Exists('a.txt', 'DATA') end end");
    e.run::<()>("collectgarbage() collectgarbage()");
    assert_eq!(e.run::<i64>("return ran"), 3, "they run while the state is open");
    e.run::<()>("KEPT = {} for k = 1, 50 do KEPT[k] = newproxy(true) getmetatable(KEPT[k]).__gc = function() file.Exists('a.txt', 'DATA') end end");
}

/// On stock, the engine reads and moves entities without the functions that an addon redefines. DrGBase redefines SetPos to rebuild
/// the physics of its bots, and EyePos to look for a bone.
#[test]
fn the_engine_does_not_call_the_entity_functions_that_an_addon_redefines() {
    let _alone = alone();
    let e = env("redefined", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    let g = e.rt.lua.globals();
    g.set("I", ienv.get::<mlua::Table>("__lemni_int").unwrap()).unwrap();
    g.set("__lemni_ent", ienv.get::<mlua::Value>("__lemni_ent").unwrap()).unwrap();
    e.run::<()>(
        r#"
        local E, EM = I.E, FindMetaTable("Entity")
        moved, redefined, traced = {}, 0, {}
        E.serial, E.get, E.pos = function() return 1 end, function() end, function(i) return i, 0, 0 end
        E.setvec = function(i, k, x) if k == "origin" or k == "angles" then moved[#moved + 1] = k .. " " .. x end end
        E.c_physvalid, E.physvalid = nil, function() return true end
        E.trace_fill, E.trace_run = nil, nil
        E.trace_n = function(x, _, _, ex) traced[#traced + 1] = x .. " " .. ex return 1, 0, 0, 0, 0, 0, 0, -1, 0, 0, 0, "", 0, 0, 0, 0, 0 end
        EM.IsFlagSet, EM.GetMoveType = function() return false end, function() return MOVETYPE_VPHYSICS end
        IsValid = function(e) return e ~= nil and e ~= NULL and I.IDX[e] ~= 0 end
        a, b = __lemni_ent(10, 1, "thing"), __lemni_ent(20, 1, "thing")
        for _, k in ipairs({ "SetPos", "SetAngles", "EyePos" }) do
            local f = EM[k]
            EM[k] = function(...) redefined = redefined + 1 return f(...) end
        end
        "#,
    );
    e.run::<()>("local p = a:GetPhysicsObject() p:SetPos(Vector(7, 0, 0)) p:SetAngles(Angle(8, 0, 0))");
    assert_eq!(e.run::<Vec<String>>("return moved"), ["origin 7", "angles 8"], "the entity still moves");
    assert!(e.run::<bool>("return a:Visible(b)"));
    assert_eq!(e.run::<Vec<String>>("return traced"), ["10 20"], "from one eye to the other");
    assert_eq!(e.run::<i64>("return redefined"), 0);
    e.run::<()>("a:SetPos(Vector(9, 0, 0))");
    assert_eq!(e.run::<i64>("return redefined"), 1, "Lua code still calls the redefined one");
}

/// The events of a map run by time then by order of arrival, one added by another waits for those already due, and one that is
/// cancelled does not run, even in the tick where it was due.
#[test]
fn map_events_run_in_order() {
    let _alone = alone();
    let e = env("map_events", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    for name in ["__lemni_int", "__lemni_ent", "__lemni_mapapi", "__lemni_io_tick"] {
        e.rt.lua.globals().set(name, ienv.get::<mlua::Value>(name).unwrap()).unwrap();
    }
    let ran: Vec<String> = e.run(
        r#"
        local I, M, ran = __lemni_int, __lemni_mapapi, {}
        I.E.serial, I.E.get = function() return 1 end, function() end
        IsValid = function(e) return e ~= nil and e ~= NULL end
        CurTime = function() return 5 end
        local a, b = __lemni_ent(10, 1, "thing"), __lemni_ent(11, 1, "thing")
        local function push(t, what, caller) M.qpush(t, a, "go", what, NULL, caller or NULL) end
        I.state(a).def = { input = { go = function(_, _, what)
            ran[#ran + 1] = what
            if what == "first" then push(5, "added") M.cancel_pending(b) end
        end } }
        push(4, "second") push(1, "first") push(4, "third") push(4, "cancelled", b) push(5, "fourth") push(9, "later")
        __lemni_io_tick()
        return ran
        "#,
    );
    assert_eq!(ran, ["first", "second", "third", "fourth", "added"]);
    assert_eq!(e.run::<Vec<String>>("local l = {} for i, ev in ipairs(__lemni_mapapi.QUEUE) do l[i] = ev.param end return l"), ["later"]);
}

/// A rocket from `ents.Create`, without a weapon. The positions are those of the stock server, from where it was created.
#[test]
fn a_rocket_that_an_addon_creates_flies_like_stock() {
    let _alone = alone();
    let e = env("addon_rocket", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    for name in ["__lemni_int", "__lemni_ent", "__lemni_metas", "__lemni_mapapi", "__lemni_mapents_tick"] {
        e.rt.lua.globals().set(name, ienv.get::<mlua::Value>(name).unwrap()).unwrap();
    }
    e.run::<()>(
        r#"
        local I, EM = __lemni_int, __lemni_metas.Entity
        local E, ROCKET = I.E, __lemni_mapapi.MC.rpg_missile
        local n, movetype, at, ang, saved = 4, {}, {}, {}, {}
        E.serial = function() return 1 end
        E.get, E.setnum, E.setvec, E.setstr = function() end, function() end, function() end, function() end
        E.setint = function(i, k, v) if k == "movetype" then movetype[i] = v end end
        IsValid = function(e) return e ~= nil and e ~= NULL and I.IDX[e] ~= 0 and not GONE end
        EM.GetMoveType = function(e) return movetype[I.IDX[e]] or 0 end
        EM.GetPos, EM.SetPos = function(e) return at[e] end, function(e, v) at[e] = v end
        EM.GetAngles, EM.SetAngles = function(e) return ang[e] end, function(e, a) ang[e] = a end
        EM.GetForward = function(e) return ang[e]:Forward() end
        EM.GetParent, EM.GetOwner = function() return NULL end, function(e) return OWNED and OWNER or NULL end
        EM.IsNPC, EM.IsNextBot = function() return false end, function() return false end
        EM.OBBMins, EM.OBBMaxs = function() return Vector(0, 0, 0) end, function() return Vector(0, 0, 0) end
        EM.GetCollisionGroup, EM.GetModel, EM.GetGravity = function() return 0 end, function() return "" end, function() return 1 end
        EM.SetSaveValue, EM.GetInternalVariable = function(e, k, v) saved[k] = v end, function(e, k) return saved[k] end
        EM.Remove = function() GONE = true end
        for _, k in ipairs({ "SetModel", "SetCollisionBounds", "EmitSound", "StopSound", "SetHealth", "SetSolid", "SetGravity", "SetMoveCollide" }) do EM[k] = function() end end
        GetConVar, GetConVarNumber = function() end, function() return 600 end
        I.missile_smoke = function() end
        I.explode = function(_, who, with, dmg, radius) BLAST, WHO = { dmg, radius }, who == OWNER and "owner" or who.blast and "env_explosion" or "rocket" end
        ents.Create = function(class) assert(class == "env_explosion") return FAKE({ blast = true, SetPos = function() end, Remove = function() end }) end
        local function clear(q) return { Hit = WALL ~= nil and q.endpos.x > WALL, HitPos = q.endpos } end
        util.TraceHull = clear
        util.TraceLine = function(q) LINES = true return clear(q) end
        OWNER = FAKE({ WorldSpaceCenter = function() return Vector(-3000, -2100, 18) end })
        DOT = FAKE({ GetPos = function() return Vector(1500, 1200, 60) end, GetOwner = function() return OWNER end, GetInternalVariable = function() return LIT end })
        ents.FindByClass = function(class) return class == "env_laserdot" and { DOT } or {} end
        local time = 0
        CurTime = function() return time end
        function launch(owned, lit)
            n, GONE, BLAST, WALL, LINES, OWNED, LIT, time = n + 1, false, nil, nil, false, owned, lit, 0
            R = __lemni_ent(n, 1, "rpg_missile")
            R:SetPos(Vector(0, 0, 60)) R:SetAngles(Angle(0, 0, 0))
            ROCKET.init(R, I.state(R))
        end
        function fly(ticks)
            for _ = 1, ticks do
                time = time + 0.015
                ROCKET.cont(R, I.state(R), time)
                if not GONE then __lemni_mapents_tick(time, 0.015) end
                if GONE then break end
            end
            return { at[R].x, at[R].y, at[R].z }
        end
        "#,
    );
    let near = |at: Vec<f64>, stock: [f64; 3], what: &str| {
        let apart = at.iter().zip(stock).map(|(a, b)| (a - b).powi(2)).sum::<f64>().sqrt();
        assert!(apart < 5.0, "{what}: {at:?} instead of {stock:?}");
    };
    // On stock, these positions were read before the step of the tick: one step less here.
    e.run::<()>("launch(false, true)");
    near(e.run("return fly(16)"), [0.0, 0.0, 40.0], "it falls");
    near(e.run("return fly(10)"), [157.0, 0.0, 33.0], "it lights up after 0.3 s");
    assert!(e.run::<bool>("return LINES"), "once lit, it looks for hitboxes");
    near(e.run("return fly(107)"), [2565.0, 0.0, 33.0], "the laser of somebody else does not guide it");
    e.run::<()>("launch(true, true)");
    near(e.run("return fly(26)"), [148.0, 45.0, 35.0], "it turns to the laser of its owner");
    near(e.run("return fly(13)"), [342.0, 261.0, 45.0], "and follows it");
    near(e.run("launch(true, false) return fly(26)"), [157.0, 0.0, 33.0], "a laser that is off");
    e.run::<()>("R:SetSaveValue('m_flDamage', 50) WALL = 400 fly(60)");
    assert_eq!(e.run::<Vec<f64>>("return BLAST"), [50.0, 200.0], "it explodes with the damage that the addon chose");
    assert_eq!(e.run::<String>("return WHO"), "owner");
    assert_eq!(e.run::<String>("launch(false, false) WALL = 400 fly(60) return WHO"), "env_explosion", "nobody owns it");
    e.run::<()>("launch(false, false) fly(10) R:SetMoveType(6) fly(60)"); // an addon gives it a physics object: no error
}

/// Read on the stock server: the prop is said to hurt, and to attack too when nobody broke it.
#[test]
fn a_barrel_blows_up_once_from_its_middle() {
    let _alone = alone();
    let e = env("barrel", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    for name in ["__lemni_int", "__lemni_ent", "__lemni_metas"] {
        e.rt.lua.globals().set(name, ienv.get::<mlua::Value>(name).unwrap()).unwrap();
    }
    e.run::<()>(
        r#"
        local I, EM = __lemni_int, __lemni_metas.Entity
        I.E.serial = function() return 1 end
        I.propdata = function() return { explosive_damage = "120", explosive_radius = "256" } end
        IsValid = function(e) return e ~= nil and e ~= NULL end
        util.PrecacheModel = function() return 0 end
        util.BlastDamageInfo = function(d, at, radius) BLAST = { d:GetDamage(), radius, at.z, d:GetDamageType() } FROM = { d:GetAttacker(), d:GetInflictor() } end
        EM.WorldSpaceCenter, EM.SetSaveValue = function() return Vector(0, 0, 22) end, function(_, k, v) SAVED = k .. "=" .. v end
        BARREL, WHO = __lemni_ent(4, 1, "prop_physics"), __lemni_ent(5, 1, "npc_citizen")
        function blow(who) I.prop_broken("prop_physics", "models/x.mdl", Vector(0, 0, 0), Angle(0, 0, 0), who, BARREL) end
        "#,
    );
    e.run::<()>("blow(nil)");
    assert_eq!(e.run::<Vec<f64>>("return BLAST"), [120.0, 256.0, 22.0, 134217792.0]);
    assert!(e.run::<bool>("return FROM[1] == BARREL and FROM[2] == BARREL and SAVED == 'm_takedamage=0'"));
    assert!(e.run::<bool>("blow(WHO) return FROM[1] == WHO and FROM[2] == BARREL"));
}

/// Read on the stock server with a real barrel, crate and gas can.
#[test]
fn explosive_props_burn_before_they_blow_up() {
    let _alone = alone();
    let e = env("prop_fire", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    for name in ["__lemni_int", "__lemni_ent", "__lemni_metas"] {
        e.rt.lua.globals().set(name, ienv.get::<mlua::Value>(name).unwrap()).unwrap();
    }
    e.rt.lua.globals().set("INTERNAL", ienv).unwrap();
    e.run::<()>(
        r#"
        local I, EM = __lemni_int, __lemni_metas.Entity
        local MODELS = {
            barrel = { explosive_damage = "120", fire = { ignite = "halfhealth" } },
            gascan = { explosive_damage = "25", fire = {} },
            crate = { fire = {} },
        }
        I.propdata = function(model) return MODELS[model] end
        I.E.serial = function() return 1 end
        I.E.get = function(_, k) if k == "maxhealth" then return 20 end end
        math.Rand = function(low) return low end
        EM.GetModel = function() return MODEL end
        EM.IsOnFire, EM.Ignite = function() return BURNS end, function(_, t) LIT = t end
        EM.WorldSpaceCenter = function(e) return Vector(I.IDX[e] == 5 and FAR or 0, 0, 0) end
        local prop, bomb = __lemni_ent(4, 1, "prop_physics"), __lemni_ent(5, 1, "prop_physics")
        -- The health that is left, and for how long it burns at least.
        function hit(model, kind, damage, health, far)
            MODEL, FAR, LIT = model, far or 0, 0
            local d = DamageInfo()
            d:SetDamageType(kind) d:SetInflictor(bomb)
            return { INTERNAL.__lemni_prop_burns(prop, d, health, health - damage), LIT }
        end
        "#,
    );
    let hit = |call: &str| e.run::<Vec<f64>>(&format!("return hit({call})"));
    assert_eq!(hit("'barrel', DMG_BLAST, 500, 20, 20"), [1.0, 10.0], "near a deadly blast");
    assert_eq!(hit("'barrel', DMG_BLAST, 500, 20, 128"), [13.0, 10.0]);
    assert_eq!(hit("'gascan', DMG_BLAST, 500, 20, 900"), [20.0, 10.0], "never more than its health");
    assert_eq!(hit("'crate', DMG_BLAST, 500, 30, 128"), [-470.0, 0.0], "nothing in it blows up");
    assert_eq!(hit("'crate', DMG_BURN, 1, 30"), [29.0, 10.0]);
    assert_eq!(hit("'barrel', DMG_BURN, 20, 20"), [0.0, 0.0], "flames do break it");
    assert_eq!(hit("'barrel', DMG_BULLET, 10, 20"), [10.0, 10.0]);
    assert_eq!(hit("'barrel', DMG_BULLET, 9, 20"), [11.0, 0.0], "more than half of its health");
    assert_eq!(hit("'gascan', DMG_BULLET, 15, 20"), [5.0, 0.0]);
    assert_eq!(hit("'barrel', DMG_CLUB, 15, 20"), [5.0, 0.0]);
    assert_eq!(e.run::<f64>("BURNS = true return hit('barrel', DMG_BLAST, 5, 20)[2]"), 0.0, "it burns already");
}

/// Read on the stock server, with the entities as `ents.Create` gives them.
#[test]
fn water_stops_explosions_like_stock() {
    let _alone = alone();
    let e = env("water_and_blasts", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    for name in ["__lemni_int", "__lemni_ent", "__lemni_metas"] {
        e.rt.lua.globals().set(name, ienv.get::<mlua::Value>(name).unwrap()).unwrap();
    }
    e.run::<()>(
        r#"
        local I, EM = __lemni_int, __lemni_metas.Entity
        IsValid = function(v) return v ~= nil and v:EntIndex() > 0 end
        GetConVarNumber, math.Rand = function() return 1 end, function(low) return low end
        local names, levels = {}, {}
        for level = 0, 3 do local v = __lemni_ent(4 + level, 1, "prop_physics") names[4 + level], levels[#levels + 1] = level, v end
        util.PointContents = function(at) return at.z < 0 and 32 or 0 end
        ents.FindInSphere = function() return levels end
        I.E.get = function() return 2 end
        I.E.trace_fill, I.E.TRB = function() return 1, 0 end, setmetatable({}, { __index = function() return 0 end })
        EM.IsNPC = function() return false end
        EM.BodyTarget = function() return Vector(0, 0, 0) end
        EM.WaterLevel = function(v) return names[v:EntIndex()] end
        EM.TakeDamageInfo = function(v) HURT[#HURT + 1] = names[v:EntIndex()] end
        function blast(z)
            HURT = {}
            local d = DamageInfo()
            d:SetDamage(100)
            util.BlastDamageInfo(d, Vector(0, 0, z), 200)
            return table.concat(HURT, " ")
        end
    "#,
    );
    // The levels of what it hurts. An explosion less than 24 units deep counts as out of the water.
    for (z, hurts) in [(50, "0 1 2"), (-5, "0 1 2"), (-24, "0 1 2"), (-25, "1 2 3"), (-100, "1 2 3")] {
        assert_eq!(e.run::<String>(&format!("return blast({z})")), hurts, "explosion at {z}");
    }
}

#[test]
fn sounds_of_create_sound_like_stock() {
    let _alone = alone();
    let e = env("sound_patches", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    for name in ["__lemni_int", "__lemni_ent", "__lemni_scrape", "__lemni_ent_think"] {
        e.rt.lua.globals().set(name, ienv.get::<mlua::Value>(name).unwrap()).unwrap();
    }
    e.run::<()>(
        r#"
        local E, out, time, wave = __lemni_int.E, {}, 0, 0
        math.Clamp = function(v, low, high) return math.min(math.max(v, low), high) end
        math.Approach = function(v, to, by) return v < to and math.min(v + by, to) or math.max(v - by, to) end
        math.random = function(low) return low end
        CurTime = function() return time end
        E.soundprops = function() return { volume = 0.5, pitch = { 96, 104 } } end
        -- A script with several waves.
        E.soundres = function(name) wave = wave + 1 if name ~= "No.Such" then return "wave" .. wave .. ".wav", 6, 0.5, 100, 90 end end
        E.sound = function(t) out[#out + 1] = string.format("%s %.2f %d %d", t.name, t.volume, t.pitch, t.flags) end
        crate = __lemni_ent(7, 1, "prop_physics")
        Entity, IsValid = function() return crate end, function(v) return v == crate end
        function tick() time = time + 0.5 __lemni_ent_think(time) end
        function sent() local s = table.concat(out, ", ") out = {} return s end
        tick()
    "#,
    );
    let sent = |src: &str| e.run::<String>(&format!("{src} return sent()"));
    assert_eq!(sent("p = CreateSound(crate, 'Some.Script') p:Play()"), "wave1.wav 0.50 100 1");
    assert_eq!(sent("p:ChangeVolume(0.4) p:ChangePitch(80)"), "", "the changes wait for the next tick");
    assert_eq!(sent("tick() tick()"), "wave1.wav 0.20 80 3", "and go together, with the same wave");
    assert_eq!(sent("p:ChangeVolume(0.8, 1) tick() tick() tick()"), "wave1.wav 0.30 80 1, wave1.wav 0.40 80 1");
    assert_eq!(sent("p:FadeOut(0.5) tick() p:Play()"), "wave1.wav 0.00 80 4, wave1.wav 0.50 100 1", "after a fade it is as loud as at first");
    assert_eq!(sent("p:Stop() p:Stop()"), "wave1.wav 0.50 100 4");
    assert_eq!(sent("q = CreateSound(crate, 'No.Such') q:Play() q:ChangeVolume(0.4) tick()"), "");
    // What a hook changes is what the end stops.
    assert_eq!(sent("hook.Call = function(_, _, t) t.SoundName = 'other.wav' t.Volume = 0.1 return true end p:Play() p:Stop()"), "other.wav 0.10 100 1, other.wav 0.50 100 4");
    assert_eq!(sent("hook.Call = function() return false end p:Play() p:Stop()"), "wave1.wav 0.50 100 4");

    // The sound of a body that slides: a quiet one does not start.
    let scrape = |src: &str| sent(&format!("hook.Call = nil wave = 0 {src}"));
    assert_eq!(scrape("assert(not __lemni_scrape(7, 0.2, 'Wood.ScrapeRough', true))"), "");
    assert_eq!(scrape("assert(__lemni_scrape(7, 0.8, 'Wood.ScrapeRough', true))").split_once(' ').unwrap().1, "0.20 96 1");
    assert_eq!(scrape("__lemni_scrape(7, 0.1, 'Wood.ScrapeRough') tick()").split_once(' ').unwrap().1, "0.03 96 1");
    assert_eq!(scrape("__lemni_scrape(7, nil) __lemni_scrape(7, nil)").split_once(' ').unwrap().1, "0.03 96 4");
}

#[test]
fn bombs_that_addons_create_go_off_like_stock() {
    let _alone = alone();
    let e = env("addon_bombs", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    for name in ["__lemni_int", "__lemni_ent", "__lemni_metas", "__lemni_mapapi"] {
        e.rt.lua.globals().set(name, ienv.get::<mlua::Value>(name).unwrap()).unwrap();
    }
    e.run::<()>(
        r#"
        local I, EM, MC = __lemni_int, __lemni_metas.Entity, __lemni_mapapi.MC
        local time, n = 0, 3
        CurTime, math.Rand = function() return time end, function(low) return low end
        I.E.serial = function() return 1 end
        I.E.get, I.E.setint, I.E.setnum, I.E.setvec, I.E.setstr = function() end, function() end, function() end, function() end, function() end
        IsValid = function(e) return e ~= nil and e ~= NULL end
        GetConVar = function() end
        local health, saved, skin
        EM.Health, EM.SetHealth = function() return health end, function(_, v) health = v end
        EM.GetInternalVariable, EM.SetSaveValue = function(_, k) return saved[k] end, function(_, k, v) saved[k] = v end
        EM.GetSkin, EM.SetSkin = function() return skin end, function(_, v) skin = v BLINKS = BLINKS + 1 end
        EM.GetPos, EM.GetAngles, EM.GetModel = function() return Vector(0, 0, 0) end, function() return Angle(0, 0, 0) end, function() return "" end
        EM.GetOwner = function() return OWNER end
        EM.AddCallback = function(_, _, f) TOUCH = f end
        EM.Remove = function() GONE = true end
        for _, k in ipairs({ "SetModel", "SetCollisionBounds", "EmitSound", "StopSound", "SetSolid", "SetGravity", "SetMoveCollide", "SetMoveType", "SetCollisionGroup", "SetAngles", "PhysicsInit", "CallOnRemove", "DeleteOnRemove", "SetPos",
            "SetElasticity", "SetFriction", "AddEffects", "AddSolidFlags" }) do EM[k] = function() end end
        EM.GetPhysicsObject = function() return NULL end
        EM.GetUp, EM.LookupAttachment = function() return Vector(0, 0, 1) end, function() return 1 end
        I.E.precache_model, I.grenade_heard = function() return 1 end, function() end
        engine.TickInterval = function() return 0.015 end
        util.TraceLine = function(q) if q.endpos == Vector(0, 0, 2048) then return BEAM end return { Hit = false } end
        util.Decal, ParticleEffect, Color = function() end, function() end, function() end
        OWNER = { who = "owner" }
        ents.Create = function(class) if class == "env_sprite" or class == "info_particle_system" then return NULL end return FAKE({ who = class, SetPos = function() end, SetColor = function() end, SetCollisionBounds = function() end, Remove = function() end }) end
        I.explode = function(_, who, with, damage, radius) BOOM[#BOOM + 1] = (who == BOMB and "itself" or who.who) .. " " .. damage .. " " .. radius end
        local function make(class)
            n, health, saved, skin, BOOM, GONE, TOUCH, BLINKS, time = n + 1, 0, {}, 0, {}, false, nil, 0, 0
            BOMB = __lemni_ent(n, 1, class)
            state = I.state(BOMB)
            state.fly = {}
            MC[class].init(BOMB, state)
            return MC[class]
        end
        -- What explodes when it is hit.
        function shot(class, kind, damage, set)
            local c, d = make(class), DamageInfo()
            for k, v in pairs(set or {}) do saved[k] = v end
            d:SetDamageType(kind) d:SetDamage(damage)
            c.damage(BOMB, state, d)
            return table.concat(BOOM, ", ")
        end
        function input(class, name, set)
            local c = make(class)
            for k, v in pairs(set or {}) do saved[k] = v end
            c.input[name](BOMB, state, nil)
            return table.concat(BOOM, ", ")
        end
        -- When a bomb that touches `what` after a second explodes, and how.
        function falls(what)
            local c = make("grenade_helicopter")
            for k = 1, 700 do
                time = k * 0.015
                if k == 67 then TOUCH(BOMB, { HitEntity = what }) end
                c.cont(BOMB, state, time)
                if GONE then return math.floor(time * 10) / 10 .. " s: " .. table.concat(BOOM, ", ") end
            end
        end
        function thing(player, npc, move) return FAKE({ IsPlayer = function() return player end, IsNPC = function() return npc end, IsNextBot = function() return false end, GetMoveType = function() return move end }) end
        -- When a charge explodes, and how, if `event` happens to it after `at` seconds.
        function waits(class, at, event)
            BEAM = { Fraction = 0.5, HitPos = Vector(0, 0, 1024), Entity = NULL }
            local c = make(class)
            for k = 1, 700 do
                time = k * 0.015
                if event and time >= at then event(c) event = nil end
                c.cont(BOMB, state, time)
                if GONE then return string.format("%.1f s: ", time) .. table.concat(BOOM, ", ") end
            end
            return "waits"
        end
        function hurts(damage) return function(c) local d = DamageInfo() d:SetDamage(damage) d:SetDamageType(DMG_BULLET) c.damage(BOMB, state, d) end end
        function crosses(who, length) return function() BEAM = { Fraction = length or 0.5, HitPos = Vector(0, 0, 1024), Entity = who } end end
        THROWER = __lemni_ent(2, 1, "npc_citizen")
        -- What a projectile does to what it touches.
        function touches(class, set)
            make(class)
            for k, v in pairs(set or {}) do saved[k] = v end
            local who = thing(false, true, 3)
            who.TakeDamageInfo = function(_, d) local by = d:GetAttacker() BOOM[#BOOM + 1] = (by == BOMB and "itself" or by == THROWER and "thrower" or "nobody") .. " " .. string.format("%.1f", d:GetDamage()) .. " " .. d:GetDamageType() end
            state.fly.hit(BOMB, { Entity = who, HitPos = Vector(0, 0, 0), HitNormal = Vector(0, 0, 1) }, Vector(0, 0, -100))
            return table.concat(BOOM, ", ") .. (GONE and " gone" or "")
        end
        "#,
    );
    let s = |code: &str| e.run::<String>(&format!("return {code}"));
    assert_eq!(s("shot('npc_contactgrenade', DMG_BULLET, 0.5)"), "itself 150 100");
    assert_eq!(s("shot('npc_contactgrenade', DMG_BLAST, 5, { m_flDamage = 40, m_DmgRadius = 300, m_hThrower = { who = 'thrower' } })"), "thrower 40 300");
    assert_eq!(s("shot('grenade_helicopter', DMG_CLUB, 5)"), "itself 30 100");
    assert_eq!(s("shot('grenade_helicopter', DMG_BLAST, 500)"), "", "a blast only pushes it");
    assert_eq!(s("falls(NULL)"), "6 s: itself 30 275", "five seconds after the ground");
    assert!(e.run::<bool>("return BLINKS > 10"), "its light warns");
    for (who, what) in [("thing(true, false, 2)", "a player"), ("thing(false, true, 3)", "an NPC"), ("thing(false, false, 6)", "a prop")] {
        assert_eq!(s(&format!("falls({who})")), "1 s: itself 30 275", "{what}");
    }
    assert_eq!(s("falls(thing(false, false, 0))"), "6 s: itself 30 275", "a prop_dynamic is like the ground");
    assert_eq!(s("input('npc_satchel', 'explode')"), "owner 150 200");
    assert_eq!(s("input('npc_satchel', 'explode', { m_flDamage = 40, m_DmgRadius = 60 })"), "owner 40 200, itself 40 60");
    assert_eq!(s("shot('npc_satchel', DMG_BULLET, 5)"), "itself 150 0", "without a radius, a shot wastes it");
    e.run::<()>("OWNER = NULL");
    assert_eq!(s("input('npc_satchel', 'explode')"), "env_explosion 150 200");
    assert_eq!(s("waits('npc_satchel', 1, function() state.boom = CurTime() + 0.2 end)"), "1.2 s: itself 150 250", "the detonator");

    assert_eq!(s("waits('npc_tripmine', 0)"), "waits");
    let npc = "thing(false, true, 3)";
    assert_eq!(s(&format!("waits('npc_tripmine', 0, crosses({npc}))")), "2.4 s: env_explosion 200 200", "it looks two seconds after it was placed");
    assert_eq!(s(&format!("waits('npc_tripmine', 5, crosses({npc}))")), "5.3 s: env_explosion 200 200");
    assert_eq!(s("waits('npc_tripmine', 5, crosses(NULL, 0.4))"), "5.3 s: env_explosion 200 200", "a prop cuts the beam");
    assert_eq!(s("waits('npc_tripmine', 5, crosses(NULL, 0.5005))"), "waits");
    assert_eq!(s("waits('npc_tripmine', 1, hurts(1))"), "1.3 s: env_explosion 200 200", "a shot sets it off before it looks");
    assert_eq!(s("waits('npc_tripmine', 1, hurts(0.5))"), "waits");
    assert_eq!(s("waits('npc_tripmine', 1, function(c) state.placed_by = { who = 'player' } hurts(5)(c) end)"), "1.3 s: player 200 200");

    assert_eq!(s("waits('npc_handgrenade', 0)"), "0.1 s: itself 100 100");
    assert_eq!(s("waits('npc_handgrenade', 0, function() __lemni_int.DATADESC_SET.m_flDetonateTime(BOMB, 2) end)"), "2.2 s: itself 100 100", "its timer");
    assert_eq!(s("touches('grenade_spit')"), "itself 14.0 1048576, itself 6.0 131072 gone", "acid, then poison");
    assert_eq!(s("touches('grenade_spit', { m_flDamage = 50, m_hThrower = THROWER })"), "thrower 35.0 1048576, thrower 15.0 131072 gone");
    assert_eq!(s("touches('npc_grenade_bugbait')"), " gone", "it hurts nobody");
}

/// The value that comes back is the one of a 32-bit number, as on stock, and nothing bounds it.
#[test]
fn the_time_scale_takes_any_number() {
    let _alone = alone();
    let e = env("time_scale", cvar::Registry::new());
    assert_eq!(e.run::<f64>("return game.GetTimeScale()"), 1.0);
    assert_eq!(e.run::<f64>("game.SetTimeScale(0.01) return game.GetTimeScale()"), 0.01_f32 as f64);
    assert_eq!(e.run::<f64>("game.SetTimeScale(-1) return game.GetTimeScale()"), -1.0);
    assert_eq!(e.rt.game_timescale(), -1.0);
}

/// Read on the stock server: props go through a nextbot until an addon gives it a body.
#[test]
fn a_nextbot_has_no_body_of_its_own() {
    let _alone = alone();
    let e = env("nextbot_body", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    for name in ["__lemni_int", "__lemni_ent", "__lemni_metas", "__lemni_npcfx"] {
        e.rt.lua.globals().set(name, ienv.get::<mlua::Value>(name).unwrap()).unwrap();
    }
    e.rt.lua.globals().set("INTERNAL", ienv).unwrap();
    e.run::<()>(
        r#"
        local I, EM = __lemni_int, __lemni_metas.Entity
        local HURT, body, later = __lemni_npcfx.shadows, {}, {}
        INTERNAL.__lemni_model_info = function() return { mass = 70 } end
        I.E.serial = function() return 1 end
        I.E.get = function(i, k) if k == "phys_valid" then return body[i] ~= nil end end
        I.E.setint = function(i, k) if k == "physinit_shadow" then body[i] = 85 end return true end
        IsValid = function(e) return e ~= nil and e ~= NULL and I.IDX[e] ~= 0 end
        timer.Simple = function(_, f) later[#later + 1] = f end
        EM.IsNPC, EM.IsNextBot = function(e) return I.IDX[e] == 7 end, function(e) return I.IDX[e] ~= 7 end
        EM.Health, EM.GetMoveType, EM.GetSolid = function() return 100 end, function() return 11 end, function() return 2 end
        EM.OBBMins, EM.OBBMaxs = function() return Vector(-16, -16, 0) end, function() return Vector(16, 16, 72) end
        EM.GetPhysicsObject = function(e) return { SetMass = function(_, m) body[I.IDX[e]] = m end } end
        -- Its mass, or 0 without a body, and whether props hurt it.
        function character(i, shadow)
            local e = __lemni_ent(i, 1, i == 7 and "npc_citizen" or "nextbot")
            e:Spawn()
            for _, f in ipairs(later) do f() end
            later = {}
            if shadow then e:PhysicsInitShadow(unpack(shadow)) end
            return { body[i] or 0, HURT[i] == e and 1 or 0 }
        end
        "#,
    );
    let character = |code: &str| e.run::<Vec<f64>>(&format!("return character({code})"));
    assert_eq!(character("4"), [0.0, 0.0]);
    assert_eq!(character("5, {}"), [50000.0, 0.0], "a body that nothing moves");
    assert_eq!(character("6, { true, false }"), [85.0, 1.0]);
    assert_eq!(character("7"), [70.0, 1.0], "an NPC weighs what its model says");
}

/// Read on the stock server. Addons make a player or an NPC immortal with `SetHealth(math.huge)`: no number of 32 bits is
/// that large, the lowest one takes its place, and the first blow goes round to the highest.
#[test]
fn a_health_without_end_outlives_the_blows() {
    let _alone = alone();
    let e = env("endless_health", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    for name in ["__lemni_int", "__lemni_ent", "__lemni_metas"] {
        e.rt.lua.globals().set(name, ienv.get::<mlua::Value>(name).unwrap()).unwrap();
    }
    e.run::<()>(
        r#"
        local I, EM, PM = __lemni_int, __lemni_metas.Entity, __lemni_metas.Player
        local values, died = {}, false
        IsValid = function(e) return e ~= nil and e ~= NULL end
        I.E.serial, I.E.alive_i, I.E.next_weapon = function() return 1 end, function() return true end, function() end
        I.E.setint = function(_, k, v) values[k] = v return true end
        I.E.get = function(_, k) return values[k] end
        for _, name in ipairs({ "SetMoveType", "RemoveFlags" }) do PM[name] = function() end end
        PM.GetActiveWeapon, PM.Alive = function() return NULL end, function() return not died end
        PM.IsPlayer, PM.HasGodMode, PM.Armor = function() return true end, function() return false end, function() return 0 end
        hook = { Call = function(event) if event == "DoPlayerDeath" then died = true end end }
        local ply = __lemni_ent(1, 1, "player")
        function SET(h)
            ply:SetHealth(h)
            ply:SetMaxHealth(h)
            assert(values.health == values.maxhealth)
            return values.health
        end
        function BLOW(h, amount)
            ply:SetHealth(h)
            died = false
            local d = DamageInfo()
            d:SetDamage(amount)
            ply:TakeDamageInfo(d)
            return values.health .. (died and " dead" or "")
        end
        "#,
    );
    for (given, kept) in [("math.huge", i32::MIN), ("-math.huge", i32::MIN), ("0 / 0", i32::MIN), ("3e9", i32::MIN), ("-1e10", i32::MIN), ("2147483647", i32::MAX), ("-2147483648", i32::MIN), ("77.9", 77)] {
        assert_eq!(e.run::<i64>(&format!("return SET({given})")), kept as i64, "{given}");
    }
    for (blow, left) in [("math.huge, 10", "2147483638"), ("2147483638, 10", "2147483628"), ("100, 10", "90"), ("5, 10", "0 dead")] {
        assert_eq!(e.run::<String>(&format!("return BLOW({blow})")), left, "{blow}");
    }
}

/// Read on the stock server with one scripted NPC for each of these functions. Only the function takes the health away and
/// decides of the death, and what it returns tells `PostEntityTakeDamage` whether the damage was taken.
#[test]
fn a_scripted_npc_takes_its_damage_itself() {
    let _alone = alone();
    let e = npc_env("scripted_damage");
    e.run::<()>(
        r#"
        local EM, health, blood = __lemni_metas.Entity, 0, 0
        I.E.setint = function(_, k, v) if k == "health" then health = v end return true end
        EM.Health, EM.SetHealth = function() return health end, function(_, h) health = h end
        EM.IsNPC, EM.IsPlayer, EM.IsNextBot = function() return true end, function() return false end, function() return false end
        EM.GetLifeState = function() return LIFE or 0 end
        ErrorNoHalt, ErrorNoHaltWithStack = function() end, function() end
        util.Effect = function(name) if name == "BloodImpact" then blood = blood + 1 end end
        util.Decal = function() end
        hook = { Call = function(event, _, _, _, took) if event == "PostEntityTakeDamage" then TOOK = took end end }
        function TAKES(amount, take)
            health, TOOK = 50, nil
            local st = PUT(NPC, "npc_test", 0, 0, { npc = true, scripted = true })
            I.TABLES[NPC] = { OnTakeDamage = take }
            local d = DamageInfo()
            d:SetDamage(amount)
            NPC:TakeDamageInfo(d)
            return health .. " " .. tostring(TOOK) .. (st.dead and " dead" or "")
        end
        function BLOOD(amount, colour, kind)
            blood = 0
            PUT(NPC, "npc_test", 0, 0, { npc = true, scripted = true, blood = colour })
            I.TABLES[NPC] = {}
            local d = DamageInfo()
            d:SetDamage(amount)
            d:SetDamageType(kind)
            I.E.trace_attack(NPC, d, Vector(1, 0, 0), { HitGroup = 0 })
            return blood
        end
        "#,
    );
    for (take, left) in [
        ("60", "50 false"),
        ("60, function() end", "50 false"),
        ("60, function() return 0 end", "50 false"),
        ("60, function() return 1 end", "50 true"),
        ("60, function() return true end", "50 false"),
        ("60, function() error('broken') end", "50 false"),
        ("60, function(s, d) s:SetHealth(s:Health() - d:GetDamage()) end", "-10 false"),
        ("60, function(s, d) s:SetHealth(s:Health() - d:GetDamage()) return 1 end", "-10 true"),
    ] {
        assert_eq!(e.run::<String>(&format!("return TAKES({take})")), left, "{take}");
    }
    for (blow, blood) in [("10, 0, 2", 1), ("10, -1, 2", 0), ("0.5, 0, 2", 0), ("10, 0, 256", 0)] {
        assert_eq!(e.run::<i64>(&format!("return BLOOD({blow})")), blood, "damage, colour, kind: {blow}");
    }
    // The other NPCs leave one alone once its script says that it is dead.
    assert!(e.run::<bool>("PUT(NPC, 'npc_test', 0, 0, { scripted = true }) return N.alive(NPC)"));
    assert!(!e.run::<bool>("LIFE = 1 return N.alive(NPC)"));
}

/// Read on the stock server: after its spawn a scripted NPC has the health, the group and the blood that its script chose.
#[test]
fn a_scripted_npc_keeps_what_its_script_chose() {
    let _alone = alone();
    let e = env("scripted_spawn", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    for name in ["__lemni_int", "__lemni_metas"] {
        e.rt.lua.globals().set(name, ienv.get::<mlua::Value>(name).unwrap()).unwrap();
    }
    e.run::<()>(
        r#"
        local I, EM, values, next_index = __lemni_int, __lemni_metas.Entity, {}, 300
        IsValid = function(e) return e ~= nil and e ~= NULL end
        I.E.serial = function() return 1 end
        I.E.create = function() next_index, values = next_index + 1, {} return next_index, 1 end
        I.E.setint = function(_, k, v) values[k] = v return true end
        I.E.get = function(_, k) return values[k] end
        EM.IsNPC, EM.IsPlayer, EM.IsNextBot = function() return true end, function() return false end, function() return false end
        EM.GetPos, EM.GetAngles, EM.OBBMaxs = function() return Vector(0, 0, 0) end, function() return Angle(0, 0, 0) end, function() return Vector(13, 13, 72) end
        function SPAWN(initialize)
            scripted_ents = { Get = function(class) return class == "ask_npc" and { Type = "ai", Initialize = initialize } or nil end, IsBasedOn = function() return false end, GetStored = function() end }
            local e = ents.Create("ask_npc")
            e:Spawn()
            return table.concat({ e:Health(), e:GetMaxHealth(), e:GetFlags(), values["prop:m_takedamage"] or 0, e:GetSolidFlags(), e:GetCollisionGroup(), e:GetBloodColor() }, " ")
        end
        "#,
    );
    for (initialize, chosen) in [
        ("function() end", "0 0 147456 2 16 9 -1"),
        ("function(s) s:SetMaxHealth(90) s:SetHealth(30) end", "30 30 147456 2 16 9 -1"),
        ("function(s) s:SetHealth(30) s:SetCollisionGroup(4) s:SetBloodColor(2) end", "30 30 147456 2 16 4 2"),
        ("function(s) s:SetHealth(30) s:SetCollisionGroup(0) s:AddFlags(2048) end", "30 30 149504 2 16 0 -1"),
    ] {
        assert_eq!(e.run::<String>(&format!("return SPAWN({initialize})")), chosen, "{initialize}");
    }
}

/// Read on the stock server: in its Initialize a scripted brush entity already is a hidden zone, which its inputs turn off and on.
#[test]
fn a_scripted_brush_entity_is_born_a_zone() {
    let _alone = alone();
    let e = env("scripted_zone", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    for name in ["__lemni_int", "__lemni_metas"] {
        e.rt.lua.globals().set(name, ienv.get::<mlua::Value>(name).unwrap()).unwrap();
    }
    e.run::<()>(
        r#"
        local I, EM, values, next_index = __lemni_int, __lemni_metas.Entity, {}, 300
        IsValid = function(e) return e ~= nil and e ~= NULL end
        I.E.serial = function() return 1 end
        I.E.create = function() next_index, values = next_index + 1, {} return next_index, 1 end
        I.E.setint = function(_, k, v) values[k] = v return true end
        I.E.get = function(_, k) return values[k] end
        EM.IsNPC, EM.IsPlayer, EM.IsNextBot = function() return false end, function() return false end, function() return false end
        EM.GetPos, EM.GetAngles = function() return Vector(0, 0, 0) end, function() return Angle(0, 0, 0) end
        local parent
        EM.GetParent = function() return parent or NULL end
        function BORN(kind, flags, child, initialize)
            local seen
            local function state(e) return table.concat({ e:GetSolid(), e:GetSolidFlags(), e:GetEffects() }, " ") end
            scripted_ents = { Get = function(class) return class == "ask_zone" and { Type = kind, Initialize = function(s) seen = state(s) if initialize then initialize(s) end end } or nil end, IsBasedOn = function() return false end, GetStored = function() end }
            local e = ents.Create("ask_zone")
            parent = child and e or nil
            if flags then e:SetKeyValue("spawnflags", flags) end
            e:Spawn()
            local out = { seen, state(e) }
            for _, input in ipairs({ "Disable", "Toggle", "Toggle", "Enable" }) do e:Input(input) out[#out + 1] = e:GetSolidFlags() end
            return table.concat(out, ", ")
        end
        "#,
    );
    for (made, states) in [
        ("'brush'", "1 12 32, 1 12 32, 4, 12, 4, 12"),
        ("'brush', 1024", "1 524 32, 1 524 32, 516, 524, 516, 524"),
        ("'brush', nil, true", "6 12 32, 6 12 32, 4, 12, 4, 12"),
        ("'brush', nil, nil, function(s) s:SetSolid(2) s:SetNotSolid(false) end", "1 12 32, 2 8 32, 0, 8, 0, 8"),
        ("'point'", "0 0 0, 0 0 0, 0, 0, 0, 0"),
    ] {
        assert_eq!(e.run::<String>(&format!("return BORN({made})")), states, "{made}");
    }
}

/// Read on the stock server with two hooks that halve the damage, and a bot that tells what it gets. The damage of the caller
/// never changes: an addon gives the same one to several targets.
#[test]
fn a_nextbot_is_told_of_a_blow_before_it_loses_health() {
    let _alone = alone();
    let e = env("nextbot_damage", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    for name in ["__lemni_int", "__lemni_ent", "__lemni_metas"] {
        e.rt.lua.globals().set(name, ienv.get::<mlua::Value>(name).unwrap()).unwrap();
    }
    e.run::<()>(
        r#"
        local I, EM, health, said = __lemni_int, __lemni_metas.Entity, 0, {}
        I.E.serial = function() return 1 end
        I.E.setint = function(_, k, v) if k == "health" then health = v end return true end
        IsValid = function(e) return e ~= nil and e ~= NULL end
        EM.IsNextBot, EM.IsPlayer, EM.Health = function() return true end, function() return false end, function() return health end
        local function say(s) said[#said + 1] = s end
        hook = { Call = function(event, _, _, d, took)
            if event == "EntityTakeDamage" then d:ScaleDamage(SCALE) elseif event == "PostEntityTakeDamage" then say("post " .. d:GetDamage() .. " " .. tostring(took)) end
        end }
        local bot, next_index = nil, 3
        -- A new bot with 100 points takes the same damage `times` times.
        function blows(amount, times, scale, functions)
            SCALE, health, said, next_index = scale, 100, {}, next_index + 1
            bot = __lemni_ent(next_index, 1, "nextbot")
            functions = functions or {}
            I.TABLES[bot] = {
                OnInjured = function(_, d) say("injured " .. health .. " " .. d:GetDamage()) if functions.injured then functions.injured(d, function(v) health = v end) end end,
                OnKilled = function(_, d) say("killed " .. d:GetDamage()) end,
                OnTakeDamage = functions.take,
            }
            local d = DamageInfo()
            d:SetDamage(amount)
            for _ = 1, times do bot:TakeDamageInfo(d) say(health) end
            return table.concat(said, ", ") .. (d:GetDamage() == amount and "" or ", the damage of the caller changed")
        end
        "#,
    );
    for (blows, said) in [
        ("blows(8, 2, 0.5)", "injured 100 4, post 4 true, 96, injured 96 4, post 4 true, 92"),
        ("blows(2.5, 2, 1)", "injured 100 2.5, post 2.5 true, 98, injured 98 2.5, post 2.5 true, 95"),
        ("blows(0.5, 2, 1)", "injured 100 0.5, post 0.5 false, 100, injured 100 0.5, post 0.5 true, 99"),
        ("blows(-10.5, 2, 1)", "injured 100 -10.5, post -10.5 false, 100, injured 100 -10.5, post -10.5 false, 100"),
        ("blows(120, 2, 1)", "injured 100 120, killed 120, post 120 true, -20, injured -20 120, post 120 true, -20"),
        ("blows(8, 1, 1, { injured = function(d) d:SetDamage(200) end })", "injured 100 8, killed 200, post 200 true, -100"),
        // DrGBase kills its bots this way.
        ("blows(8, 1, 1, { injured = function(d, set) set(0) d:ScaleDamage(0) end })", "injured 100 8, killed 0, post 0 false, 0"),
        ("blows(8, 1, 1, { take = function() return 3 end })", "post 8 true, 100"),
        ("blows(8, 1, 1, { take = function() return 0 end })", "post 8 false, 100"),
        ("blows(8, 1, 1, { take = function() return true end })", "injured 100 8, post 8 true, 92"),
    ] {
        assert_eq!(e.run::<String>(&format!("return {blows}")), said, "{blows}");
    }
}

/// On the stock server, an entity that became a body thinks no more: it only waits for its removal.
#[test]
fn an_entity_that_became_a_body_thinks_no_more() {
    let _alone = alone();
    let e = env("corpse_think", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    for name in ["__lemni_int", "__lemni_ent", "__lemni_metas", "__lemni_ent_think"] {
        e.rt.lua.globals().set(name, ienv.get::<mlua::Value>(name).unwrap()).unwrap();
    }
    let thoughts = e.run::<Vec<i64>>(
        r#"
        local I, EM, tick, n = __lemni_int, __lemni_metas.Entity, 100, 0
        I.E.serial = function() return 1 end
        engine.TickCount, CurTime = function() return tick end, function() return tick * engine.TickInterval() end
        IsValid = function(e) return e ~= nil and e ~= NULL end
        EM.IsNextBot, EM.IsWeapon = function() return true end, function() return false end
        local bot = __lemni_ent(4, 1, "nextbot")
        I.SCRIPTED[4], I.TABLES[bot] = bot, { Think = function() n = n + 1 end }
        local function ten()
            n = 0
            for _ = 1, 10 do tick = tick + 1 __lemni_ent_think(CurTime()) end
            return n
        end
        bot:NextThink(CurTime())
        local alive = ten()
        I.E.becomes_corpse(bot)
        return { alive, ten() }
        "#,
    );
    assert_eq!(thoughts, [10, 0]);
}

/// Read on the stock server: nobody hears of the start nor of the end of a contact with a weapon, an item or a scripted trigger, and
/// both sides are touched all along.
#[test]
fn a_silent_contact_is_still_a_touch() {
    let e = npc_env("silent_contact");
    e.rt.lua.globals().set("TOUCH", gmod::ienv(&e.rt.lua).get::<mlua::Value>("__lemni_touch").unwrap()).unwrap();
    let heard = e.run::<Vec<String>>(
        r#"
        local EM, log = __lemni_metas.Entity, {}
        EM.IsWeapon = function() return false end
        for name, e in pairs({ a = A, b = B }) do
            local t = {}
            for _, what in ipairs({ "StartTouch", "Touch", "EndTouch" }) do t[what] = function() log[#log + 1] = name .. " " .. what end end
            I.SCRIPTED[e:EntIndex()], I.TABLES[e] = e, t
        end
        local a, b, out = A:EntIndex(), B:EntIndex(), {}
        for told = 0, 3 do
            log = {}
            TOUCH({ a, b, told }, {}, {}) TOUCH({}, {}, { a, b }) TOUCH({}, { a, b, told }, {})
            out[#out + 1] = table.concat(log, ", ")
        end
        return out
        "#,
    );
    let all = ["a Touch, b Touch", "a StartTouch, a Touch, b Touch, a EndTouch", "b StartTouch, a Touch, b Touch, b EndTouch", "a StartTouch, b StartTouch, a Touch, b Touch, a EndTouch, b EndTouch"];
    assert_eq!(heard, all);
}

/// Read on the stock server: the time given to SetPhysicsAttacker changes nothing.
#[test]
fn who_threw_an_object_answers_for_it_during_five_seconds() {
    let _alone = alone();
    let e = env("thrower", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    for name in ["__lemni_int", "__lemni_ent", "__lemni_metas"] {
        e.rt.lua.globals().set(name, ienv.get::<mlua::Value>(name).unwrap()).unwrap();
    }
    let kept = e.run::<String>(
        r#"
        local E, EM, now = __lemni_int.E, __lemni_metas.Entity, 100
        E.serial = function() return 1 end
        CurTime = function() return now end
        IsValid = function(e) return e ~= nil and e ~= NULL end
        local prop, ply = __lemni_ent(9, 1, "prop_physics"), __lemni_ent(1, 1, "player")
        EM.IsPlayer = function(e) return e == ply end
        local function kept(throw, ...)
            local out = {}
            for _, ask in ipairs({ 0, 1, 4, "default" }) do
                now = 100
                throw(...)
                now = 99.5
                repeat now = now + 0.5 until now > 120 or (ask == "default" and prop:GetPhysicsAttacker() or ask ~= "default" and prop:GetPhysicsAttacker(ask)) ~= ply
                out[#out + 1] = now - 100.5
            end
            return table.concat(out, " ")
        end
        local set = function(t) prop:SetPhysicsAttacker(ply, t) end
        return kept(set) .. ", " .. kept(set, 1) .. ", " .. kept(E.thrown_by, prop, ply)
        "#,
    );
    assert_eq!(kept, "5 6 9 6, 5 6 9 6, 0 1 4 1");
}

/// Without its locomotion, the methods of a nextbot and those of an entity called one another for good.
#[test]
fn a_nextbot_without_locomotion_has_a_velocity() {
    let _alone = alone();
    let e = env("nextbot_loco", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    for name in ["__lemni_int", "__lemni_ent", "__lemni_metas"] {
        e.rt.lua.globals().set(name, ienv.get::<mlua::Value>(name).unwrap()).unwrap();
    }
    let v = e.run::<Vec<f64>>(
        r#"
        local I, EM, n = __lemni_int, __lemni_metas.Entity, 0
        I.E.serial = function() return 1 end
        EM.IsNextBot = function() n = n + 1 if n > 50 then error("it goes round in circles") end return true end
        local e = __lemni_ent(4, 1, "nextbot")
        e:SetVelocity(Vector(1, 2, 3))
        local v = e:GetVelocity()
        return { v.x, v.y, v.z }
        "#,
    );
    assert_eq!(v.len(), 3);
}

/// Read on the stock server: a new model gives its box, times the scale, and nothing else resizes an NPC that has spawned.
#[test]
fn a_new_model_gives_its_box() {
    let _alone = alone();
    let e = env("model_box", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    for name in ["__lemni_int", "__lemni_ent", "__lemni_metas"] {
        e.rt.lua.globals().set(name, ienv.get::<mlua::Value>(name).unwrap()).unwrap();
    }
    e.rt.lua.globals().set("INTERNAL", ienv).unwrap();
    e.run::<()>(
        r#"
        local E, EM, props = __lemni_int.E, __lemni_metas.Entity, {}
        INTERNAL.__lemni_model_info = function(m) return m ~= "" and { mins = { -13, -13, -8 }, maxs = { 13, 13, 72 }, drawmins = { -13, -13, 0 }, drawmaxs = { 13, 13, 72 } } or nil end
        E.serial = function() return 1 end
        E.setvec = function(i, k, x, y, z) props[i .. k] = { x, y, z } return true end
        E.setint, E.setstr = function() return true end, function() return true end
        EM.IsPlayer = function() return false end
        SCALE = 1
        EM.GetModelScale = function() return SCALE end
        function box(e, pre)
            local i = __lemni_int.IDX[e]
            local a, b = props[i .. "prop:m_vecMins" .. (pre or "")], props[i .. "prop:m_vecMaxs" .. (pre or "")]
            return { a[1], a[3], b[1], b[3] }
        end
        PROP, NPC = __lemni_ent(9, 1, "prop_physics"), __lemni_ent(7, 1, "npc_citizen")
        "#,
    );
    let after = |code: &str| e.run::<Vec<f64>>(code);
    assert_eq!(after("PROP:SetModel('a.mdl') return box(PROP)"), [-13.0, -8.0, 13.0, 72.0]);
    assert_eq!(after("SCALE = 2 PROP:SetModel('a.mdl') return box(PROP)"), [-26.0, -16.0, 26.0, 144.0]);
    assert_eq!(after("return box(PROP, 'PreScaled')"), [-13.0, -8.0, 13.0, 72.0]);
    assert_eq!(after("SCALE = 1 PROP:SetCollisionBounds(Vector(-5, -5, -5), Vector(5, 5, 5)) PROP:PhysicsInit(6) return box(PROP)"), [-5.0, -5.0, 5.0, 5.0], "physics keep the box");
    assert_eq!(after("NPC:SetModel('a.mdl') NPC:SetHullSizeNormal() return box(NPC)"), [-13.0, 0.0, 13.0, 72.0], "a new NPC takes its hull");
    assert_eq!(after("NPC:SetModel('a.mdl') NPC:SetHullSizeNormal() return box(NPC)"), [-13.0, -8.0, 13.0, 72.0], "only once");
}

/// Read on the stock server: the solid type, the movement and the solid flags after each function, from 2, 5 and 8.
#[test]
fn physics_leave_the_solid_type_and_movement_of_stock() {
    let _alone = alone();
    let e = env("physics_init", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    for name in ["__lemni_int", "__lemni_ent"] {
        e.rt.lua.globals().set(name, ienv.get::<mlua::Value>(name).unwrap()).unwrap();
    }
    e.run::<()>(
        r#"
        local E, props = __lemni_int.E, {}
        E.serial = function() return 1 end
        E.get = function(_, k) return props[k] end
        E.setvec, E.setnum = function() return true end, function() props.body = "awake" return true end
        E.setstr = function(_, k, v) props[k] = v if k:sub(1, 9) == "physinit_" then props.body = k end return true end
        E.setint = function(_, k, v)
            if k == "physdestroy" then props.body = nil
            elseif k == "phys_sleep" then props.body = "asleep"
            elseif k == "physinit_model" and not MODEL then return false
            elseif k:sub(1, 9) == "physinit_" then props.body = k
            else props[k] = v end
            return true
        end
        local e = __lemni_ent(9, 1, "prop_physics")
        local points = { Vector(-5, -5, -5), Vector(5, -5, -5), Vector(0, 6, -5), Vector(0, 0, 8) }
        function after(solid, model, name, ...)
            MODEL = model
            props["prop:m_nSolidType"], props.movetype, props["prop:m_usSolidFlags"], props.body = solid, 5, 8, "old"
            local a = ...
            if a == "points" then a = points elseif a == "hulls" then a = { points } end
            local ok = e[name](e, a, select(2, ...))
            return string.format("%s %d %d %d %s", ok, props["prop:m_nSolidType"], props.movetype, props["prop:m_usSolidFlags"], props.body)
        end
        function material(...) props.physmat_pending = nil after(6, true, ...) return props.physmat_pending end
        function sent(key, ...) props[key] = nil after(0, true, ...) return props[key] end
        "#,
    );
    let after = |call: &str| e.run::<String>(&format!("return after({call})"));
    assert_eq!(after("0, true, 'PhysicsInit', 6"), "true 6 6 0 asleep");
    assert_eq!(after("0, true, 'PhysicsInit', 2"), "true 2 6 0 asleep", "each solid type gets a body");
    assert_eq!(after("0, true, 'PhysicsInit', 8"), "true 6 6 0 asleep");
    assert_eq!(after("2, true, 'PhysicsInit', 0"), "true 0 5 0 nil");
    assert_eq!(after("2, false, 'PhysicsInit', 6"), "false 2 5 8 old", "a model without physics changes nothing");
    assert_eq!(after("2, false, 'PhysicsInit', 0"), "false 2 5 8 old");
    assert_eq!(after("2, true, 'PhysicsInitStatic', 6"), "true 6 5 8 physinit_static", "a static body keeps the movement");
    assert_eq!(after("2, true, 'PhysicsInitStatic', 0"), "true 0 5 8 nil");
    assert_eq!(after("2, true, 'PhysicsInitShadow', true"), "true 2 5 8 physinit_shadow");
    assert_eq!(after("6, true, 'PhysicsInitShadow', true"), "true 6 5 8 physinit_mshadow");
    assert_eq!(after("0, true, 'PhysicsInitShadow', true"), "false 0 5 8 nil", "nothing solid, no shadow");
    assert_eq!(after("0, true, 'PhysicsInitConvex', 'points'"), "true 0 5 8 asleep", "the addon sets the rest");
    assert_eq!(after("0, true, 'PhysicsInitMultiConvex', 'hulls'"), "true 0 5 8 asleep");
    assert_eq!(after("0, true, 'PhysicsInitConvex', {}"), "false 0 5 8 old");
    assert_eq!(after("0, true, 'PhysicsInitSphere', 9"), "true 6 6 8 asleep");
    assert_eq!(after("0, true, 'PhysicsInitBox', Vector(-7, -8, -9), Vector(10, 11, 12)"), "true 2 6 8 asleep");
    let material = |call: &str| e.run::<Option<String>>(&format!("return material({call})"));
    for call in ["'PhysicsInitSphere', 9", "'PhysicsInitBox', Vector(), Vector(1, 1, 1)", "'PhysicsInitConvex', 'points'", "'PhysicsInitMultiConvex', 'hulls'"] {
        assert_eq!(material(call), None, "{call}");
        assert_eq!(material(&format!("{call}, 'wood'")).as_deref(), Some("wood"), "{call}");
    }
    let sent = |call: &str| e.run::<Option<String>>(&format!("return sent({call})"));
    assert_eq!(sent("'physinit_convex', 'PhysicsInitConvex', 'points'").as_deref(), Some("-5 -5 -5 5 -5 -5 0 6 -5 0 0 8 ;"));
    assert_eq!(sent("'physinit_convex', 'PhysicsInitMultiConvex', { { Vector(1, 2, 3), Vector(4.5, 5, 6) }, { Vector(7, 8, 9), Vector() } }").as_deref(), Some("1 2 3 4.5 5 6 ; 7 8 9 0 0 0 ;"));
    assert_eq!(sent("'physinit_mesh', 'PhysicsFromMesh', { { pos = Vector(1, 2, 3) }, { pos = Vector(4, 5, 6) }, Vector(7, 8, 9), Vector() }").as_deref(), Some("1 2 3 4 5 6 7 8 9 0 0 0 ;"));
}

/// The speeds and the damage are those of the stock server, for `wood_crate001a`.
#[test]
fn a_thrown_crate_hurts_like_stock() {
    let _alone = alone();
    let e = env("thrown_crate", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    for name in ["__lemni_int", "__lemni_ent", "__lemni_metas", "__lemni_npcfx", "__lemni_phys_collide"] {
        e.rt.lua.globals().set(name, ienv.get::<mlua::Value>(name).unwrap()).unwrap();
    }
    e.run::<()>(
        r#"
        local I, EM = __lemni_int, __lemni_metas.Entity
        I.E.serial = function() return 1 end
        IsValid = function(e) return e ~= nil and e ~= NULL end
        game.MaxPlayers = function() return 1 end
        EM.IsPlayer, EM.IsNPC, EM.IsVehicle = function(e) return I.IDX[e] == 1 end, function(e) return I.IDX[e] == 7 end, function() return false end
        EM.Health, EM.GetMoveType, EM.IsWorld = function() return 100 end, function() return 6 end, function() return false end
        EM.GetGroundEntity, EM.GetPhysicsAttacker, EM.GetPhysicsObjectCount = function() return NULL end, function() return NULL end, function() return 1 end
        local PM = __lemni_metas.Player
        PM.Alive, PM.InVehicle, PM.IsPlayer = function() return true end, function() return false end, function() return true end
        EM.GetPhysicsObject = function(e)
            local mass = I.IDX[e] == 7 and WEIGHT or 30
            return { GetMass = function() return mass end, IsMotionEnabled = function() return true end, IsValid = function() return true end }
        end
        EM.TakeDamageInfo = function(_, d) HURT = HURT + d:GetDamage() end
        PM.TakeDamageInfo = EM.TakeDamageInfo
        EM.IsRagdoll, EM.GetPhysicsObjectNum = function(e) return BONE ~= nil and I.IDX[e] == 9 end, function(_, n) return "bone " .. n end
        NPC, CRATE, PLAYER = __lemni_ent(7, 1, "npc_citizen"), __lemni_ent(9, 1, "prop_physics"), __lemni_ent(1, 1, "player")
        __lemni_npcfx.shadows[7] = NPC
        -- The speeds of the crate, then of the character, before and after one blow. The normal goes from the crate to the character.
        function blow(who, crate, crate_after, own, own_after)
            HURT = 0
            local a, b, c, d = crate, own, crate_after, own_after
            __lemni_phys_collide(9, who, 500, 0.1, 0, 0, 0, 0, 0, 1, 0, 0, a[1], a[2], a[3], b[1], b[2], b[3], 0, 0, 0, 0, 0, 0, c[1], c[2], c[3], d[1], d[2], d[3], 0, 0, 0, BONE, 0)
            return HURT
        end
        "#,
    );
    let hurt = |blow: &str| e.run::<f64>(&format!("return blow({blow})"));
    e.run::<()>("WEIGHT = 70");
    assert_eq!(hurt("7, { 500, 0, 0 }, { 343.8, -36.5, -56.6 }, { 0, 0, 0 }, { 66.9, 15.7, 24.3 }"), 0.0, "the first corner");
    assert_eq!(hurt("7, { 343.8, -36.5, -56.6 }, { 125.2, -8.2, -12.8 }, { 66.9, 15.7, 24.3 }, { 160.6, 3.5, 5.5 }"), 5.0, "the second");
    e.run::<()>("WEIGHT = 90");
    assert_eq!(hurt("7, { 700, 0, 0 }, { 178.9, 64.1, -107.5 }, { 0, 0, 0 }, { 173.7, -21.4, 35.8 }"), 10.0);
    assert_eq!(hurt("1, { 400, 0, 0 }, { 220.8, -51.7, 13.1 }, { 0, 0, 0 }, { 63.3, 18.2, -4.6 }"), 5.0, "a player");
    assert_eq!(hurt("1, { 600, 0, 0 }, { 169.2, -26, 117.8 }, { 0, 0, 0 }, { 152, 9.2, -41.6 }"), 50.0, "a player");
    let runs = "{ 0, 0, 0 }, { -300, 0, 0 }, { -900, 0, 0 }, { -400, 0, 0 }";
    assert_eq!(hurt(&format!("7, {runs}")) + hurt(&format!("1, {runs}")), 0.0, "one that runs into it");

    // The chest of a ragdoll: what it loses counts for an NPC and not for a player.
    e.run::<()>("BONE = 1 CRATE:AddCallback('PhysicsCollide', function(_, data) STRUCK = data.PhysObject end)");
    let chest = "{ 881, 0, -62 }, { 203, -110, -115 }, { 0, 0, 0 }, { 179, 29, 14 }";
    assert_eq!((hurt(&format!("1, {chest}")), e.run::<String>("return STRUCK")), (10.0, "bone 1".into()), "a player");
    assert_eq!(hurt(&format!("7, {chest}")), 50.0, "an NPC");

    // A manhack is not hurt by what it flies into, unless somebody threw it, or threw what it meets.
    e.run::<()>(
        r#"
        BONE, WEIGHT = nil, 30
        timer.Simple = function(_, f) f() end
        __lemni_metas.Entity.IsNPC = function(e) return __lemni_int.IDX[e] == 8 end
        __lemni_metas.Entity.GetPhysicsAttacker = function(e) return e == THROWN and PLAYER or NULL end
        HACK = __lemni_ent(8, 1, "npc_manhack")
        __lemni_npcfx.shadows[8] = HACK
        "#,
    );
    let wall = "{ 0, 0, 0 }, { 0, 0, 0 }, { -900, 0, 0 }, { 100, 0, 0 }";
    let crate_ = "{ 900, 0, 0 }, { 200, 0, 0 }, { 0, 0, 0 }, { 500, 0, 0 }";
    let thrown = |what: &str, blow: &str| e.run::<f64>(&format!("THROWN = {what} return blow(8, {blow})"));
    assert_eq!((hurt(&format!("8, {wall}")), hurt(&format!("8, {crate_}"))), (0.0, 0.0), "on its own");
    assert!(thrown("CRATE", crate_) > 0.0, "somebody threw the crate");
    assert_eq!(thrown("HACK", wall), 40.0, "somebody threw the manhack");
}

/// The speeds are those of the stock server: a fifth is left, reflected by the hitbox.
#[test]
fn a_grenade_bounces_on_characters() {
    let _alone = alone();
    let e = env("grenade_bounce", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    for name in ["__lemni_int", "__lemni_ent", "__lemni_metas"] {
        e.rt.lua.globals().set(name, ienv.get::<mlua::Value>(name).unwrap()).unwrap();
    }
    e.run::<()>(
        r#"
        I = __lemni_int
        local EM = __lemni_metas.Entity
        I.E.serial = function() return 1 end
        IsValid = function(e) return e ~= nil and e ~= NULL end
        engine.TickInterval = function() return 0.015 end
        BODY = FAKE({ TakeDamageInfo = function(_, d) HURT = { d:GetDamage(), d:GetDamageType(), d:GetDamageForce().x } end })
        PH = FAKE({ IsAsleep = function() return false end, GetVelocity = function() return VEL end, SetVelocity = function(_, v) VEL = v end, GetMass = function() return 1 end })
        PH.GetAngleVelocity, PH.SetAngleVelocity = function() return Vector(100, 0, 0) end, function(_, v) SPIN = v.x end
        EM.GetPhysicsObject, EM.GetPos = function() return PH end, function() return Vector(-15, 0, 25) end
        EM.GetOwner, EM.GetCollisionGroup = function() return NULL end, function() return 11 end
        G = __lemni_ent(5, 1, "npc_grenade_frag")
        -- `box`: the line crosses its collision box. `physics`: the two groups collide.
        function throw(box, physics, line)
            VEL, HURT, SPIN = Vector(700, 0, 0), nil, nil
            util.TraceHull = function(q) assert(q.endpos.x == -4.5) return { Entity = box and (not q.collisiongroup or physics) and BODY or NULL } end
            util.TraceLine = function() return line or { Entity = NULL } end
            I.grenade_bounces(P, G)
            return { VEL.x, VEL.y, VEL.z }
        end
        HIT = { Entity = BODY, HitNormal = Vector(-0.984, -0.174, 0) }
        INSIDE = { Entity = BODY, StartSolid = true, HitNormal = Vector(0, 0, 0) }
        P = {}
        "#,
    );
    let speed = |call: &str| e.run::<Vec<f64>>(&format!("return throw({call})")).iter().map(|v| v.round() as i64).collect::<Vec<_>>();
    assert_eq!(speed("true, false, HIT"), [-131, -48, 0]);
    assert_eq!(e.run::<(Vec<f64>, f64)>("return HURT, SPIN"), (vec![0.1, 1.0, 700.0], -50.0), "it hurts a little");
    assert_eq!(speed("true, true, HIT"), [700, 0, 0], "physics stops it already");
    assert_eq!(speed("true, false"), [700, 0, 0], "between two hitboxes");
    assert_eq!(speed("false, false, HIT"), [700, 0, 0], "over the box of somebody who crouches");
    assert_eq!((speed("true, false, INSIDE"), speed("true, false, INSIDE")), (vec![-140, 0, 0], vec![700, 0, 0]), "from the inside, it turns back once");
}

/// The numbers are those of the stock server, played with the same entities.
#[test]
fn what_flies_falls_slides_bounces_and_rests() {
    let _alone = alone();
    let e = env("flight", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    let int: mlua::Table = ienv.get("__lemni_int").unwrap();
    let g = e.rt.lua.globals();
    g.set("I", int).unwrap();
    for name in ["__lemni_ent", "__lemni_metas", "__lemni_mapapi"] {
        g.set(name, ienv.get::<mlua::Value>(name).unwrap()).unwrap();
    }
    g.set("tick", ienv.get::<mlua::Value>("__lemni_mapents_tick").unwrap()).unwrap();
    e.run::<()>(
        r#"
        local E, EM = I.E, __lemni_metas.Entity
        local movetype, at, group = {}, {}, {}
        E.serial = function() return 1 end
        IsValid = function(e) return e ~= nil and e ~= NULL and I.IDX[e] ~= 0 end
        E.get = function() end
        E.setnum, E.setvec, E.setstr = function() end, function() end, function() end
        E.setint = function(i, k, v) if k == "movetype" then movetype[i] = v elseif k == "prop:movecollide" then group[i] = v end end
        EM.GetMoveType = function(e) return movetype[I.IDX[e]] or 0 end
        EM.GetMoveCollide = function(e) return group[I.IDX[e]] or 0 end
        EM.GetPos = function(e) return at[e] end
        EM.SetPos = function(e, v) at[e] = v end
        EM.GetAngles, EM.SetAngles = function() return Angle(0, 0, 0) end, function() end
        EM.GetParent, EM.GetOwner = function() return NULL end, function() return NULL end
        EM.IsNPC, EM.IsNextBot = function() return false end, function() return false end
        EM.OBBMins, EM.OBBMaxs = function() return Vector(0, 0, 0) end, function() return Vector(0, 0, 0) end
        EM.GetCollisionGroup = function() return 0 end
        GetConVarNumber = function() return 600 end
        util.GetSurfaceData = function() return { friction = 0.8, elasticity = 0.2 } end
        local world = __lemni_ent(0, 1, "worldspawn")
        game.GetWorld = function() return world end
        util.TraceHull = function(t)
            local a, b = t.start, t.endpos
            if b.z >= 0 then return { Hit = false, Fraction = 1, HitPos = b } end
            local f = a.z / (a.z - b.z)
            return { Hit = true, HitWorld = true, Entity = world, Fraction = f, HitPos = a + (b - a) * f, HitNormal = Vector(0, 0, 1) }
        end
        local n = 4
        function fly(movetype, velocity, collide)
            n = n + 1
            local e = __lemni_ent(n, 1, "thing")
            local count = { start = 0, stay = 0, stop = 0 }
            I.SCRIPTED[n], I.TABLES[e] = true, { StartTouch = function() count.start = count.start + 1 end, Touch = function() count.stay = count.stay + 1 end, EndTouch = function() count.stop = count.stop + 1 end }
            e:SetPos(Vector(0, 0, 50))
            e:SetMoveType(movetype)
            e:SetMoveCollide(collide or 0)
            e:SetLocalVelocity(velocity)
            return e, count
        end
        function run(ticks) for _ = 1, ticks do tick(0, 0.015) end end
        function shown(v) return string.format("%.2f %.2f %.2f", v.x, v.y, v.z) end
        "#,
    );
    let shown = |src: &str| e.run::<Vec<String>>(src);
    assert_eq!(shown("local e = fly(5, Vector(150, 0, 0)) run(11) return { shown(e:GetVelocity()), shown(e:GetPos()) }"), ["150.00 0.00 -99.00", "24.75 0.00 41.83"], "gravity");
    assert_eq!(shown("local e = fly(5, Vector(100, 0, 0)) e:SetGravity(0.5) run(11) return { shown(e:GetVelocity()), shown(e:GetPos()) }"), ["100.00 0.00 -49.50", "16.50 0.00 45.92"], "half gravity");
    assert_eq!(shown("local e = fly(4, Vector(0, 0, 0)) e:SetVelocity(Vector(100, 0, 0)) run(1) return { shown(e:GetVelocity()) }"), ["100.75 0.00 0.00"], "impulse");
    assert_eq!(shown("local e = fly(4, Vector(100, 0, 0)) e:SetAbsVelocity(Vector(0, 80, 0)) run(7) return { shown(e:GetVelocity()) }"), ["100.00 0.00 0.00"], "absolute velocity");
    assert_eq!(shown("local e = fly(8, Vector(0, 0, 0)) e:SetVelocity(Vector(500, 0, 100)) run(1) return { shown(e:GetVelocity()), shown(e:GetPos()) }"), ["503.75 0.00 100.75", "7.56 0.00 51.51"], "noclip");
    // It slides on the floor at 0.8 of its speed and touches it again at every tick.
    assert_eq!(e.run::<(String, i64, i64)>("local e, c = fly(5, Vector(150, 0, 0)) run(60) local x, n = e:GetPos().x, c.start run(10) return shown(e:GetPos() - Vector(x, 0, 0)), c.start - n, c.start - c.stop"), ("18.00 0.00 0.00".into(), 10, 1));
    // It keeps a fifth of its speed at the first bounce, then rests: one last touch, that ends when it is removed.
    assert_eq!(
        e.run::<(String, i64, i64, bool, i64)>(
            r#"local e, c = fly(5, Vector(200, 0, 0), 1) run(30) local v = e:GetVelocity().x run(100)
            local open, ground = c.start - c.stop, e:GetGroundEntity() == game.GetWorld() local rest = shown(e:GetVelocity())
            e:Remove() return rest, math.floor(v + 0.5), open, ground, c.start - c.stop"#
        ),
        ("0.00 0.00 0.00".into(), 40, 1, true, 0)
    );
}

#[test]
fn outputs_of_map_entities_are_told_from_their_keys() {
    let _alone = alone();
    let e = env("outputs", cvar::Registry::new());
    e.rt.lua.globals().set("M", gmod::ienv(&e.rt.lua).get::<mlua::Value>("__lemni_mapapi").unwrap()).unwrap();
    let is_output = |k: &str, v: &str| e.run::<bool>(&format!("return M.looks_output({k:?}, {v:?}) and true or false"));
    assert!(is_output("OnTrigger", "door,Open,,0,-1"));
    assert!(is_output("Position", "sink,Add,1,0.5,1"), "an output does not always start with On");
    assert!(is_output("PlayersInCount", "sink\u{1b}SetValue\u{1b}\u{1b}0\u{1b}-1"));
    assert!(!is_output("origin", "0 0 0"));
    assert!(!is_output("message", "one, two, three"));
}

#[test]
fn a_line_always_asks_for_the_hitboxes_and_a_hull_keeps_its_mask() {
    let _alone = alone();
    let e = env("lines", cvar::Registry::new());
    let int: mlua::Table = gmod::ienv(&e.rt.lua).get("__lemni_int").unwrap();
    e.rt.lua.globals().set("I", int).unwrap();
    let masks: Vec<i64> = e.run(
        r#"
        local E, asked = I.E, {}
        E.trace_fill, E.trace_run = nil, nil
        E.slow_fill = function(...)
            asked[#asked + 1] = (select(13, ...))
            for k = 16, 32 do E.SLOWT[k] = 0 end
            return 1, -1
        end
        local a, b = Vector(0, 0, 0), Vector(100, 0, 0)
        util.TraceLine({ start = a, endpos = b })
        util.TraceLine({ start = a, endpos = b, mask = MASK_SHOT })
        util.TraceHull({ start = a, endpos = b, mins = a, maxs = a, mask = MASK_SOLID })
        util.TraceHull({ start = a, endpos = b, mins = a, maxs = a, mask = MASK_SHOT })
        return asked
        "#,
    );
    let (solid, shot, hitbox) = (0x200_400B, 0x4600_4003, 0x4000_0000);
    assert_eq!(masks, [solid | hitbox, shot, solid, shot]);
}

/// A bullet with a damage of 0, like all those of the NPCs, does the damage of its ammo. The numbers are those of the stock server.
#[test]
fn a_bullet_without_damage_does_the_one_of_its_ammo() {
    let _alone = alone();
    let e = env("ammo_damage", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    let engine: mlua::Table = ienv.get::<mlua::Table>("__lemni_int").unwrap().get("E").unwrap();
    e.rt.lua.globals().set("DAMAGE", engine.get::<mlua::Function>("ammo_damage").unwrap()).unwrap();
    e.run::<()>(
        r#"
        local settings = { sk_plr_dmg_ar2 = 8, sk_npc_dmg_ar2 = 3, sk_plr_dmg_sniper_round = 20, sk_npc_dmg_sniper_round = 100, sk_npc_dmg_helicopter_to_plr = 3, sk_npc_dmg_helicopter = 6, sk_npc_dmg_gunship_to_plr = 3, sk_npc_dmg_gunship = 40 }
        function GetConVarNumber(name) return settings[name] end
        function IsValid(e) return e ~= nil end
        PLAYER, NPC = FAKE({ IsPlayer = function() return true end }), FAKE({ IsPlayer = function() return false end })
        "#,
    );
    for (ammo, attacker, victim, damage) in [
        ("AR2", "NPC", "PLAYER", 3.0),
        ("AR2", "NPC", "NPC", 3.0),
        ("AR2", "NPC", "nil", 3.0),
        ("AR2", "PLAYER", "NPC", 8.0),
        ("CombineCannon", "NPC", "PLAYER", 40.0),
        ("CombineCannon", "PLAYER", "NPC", 3.0),
        ("HelicopterGun", "NPC", "PLAYER", 3.0),
        ("HelicopterGun", "NPC", "NPC", 6.0),
        ("SniperRound", "NPC", "PLAYER", 20.0),
        ("SniperRound", "NPC", "NPC", 100.0),
        ("SniperRound", "PLAYER", "NPC", 20.0),
    ] {
        assert_eq!(e.run::<f64>(&format!("return DAMAGE(game.GetAmmoID('{ammo}'), {attacker}, {victim})")), damage, "{ammo} from {attacker} to {victim}");
    }
}

/// The numbers are those of the stock server.
#[test]
fn a_bullet_has_the_type_and_the_force_of_its_ammo() {
    let _alone = alone();
    let e = env("bullets", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    let g = e.rt.lua.globals();
    g.set("I", ienv.get::<mlua::Table>("__lemni_int").unwrap()).unwrap();
    g.set("__lemni_ent", ienv.get::<mlua::Value>("__lemni_ent").unwrap()).unwrap();
    g.set("shooter", ienv.get::<mlua::Function>("__lemni_ent").unwrap().call::<mlua::Value>((5, 1, "thing")).unwrap()).unwrap();
    e.run::<()>(
        r#"
        local E = I.E
        E.trace_fill, E.trace_run = nil, nil
        E.slow_fill = function() for k = 16, 32 do E.SLOWT[k] = 0 end return 1, -1 end
        IsValid = function(e) return e ~= nil and e ~= NULL end
        GetConVarNumber = function() return 1 end
        shooter.IsPlayer = function() return false end
        function shoot(damage, ammo, damage_type)
            local got
            shooter:FireBullets({ Src = Vector(0, 0, 0), Dir = Vector(1, 0, 0), Damage = damage, AmmoType = ammo, DamageType = damage_type, Callback = function(_, _, d) got = { d:GetDamageType(), d:GetAmmoType() } end })
            return got
        end
        function push(ammo, force, dir, inflictor)
            local got
            shooter:FireBullets({ Src = Vector(0, 0, 0), Dir = dir or Vector(1, 0, 0), AmmoType = ammo, Force = force, Inflictor = inflictor, Callback = function(_, _, d) got = d end })
            local f = got:GetDamageForce()
            return string.format("%.0f %.0f %.0f", f.x, f.y, f.z), got:GetInflictor() == (inflictor or shooter) and got:GetWeapon() == (inflictor or shooter)
        end
        "#,
    );
    const NEVERGIB: i64 = 4096;
    const ALWAYSGIB: i64 = 8192;
    for (bullet, damage_type, ammo) in [
        ("5, 'Pistol'", 2 | NEVERGIB, 3),
        ("16, 'Pistol'", 2 | NEVERGIB, 3),
        ("16.01, 'Pistol'", 2 | ALWAYSGIB, 3),
        ("-5, 'Pistol'", 2 | NEVERGIB, 3),
        ("0, 'Pistol'", 2, 3),
        ("20, 'Buckshot'", 536870914 | ALWAYSGIB, 7),
        ("0, 'AirboatGun'", 33554432, 20),
        ("20, '9mmRound'", 4098 | ALWAYSGIB, 23),
        ("nil, nil", 2 | NEVERGIB, 3),
        ("0, 'none'", 2, 3),
        ("5, 'Pistol', 8", 2 | NEVERGIB, 3),
    ] {
        assert_eq!(e.run::<Vec<i64>>(&format!("return shoot({bullet})")), [damage_type, ammo], "{bullet}");
    }
    for (bullet, force) in [
        ("'Pistol'", "668 0 0"),
        ("'Pistol', 10", "6680 0 0"),
        ("'Pistol', -2", "0 0 0"),
        ("'357'", "10906 0 0"),
        ("nil", "668 0 0"),
        ("'Pistol', 1, Vector(0, -3, 0)", "0 -668 0"),
        ("'Pistol', 1, nil, __lemni_ent(6, 1, 'other')", "668 0 0"),
    ] {
        assert_eq!(e.run::<(String, bool)>(&format!("return push({bullet})")), (force.into(), true), "{bullet}");
    }
}

/// The pellets of a shot that hit the same entity do one damage, their sum. The hooks that scale it still run for each.
#[test]
fn the_pellets_of_a_shot_do_one_damage() {
    let _alone = alone();
    let e = env("pellets", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    let g = e.rt.lua.globals();
    let wrap: mlua::Function = ienv.get("__lemni_ent").unwrap();
    g.set("I", ienv.get::<mlua::Table>("__lemni_int").unwrap()).unwrap();
    for (name, idx) in [("shooter", 5), ("A", 6), ("B", 7)] {
        g.set(name, wrap.call::<mlua::Value>((idx, 1, "thing")).unwrap()).unwrap();
    }
    e.run::<()>(
        r#"
        local E = I.E
        IsValid = function(e) return e ~= nil and e ~= NULL end
        GetConVarNumber = function() return 1 end
        shooter.IsPlayer = function() return false end
        E.serial = function() return 1 end
        local path, shot
        E.trace_fill, E.trace_run = nil, nil
        E.slow_fill = function()
            shot = shot + 1
            for k = 16, 32 do E.SLOWT[k] = 0 end
            E.SLOWT[17] = shot
            return path[shot] and 0.5 or 1, path[shot] and I.IDX[path[shot]] or -1
        end
        E.trace_hooks = function(ent, d) scaled = scaled + 1 if d:GetDamage() == 7 then d:SetDamage(20) end return d:GetDamage() ~= 9 end
        FindMetaTable("Entity").TakeDamageInfo = function(e, d)
            log[#log + 1] = string.format("%s %.0f max %.0f force %.0f at %.0f", e == A and "A" or "B", d:GetDamage(), d:GetMaxDamage(), d:GetDamageForce().x, d:GetDamagePosition().x)
        end
        function shoot(hits, damages)
            path, shot, scaled, log = hits, 0, 0, {}
            local n = 0
            shooter:FireBullets({ Num = 4, Src = Vector(0, 0, 0), Dir = Vector(1, 0, 0), Damage = 5, AmmoType = "Pistol", Callback = function(_, _, d) n = n + 1 d:SetDamage(damages[n]) d:SetMaxDamage(damages[n]) end })
            return scaled .. ": " .. table.concat(log, ", ")
        end
        "#,
    );
    for (shot, damage) in [
        ("{ A, A, A, A }, { 5, 5, 5, 5 }", "4: A 20 max 5 force 2672 at 4"),
        ("{ A, A, B, A }, { 5, 6, 5, 5 }", "4: A 11 max 6 force 1336 at 2, B 5 max 5 force 668 at 3, A 5 max 5 force 668 at 4"),
        ("{ A, nil, nil, A }, { 5, 5, 5, 5 }", "2: A 10 max 5 force 1336 at 4"),
        ("{ A, A }, { 9, 5 }", "2: A 5 max 5 force 668 at 2"),
        ("{}, { 5, 5, 5, 5 }", "0: "),
    ] {
        assert_eq!(e.run::<String>(&format!("return shoot({shot})")), damage, "{shot}");
    }
}

/// The crowbar and the knife of TTT give the two ends of their blow instead of a trace.
#[test]
fn a_blow_between_two_places_hurts() {
    let _alone = alone();
    let e = npc_env("npc_twoplaces");
    let out: String = e.run(
        r#"
        local EM, SEEN = __lemni_metas.Entity, {}
        IsValid = function(e) return e ~= nil and e ~= NULL end
        EM.IsPlayer, EM.IsNPC = function() return true end, function() return false end
        __lemni_metas.NPC.IsPlayer, __lemni_metas.NPC.IsNPC, EM.SetLastHitGroup = EM.IsPlayer, EM.IsNPC, function() end
        EM.TakeDamageInfo = function(_, d) SEEN[#SEEN + 1] = "damage " .. d:GetDamage() end
        hook = { Call = function(ev, _, ply, a, dir, tr)
            if ev == "PlayerTraceAttack" then SEEN[#SEEN + 1] = string.format("dir %g %g %g, %s, %s, %g, ends at %g", dir.x, dir.y, dir.z, tr.Hit and "hit" or "no hit", tr.Entity == NULL and "nobody" or "somebody", tr.Fraction, tr.HitPos.x) end
        end }
        local d = DamageInfo() d:SetDamage(20)
        NPC:DispatchTraceAttack(d, Vector(100, 0, 45), Vector(-100, 0, 45))
        NPC:DispatchTraceAttack(d, {})
        for _, bad in ipairs({ { Vector(1, 2, 3) }, { 5 }, { Vector(1, 2, 3), {} } }) do assert(not pcall(NPC.DispatchTraceAttack, NPC, d, unpack(bad))) end
        return table.concat(SEEN, "; ")
        "#,
    );
    assert_eq!(out, "dir -1 0 0, no hit, nobody, 1, ends at -100; damage 20; dir 0 0 0, hit, nobody, 0, ends at 0; damage 20");
}

/// The numbers are those of the stock server, for an attacker 200 units away.
#[test]
fn damage_pushes_a_player_away_from_the_inflictor() {
    let _alone = alone();
    let e = env("push", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    let g = e.rt.lua.globals();
    g.set("I", ienv.get::<mlua::Table>("__lemni_int").unwrap()).unwrap();
    e.run::<()>(
        r#"
        IsValid = function(e) return e ~= nil and e ~= NULL end
        function thing(center)
            return FAKE({ WorldSpaceCenter = function() return center end, GetSolidFlags = function() return flags or 0 end })
        end
        world = thing(Vector(0, 0, 0))
        game.GetWorld = function() return world end
        function hit(damage, height, move, inflictor)
            local ply, got = thing(Vector(0, 0, height / 2)), "none"
            ply.OBBMins, ply.OBBMaxs = function() return Vector(-16, -16, 0) end, function() return Vector(16, 16, height) end
            ply.GetMoveType = function() return move or 2 end
            ply.GetVelocity = function() return Vector(0, 1, 0) end
            ply.SetLocalVelocity = function(_, v) got = string.format("%.1f %.1f %.1f", v.x, v.y, v.z) end
            local from = inflictor or thing(Vector(-200, 0, 36))
            I.E.push_player(ply, { GetInflictor = function() return from end }, from, damage)
            return got
        end
        "#,
    );
    for (hit, velocity) in [
        ("hit(10, 72)", "49.9 1.0 2.5"),
        ("hit(500, 72)", "998.8 1.0 49.9"),
        ("hit(10, 36)", "99.9 1.0 -4.0"),
        ("hit(60, 72, 2, thing(Vector(0, 0, -100)))", "0.0 1.0 250.0"),
        ("hit(10, 72, 8)", "none"),
        ("hit(10, 72, 2, NULL)", "none"),
        ("hit(10, 72, 2, world)", "0.0 1.0 50.0"),
    ] {
        assert_eq!(e.run::<String>(&format!("return {hit}")), velocity, "{hit}");
    }
    assert_eq!(e.run::<String>("flags = 8 return hit(10, 72)"), "none", "a trigger pushes nobody");
}

#[test]
fn a_trace_attack_runs_the_hooks_of_stock_in_order() {
    let _alone = alone();
    let e = env("traceattack", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    let g = e.rt.lua.globals();
    g.set("I", ienv.get::<mlua::Table>("__lemni_int").unwrap()).unwrap();
    e.run::<()>(
        r#"
        IsValid = function(e) return e ~= nil and e ~= NULL end
        function GetConVar() end
        function attack(kind, group, answers)
            local seen, setint = {}, I.E.setint
            local ent = FAKE({ IsPlayer = function() return kind == "player" end, IsNPC = function() return kind:sub(1, 3) == "npc" end, GetClass = function() return kind end })
            ent.SetLastHitGroup = function(_, g) seen[#seen + 1] = "last " .. g end
            ent.TakeDamageInfo = function(_, d) seen[#seen + 1] = "damage " .. d:GetDamage() .. " max " .. d:GetMaxDamage() end
            if kind == "scripted" then I.TABLES[ent] = { OnTraceAttack = function(_, d) seen[#seen + 1] = "OnTraceAttack" d:ScaleDamage(0.5) return true end } end
            hook = { Call = function(ev, _, a, b, c)
                seen[#seen + 1] = ev
                local d = ev == "PlayerTraceAttack" and b or c
                if ev ~= "PlayerTraceAttack" and answers.scale then d:ScaleDamage(answers.scale) end
                return answers[ev]
            end }
            local d = DamageInfo()
            d:SetDamage(10)
            d:SetDamageType(answers.type or 0)
            I.E.setint = function() end
            I.E.trace_attack(ent, d, Vector(1, 0, 0), { HitGroup = group })
            I.E.setint = setint
            return table.concat(seen, ", ")
        end
        "#,
    );
    for (attack, seen) in [
        ("attack('player', 1, {})", "PlayerTraceAttack, last 1, ScalePlayerDamage, damage 10 max 10"),
        ("attack('player', 0, { scale = 0.5 })", "PlayerTraceAttack, last 0, ScalePlayerDamage, damage 5 max 5"),
        ("attack('player', 0, { scale = 0 })", "PlayerTraceAttack, last 0, ScalePlayerDamage, damage 0 max 0"),
        ("attack('player', 2, { PlayerTraceAttack = true })", "PlayerTraceAttack"),
        ("attack('player', 2, { ScalePlayerDamage = true })", "PlayerTraceAttack, last 2, ScalePlayerDamage"),
        ("attack('npc', 0, { scale = 2, ScaleNPCDamage = true })", "ScaleNPCDamage, damage 20 max 20"),
        ("attack('npc_helicopter', 0, { type = 64 })", ""),
        ("attack('npc_helicopter', 0, { type = 33554432 })", "ScaleNPCDamage, damage 10 max 10"),
        ("attack('npc_combinegunship', 0, { type = 2 })", ""),
        ("attack('npc_combinegunship', 0, { type = 64 })", "ScaleNPCDamage, damage 10 max 10"),
        ("attack('npc_strider', 2, { type = 2 })", "ScaleNPCDamage, damage 0.01 max 0.01"),
        ("attack('npc_strider', 1, { type = 2 })", "ScaleNPCDamage, damage 10 max 10"),
        ("attack('npc_hunter', 0, { type = 536870914 })", "ScaleNPCDamage, damage 5 max 5"),
        ("attack('npc_hunter', 0, { type = 2 })", "ScaleNPCDamage, damage 6 max 6"),
        ("attack('npc_antlionguard', 0, { type = 2 })", "ScaleNPCDamage, damage 2.5 max 2.5"),
        ("attack('npc_antlionguard', 0, { type = 128 })", "ScaleNPCDamage, damage 10 max 10"),
        ("attack('npc_zombie', 2, { type = 536870914 })", "ScaleNPCDamage, damage 6.25 max 6.25"),
        ("attack('npc_vortigaunt', 2, { type = 2 })", "ScaleNPCDamage, damage 5 max 5"),
        ("attack('npc_vortigaunt', 10, { type = 2 })", "ScaleNPCDamage, damage 0.01 max 0.01"),
        ("attack('npc_vortigaunt', 10, { type = 64 })", "ScaleNPCDamage, damage 10 max 10"),
        ("attack('scripted', 0, {})", "OnTraceAttack, damage 5 max 5"),
        ("attack('prop', 0, {})", "damage 10 max 10"),
    ] {
        assert_eq!(e.run::<String>(&format!("return {attack}")), seen, "{attack}");
    }
}

/// A scripted weapon on the ground has no OnTakeDamage: the damage must not raise an error, which cut explosions short.
/// The error of a function of an addon names the addon and tells the calls that led to it.
#[test]
fn damage_to_a_scripted_entity_reports_its_errors() {
    let _alone = alone();
    let printed = Arc::new(Mutex::new(String::new()));
    let sink = printed.clone();
    let e = env_printing("scripted_damage", cvar::Registry::new(), Arc::new(vfs::Vfs::new()), Arc::new(move |s: &str| sink.lock().unwrap().push_str(s)));
    let g = e.rt.lua.globals();
    let ienv = gmod::ienv(&e.rt.lua);
    g.set("I", ienv.get::<mlua::Value>("__lemni_int").unwrap()).unwrap();
    let wrap: mlua::Function = ienv.get("__lemni_ent").unwrap();
    g.set("ENTITY", wrap.call::<mlua::Value>((5, 1, "test_weapon")).unwrap()).unwrap();
    e.run::<()>(
        r#"
        I.E.serial = function() return 1 end
        hook = { Call = function() end }
        function IsValid(e) return e ~= nil and e ~= NULL end
        I.SCRIPTED[ENTITY:EntIndex()], I.TABLES[ENTITY] = ENTITY, {}
        function HURT() local d = DamageInfo() d:SetDamage(10) ENTITY:TakeDamageInfo(d) end
        HURT()
        "#,
    );
    assert_eq!(*printed.lock().unwrap(), "");
    let addon = "local function deeper(t) return t.missing.field end\nI.TABLES[ENTITY].OnTakeDamage = function(self, dmg) deeper(self:GetTable()) end";
    e.rt.lua.load(addon).set_name("@addons/my_addon/lua/entities/test_weapon.lua").exec().unwrap();
    e.run::<()>("HURT()");
    let printed = printed.lock().unwrap();
    for part in ["[my_addon] addons/my_addon/lua/entities/test_weapon.lua:1: attempt to index field 'missing' (a nil value)", "\n  1. deeper - addons/my_addon/lua/entities/test_weapon.lua:1\n", " - addons/my_addon/lua/entities/test_weapon.lua:2\n    3. TakeDamageInfo - [C]:-1\n"] {
        assert!(printed.contains(part), "{part:?} is not in {printed:?}");
    }
}

/// Rust code makes Lua strings and tables while it holds the lock of the game. A `__gc` that runs at that moment and
/// asks for the lock, as the one of the paths of NextBots does, stopped the server for good.
#[test]
fn a_finalizer_never_runs_inside_a_rust_function() {
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
    static INSIDE: AtomicU32 = AtomicU32::new(0);
    static WRONG: AtomicU32 = AtomicU32::new(0);
    static RUN: AtomicU32 = AtomicU32::new(0);
    let lua = unsafe { mlua::Lua::unsafe_new() };
    let g = lua.globals();
    g.set("finalized", lua.create_function(|_, ()| {
        RUN.fetch_add(1, Relaxed);
        WRONG.fetch_add(INSIDE.load(Relaxed), Relaxed);
        Ok(())
    }).unwrap()).unwrap();
    g.set("rust_allocates", lua.create_function(|lua, n: u32| {
        INSIDE.store(1, Relaxed);
        for i in 0..n {
            lua.create_table()?.set(1, lua.create_string(format!("some text of the server {i}"))?)?;
        }
        // A binary module may ask for a step of the collector: it must come to an end.
        lua.gc_step()?;
        INSIDE.store(0, Relaxed);
        Ok(())
    }).unwrap()).unwrap();
    lua.load(
        r#"
        local function garbage(n) for i = 1, n do getmetatable(newproxy(true)).__gc = function() finalized() end end end
        for round = 1, 30 do garbage(300) rust_allocates(20000) end
        "#,
    )
    .exec()
    .unwrap();
    assert_eq!(WRONG.load(Relaxed), 0, "finalizers that ran inside a Rust function");
    assert!(RUN.load(Relaxed) > 5000, "and they do run: {}", RUN.load(Relaxed));
    let before = RUN.load(Relaxed);
    lua.load("collectgarbage() collectgarbage()").exec().unwrap();
    assert_eq!(RUN.load(Relaxed), 9000, "all of them after a full collection, {before} before");
}

/// Our scripts keep what they know of an entity in tables with weak keys, and that often holds the entity itself. In
/// LuaJIT, such an entry stayed for good, with everything about the player or the prop: here, it goes with its key.
#[test]
fn a_weak_entry_that_refers_to_its_own_key_is_collected() {
    let lua = unsafe { mlua::Lua::unsafe_new() };
    lua.load(
        r#"
        local function weak() return setmetatable({}, { __mode = "k" }) end
        local function size(t) local n = 0 for _ in pairs(t) do n = n + 1 end return n end
        local function clean() collectgarbage() collectgarbage() collectgarbage() end
        local A, B, C = weak(), weak(), weak()
        local kept = {}
        for i = 1, 300 do
            local e, f = newproxy(true), {}
            A[e] = { ply = e, i = i }          -- to itself
            B[e], C[f] = { f }, { e }          -- to each other, through two tables
            if i % 100 == 0 then kept[#kept + 1] = e end
        end
        clean()
        assert(size(A) == 3 and size(B) == 3 and size(C) == 3, size(A) .. " " .. size(B) .. " " .. size(C))
        for i, e in ipairs(kept) do assert(A[e].i == i * 100 and C[B[e][1]][1] == e) end

        -- A key that only the value of another key holds: a chain, in both orders of creation.
        local chain, first, last = weak(), {}, {}
        local k = first for i = 1, 2000 do local n = {} chain[k] = n k = n end
        local j = last for i = 1, 2000 do local n = {} chain[n] = j j = n end
        clean()
        assert(size(chain) == 2000 + 2000, size(chain))
        first, j, k = nil clean()
        assert(size(chain) == 0, size(chain))

        -- A finalizer still finds what belongs to its object.
        local D, seen = weak(), 0
        for i = 1, 50 do local p = newproxy(true) D[p] = { id = i, me = p } getmetatable(p).__gc = function(o) seen = seen + D[o].id end end
        clean()
        assert(seen == 1275 and size(D) == 0, seen .. " " .. size(D))

        -- While the program runs, no value is lost: a step of the collector at every store.
        local E, alive = weak(), {}
        for i = 1, 20000 do
            local key = {}
            E[key] = { i }
            alive[i % 50 + 1] = key
            for _, a in ipairs(alive) do assert(type(E[a][1]) == "number") end
        end
        assert(size(E) < 20000)
        "#,
    )
    .exec()
    .unwrap();
}

/// A tick compiles no more than its share of the hot code; the rest stays interpreted until a later one, unless this tick lasts.
#[test]
fn a_tick_compiles_no_more_than_its_share() {
    static SECONDS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    extern "C" fn clock() -> f64 {
        SECONDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) as f64
    }
    let lua = unsafe { mlua::Lua::unsafe_new() };
    lua.load(
        "collectgarbage('stop') -- A trace goes away with its function.
        local info = require('jit.util').traceinfo
        function traces_after(loops)
            for _ = 1, loops do assert(loadstring('local s = 0 for i = 1, 100 do s = s + i end return s')() == 5050) end
            local n = 0
            while info(n + 1) do n = n + 1 end
            return n
        end",
    )
    .exec()
    .unwrap();
    let tick = |budget: f64, loops: u32| {
        unsafe { lua.exec_raw::<()>((), |l| gmod::native::lj::lua_lemni_jitbudget(l as _, budget, clock)) }.unwrap();
        lua.load(format!("return traces_after({loops})")).eval::<u32>().unwrap()
    };
    // Each trace takes a second of this clock, and so does each question about the time left.
    assert_eq!([tick(1.0, 4), tick(2.5, 4), tick(100.0, 4)], [1, 4, 8]);
    let more = tick(1.0, 300) - 8;
    assert!((100..300).contains(&more), "{more} traces in a long tick");
}

/// Read on the stock server.
#[test]
fn key_values_are_read_and_written_as_on_stock() {
    let _alone = alone();
    let e = env("kv", cvar::Registry::new());
    e.run::<()>(
        r##"
        local function show(v)
            if type(v) ~= "table" then return (isnumber(v) and "#" or "") .. tostring(v) end
            local r = {}
            for k, x in pairs(v) do r[#r + 1] = tostring(k) .. "=" .. show(x) end
            table.sort(r)
            return "{" .. table.concat(r, " ") .. "}"
        end
        for text, want in pairs({
            -- A Steam ID keeps its digits, a number in base 16 stays a text, and four digits are kept after the point.
            ['a 76561198000000000 b 0x10 c 1.5 d 99999999999 e " 7" f -0 g 2147483647 h "7 "'] = "{a=76561198000000000 b=0x10 c=#1.5 d=99999999999 e=#7 f=#0 g=#2147483647 h=7 }",
            ["a 0.00005 b -7.77777"] = "{a=#0 b=#-7.7777996063232}",
            -- Conditions, with and without quotes.
            ["a b [$WIN32] c d [$X360] e [$X360] { f g } h [!$X360] { i j }"] = "{a=b h={i=j}}",
            ['a "[b]" c d'] = "{a=[b] c=d}",
            ["a b [ $FOO || $WIN32&&!$X360 ] c d [] e f [!!$WIN32]"] = "{a=b}",
            -- Equal signs, a name without a value, an empty name.
            ["a = b c=d e={f=g}"] = "{a=b c=d e={f=g}}",
            ["a == b"] = "{a== b={}}",
            ["a b c"] = "{a=b c={}}",
            ['a b "" c d e'] = "{a=b}",
        }) do
            local got = show(util.KeyValuesToTable("x{ " .. text .. " }"))
            assert(got == want, text .. ": " .. got)
        end
        assert(show(util.KeyValuesToTable("#include foo x [$WIN32] { a b }")) == "{a=b}")
        assert(show(util.KeyValuesToTablePreserveOrder("x{ a 1 a 1.5 a 76561198000000000 }")) == "{1={Key=a Value=#1} 2={Key=a Value=#1.5} 3={Key=a Value=76561198000000000}}")
        for want, t in pairs({
            [""] = { a = true, b = "", c = {}, d = Vector(1, 2, 3), e = print, [true] = 1, [""] = 1 },
            ['\t"a"\n\t{\n\t}\n'] = { a = { b = true } },
            ['\t"1.5"\t\t"2"\n'] = { [1.5] = 2 },
            ['\t"a\\"b"\t\t"c\\"d\\e"\n'] = { ['a"b'] = 'c"d\\e' },
            ['\t"a"\n\t{\n\t\t"b"\t\t"c"\n\t}\n'] = { a = { b = "c" } },
        }) do
            local got = util.TableToKeyValues(t, "x")
            assert(got == '"x"\n{\n' .. want .. "}\n", got)
        end
        assert(select(2, util.TableToKeyValues({ A = 1, a = 2 }):gsub('"1"', "")) + select(2, util.TableToKeyValues({ A = 1, a = 2 }):gsub('"2"', "")) == 1)
        "##,
    );
}

/// Read on the stock server.
#[test]
fn small_library_functions_follow_stock() {
    let _alone = alone();
    let e = env("small", cvar::Registry::new());
    e.run::<()>(
        r#"
        for text, want in pairs({ MQ = "1", ["MTI="] = "12", ["MTIz NA==\n"] = "1234", ["MT!Iz"] = "1", ["MTI=Mw"] = "12", M = "", ["=MTI"] = "", abcdefg = "i\183\29y\248" }) do
            assert(util.Base64Decode(text) == want, text)
        end
        for id, want in pairs({ [" 7 "] = "1:3", ["5 apples"] = "1:2", ["-5"] = "1:2147483645", x = "0:0", ["0x10"] = "0:0", ["+8"] = "0:4", ["76561197960265739"] = "1:5", ["99999999999999999999"] = "1:2147483647" }) do
            assert(util.SteamIDFrom64(id) == "STEAM_0:" .. want, id)
        end
        for id, want in pairs({ ["STEAM_1:1:2"] = "76561197960265733", ["steam_0:5:2"] = "76561197960265737", ["a:1:2"] = "0", [" STEAM_0:1:2"] = "0", ["STEAM_0:1:-2"] = "76561202255233021", ["STEAM_0:1:2x"] = "0" }) do
            assert(util.SteamIDTo64(id) == want, id)
        end
        for from, to in pairs({ [180] = 180, [-180] = -180, [540] = 180, [-540] = -180, [-900] = -180, [360] = 0, [181] = -179, [-181] = 179 }) do
            local a = Angle(from, 0, 0)
            a:Normalize()
            assert(a.p == to, from .. ": " .. a.p)
        end
        local function near(want, ...)
            for i, v in ipairs({ ... }) do assert(v == want[i], i .. ": " .. string.format("%.17g", v)) end
        end
        near({ 20, 0.74901962280273438, 0.78431379795074463 }, ColorToHSV({ r = 200, g = 100, b = 50 }))
        near({ 210, 0.66666668653488159, 0.11764706671237946 }, ColorToHSV({ r = 10.9, g = 20.9, b = 30.9 }))
        near({ 0, 0, 1 }, ColorToHSV({ r = "5" }))
        near({ 0, 0, 0 }, ColorToHSV({ r = 0, g = 0, b = 0 }))
        near({ 180, 0.9960784912109375, 0.50196081399917603 }, ColorToHSL({ r = 1 }))
        near({ 60, 0.0039215688593685627, 0.5 }, ColorToHSL({ r = 128, g = 128, b = 127 }))
        assert(util.SharedRandom("a", 0, 1, 4294967297) == util.SharedRandom("a", 0, 1, -2147483648))
        assert(util.SharedRandom("a", 0, 1, 0 / 0) == util.SharedRandom("a", 0, 1, -2147483648))
        local up, down, zero = Vector(0, 0, 1), Vector(0, 0, -1), Vector(0, 0, 0)
        assert(util.IntersectRayWithPlane(zero, down, zero, up) == nil and util.IntersectRayWithPlane(up, down, zero, up) == zero)
        local t = { 1, 2, 3 }
        assert(table.insert(t, 2.5, "a") == 2 and table.insert(t, "3", "b") == 3 and table.concat(t, ",") == "1,a,b,2,3")
        "#,
    );
}

/// Our Lua and the engine share one table of functions. A function of ours that takes the name of one of the engine replaces it
/// without a word: kicking a player once pushed an NPC.
#[test]
fn no_library_takes_the_name_of_an_engine_function() {
    // These call the function that they replace.
    const WRAPPED: &[&str] = &["effect", "get", "list", "pvs", "setbool", "setint", "setnum", "setvec", "sound", "trace_n"];
    fn files(dir: &std::path::Path, ext: &str, out: &mut Vec<String>) {
        for f in std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()) {
            if f.is_dir() {
                files(&f, ext, out);
            } else if f.extension().is_some_and(|x| x == ext) {
                out.push(String::from_utf8_lossy(&std::fs::read(&f).unwrap()).into_owned());
            }
        }
    }
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let (mut rust, mut lua) = (Vec::new(), Vec::new());
    files(&src, "rs", &mut rust);
    files(&src, "lua", &mut lua);
    let word = |s: &str| s.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').next().unwrap_or("").to_string();
    let engine: std::collections::HashSet<String> = rust.iter().flat_map(|s| s.split("e.set(").skip(1)).filter_map(|s| s.trim_start().strip_prefix('"').map(word)).collect();
    assert!(engine.contains("kick") && engine.contains("remove"));
    for text in &lua {
        for line in text.lines() {
            for (at, _) in line.match_indices("E.").filter(|(at, _)| !line[..*at].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_')) {
                let name = word(&line[at + 2..]);
                let (before, after) = (line[..at].trim_end().trim_end_matches("__lemni_int."), line[at + 2 + name.len()..].trim_start());
                let given = before.ends_with("function") || after.starts_with('=') && !after.starts_with("==") && !before.ends_with("local");
                assert!(!given || !engine.contains(&name) || WRAPPED.contains(&name.as_str()), "{line}");
            }
        }
    }
}

/// The order in which a weapon, its owner and the hooks learn what happens, recorded on the stock server.
#[test]
fn the_events_of_a_weapon_come_in_the_order_of_stock() {
    let _alone = alone();
    let e = env("weapon_events", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    for name in ["__lemni_int", "__lemni_player_gone"] {
        e.rt.lua.globals().set(name, ienv.get::<mlua::Value>(name).unwrap()).unwrap();
    }
    e.run::<()>(
        r#"
        local I, E, seen, active = __lemni_int, __lemni_int.E, {}, NULL
        owner = NULL
        IsValid = function(e) return e ~= nil and e ~= NULL end
        function told(event) seen[#seen + 1] = event .. (owner == ply and " held" or " free") end
        function events() local s = table.concat(seen, ", ") seen = {} return s end
        ply = FAKE({ IsPlayer = function() return true end, GetActiveWeapon = function() return active end })
        gun = FAKE({ IsPlayer = function() return false end, IsWeapon = function() return true end, GetOwner = function() return owner end, Clip1 = function() return 3 end, Clip2 = function() return -1 end })
        gun.SetPos, gun.SetAngles, gun.GetPhysicsObject = function() end, function() end, function() return NULL end
        gun.SetClip1 = function(_, n) told("magazine " .. n) end
        for i, e in pairs({ [1] = ply, [300] = gun }) do I.IDX[e], I.SERIAL[e], I.TABLES[e] = i, 1, {} end
        I.SCRIPTED[300] = gun
        for _, name in ipairs({ "OwnerChanged", "Equip", "OnDrop", "Holster", "OnRemove" }) do I.TABLES[gun][name] = function(_, who) told(name .. (who == ply and " by" or "")) end end
        hook = { Call = function(event) told(event) end }
        E.SERP, E.serial = nil, function() return 1 end
        E.weapon_falls = function() told("falls") end
        E.setint = function(_, key, v)
            if key == "give" then owner, active = ply, gun elseif key == "activeweapon" and v == -1 then active = NULL end
            return true
        end
        "#,
    );
    ienv.set("__lemni_mark_dropped_weapon", e.rt.lua.load("return function() end").eval::<mlua::Function>().unwrap()).unwrap();
    ienv.set("__lemni_should_autoswitch", e.rt.lua.load("return function() return false end").eval::<mlua::Function>().unwrap()).unwrap();
    for (what, seen) in [
        ("__lemni_int.E.take_weapon(ply, gun)", "WeaponEquip free, OwnerChanged held, Equip by held"),
        ("owner = NULL __lemni_int.E.take_weapon(ply, gun, true)", "WeaponEquip free, OwnerChanged held, Equip by held, magazine 0 held"),
        ("owner = NULL __lemni_int.E.drop_weapon(gun, ply, Vector(), Angle(), Vector(), 1)", "falls free, OwnerChanged free, PlayerDroppedWeapon free, OnDrop by free"),
        ("owner = ply __lemni_player_gone(ply, { ply, gun })", "Holster held, EntityRemoved held, OnRemove held, EntityRemoved held"),
    ] {
        assert_eq!(e.run::<String>(&format!("{what} return events()")), seen, "{what}");
    }
}

/// The motors of the Motor and Wheel tools, and keep upright, have no name to find their object by: Lua gives them its
/// physics object. They found nothing, so wheels never turned.
#[test]
fn forces_act_on_the_object_that_lua_gives() {
    let _alone = alone();
    let e = npc_env("lua_forces");
    let wrap: mlua::Function = gmod::ienv(&e.rt.lua).get("__lemni_ent").unwrap();
    e.rt.lua.globals().set("WRAP", wrap).unwrap();
    e.run::<()>(
        r#"
        local M, EM, PM = __lemni_mapapi_test, __lemni_metas.Entity, __lemni_metas.PhysObj
        I.E.c_physvalid = function() return 1 end
        EM.WorldToLocal, PM.WorldToLocalVector = function(_, v) return v end, function(_, v) return v end
        local spin
        PM.AddAngleVelocity = function(_, v) spin = spin + v.z end
        local wheel = B:GetPhysicsObject()
        local function make(idx, class, kv)
            local c = WRAP(idx, 1, class)
            local s, def = I.state(c), M.MC[class]
            c:SetPhysConstraintObjects(wheel, wheel)
            def.init(c, s, kv)
            def.activate(c, s, kv)
            return c, s, def
        end
        local motor, s, def = make(300, "phys_torque", { force = "500", axis = "0 0 10" })
        -- What the wheel tool does with its motor, then one second.
        function DRIVE(scale)
            spin = 0
            def.input.scale(motor, s, scale)
            def.input.activate(motor, s)
            for _ = 1, 100 do if M.CONT[motor] then def.cont(motor, s, 0, 0.01) end end
            return spin
        end
        function UPRIGHT() local c = make(301, "phys_keepupright", { angularlimit = "5" }) return M.CONT[c] == true end
        "#,
    );
    for (scale, want) in [("0", 0.0), ("1", 500.0), ("-0.5", -250.0), ("0", 0.0)] {
        let spin = e.run::<f64>(&format!("return DRIVE('{scale}')"));
        assert!((spin - want).abs() < 0.1, "scale {scale}: {spin}");
    }
    assert!(e.run::<bool>("return UPRIGHT()"), "keep upright has its object");
}

/// TTT and DarkRP drop the weapon of a dead player in `DoPlayerDeath`. It stays on the ground, and only what the player
/// still holds then goes with them.
#[test]
fn a_weapon_dropped_by_the_hook_of_a_death_stays() {
    let _alone = alone();
    let e = env("dropped_at_death", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    for name in ["__lemni_int", "__lemni_ent", "__lemni_metas"] {
        e.rt.lua.globals().set(name, ienv.get::<mlua::Value>(name).unwrap()).unwrap();
    }
    e.run::<()>(
        r#"
        local I, PM = __lemni_int, __lemni_metas.Player
        local E, active, gone = I.E, NULL, {}
        IsValid = function(e) return e ~= nil and e ~= NULL end
        E.serial, E.setint, E.alive_i = function() return 1 end, function() return true end, function() return true end
        E.next_weapon = function() end
        E.util_remove = function(e) gone[#gone + 1] = e:GetClass() end
        local ply = __lemni_ent(1, 1, "player")
        local gun, knife = __lemni_ent(300, 1, "gun"), __lemni_ent(301, 1, "knife")
        for _, name in ipairs({ "SetMoveType", "RemoveFlags" }) do PM[name] = function() end end
        PM.GetActiveWeapon, PM.Health, PM.Alive = function() return active end, function() return 0 end, function() return false end
        PM.IsPlayer, PM.HasGodMode, PM.Armor = function() return true end, function() return false end, function() return 0 end
        function DIE(next)
            active, gone = gun, {}
            hook = { Call = function(event) if event == "DoPlayerDeath" and next then active = next == "knife" and knife or NULL end end }
            local d = DamageInfo()
            d:SetDamage(100)
            ply:TakeDamageInfo(d)
            return table.concat(gone, " ")
        end
        "#,
    );
    for (next, gone) in [("nil", "gun"), ("'nothing'", ""), ("'knife'", "knife")] {
        assert_eq!(e.run::<String>(&format!("return DIE({next})")), gone, "in hand after the hook: {next}");
    }
}

/// Recorded on the stock server: with a callback, `game.CleanUpMap` only notes what to do. The cleanup comes after the
/// timers, and the calls made in the meantime do not count.
#[test]
fn a_cleanup_with_a_callback_waits_for_the_end_of_the_timers() {
    let _alone = alone();
    let e = env("cleanup_later", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    e.run::<()>(
        r#"
        local seen = {}
        function told(event) seen[#seen + 1] = event end
        function events() local s = table.concat(seen, ", ") seen = {} return s end
        hook = { Call = function(event) told(event) end }
        "#,
    );
    ienv.set("__lemni_cleanup_map", e.run::<mlua::Function>("return function(_, filters) told('without ' .. table.concat(filters or { 'filter' }, ' ')) end")).unwrap();
    let after_timers = || {
        e.rt.call_global("__lemni_remove_pending", ()).unwrap();
        e.run::<String>("return events()")
    };
    let call = |src: &str| e.run::<String>(&format!("{src} return events()"));
    assert_eq!(call("game.CleanUpMap()"), "PreCleanupMap, without filter, PostCleanupMap");
    assert_eq!(after_timers(), "");
    assert_eq!(call("game.CleanUpMap(false, { 'a' }, function() told('done') end)"), "");
    assert_eq!(call("game.CleanUpMap(false, { 'b' }, function() told('never') end) game.CleanUpMap()"), "");
    assert_eq!(after_timers(), "PreCleanupMap, without a, PostCleanupMap, done");
    assert_eq!(after_timers(), "");
    assert_eq!(call("game.CleanUpMap(false, {}, function() told('first') game.CleanUpMap(false, {}, function() told('second') end) end)"), "");
    assert!(after_timers().ends_with("PostCleanupMap, first"));
    assert!(after_timers().ends_with("PostCleanupMap, second"));
    assert_eq!(call("game.CleanUpMap(false, {}, function() error('broken') end)"), "");
    after_timers();
    assert_eq!(call("game.CleanUpMap()"), "PreCleanupMap, without filter, PostCleanupMap", "a broken callback holds nothing back");
}

/// Recorded on the stock server with the hook `EntityEmitSound`.
#[test]
fn the_sounds_of_a_weapon_come_from_its_owner() {
    let _alone = alone();
    let e = env("weapon_sounds", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    for name in ["__lemni_int", "__lemni_ent", "__lemni_metas"] {
        e.rt.lua.globals().set(name, ienv.get::<mlua::Value>(name).unwrap()).unwrap();
    }
    e.run::<()>(
        r#"
        local I, EM = __lemni_int, __lemni_metas.Entity
        local sent, owner = {}, NULL
        IsValid = function(e) return e ~= nil and e ~= NULL end
        I.E.serial = function() return 1 end
        -- As for a file: a channel that is not given is 0.
        I.E.soundres = function(name, level, pitch, volume, channel) return name, math.max(channel, 0), volume, pitch, level end
        I.E.sound = function(t) sent[#sent + 1] = (t.flags == 4 and "stop " or "") .. t.entity .. " on " .. t.channel end
        EM.GetOwner = function() return owner end
        EM.IsWeapon = function(e) return e:GetClass() == "gun" end
        hook = { Call = function(event, _, t) if event == "EntityEmitSound" then sent[#sent + 1] = t.Entity:GetClass() end end }
        EM.EmitGlobal = function(e, name) EmitSound(name, Vector(), e:EntIndex()) end
        local who = { player = __lemni_ent(1, 1, "player"), gun = __lemni_ent(300, 1, "gun"), box = __lemni_ent(301, 1, "box"), nobody = NULL }
        function SOUND(what, by, method, ...)
            sent, owner = {}, who[by]
            who[what][method](who[what], "a.wav", ...)
            return table.concat(sent, ", ")
        end
        "#,
    );
    for (call, sent) in [
        ("'gun', 'player', 'EmitSound'", "player, 1 on 1"),
        ("'gun', 'player', 'EmitSound', 75, 100, 1, 6", "player, 1 on 6"),
        ("'gun', 'nobody', 'EmitSound'", "gun, 300 on 1"),
        ("'box', 'player', 'EmitSound'", "box, 301 on 0"),
        // Here the channel of the weapon itself: the caller names the entity.
        ("'gun', 'player', 'EmitGlobal'", "gun, 300 on 0"),
        // A sound can have begun before somebody took the weapon.
        ("'gun', 'player', 'StopSound'", "stop 300 on -1, stop 1 on 1"),
        ("'box', 'player', 'StopSound'", "stop 301 on -1"),
    ] {
        assert_eq!(e.run::<String>(&format!("return SOUND({call})")), sent, "{call}");
    }
    // Each value given to the global function replaces that of a sound script.
    e.run::<()>(
        r#"
        local I, last = __lemni_int
        I.E.soundres = function() return "a.wav", 4, 0.5, 90, 80 end
        I.E.sound = function(t) last = t.channel .. " " .. t.volume .. " " .. t.level .. " " .. t.pitch end
        function SCRIPT(...) EmitSound("script", Vector(), 0, ...) return last end
        "#,
    );
    for (given, sent) in [("", "4 0.5 80 90"), ("0", "0 0.5 80 90"), ("nil, 1", "4 1 80 90"), ("nil, nil, 75", "4 0.5 75 90"), ("nil, nil, nil, 0, 100", "4 0.5 80 100")] {
        assert_eq!(e.run::<String>(&format!("return SCRIPT({given})")), sent, "{given}");
    }
}

/// The reserve that comes with a new weapon is heard, once for each kind of ammunition, as on the stock server.
#[test]
fn the_ammunition_of_a_new_weapon_is_heard() {
    let _alone = alone();
    let e = env("new_weapon_ammo", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    for name in ["__lemni_int", "__lemni_ent", "__lemni_metas"] {
        e.rt.lua.globals().set(name, ienv.get::<mlua::Value>(name).unwrap()).unwrap();
    }
    e.run::<()>(
        r#"
        local I, PM, EM = __lemni_int, __lemni_metas.Player, __lemni_metas.Entity
        local heard = {}
        IsValid = function(e) return e ~= nil and e ~= NULL end
        I.E.serial, I.E.setint = function() return 1 end, function() return true end
        I.E.swep_ammo_type = function(_, slot) return slot end
        GetConVarNumber = function() return 9999 end -- the most of each kind
        PM.IsPlayer, PM.GetAmmoCount, PM.SetAmmo = function() return true end, function() return 0 end, function(_, n, id) heard[#heard + 1] = n .. " of " .. id end
        PM.EmitSound = function(_, name) heard[#heard + 1] = name:match("[^.]+$") end
        EM.SetClip1, EM.SetClip2 = function() end, function() end
        local ply, gun = __lemni_ent(1, 1, "player"), __lemni_ent(300, 1, "gun")
        function TAKE(first, second, without)
            heard = {}
            I.TABLES[gun] = { Primary = { ClipSize = 10, DefaultClip = first }, Secondary = { ClipSize = -1, DefaultClip = second } }
            I.state(gun).load_default_ammo = { true, true }
            I.E.first_ammo(gun, ply, without)
            return table.concat(heard, ", ")
        end
        "#,
    );
    for (take, heard) in [
        ("30, 2", "AmmoPickup, 20 of 1, AmmoPickup, 2 of 2"),
        ("30, -1", "AmmoPickup, 20 of 1"),
        ("10, -1", ""),
        ("30, 2, true", ""),
    ] {
        assert_eq!(e.run::<String>(&format!("return TAKE({take})")), heard, "{take}");
    }
}

/// Recorded on the stock server with thirteen ways to lose a weapon: a dead player takes the best weapon again, even the one
/// that has just been removed. Their hands are empty when it is gone.
#[test]
fn a_dead_player_takes_the_best_weapon_even_removed() {
    let _alone = alone();
    let e = env("best_weapon_left", cvar::Registry::new());
    let ienv = gmod::ienv(&e.rt.lua);
    e.rt.lua.globals().set("E", ienv.get::<mlua::Table>("__lemni_int").unwrap().get::<mlua::Value>("E").unwrap()).unwrap();
    e.run::<()>(
        r#"
        IsValid = function(e) return e ~= nil and e ~= NULL end
        local function gun(name, weight, marked)
            return FAKE({ name = name, GetWeight = function() return weight end, IsMarkedForDeletion = function() return marked end, HasAmmo = function() return true end, GetOwner = function() return NULL end, IsWeapon = function() return true end })
        end
        guns = { light = gun("light", 3), best = gun("best", 5), removed = gun("removed", 5, true), none = gun("none", -1) }
        function LEFT(...)
            local list, taken = {}, "nothing"
            for i, name in ipairs({ ... }) do list[i] = guns[name] end
            SELECTED = function(w) taken = w.name end
            E.next_weapon(FAKE({ GetWeapons = function() return list end, GetActiveWeapon = function() return NULL end, IsPlayer = function() return true end }))
            return taken
        end
        "#,
    );
    ienv.set("__lemni_select_weapon_raw", e.run::<mlua::Function>("return function(_, w) SELECTED(w) end")).unwrap();
    for (left, taken) in [("'light', 'best'", "best"), ("'light', 'removed'", "removed"), ("'removed'", "removed"), ("'light', 'none'", "light"), ("'none'", "nothing"), ("", "nothing")] {
        assert_eq!(e.run::<String>(&format!("return LEFT({left})")), taken, "{left}");
    }
}

/// A map names what its constraints bind, and nothing read those names: none of them was made.
#[test]
fn constraints_of_a_map_bind_what_it_names() {
    let _alone = alone();
    let e = npc_env("lua_map_constraints");
    for (name, func) in [("WRAP", "__lemni_ent"), ("INPUT", "__lemni_accept_input"), ("GONE", "__lemni_remove_now")] {
        e.rt.lua.globals().set(name, gmod::ienv(&e.rt.lua).get::<mlua::Function>(func).unwrap()).unwrap();
    }
    let log = e.run::<String>(
        r#"
        local EM, log = __lemni_metas.Entity, {}
        I.E.c_physvalid = function() return 1 end
        EM.WorldToLocal = function(_, v) return v end
        EM.Remove = function() log[#log + 1] = "removed" end
        local function name(i) return i == A:EntIndex() and "A" or i == B:EntIndex() and "B" or i end
        I.E.constraint = function(_, kind, a, b, t)
            log[#log + 1] = kind .. " " .. name(a) .. " " .. name(b) .. (kind == "pulley" and string.format(" %g %g", t[19], t[37]) or "") .. (t[38] == 1 and " grouped" or "")
            return true
        end
        local num, vec = I.E.setnum, I.E.setvec
        I.E.setnum = function(i, k, v) if i >= 300 then log[#log + 1] = k .. " " .. v else num(i, k, v) end end
        I.E.setvec = function(i, k, x, y, z) if i >= 300 then log[#log + 1] = k .. " " .. x .. " " .. y else vec(i, k, x, y, z) end end
        A:SetKeyValue("targetname", "door") B:SetKeyValue("targetname", "frame")
        local n = 299
        local function make(class, kv)
            n = n + 1
            local c = WRAP(n, 1, class)
            for k, v in pairs(kv) do c:SetKeyValue(k, v) end
            log[#log + 1] = "|"
            c:Activate()
            return n
        end
        make("phys_hinge", { attach1 = "Door", attach2 = "frame", hingeaxis = "0 0 9" })
        make("phys_ballsocket", { attach1 = "door", attach2 = "nobody", constraintsystem = "walls" })
        make("phys_constraint", { attach1 = "nobody" })
        make("phys_hinge", { attach1 = "door", hingeaxis = "0 0 0" })
        local off = make("phys_hinge", { attach1 = "door", hingeaxis = "0 0 9", spawnflags = "4", SystemLoadScale = "2" })
        INPUT(off, "TurnOn", "") INPUT(off, "SetAngularVelocity", "90") INPUT(off, "TurnOff", "")
        local late = make("phys_hinge", { attach1 = "door", hingeaxis = "0 0 9", spawnflags = "16" })
        log[#log + 1] = "later" INPUT(late, "TurnOn", "")
        -- The ropes of a pulley run from its wheels to a point of each object, here 40 and 30 units away.
        n = 499
        make("phys_pulleyconstraint", { attach2 = "door", position2 = "0 30 0", ObjOffset1 = "0 0 40", addlength = "5", gearratio = "2" })
        -- The No Collide tool gives its objects itself.
        local pair = WRAP(400, 1, "logic_collision_pair")
        pair:SetKeyValue("startdisabled", "1") pair:SetKeyValue("disable_on_remove", "1") pair:SetPhysConstraintObjects(A:GetPhysicsObject(), B:GetPhysicsObject())
        log[#log + 1] = "|" pair:Activate() INPUT(400, "DisableCollisions", "") log[#log + 1] = "gone" GONE(pair)
        n = 400
        INPUT(make("logic_collision_pair", { attach1 = "door", attach2 = "frame" }), "DisableCollisions", "") INPUT(n, "EnableCollisions", "") GONE(WRAP(n))
        make("logic_collision_pair", { attach1 = "door", attach2 = "frame", startdisabled = "1" }) GONE(WRAP(n))
        make("logic_collision_pair", { attach1 = "door", attach2 = "nobody", startdisabled = "1" })
        return table.concat(log, ", ")
        "#,
    );
    let made: Vec<&str> = log.split('|').map(|m| m.trim_matches([',', ' '])).collect();
    assert_eq!(
        made,
        [
            "",
            "hinge A B",
            "ballsocket A 0 grouped",
            "removed",
            "removed",
            "hinge A 0, phys_constraint_on 0, phys_constraint_on 1, phys_hinge_speed 90 2, phys_constraint_on 0",
            "later, hinge A 0, phys_constraint_on 1",
            "pulley 0 A 105 2",
            "nocollide A B, nocollide A B, gone, collide A B",
            "nocollide A B, collide A B",
            "nocollide A B",
            "nocollide A 0",
        ]
    );
}

/// A physics trap had no class: it stood as a solid block that threw out all it covered. It dissolves what its flags let in.
#[test]
fn a_physics_trap_dissolves_what_its_flags_let_in() {
    let _alone = alone();
    let e = npc_env("lua_physics_trap");
    e.rt.lua.globals().set("WRAP", gmod::ienv(&e.rt.lua).get::<mlua::Function>("__lemni_ent").unwrap()).unwrap();
    let log = e.run::<String>(
        r#"
        local EM, trap, log = __lemni_metas.Entity, __lemni_mapapi_test.MC.trigger_physics_trap, {}
        local move, group, gone, flags = 6, 0, 0, 0
        EM.GetMoveType, EM.GetCollisionGroup = function() return move end, function() return group end
        local prop = WRAP(300, 1, "prop_physics")
        EM.Dissolve = function(_, kind) gone = gone + 1 + kind end
        EM.GetSolidFlags, EM.AddSolidFlags = function() return flags end, function(_, f) flags = bit.bor(flags, f) end
        local function touch(spawnflags, off)
            local s = { sf = spawnflags, lkv = { dissolvetype = "2" }, def = trap }
            trap.init(A, s, { startdisabled = off and "1" or "0" })
            gone = 0
            trap.touch(A, s, prop)
            log[#log + 1] = tostring(gone)
        end
        touch(8) touch(2) touch(1024) touch(8, true)
        group = 1 touch(1024)
        move = 0 touch(8)
        return table.concat(log, " ")
        "#,
    );
    assert_eq!(log, "3 0 0 0 3 0", "a prop, a prop for NPCs only, for debris only, for a trap turned off, debris, what has no body");
    assert!(e.run::<bool>("for _, c in ipairs({ 'hierarchy', 'waterydeath', 'rpgfire', 'togglesave', 'super_armor', 'proximity' }) do if not __lemni_mapapi_test.MC['trigger_' .. c] then return false end end return true"));
}

/// A trigger that Lua makes with the brush model of another one had no box, so it touched nothing.
#[test]
fn a_brush_model_gives_its_box() {
    let _alone = alone();
    let e = npc_env("lua_brush_box");
    let set = e.run::<String>(
        r#"
        local EM, log = __lemni_metas.Entity, {}
        I.E.setstr = function() end
        I.E.get = function(_, key) if key == "bmodel_mins" then return -1, -2, -3 elseif key == "bmodel_maxs" then return 4, 5, 6 end end
        EM.SetCollisionBounds = function(_, a, b) log[#log + 1] = tostring(a) .. " / " .. tostring(b) end
        A:SetModel("*12")
        I.E.get = function() end
        A:SetModel("*999")
        return table.concat(log, ", ")
        "#,
    );
    assert_eq!(set, "-1.000000 -2.000000 -3.000000 / 4.000000 5.000000 6.000000");
}

/// The Axis, Motor and Wheel tools write the friction of the axle on their hinge, and it was left there.
#[test]
fn a_hinge_hands_over_its_friction() {
    let _alone = alone();
    let e = npc_env("lua_hinge_friction");
    let wrap: mlua::Function = gmod::ienv(&e.rt.lua).get("__lemni_ent").unwrap();
    e.rt.lua.globals().set("WRAP", wrap).unwrap();
    let friction = e.run::<f64>(
        r#"
        local EM, got = __lemni_metas.Entity
        I.E.c_physvalid = function() return 1 end
        EM.WorldToLocal = function(_, v) return v end
        I.E.constraint = function(_, kind, _, _, args) got = kind == "hinge" and args[36] return true end
        local c = WRAP(300, 1, "phys_hinge")
        c:SetKeyValue("hingefriction", "2.5") c:SetKeyValue("hingeaxis", "0 0 9")
        c:SetPhysConstraintObjects(A:GetPhysicsObject(), B:GetPhysicsObject())
        c:Activate()
        return got or -1
        "#,
    );
    assert_eq!(friction, 2.5);
}
