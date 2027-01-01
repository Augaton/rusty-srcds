use std::cell::Cell;
use std::ffi::{c_char, c_int, c_void, CStr};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use gmod::OVERTIME as HOOKED;

#[repr(C)]
struct LuaDebug {
    event: c_int,
    name: *const c_char,
    namewhat: *const c_char,
    what: *const c_char,
    source: *const c_char,
    currentline: c_int,
    nups: c_int,
    linedefined: c_int,
    lastlinedefined: c_int,
    short_src: [c_char; 128],
    i_ci: c_int,
    pad: [u8; 256],
}

type Hook = unsafe extern "C-unwind" fn(*mut c_void, *mut LuaDebug);

extern "C-unwind" {
    fn lua_sethook(l: *mut c_void, f: Option<Hook>, mask: c_int, count: c_int) -> c_int;
    fn lua_getstack(l: *mut c_void, level: c_int, ar: *mut LuaDebug) -> c_int;
    fn lua_getinfo(l: *mut c_void, what: *const c_char, ar: *mut LuaDebug) -> c_int;
    fn luaL_where(l: *mut c_void, level: c_int);
    fn lua_pushlstring(l: *mut c_void, s: *const c_char, len: usize);
    fn lua_concat(l: *mut c_void, n: c_int);
    fn lua_error(l: *mut c_void) -> c_int;
    fn lua_setfield(l: *mut c_void, idx: c_int, k: *const c_char);
}

const LUA_REGISTRYINDEX: c_int = -10000;
const LUA_MASKCOUNT: c_int = 8;
const HOOK_COUNT: c_int = 1000;
const GRACE_MS: u64 = 1000;

static STATE: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static BEAT: AtomicU64 = AtomicU64::new(0);
static ARMED: AtomicBool = AtomicBool::new(false);
static TRIP_BEAT: AtomicU64 = AtomicU64::new(0);
static TRIP_MS: AtomicU64 = AtomicU64::new(0);
static FIRST_FIRE: AtomicU64 = AtomicU64::new(0);
static TIMEOUT_MS: AtomicU64 = AtomicU64::new(0);
static QUARANTINE: AtomicBool = AtomicBool::new(false);
static LOCK: Mutex<()> = Mutex::new(());
static START: OnceLock<Instant> = OnceLock::new();
static QFILE: OnceLock<PathBuf> = OnceLock::new();
static PENDING: Mutex<Vec<Culprit>> = Mutex::new(Vec::new());
static LOADED: AtomicU64 = AtomicU64::new(0);
static FORGIVE: AtomicBool = AtomicBool::new(false);
/// Culprit of the last panic that the server survived.
static SUSPECT: Mutex<Option<Culprit>> = Mutex::new(None);
#[cfg(target_os = "linux")]
static MAIN_THREAD: AtomicU64 = AtomicU64::new(0);

/// A server that has not finished a tick for this long has lost its players: starting again serves them better.
const FROZEN_MS: u64 = 60_000;

thread_local! {
    static MAIN: Cell<bool> = const { Cell::new(false) };
}

#[derive(Clone, Debug)]
pub struct Culprit {
    pub source: String,
    pub first: i32,
    pub last: i32,
    pub at: String,
    /// False for code without a file (RunString, CompileString). Many snippets share such a name, so it is
    /// never written down: the function itself waits in the registry under `LOOP_FN`.
    pub file: bool,
}

pub const LOOP_FN: &str = "lemni_loop_fn";

impl Culprit {
    fn line(&self) -> String {
        format!("{}\t{}\t{}", self.source, self.first, self.last)
    }
}

fn now_ms() -> u64 {
    START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

pub fn configure(timeout_secs: u64, quarantine: bool, data_dir: PathBuf) {
    TIMEOUT_MS.store(timeout_secs.saturating_mul(1000), Ordering::Relaxed);
    QUARANTINE.store(quarantine, Ordering::Relaxed);
    let _ = QFILE.set(crate::settings::own_file(&data_dir, "_quarantine.txt"));
    now_ms();
    #[cfg(target_os = "linux")]
    MAIN_THREAD.store(unsafe { libc::pthread_self() } as u64, Ordering::Relaxed);
    if timeout_secs == 0 {
        return;
    }
    let _ = std::thread::Builder::new().name("lemni-luawatch".into()).spawn(monitor);
}

pub fn quarantine_enabled() -> bool {
    QUARANTINE.load(Ordering::Relaxed)
}

pub fn set_state(l: *mut c_void) {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ARMED.store(false, Ordering::SeqCst);
    let old = STATE.load(Ordering::SeqCst);
    if HOOKED.swap(false, Ordering::SeqCst) && !old.is_null() {
        unsafe { lua_sethook(old, None, 0, 0) };
    }
    STATE.store(l, Ordering::SeqCst);
    MAIN.with(|m| m.set(true));
}

pub fn disarm() {
    ARMED.store(false, Ordering::SeqCst);
}

pub fn beat() {
    BEAT.fetch_add(1, Ordering::Relaxed);
    if !ARMED.load(Ordering::Relaxed) {
        ARMED.store(true, Ordering::Relaxed);
    }
    if HOOKED.load(Ordering::Relaxed) {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let l = STATE.load(Ordering::SeqCst);
        if HOOKED.swap(false, Ordering::SeqCst) && !l.is_null() {
            unsafe { lua_sethook(l, None, 0, 0) };
        }
    }
}

pub fn take_pending() -> Vec<Culprit> {
    let mut p = PENDING.lock().unwrap_or_else(|e| e.into_inner());
    std::mem::take(&mut *p)
}

fn monitor() {
    let mut last = BEAT.load(Ordering::Relaxed);
    let mut since = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(200));
        let b = BEAT.load(Ordering::Relaxed);
        if b != last || !ARMED.load(Ordering::Relaxed) {
            last = b;
            since = Instant::now();
            continue;
        }
        let limit = TIMEOUT_MS.load(Ordering::Relaxed);
        if since.elapsed().as_millis() as u64 >= limit.saturating_mul(6).max(FROZEN_MS) {
            end_frozen(since.elapsed().as_secs());
        }
        if HOOKED.load(Ordering::Relaxed) {
            continue;
        }
        if limit == 0 || (since.elapsed().as_millis() as u64) < limit {
            continue;
        }
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let l = STATE.load(Ordering::SeqCst);
        if l.is_null() || !ARMED.load(Ordering::SeqCst) || BEAT.load(Ordering::SeqCst) != b {
            continue;
        }
        TRIP_BEAT.store(b, Ordering::SeqCst);
        TRIP_MS.store(now_ms().saturating_sub(since.elapsed().as_millis() as u64), Ordering::SeqCst);
        FIRST_FIRE.store(0, Ordering::SeqCst);
        HOOKED.store(true, Ordering::SeqCst);
        unsafe { lua_sethook(l, Some(on_hook), LUA_MASKCOUNT, HOOK_COUNT) };
    }
}

/// The code that runs is not Lua, or Lua that catches the error of `on_hook` and goes on: nothing can stop it but
/// the end of the process. The crash report of the main thread names what it was doing.
fn end_frozen(secs: u64) -> ! {
    crate::console::report(format!("[Rusty] the server has not finished a tick for {secs} seconds and nothing could stop what it is doing: ending it"));
    #[cfg(target_os = "linux")]
    {
        unsafe { libc::pthread_kill(MAIN_THREAD.load(Ordering::Relaxed) as libc::pthread_t, libc::SIGABRT) };
        std::thread::sleep(Duration::from_secs(15));
    }
    std::process::abort()
}

/// While this is on, a panic of the main thread does not end the server.
pub fn forgive_panics(on: bool) {
    FORGIVE.store(on, Ordering::Relaxed);
}

/// The server gives up after several panics: the hook or timer of the last one must not run after the restart.
pub fn blame_last_panic() {
    if let Some(c) = SUSPECT.lock().unwrap_or_else(|e| e.into_inner()).take() {
        record(&c);
        crate::console::report(format!("[Rusty] the hook or timer defined at {}:{} was quarantined and will not run after the restart (crash_quarantine in rusty.ini, list in data/rusty_quarantine.txt)", c.source, c.first));
    }
}

unsafe extern "C-unwind" fn on_hook(l: *mut c_void, _ar: *mut LuaDebug) {
    if BEAT.load(Ordering::SeqCst) != TRIP_BEAT.load(Ordering::SeqCst) || !ARMED.load(Ordering::SeqCst) {
        if HOOKED.swap(false, Ordering::SeqCst) {
            lua_sethook(l, None, 0, 0);
        }
        return;
    }
    let now = now_ms();
    let first = FIRST_FIRE.load(Ordering::SeqCst);
    if first == 0 {
        FIRST_FIRE.store(now, Ordering::SeqCst);
        return;
    }
    if now.saturating_sub(first) < GRACE_MS {
        return;
    }
    FIRST_FIRE.store(now, Ordering::SeqCst);
    let secs = now.saturating_sub(TRIP_MS.load(Ordering::SeqCst)) / 1000;
    let running = frames(l, 64);
    // In a coroutine, the hook or timer is in the main stack, which waits for the coroutine.
    let main = STATE.load(Ordering::SeqCst);
    let found = if l == main { culprit_of(&running) } else { culprit_of(&frames(main, 64)) };
    if let Some((level, mut c)) = found.filter(|_| quarantine_enabled()) {
        c.at = place(&running);
        if c.file {
            record(&c);
        } else {
            let mut ar: LuaDebug = std::mem::zeroed();
            if lua_getstack(main, level as c_int, &mut ar) != 0 && lua_getinfo(main, c"f".as_ptr(), &mut ar) != 0 {
                lua_setfield(main, LUA_REGISTRYINDEX, c"lemni_loop_fn".as_ptr());
            }
        }
        PENDING.lock().unwrap_or_else(|e| e.into_inner()).push(c);
    }
    {
        let msg = format!("infinite loop: this Lua code ran for {secs} seconds without returning, Rusty SRCDS stopped it so the server does not freeze");
        luaL_where(l, script_level(&running).unwrap_or(0) as c_int);
        lua_pushlstring(l, msg.as_ptr() as *const c_char, msg.len());
    }
    lua_concat(l, 2);
    lua_error(l);
}

fn cstr(p: *const c_char) -> &'static [u8] {
    if p.is_null() {
        return b"";
    }
    unsafe { CStr::from_ptr(p).to_bytes() }
}

struct Frame {
    what: Vec<u8>,
    source: Vec<u8>,
    short: Vec<u8>,
    line: i32,
    first: i32,
    last: i32,
}

unsafe fn frames(l: *mut c_void, max: usize) -> Vec<Frame> {
    let mut out = Vec::new();
    if l.is_null() {
        return out;
    }
    for level in 0..max as c_int {
        let mut ar: LuaDebug = std::mem::zeroed();
        if lua_getstack(l, level, &mut ar) == 0 {
            break;
        }
        if lua_getinfo(l, c"Sl".as_ptr(), &mut ar) == 0 {
            break;
        }
        out.push(Frame {
            what: cstr(ar.what).to_vec(),
            source: cstr(ar.source).to_vec(),
            short: cstr(ar.short_src.as_ptr()).to_vec(),
            line: ar.currentline,
            first: ar.linedefined,
            last: ar.lastlinedefined,
        });
    }
    out
}

fn dispatcher(f: &Frame) -> bool {
    if f.source.first() == Some(&b'=') {
        return true;
    }
    let s = String::from_utf8_lossy(&f.source).to_ascii_lowercase();
    s.ends_with("/hook.lua") || s.ends_with("\\hook.lua") || s == "@hook.lua"
}

/// The level of the innermost line of a script: our own libraries and `hook.lua` only when nothing else runs.
fn script_level(fs: &[Frame]) -> Option<usize> {
    let lua = |f: &Frame| f.what.as_slice() != b"C" && f.line > 0;
    fs.iter().position(|f| lua(f) && !dispatcher(f)).or_else(|| fs.iter().position(lua))
}

/// The line of a script that runs, then the line of our library that it was in.
fn place(fs: &[Frame]) -> String {
    let at = |i: usize| format!("{}:{}", String::from_utf8_lossy(&fs[i].short), fs[i].line);
    let Some(i) = script_level(fs) else { return String::new() };
    match fs[..i].iter().position(|f| f.what.as_slice() != b"C" && f.line > 0) {
        Some(ours) => format!("{}, in {}", at(i), at(ours)),
        None => at(i),
    }
}

/// The outermost Lua function that a dispatcher or the engine called, with its stack level.
fn culprit_of(fs: &[Frame]) -> Option<(usize, Culprit)> {
    let lua_idx: Vec<usize> = (0..fs.len()).filter(|&i| fs[i].what.as_slice() != b"C").collect();
    for (k, &i) in lua_idx.iter().enumerate() {
        let f = &fs[i];
        if dispatcher(f) || f.what.as_slice() == b"main" {
            continue;
        }
        let outer = lua_idx.get(k + 1).map(|&j| &fs[j]);
        if outer.is_none_or(dispatcher) {
            let src = String::from_utf8_lossy(&f.source);
            let src = src.strip_prefix('@').unwrap_or(&src).to_string();
            let file = src.to_ascii_lowercase().ends_with(".lua");
            return Some((i, Culprit { source: src, first: f.first, last: f.last, at: place(fs), file }));
        }
    }
    None
}

fn record(c: &Culprit) {
    let Some(path) = QFILE.get() else { return };
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{}", c.line());
    }
}

pub fn load_quarantine() -> Vec<(String, i32, i32)> {
    let mut out = Vec::new();
    if !quarantine_enabled() {
        return out;
    }
    let Some(path) = QFILE.get() else { return out };
    let Ok(text) = std::fs::read_to_string(path) else { return out };
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        let mut it = line.split('\t');
        if let (Some(s), Some(a), Some(b)) = (it.next(), it.next(), it.next()) {
            if let (Ok(a), Ok(b)) = (a.trim().parse(), b.trim().parse()) {
                if !out.iter().any(|(x, y, z): &(String, i32, i32)| x == s && *y == a && *z == b) {
                    out.push((s.to_string(), a, b));
                }
            }
        }
    }
    LOADED.store(out.len() as u64, Ordering::Relaxed);
    out
}

pub fn quarantine_count() -> u64 {
    LOADED.load(Ordering::Relaxed)
}

pub fn note_added() {
    LOADED.fetch_add(1, Ordering::Relaxed);
}

pub fn crash_report(fatal: bool, out: &mut dyn FnMut(&[u8])) {
    if !MAIN.with(|m| m.get()) {
        return;
    }
    if !fatal {
        SUSPECT.lock().unwrap_or_else(|e| e.into_inner()).take();
    }
    let l = STATE.load(Ordering::SeqCst);
    if l.is_null() {
        return;
    }
    let fs = unsafe { frames(l, 24) };
    let all: Vec<&Frame> = fs.iter().filter(|f| f.what.as_slice() != b"C").collect();
    if all.is_empty() {
        return;
    }
    let user: Vec<&Frame> = all.iter().copied().filter(|f| f.source.first() != Some(&b'=')).collect();
    let lua = if user.is_empty() { all } else { user };
    out(b"\n[Rusty] Lua that was running at that time:");
    for f in lua.iter().take(12) {
        out(b"\n[Rusty]   ");
        out(&f.short);
        if f.line > 0 {
            out(format!(":{}", f.line).as_bytes());
        }
    }
    if let Some((_, c)) = culprit_of(&fs) {
        if quarantine_enabled() && c.file && !fatal {
            *SUSPECT.lock().unwrap_or_else(|e| e.into_inner()) = Some(c);
        } else if quarantine_enabled() && c.file {
            record(&c);
            out(format!("\n[Rusty] the hook or timer defined at {}:{} was quarantined and will not run after the restart (crash_quarantine in rusty.ini, list in data/rusty_quarantine.txt)", c.source, c.first).as_bytes());
        }
    }
    out(b"\n");
}

pub fn install_panic_hook() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        prev(info);
        let mut s = Vec::new();
        crash_report(!FORGIVE.load(Ordering::Relaxed), &mut |b| s.extend_from_slice(b));
        if !s.is_empty() {
            let _ = std::io::stderr().write_all(&s);
        }
    }));
    #[cfg(windows)]
    win::install();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The watcher follows one Lua state: these tests take turns.
    static ONE: Mutex<()> = Mutex::new(());

    fn frame(what: &str, source: &str, first: i32) -> Frame {
        Frame { what: what.into(), source: source.into(), short: source.into(), line: first, first, last: first + 2 }
    }

    #[test]
    fn a_pattern_that_never_ends_is_stopped() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let lua = mlua::Lua::new();
        configure(1, false, std::env::temp_dir());
        unsafe { lua.exec_raw::<()>((), |l| set_state(l.cast())) }.unwrap();
        beat();
        let t = Instant::now();
        let r = lua.load("local s = ('a'):rep(64) return (s:find(('a?'):rep(64) .. s))").set_name("@slow.lua").exec();
        let e = r.unwrap_err().to_string();
        assert!(e.contains("slow.lua:1: infinite loop"), "{e}");
        assert!(t.elapsed() < Duration::from_secs(20));
        set_state(std::ptr::null_mut());
        disarm();
    }

    #[test]
    fn a_loop_in_a_coroutine_is_blamed_on_the_hook_that_resumed_it() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let lua = mlua::Lua::new();
        configure(1, true, std::env::temp_dir().join("lemni_no_such_folder"));
        unsafe { lua.exec_raw::<()>((), |l| set_state(l.cast())) }.unwrap();
        take_pending();
        beat();
        lua.load("function spin() while true do end end").set_name("@co.lua").exec().unwrap();
        lua.load("function think() local ok, e = coroutine.resume(coroutine.create(function() spin() end)) return ok, e end").set_name("snippet").exec().unwrap();
        lua.load("ok, err = think()").set_name("=engine").exec().unwrap();
        assert!(lua.globals().get::<String>("err").unwrap().contains("co.lua:1: infinite loop"));
        let c = take_pending().pop().unwrap();
        assert_eq!((c.source.as_str(), c.file, c.at.as_str()), ("snippet", false, "co.lua:1"));
        assert!(lua.named_registry_value::<mlua::Function>(LOOP_FN).unwrap() == lua.globals().get::<mlua::Function>("think").unwrap());
        set_state(std::ptr::null_mut());
        disarm();
    }

    #[test]
    fn recursion_through_native_code_is_a_lua_error() {
        let lua = mlua::Lua::new();
        for code in ["local function r() return (('a'):gsub('a', r)) end r()", "local function r() local ok, e = pcall(string.gsub, 'a', 'a', r) if not ok then error(e, 0) end end r()"] {
            let e = lua.load(code).exec().unwrap_err().to_string();
            assert!(e.contains("stack overflow"), "{e}");
        }
        let f = lua.create_function(|lua, ()| lua.globals().get::<mlua::Function>("r")?.call::<()>(())).unwrap();
        lua.globals().set("f", f).unwrap();
        assert!(lua.load("function r() f() end r()").exec().is_err());
        assert_eq!(lua.load("return 1 + 1").eval::<i32>().unwrap(), 2);
    }

    #[test]
    fn the_culprit_is_the_function_the_hook_library_called() {
        let hook = || frame("Lua", "@lua/includes/modules/hook.lua", 80);
        let fs = [frame("C", "=[C]", -1), frame("Lua", "@lua/a.lua", 40), frame("Lua", "@lua/a.lua", 7), hook()];
        let (level, c) = culprit_of(&fs).unwrap();
        assert_eq!((level, c.first, c.file, c.at.as_str()), (2, 7, true, "@lua/a.lua:40"));
        // Code from RunString: found by its level, never by a name that other snippets share.
        let (level, c) = culprit_of(&[frame("Lua", "RunString", 1), hook()]).unwrap();
        assert_eq!((level, c.file), (0, false));
        assert!(culprit_of(&[frame("main", "RunString", 0), hook()]).is_none());
        // A loop that calls our library is found in the library half of the time: the script is what to correct.
        let fs = [frame("Lua", "=lemni_prelude", 324), frame("Lua", "@lua/a.lua", 40), hook()];
        assert_eq!((script_level(&fs), place(&fs).as_str()), (Some(1), "@lua/a.lua:40, in =lemni_prelude:324"));
        assert_eq!((script_level(&fs[..1]), place(&fs[..1]).as_str()), (Some(0), "=lemni_prelude:324"));
        assert_eq!(place(&[frame("Lua", "=lemni_npc", 9), hook()]), "=lemni_npc:9");
    }
}

#[cfg(windows)]
mod win {
    use windows_sys::Win32::Foundation::HMODULE;
    use windows_sys::Win32::System::Diagnostics::Debug::{SetUnhandledExceptionFilter, EXCEPTION_POINTERS};
    use windows_sys::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT};

    unsafe extern "system" fn filter(info: *const EXCEPTION_POINTERS) -> i32 {
        let mut s: Vec<u8> = Vec::new();
        if !info.is_null() && !(*info).ExceptionRecord.is_null() {
            let rec = &*(*info).ExceptionRecord;
            let addr = rec.ExceptionAddress as usize;
            s.extend_from_slice(format!("\n[Rusty] crash: exception {:#010x} at {:#x}", rec.ExceptionCode as u32, addr).as_bytes());
            let mut m: HMODULE = std::ptr::null_mut();
            if GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, addr as *const u16, &mut m) != 0 {
                let mut buf = [0u16; 260];
                let n = GetModuleFileNameW(m, buf.as_mut_ptr(), buf.len() as u32) as usize;
                let name = String::from_utf16_lossy(&buf[..n]);
                let short = name.rsplit(['\\', '/']).next().unwrap_or(&name).to_string();
                s.extend_from_slice(format!(" in {}+{:#x}", short, addr - m as usize).as_bytes());
            }
            if rec.ExceptionCode as u32 != 0xC00000FD {
                super::crash_report(true, &mut |b| s.extend_from_slice(b));
            }
        }
        s.push(b'\n');
        let _ = std::io::Write::write_all(&mut std::io::stderr(), &s);
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open("rusty_crash.log") {
            let _ = std::io::Write::write_all(&mut f, &s);
        }
        0
    }

    pub fn install() {
        unsafe {
            SetUnhandledExceptionFilter(Some(filter));
        }
    }
}
