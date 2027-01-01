use crate::{ctx, Runtime, Shared, Timer, TimerStore};
use mlua::{Function, Lua, MultiValue, Table, Value};
use parking_lot::{Mutex, RwLock};
use std::sync::Arc;

struct FfiTimers {
    timers: Arc<Mutex<TimerStore>>,
    order: Arc<Mutex<u64>>,
    shared: Arc<Mutex<Shared>>,
}

static FT: RwLock<Option<FfiTimers>> = RwLock::new(None);

/// The function of the `timer.Simple` that runs, or that ran last. As on stock, when it makes a `timer.Simple` with
/// itself, that one waits for the next tick: this is how addons spread their work over the ticks.
static RUNNING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn runs_now(f: *const std::ffi::c_void) -> bool {
    RUNNING.load(std::sync::atomic::Ordering::Relaxed) == f as usize
}

extern "C" fn ffi_simple(delay: f64) -> f64 {
    add_simple(delay, false)
}

fn add_simple(delay: f64, again: bool) -> f64 {
    let g = FT.read();
    let Some(s) = g.as_ref() else { return -1.0 };
    let now = f64::from_bits(crate::CLOCK[0].load(std::sync::atomic::Ordering::Relaxed));
    let order = {
        let mut o = s.order.lock();
        *o += 1;
        *o
    };
    s.timers.lock().insert(Timer { id: None, delay, reps: 1, done: 0, next: now + delay.max(0.0), paused_left: None, func: None, order, again });
    order as f64
}

static QSET: parking_lot::RwLock<Vec<(Vec<u8>, i32, i32)>> = parking_lot::RwLock::new(Vec::new());

unsafe extern "C-unwind" fn qblocked_c(l: *mut mlua::ffi::lua_State) -> std::os::raw::c_int {
    use mlua::ffi;
    let q = QSET.read();
    if q.is_empty() || ffi::lua_type(l, 1) != ffi::LUA_TFUNCTION {
        ffi::lua_pushboolean(l, 0);
        return 1;
    }
    let mut ar: ffi::lua_Debug = std::mem::zeroed();
    ffi::lua_pushvalue(l, 1);
    let mut hit = false;
    if ffi::lua_getinfo(l, c">S".as_ptr(), &mut ar) != 0 && !ar.source.is_null() {
        let mut src = std::ffi::CStr::from_ptr(ar.source).to_bytes();
        if src.first() == Some(&b'@') {
            src = &src[1..];
        }
        hit = q.iter().any(|(s, a, b)| s.as_slice() == src && *a == ar.linedefined && *b == ar.lastlinedefined);
    }
    ffi::lua_pushboolean(l, hit as std::os::raw::c_int);
    1
}

fn qset_add(src: &str, first: i32, last: i32) {
    let mut q = QSET.write();
    let s = src.strip_prefix('@').unwrap_or(src).as_bytes().to_vec();
    if !q.iter().any(|(a, b, c)| *a == s && *b == first && *c == last) {
        q.push((s, first, last));
    }
}

unsafe extern "C-unwind" fn simple_c(l: *mut mlua::ffi::lua_State) -> std::os::raw::c_int {
    use mlua::ffi;
    let n = ffi::lua_gettop(l);
    if n >= 2 && ffi::lua_type(l, 1) == ffi::LUA_TNUMBER && ffi::lua_type(l, 2) == ffi::LUA_TFUNCTION {
        let o = add_simple(ffi::lua_tonumber(l, 1), runs_now(ffi::lua_topointer(l, 2)));
        if o >= 0.0 {
            ffi::lua_getfield_(l, ffi::LUA_REGISTRYINDEX, c"lemni_tfns".as_ptr());
            ffi::lua_pushnumber(l, o);
            ffi::lua_pushvalue(l, 2);
            ffi::lua_rawset(l, -3);
            return 0;
        }
    } else {
        ffi::luaL_checknumber(l, 1);
        ffi::luaL_checktype(l, 2, ffi::LUA_TFUNCTION);
    }
    ffi::lua_getfield_(l, ffi::LUA_REGISTRYINDEX, c"lemni_traw".as_ptr());
    ffi::lua_insert(l, 1);
    ffi::lua_call(l, n, ffi::LUA_MULTRET);
    ffi::lua_gettop(l)
}

extern "C" fn ffi_create(id: *const u8, len: usize, delay: f64, reps: f64) -> f64 {
    if id.is_null() {
        return -1.0;
    }
    let Ok(name) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(id, len) }) else { return -1.0 };
    let g = FT.read();
    let Some(s) = g.as_ref() else { return -1.0 };
    let now = s.shared.lock().curtime;
    let order = {
        let mut o = s.order.lock();
        *o += 1;
        *o
    };
    let delay = delay.max(0.0);
    let old = s.timers.lock().insert(Timer { id: Some(name.into()), delay, reps: reps.max(0.0) as u32, done: 0, next: now + delay, paused_left: None, func: None, order, again: false });
    drop(old);
    order as f64
}

extern "C" fn ffi_remove(id: *const u8, len: usize) -> f64 {
    if id.is_null() {
        return -1.0;
    }
    let Ok(name) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(id, len) }) else { return -1.0 };
    let g = FT.read();
    let Some(s) = g.as_ref() else { return -1.0 };
    let old = s.timers.lock().remove_id(name);
    match old {
        Some(t) => t.order as f64,
        None => -1.0,
    }
}

fn fn_table(lua: &Lua) -> Option<Table> {
    lua.named_registry_value::<Table>("lemni_timer_fn").ok()
}

fn ids_table(lua: &Lua) -> Option<Table> {
    lua.named_registry_value::<Table>("lemni_timer_ids").ok()
}

fn ids_set(lua: &Lua, id: &str, order: Option<u64>) {
    if let Some(t) = ids_table(lua) {
        let _ = match order {
            Some(o) => t.raw_set(id, o as f64),
            None => t.raw_set(id, Value::Nil),
        };
    }
}

fn ids_clear_if(lua: &Lua, id: &str, order: u64) {
    if let Some(t) = ids_table(lua) {
        if t.raw_get::<Option<f64>>(id).ok().flatten() == Some(order as f64) {
            let _ = t.raw_set(id, Value::Nil);
        }
    }
}

fn timer_fn(lua: &Lua, func: &Option<mlua::RegistryKey>, order: u64, fns: &mut Option<Option<Table>>) -> Option<Function> {
    match func {
        Some(k) => lua.registry_value::<Function>(k).ok(),
        None => fns.get_or_insert_with(|| fn_table(lua)).as_ref().and_then(|t| t.raw_get::<Option<Function>>(order as i64).ok().flatten()),
    }
}

fn drop_fn(lua: &Lua, func: Option<mlua::RegistryKey>, order: u64, fns: &mut Option<Option<Table>>) {
    match func {
        Some(k) => {
            let _ = lua.remove_registry_value(k);
        }
        None => {
            if let Some(t) = fns.get_or_insert_with(|| fn_table(lua)).as_ref() {
                let _ = t.raw_set(order as i64, Value::Nil);
            }
        }
    }
}

fn key_of(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.to_string_lossy()),
        Value::Integer(i) => Some(i.to_string()),
        Value::Number(n) => Some(n.to_string()),
        Value::Nil => None,
        other => Some(format!("{:p}", other.to_pointer())),
    }
}

pub fn install(rt: &Runtime) -> mlua::Result<()> {
    let lua = &rt.lua;
    let t = lua.create_table()?;

    t.set(
        "Create",
        lua.create_function(|lua, (id, delay, reps, func): (Value, f64, Option<f64>, Function)| {
            let c = ctx(lua);
            if !matches!(id, Value::String(_) | Value::Integer(_) | Value::Number(_)) {
                let got = match &id {
                    Value::Nil => "nil",
                    Value::Boolean(_) => "boolean",
                    Value::Table(_) => "table",
                    Value::Function(_) => "function",
                    _ => "userdata",
                };
                return Err(mlua::Error::runtime(format!("bad argument #1 to '?' (string expected, got {got})")));
            }
            let Some(id) = key_of(&id) else { return Ok(()) };
            let now = c.shared.lock().curtime;
            let order = c.next_timer_order();
            let key = lua.create_registry_value(func)?;
            ids_set(lua, &id, Some(order));
            let old = c.timers.lock().insert(Timer {
                id: Some(id.into()),
                delay: delay.max(0.0),
                reps: reps.unwrap_or(1.0).max(0.0) as u32,
                done: 0,
                next: now + delay.max(0.0),
                paused_left: None,
                func: Some(key),
                order,
                again: false,
            });
            if let Some(old) = old {
                drop_fn(lua, old.func, old.order, &mut None);
            }
            Ok(())
        })?,
    )?;

    t.set(
        "Simple",
        lua.create_function(|lua, (delay, func): (f64, Function)| {
            let c = ctx(lua);
            let now = c.shared.lock().curtime;
            let order = c.next_timer_order();
            let again = runs_now(func.to_pointer());
            let key = lua.create_registry_value(func)?;
            c.timers.lock().insert(Timer { id: None, delay, reps: 1, done: 0, next: now + delay.max(0.0), paused_left: None, func: Some(key), order, again });
            Ok(())
        })?,
    )?;

    let remove = lua.create_function(|lua, id: Value| {
        let c = ctx(lua);
        let Some(id) = key_of(&id) else { return Ok(()) };
        let old = c.timers.lock().remove_id(&id);
        if old.is_some() {
            ids_set(lua, &id, None);
        }
        if let Some(old) = old {
            drop_fn(lua, old.func, old.order, &mut None);
        }
        Ok(())
    })?;
    t.set("Remove", remove.clone())?;
    t.set("Destroy", remove)?;

    t.set(
        "Exists",
        lua.create_function(|lua, id: Value| {
            let c = ctx(lua);
            Ok(key_of(&id).is_some_and(|id| c.timers.lock().get_id(&id).is_some()))
        })?,
    )?;

    t.set(
        "Adjust",
        lua.create_function(|lua, (id, delay, reps, func): (Value, f64, Option<f64>, Option<Function>)| {
            let c = ctx(lua);
            let Some(id) = key_of(&id) else { return Ok(false) };
            let now = c.shared.lock().curtime;
            let new_key = match func {
                Some(f) => Some(lua.create_registry_value(f)?),
                None => None,
            };
            let mut timers = c.timers.lock();
            let Some(tm) = timers.get_id_mut(&id) else { return Ok(false) };
            tm.delay = delay.max(0.0);
            tm.next = now + tm.delay;
            if let Some(r) = reps {
                tm.reps = r.max(0.0) as u32;
            }
            let order = tm.order;
            let old = new_key.map(|k| std::mem::replace(&mut tm.func, Some(k)));
            timers.schedule(order);
            drop(timers);
            if let Some(old) = old {
                drop_fn(lua, old, order, &mut None);
            }
            Ok(true)
        })?,
    )?;

    t.set(
        "Start",
        lua.create_function(|lua, id: Value| {
            let c = ctx(lua);
            let Some(id) = key_of(&id) else { return Ok(false) };
            let now = c.shared.lock().curtime;
            let mut timers = c.timers.lock();
            let Some(tm) = timers.get_id_mut(&id) else { return Ok(false) };
            tm.done = 0;
            tm.next = now + tm.delay;
            tm.paused_left = None;
            let order = tm.order;
            timers.schedule(order);
            Ok(true)
        })?,
    )?;

    t.set(
        "Stop",
        lua.create_function(|lua, id: Value| {
            let c = ctx(lua);
            let Some(id) = key_of(&id) else { return Ok(false) };
            let mut timers = c.timers.lock();
            let Some(tm) = timers.get_id_mut(&id) else { return Ok(false) };
            tm.done = 0;
            tm.paused_left = Some(tm.delay);
            Ok(true)
        })?,
    )?;

    t.set(
        "Pause",
        lua.create_function(|lua, id: Value| {
            let c = ctx(lua);
            let Some(id) = key_of(&id) else { return Ok(false) };
            let now = c.shared.lock().curtime;
            let mut timers = c.timers.lock();
            let Some(tm) = timers.get_id_mut(&id) else { return Ok(false) };
            if tm.paused_left.is_some() {
                return Ok(false);
            }
            tm.paused_left = Some((tm.next - now).max(0.0));
            Ok(true)
        })?,
    )?;

    t.set(
        "IsPaused",
        lua.create_function(|lua, id: Value| {
            let c = ctx(lua);
            let Some(id) = key_of(&id) else { return Ok(None) };
            let r = c.timers.lock().get_id(&id).map(|t| t.paused_left.is_some());
            Ok(r)
        })?,
    )?;

    t.set(
        "UnPause",
        lua.create_function(|lua, id: Value| {
            let c = ctx(lua);
            let Some(id) = key_of(&id) else { return Ok(false) };
            let now = c.shared.lock().curtime;
            let mut timers = c.timers.lock();
            let Some(tm) = timers.get_id_mut(&id) else { return Ok(false) };
            match tm.paused_left.take() {
                Some(left) => {
                    tm.next = now + left;
                    let order = tm.order;
                    timers.schedule(order);
                    Ok(true)
                }
                None => Ok(false),
            }
        })?,
    )?;

    t.set(
        "Toggle",
        lua.create_function(|lua, id: Value| {
            let c = ctx(lua);
            let Some(id) = key_of(&id) else { return Ok(false) };
            let now = c.shared.lock().curtime;
            let mut timers = c.timers.lock();
            let Some(tm) = timers.get_id_mut(&id) else { return Ok(false) };
            match tm.paused_left.take() {
                Some(left) => {
                    tm.next = now + left;
                    let order = tm.order;
                    timers.schedule(order);
                    Ok(true)
                }
                None => {
                    tm.paused_left = Some((tm.next - now).max(0.0));
                    Ok(false)
                }
            }
        })?,
    )?;

    t.set(
        "TimeLeft",
        lua.create_function(|lua, id: Value| {
            let c = ctx(lua);
            let Some(id) = key_of(&id) else { return Ok(None) };
            let now = c.shared.lock().curtime;
            let r = c.timers.lock().get_id(&id).map(|t| match t.paused_left { Some(l) => -l, None => t.next - now });
            Ok(r)
        })?,
    )?;

    t.set(
        "RepsLeft",
        lua.create_function(|lua, id: Value| {
            let c = ctx(lua);
            let Some(id) = key_of(&id) else { return Ok(None) };
            let r = c.timers.lock().get_id(&id).map(|t| if t.reps == 0 { 0 } else { t.reps.saturating_sub(t.done) });
            Ok(r)
        })?,
    )?;

    t.set("Check", lua.create_function(|_, ()| Ok(()))?)?;
    t.set(
        "__lemni_dump",
        lua.create_function(|lua, ()| {
            let c = ctx(lua);
            let now = c.shared.lock().curtime;
            let out = lua.create_table()?;
            let timers = c.timers.lock();
            let mut fns = None;
            for (i, tm) in timers.iter().enumerate() {
                let e = lua.create_table()?;
                if let Some(id) = &tm.id {
                    e.set("id", &**id)?;
                }
                e.set("left", tm.paused_left.unwrap_or(tm.next - now))?;
                e.set("reps", if tm.reps == 0 { -1 } else { tm.reps as i64 - tm.done as i64 })?;
                e.set("paused", tm.paused_left.is_some())?;
                if let Some(f) = timer_fn(lua, &tm.func, tm.order, &mut fns) {
                    e.set("fn", f)?;
                }
                out.set(i + 1, e)?;
            }
            Ok(out)
        })?,
    )?;
    let fns = lua.create_table()?;
    lua.set_named_registry_value("lemni_timer_fn", &fns)?;
    let ids = lua.create_table()?;
    lua.set_named_registry_value("lemni_timer_ids", &ids)?;
    for tm in rt.timers.lock().iter() {
        if let Some(id) = &tm.id {
            ids.raw_set(&**id, tm.order as f64)?;
        }
    }
    let raw_create: Function = t.get("Create")?;
    let raw_remove: Function = t.get("Remove")?;
    let raw_exists: Function = t.get("Exists")?;
    *FT.write() = Some(FfiTimers { timers: rt.timers.clone(), order: rt.timer_order.clone(), shared: rt.shared.clone() });
    let raw: Function = t.get("Simple")?;
    lua.globals().set("timer", t)?;
    let a_create = ffi_create as extern "C" fn(*const u8, usize, f64, f64) -> f64 as usize as f64;
    let a_remove = ffi_remove as extern "C" fn(*const u8, usize) -> f64 as usize as f64;
    lua.set_named_registry_value("lemni_tfns", fns.clone())?;
    lua.set_named_registry_value("lemni_traw", raw.clone())?;
    crate::iload(lua, include_str!("timer.lua"), "=lemni_timer").call::<()>((fns, ffi_simple as extern "C" fn(f64) -> f64 as usize as f64, raw, ids, a_create, a_remove, raw_create, raw_remove, raw_exists))?;
    let simple = unsafe { lua.create_c_function(simple_c)? };
    let tt: mlua::Table = lua.globals().get("timer")?;
    tt.set("Simple", simple)?;
    let ienv = crate::ienv(lua);
    ienv.set("__lemni_qblocked", unsafe { lua.create_c_function(qblocked_c)? })?;
    ienv.set(
        "__lemni_qset_add",
        lua.create_function(|_, (src, first, last): (String, f64, f64)| {
            qset_add(&src, first as i32, last as i32);
            Ok(())
        })?,
    )?;
    Ok(())
}

pub fn run_due(rt: &Runtime, now: f64) {
    run_due_lua(&rt.lua, now);
}

/// Only the `timer.Simple` that are due, at the time where the clock stands.
pub fn run_simple(rt: &Runtime) {
    let now = rt.shared.lock().curtime;
    run_kinds(&rt.lua, now, &[true]);
}

pub fn run_due_lua(lua: &Lua, now: f64) {
    run_kinds(lua, now, &[true, false]);
}

fn run_kinds(lua: &Lua, now: f64, kinds: &[bool]) {
    let now = now + 1e-6;
    let c = ctx(lua);
    for &simple in kinds {
        let mut floor: Option<u64> = None;
        for _ in 0..1024 {
            let (due, top) = {
                let mut timers = c.timers.lock();
                let top = timers.max_order();
                (timers.take_due(now, floor, simple), top)
            };
            if due.is_empty() {
                break;
            }
            floor = top.max(floor);
            run_batch(lua, &c, now, due);
        }
    }
}

/// Why `run_fast` stopped before the end of a batch. The flag says whether the timer had its last run.
enum Stop {
    /// The function of this timer is not in the shared table.
    Slow(bool),
    /// The function raised the error that waits in the registry, next to the function itself.
    Failed(bool),
}

const ERR: &std::ffi::CStr = c"lemni_timer_error";
const ERR_FN: &std::ffi::CStr = c"lemni_timer_error_fn";

unsafe extern "C-unwind" fn traceback(l: *mut mlua::ffi::lua_State) -> std::os::raw::c_int {
    use mlua::ffi;
    // An error that comes from Rust travels as an object with its own trace.
    let s = match ffi::lua_type(l, 1) {
        ffi::LUA_TUSERDATA => return 1,
        ffi::LUA_TNIL => c"Nil was passed as the error message!".as_ptr(),
        ffi::LUA_TTABLE => c"error object is a table value".as_ptr(),
        ffi::LUA_TFUNCTION => c"error object is a function value".as_ptr(),
        ffi::LUA_TBOOLEAN => c"error object is a boolean value".as_ptr(),
        _ => ffi::luaL_tolstring(l, 1, std::ptr::null_mut()),
    };
    ffi::luaL_traceback(l, l, s, 1);
    1
}

/// Runs due timers through the C API and gives how many it handled. A call through `Function` moves the function
/// to a second stack and back under several locks, which costs more than most timers do.
fn run_fast(lua: &Lua, c: &crate::Ctx, now: f64, due: &[(u64, Option<Arc<str>>)]) -> mlua::Result<(usize, Option<Stop>)> {
    use mlua::ffi;
    let mut done = 0;
    let mut stop = None;
    let run = |l: *mut ffi::lua_State| unsafe {
        let base = ffi::lua_gettop(l);
        let (handler, fns) = (base + 1, base + 2);
        ffi::lua_pushcfunction(l, traceback);
        ffi::lua_getfield_(l, ffi::LUA_REGISTRYINDEX, c"lemni_tfns".as_ptr());
        for (order, _) in due {
            done += 1;
            let last = match c.timers.lock().begin(*order, now) {
                None => continue,
                Some((Some(_), last)) => {
                    stop = Some(Stop::Slow(last));
                    break;
                }
                Some((None, last)) => last,
            };
            ffi::lua_pushnumber(l, *order as f64);
            ffi::lua_rawget(l, fns);
            if ffi::lua_type(l, -1) != ffi::LUA_TFUNCTION {
                ffi::lua_settop(l, fns);
                forget(lua, c, *order);
                continue;
            }
            RUNNING.store(ffi::lua_topointer(l, -1) as usize, std::sync::atomic::Ordering::Relaxed);
            ffi::lua_pushvalue(l, -1);
            if ffi::lua_pcall(l, 0, 0, handler) != ffi::LUA_OK {
                ffi::lua_setfield(l, ffi::LUA_REGISTRYINDEX, ERR.as_ptr());
                ffi::lua_setfield(l, ffi::LUA_REGISTRYINDEX, ERR_FN.as_ptr());
                stop = Some(Stop::Failed(last));
                break;
            }
            ffi::lua_settop(l, fns);
            if last {
                finish(lua, c, *order);
            }
        }
        ffi::lua_settop(l, base);
    };
    unsafe { lua.exec_raw::<()>((), run)? };
    Ok((done, stop))
}

fn forget(lua: &Lua, c: &crate::Ctx, order: u64) {
    if let Some(old) = c.timers.lock().remove_order(order) {
        if let Some(id) = &old.id {
            ids_clear_if(lua, id, order);
        }
        drop_fn(lua, old.func, order, &mut None);
    }
}

/// Removes a timer after its last run, unless that run started it again.
fn finish(lua: &Lua, c: &crate::Ctx, order: u64) {
    let gone = c.timers.lock().get_order_mut(order).is_some_and(|t| t.reps != 0 && t.done >= t.reps && t.next == f64::INFINITY);
    if gone {
        forget(lua, c, order);
    }
}

fn run_batch(lua: &Lua, c: &crate::Ctx, now: f64, due: Vec<(u64, Option<Arc<str>>)>) {
    let mut next = 0;
    while next < due.len() {
        let (done, stop) = match run_fast(lua, c, now, &due[next..]) {
            Ok(r) => r,
            Err(e) => return c.print_error(&format!("\ntimers: {e}\n")),
        };
        next += done;
        let Some(stop) = stop else { return };
        let (order, id) = &due[next - 1];
        let (last, f, res) = match stop {
            Stop::Slow(last) => {
                let f = c.timers.lock().get_order_mut(*order).and_then(|t| timer_fn(lua, &t.func, *order, &mut None));
                let Some(f) = f else {
                    forget(lua, c, *order);
                    continue;
                };
                RUNNING.store(f.to_pointer() as usize, std::sync::atomic::Ordering::Relaxed);
                let res = f.call::<MultiValue>(());
                (last, Some(f), res.err())
            }
            Stop::Failed(last) => {
                let e = match lua.named_registry_value::<Value>(ERR.to_str().unwrap()) {
                    Ok(Value::Error(e)) => *e,
                    Ok(v) => mlua::Error::RuntimeError(v.to_string().unwrap_or_default()),
                    Err(e) => e,
                };
                let f = lua.named_registry_value::<Function>(ERR_FN.to_str().unwrap()).ok();
                let _ = lua.unset_named_registry_value(ERR.to_str().unwrap());
                let _ = lua.unset_named_registry_value(ERR_FN.to_str().unwrap());
                (last, f, Some(e))
            }
        };
        if last {
            finish(lua, c, *order);
        }
        if let Some(e) = res {
            let msg = crate::format_error(&e);
            let tag = crate::error_tag(&msg);
            let info = f.map(|f| f.info());
            let at = format!("[{} (line {})]", info.as_ref().and_then(|i| i.source.clone()).unwrap_or_default(), info.and_then(|i| i.line_defined).unwrap_or(0));
            match id {
                Some(id) => c.print_error(&format!("\n{tag} {msg}\nTimer Failed! [{id}]{at}\n")),
                None => c.print_error(&format!("\n{tag} {msg}\nTimer Failed! [Simple]{at}\n")),
            }
            c.shared.lock().errors += 1;
            c.tell_error(lua, &e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn due_timers_match_a_full_scan() {
        let mut s = TimerStore::default();
        let mut seed = 7u64;
        let mut rand = move |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        let mut order = 0;
        let mut runs = 0;
        for tick in 0..1500 {
            let now = tick as f64 * 0.015;
            // Now and then a crowd that is due at the same moment, so that both ways to empty the queue are used.
            for _ in 0..if tick % 300 == 100 { 3000 } else { rand(6) } {
                order += 1;
                let delay = rand(20) as f64 * 0.01;
                let id = (rand(3) > 0).then(|| format!("t{}", rand(4000)).into());
                s.insert(Timer { id, delay, reps: rand(4) as u32, done: 0, next: now + delay, paused_left: None, func: None, order, again: false });
            }
            if let Some(t) = s.get_order_mut(rand(order + 1)) {
                t.paused_left = if t.paused_left.is_some() { None } else { Some(0.1) };
                let o = t.order;
                s.schedule(o);
            }
            s.remove_order(rand(order + 1));
            for simple in [true, false] {
                let want: Vec<u64> = s.iter().filter(|t| t.paused_left.is_none() && t.next <= now && t.id.is_none() == simple).map(|t| t.order).collect();
                let got: Vec<u64> = s.take_due(now, None, simple).iter().map(|d| d.0).collect();
                assert_eq!(got, want, "tick {tick}");
                for o in got {
                    runs += 1;
                    if s.begin(o, now).expect("a due timer runs").1 {
                        s.remove_order(o);
                    }
                }
            }
        }
        assert!(runs > 10000);
    }
}
