use crate::{ctx, Runtime};
use mlua::{Lua, Value, Variadic};
use parking_lot::Mutex;
use rusqlite::ffi;
use std::os::raw::{c_char, c_int, c_void};
use std::sync::Arc;
use std::time::{Duration, Instant};

enum Cell {
    Null,
    Int(i64),
    Real(f64),
    Text(Vec<u8>),
}

#[derive(Clone)]
enum Param {
    Null,
    Int(i64),
    Real(f64),
    Text(Vec<u8>),
}

type Row = Vec<(String, Cell, Vec<u8>)>;

struct StmtCache {
    map: std::collections::HashMap<Vec<u8>, *mut ffi::sqlite3_stmt>,
    order: std::collections::VecDeque<Vec<u8>>,
}

impl StmtCache {
    fn new() -> Self {
        StmtCache { map: std::collections::HashMap::new(), order: std::collections::VecDeque::new() }
    }
    fn get(&self, sql: &[u8]) -> Option<*mut ffi::sqlite3_stmt> {
        self.map.get(sql).copied()
    }
    fn done(stmt: *mut ffi::sqlite3_stmt) {
        unsafe {
            ffi::sqlite3_reset(stmt);
            ffi::sqlite3_clear_bindings(stmt);
        }
    }
    fn remove(&mut self, sql: &[u8]) {
        if let Some(st) = self.map.remove(sql) {
            unsafe { ffi::sqlite3_finalize(st) };
        }
        if let Some(i) = self.order.iter().position(|k| k.as_slice() == sql) {
            self.order.remove(i);
        }
    }
    fn put(&mut self, sql: &[u8], stmt: *mut ffi::sqlite3_stmt) {
        Self::done(stmt);
        if let Some(old) = self.map.insert(sql.to_vec(), stmt) {
            unsafe { ffi::sqlite3_finalize(old) };
            return;
        }
        self.order.push_back(sql.to_vec());
        while self.order.len() > 64 {
            if let Some(k) = self.order.pop_front() {
                if let Some(st) = self.map.remove(&k) {
                    unsafe { ffi::sqlite3_finalize(st) };
                }
            }
        }
    }
}

impl Drop for StmtCache {
    fn drop(&mut self) {
        for (_, st) in self.map.drain() {
            unsafe { ffi::sqlite3_finalize(st) };
        }
    }
}

/// What the scripts write in a tick goes to the disk in one transaction: each one waits for the disk, about 1 ms, and
/// a hundred players saved one by one stopped the server for 100 ms.
///
/// Only `SELECT` and single writes run inside it. Anything else, as the `BEGIN` of a script, finds it closed.
struct Db {
    cache: StmtCache,
    conn: rusqlite::Connection,
    open: bool,
    since: Instant,
    /// The writes of the open transaction, whose callers were told that they are done.
    written: Vec<(Vec<u8>, Option<Vec<Param>>)>,
}

/// A transaction that reaches one of these limits is closed before the end of the tick, which can be far while a map
/// loads: a server that is killed loses no more.
const MOST_WRITES: usize = 1000;
const LONGEST: Duration = Duration::from_millis(100);

unsafe impl Send for Db {}

impl Db {
    fn new(conn: rusqlite::Connection) -> Self {
        Db { cache: StmtCache::new(), conn, open: false, since: Instant::now(), written: Vec::new() }
    }

    fn exec(&self, sql: &std::ffi::CStr) -> c_int {
        unsafe { ffi::sqlite3_exec(self.conn.handle(), sql.as_ptr(), None, std::ptr::null_mut(), std::ptr::null_mut()) & 0xff }
    }

    /// False inside a transaction, ours or that of a script.
    fn autocommit(&self) -> bool {
        unsafe { ffi::sqlite3_get_autocommit(self.conn.handle()) != 0 }
    }

    fn begin(&mut self) {
        if self.open && (self.written.len() >= MOST_WRITES || self.since.elapsed() > LONGEST) {
            self.commit();
        }
        if !self.open && self.autocommit() {
            self.open = self.exec(c"BEGIN") == ffi::SQLITE_OK;
            self.since = Instant::now();
        }
    }

    fn commit(&mut self) {
        if !self.open {
            return;
        }
        match self.exec(c"COMMIT") {
            ffi::SQLITE_OK => {
                self.open = false;
                self.written.clear();
            }
            // Another program reads the file: the transaction stays open, for the next tick.
            ffi::SQLITE_BUSY => tracing::warn!("sv.db is locked by another program, what the scripts wrote is not saved yet"),
            _ => {
                if !self.autocommit() {
                    self.exec(c"ROLLBACK");
                }
                self.write_again();
            }
        }
    }

    /// For what cannot run inside the transaction.
    fn close(&mut self) -> Result<(), String> {
        self.commit();
        if self.open { Err("database is locked".into()) } else { Ok(()) }
    }

    /// An error can cancel a whole transaction (a full disk, `OR ROLLBACK`). Its writes are made again one by one, so
    /// that only those that cannot be saved are lost.
    fn write_again(&mut self) {
        self.open = false;
        let db = unsafe { self.conn.handle() };
        let written = std::mem::take(&mut self.written);
        let failed: Vec<String> = written.iter().filter_map(|(sql, params)| unsafe { run(db, sql, params.as_deref()) }.err()).collect();
        if let Some(e) = failed.first() {
            tracing::error!("{} writes of the scripts could not be saved in sv.db: {e}", failed.len());
        }
    }
}

/// Saves what the scripts wrote since the last call.
pub fn commit_writes() {
    let state = SQLQ.lock().clone();
    if let Some((db, _)) = state {
        db.lock().commit();
    }
}

/// ATTACH and VACUUM INTO would let a script write a file anywhere. A plain VACUUM attaches an empty name.
unsafe extern "C" fn deny_attach(_: *mut std::ffi::c_void, action: c_int, file: *const c_char, _: *const c_char, _: *const c_char, _: *const c_char) -> c_int {
    if action == ffi::SQLITE_ATTACH && (file.is_null() || *file != 0) {
        return ffi::SQLITE_DENY;
    }
    ffi::SQLITE_OK
}

unsafe fn errmsg(db: *mut ffi::sqlite3) -> String {
    let p = ffi::sqlite3_errmsg(db);
    if p.is_null() {
        return "unknown error".into();
    }
    std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned()
}

unsafe fn col_bytes(stmt: *mut ffi::sqlite3_stmt, i: c_int, blob: bool) -> Vec<u8> {
    let p = if blob { ffi::sqlite3_column_blob(stmt, i) as *const u8 } else { ffi::sqlite3_column_text(stmt, i) as *const u8 };
    let n = ffi::sqlite3_column_bytes(stmt, i);
    if p.is_null() || n <= 0 {
        return Vec::new();
    }
    std::slice::from_raw_parts(p, n as usize).to_vec()
}

fn starts_with_one_of(sql: &[u8], words: &[&str]) -> bool {
    let sql = sql.trim_ascii_start();
    let word = &sql[..sql.iter().position(|c| !c.is_ascii_alphabetic()).unwrap_or(sql.len())];
    words.iter().any(|w| word.eq_ignore_ascii_case(w.as_bytes()))
}

unsafe fn run_db(d: &mut Db, sql: &[u8], params: Option<&[Param]>) -> Result<Vec<Row>, String> {
    let db = d.conn.handle();
    let write = starts_with_one_of(sql, &["INSERT", "REPLACE", "UPDATE", "DELETE"]);
    if !write && !starts_with_one_of(sql, &["SELECT"]) {
        // Before it is prepared: some PRAGMA act then, and do nothing inside a transaction.
        d.close()?;
    }
    let cached = d.cache.get(sql);
    let Some(stmt) = cached.or_else(|| prepare_single(db, sql)) else {
        d.close()?;
        return run(db, sql, params);
    };
    if write {
        d.begin();
    }
    let r = exec_stmt(db, stmt, params);
    match (&r, cached) {
        (Ok(_), Some(_)) => StmtCache::done(stmt),
        (Ok(_), None) => d.cache.put(sql, stmt),
        (Err(_), Some(_)) => d.cache.remove(sql),
        (Err(_), None) => {
            ffi::sqlite3_finalize(stmt);
        }
    }
    if d.open {
        if r.is_ok() && write {
            d.written.push((sql.to_vec(), params.map(<[Param]>::to_vec)));
        } else if d.autocommit() {
            d.write_again();
        }
    }
    r
}

/// None when `sql` is not exactly one correct statement.
unsafe fn prepare_single(db: *mut ffi::sqlite3, sql: &[u8]) -> Option<*mut ffi::sqlite3_stmt> {
    let mut stmt: *mut ffi::sqlite3_stmt = std::ptr::null_mut();
    let mut tail: *const c_char = std::ptr::null();
    let rc = ffi::sqlite3_prepare_v2(db, sql.as_ptr() as *const c_char, sql.len().min(c_int::MAX as usize) as c_int, &mut stmt, &mut tail);
    let single = rc == ffi::SQLITE_OK && !stmt.is_null() && {
        let end = sql.as_ptr().add(sql.len());
        let mut p = if tail.is_null() { end } else { tail as *const u8 };
        while p < end && (*p == b' ' || *p == b'\t' || *p == b'\n' || *p == b'\r' || *p == b';') {
            p = p.add(1);
        }
        p >= end
    };
    if !single {
        if !stmt.is_null() {
            ffi::sqlite3_finalize(stmt);
        }
        return None;
    }
    Some(stmt)
}

unsafe fn no_statements(d: &mut Db, sql: &[u8]) -> bool {
    if sql.iter().all(|c| c.is_ascii_whitespace() || *c == b';') {
        return true;
    }
    if !sql.windows(2).any(|w| w == b"--" || w == b"/*") {
        return false;
    }
    let db = d.conn.handle();
    let end = sql.as_ptr().add(sql.len());
    let mut cur = sql.as_ptr();
    while cur < end {
        let mut stmt: *mut ffi::sqlite3_stmt = std::ptr::null_mut();
        let mut tail: *const c_char = std::ptr::null();
        let rc = ffi::sqlite3_prepare_v2(db, cur as *const c_char, (end.offset_from(cur) as usize).min(c_int::MAX as usize) as c_int, &mut stmt, &mut tail);
        if !stmt.is_null() {
            ffi::sqlite3_finalize(stmt);
            return false;
        }
        if rc != ffi::SQLITE_OK {
            return false;
        }
        let next = if tail.is_null() { end } else { tail as *const u8 };
        if next <= cur {
            break;
        }
        cur = next;
    }
    true
}

unsafe fn exec_stmt(db: *mut ffi::sqlite3, stmt: *mut ffi::sqlite3_stmt, params: Option<&[Param]>) -> Result<Vec<Row>, String> {
    let mut rows: Vec<Row> = Vec::new();
    if let Some(ps) = params {
        let want = ffi::sqlite3_bind_parameter_count(stmt);
        if want as usize != ps.len() {
            return Err(format!("wrong number of parameters: query expects {want}, got {}", ps.len()));
        }
        for (i, p) in ps.iter().enumerate() {
            let idx = (i + 1) as c_int;
            let r = match p {
                Param::Null => ffi::sqlite3_bind_null(stmt, idx),
                Param::Int(v) => ffi::sqlite3_bind_int64(stmt, idx, *v),
                Param::Real(v) => ffi::sqlite3_bind_double(stmt, idx, *v),
                Param::Text(b) => ffi::sqlite3_bind_text(stmt, idx, b.as_ptr() as *const c_char, b.len() as c_int, ffi::SQLITE_TRANSIENT()),
            };
            if r != ffi::SQLITE_OK {
                return Err(errmsg(db));
            }
        }
    }
    let mut names: Vec<String> = Vec::new();
    loop {
        let rc = ffi::sqlite3_step(stmt);
        if rc == ffi::SQLITE_ROW {
            // The first step recompiles a cached statement when the schema changed, and its columns with it.
            let ncol = ffi::sqlite3_column_count(stmt);
            if names.is_empty() {
                names.extend((0..ncol).map(|i| {
                    let p = ffi::sqlite3_column_name(stmt, i);
                    if p.is_null() {
                        String::new()
                    } else {
                        std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned()
                    }
                }));
            }
            let mut row: Row = Vec::with_capacity(ncol as usize);
            for i in 0..ncol {
                let ty = ffi::sqlite3_column_type(stmt, i);
                let cell = match ty {
                    ffi::SQLITE_NULL => Cell::Null,
                    ffi::SQLITE_INTEGER => Cell::Int(ffi::sqlite3_column_int64(stmt, i)),
                    ffi::SQLITE_FLOAT => Cell::Real(ffi::sqlite3_column_double(stmt, i)),
                    ffi::SQLITE_BLOB => Cell::Text(col_bytes(stmt, i, true)),
                    _ => Cell::Text(col_bytes(stmt, i, false)),
                };
                let text = if matches!(cell, Cell::Null) { Vec::new() } else { col_bytes(stmt, i, false) };
                row.push((names[i as usize].clone(), cell, text));
            }
            rows.push(row);
        } else if rc == ffi::SQLITE_DONE {
            break;
        } else {
            return Err(errmsg(db));
        }
    }
    Ok(rows)
}

unsafe fn run(db: *mut ffi::sqlite3, sql: &[u8], params: Option<&[Param]>) -> Result<Vec<Row>, String> {
    let mut rows: Vec<Row> = Vec::new();
    let start = sql.as_ptr();
    let end = start.add(sql.len());
    let mut cur = start;
    loop {
        let remaining = end.offset_from(cur) as usize;
        if remaining == 0 {
            break;
        }
        let mut stmt: *mut ffi::sqlite3_stmt = std::ptr::null_mut();
        let mut tail: *const c_char = std::ptr::null();
        let rc = ffi::sqlite3_prepare_v2(db, cur as *const c_char, remaining.min(c_int::MAX as usize) as c_int, &mut stmt, &mut tail);
        if rc != ffi::SQLITE_OK {
            if !stmt.is_null() {
                ffi::sqlite3_finalize(stmt);
            }
            return Err(errmsg(db));
        }
        let next = if tail.is_null() { end } else { tail as *const u8 };
        if stmt.is_null() {
            if next <= cur {
                break;
            }
            cur = next;
            continue;
        }
        let r = exec_stmt(db, stmt, params);
        ffi::sqlite3_finalize(stmt);
        rows.extend(r?);
        if params.is_some() || next <= cur {
            break;
        }
        cur = next;
    }
    Ok(rows)
}

fn to_param(v: &Value) -> Option<Param> {
    Some(match v {
        Value::Nil => Param::Null,
        Value::Boolean(b) => Param::Int(*b as i64),
        Value::Integer(i) => Param::Int(*i),
        Value::Number(n) => {
            if n.fract() == 0.0 && n.abs() < 9.2e18 {
                Param::Int(*n as i64)
            } else {
                Param::Real(*n)
            }
        }
        Value::String(s) => Param::Text(s.as_bytes().to_vec()),
        _ => return None,
    })
}

type SqlState = (Arc<Mutex<Db>>, Arc<Mutex<Option<String>>>);

static SQLQ: Mutex<Option<SqlState>> = Mutex::new(None);

unsafe fn raw_set_error(l: *mut mlua::ffi::lua_State, e: Option<&str>) {
    use mlua::ffi as lf;
    lf::lua_getfield(l, lf::LUA_GLOBALSINDEX, c"sql".as_ptr());
    if lf::lua_type(l, -1) == lf::LUA_TTABLE {
        lf::lua_pushlstring(l, c"m_strError".as_ptr(), 10);
        match e {
            Some(m) => {
                lf::lua_pushlstring(l, m.as_ptr() as *const c_char, m.len());
            }
            None => lf::lua_pushnil(l),
        }
        lf::lua_rawset(l, -3);
    }
    lf::lua_settop(l, -2);
}

unsafe extern "C-unwind" fn sql_query_raw(l: *mut mlua::ffi::lua_State) -> c_int {
    use mlua::ffi as lf;
    let mut len = 0usize;
    let p = lf::luaL_checklstring(l, 1, &mut len);
    let st = SQLQ.lock().clone();
    let Some((db, le)) = st else {
        lf::lua_pushboolean(l, 0);
        return 1;
    };
    if len == 0 {
        raw_set_error(l, Some("No Query"));
        *le.lock() = Some("No Query".into());
        lf::lua_pushboolean(l, 0);
        return 1;
    }
    let rows = {
        let mut conn = db.lock();
        run_db(&mut conn, std::slice::from_raw_parts(p as *const u8, len), None)
    };
    let rows = match rows {
        Ok(r) => r,
        Err(e) => {
            raw_set_error(l, Some(&e));
            *le.lock() = Some(e);
            lf::lua_pushboolean(l, 0);
            return 1;
        }
    };
    if rows.is_empty() {
        lf::lua_pushnil(l);
        return 1;
    }
    lf::lua_createtable(l, rows.len().min(i32::MAX as usize) as c_int, 0);
    for (n, row) in rows.iter().enumerate() {
        lf::lua_createtable(l, 0, row.len().min(i32::MAX as usize) as c_int);
        for (name, cell, text) in row {
            lf::lua_pushlstring(l, name.as_ptr() as *const c_char, name.len());
            let v: &[u8] = match cell {
                Cell::Null => b"NULL",
                Cell::Text(b) => b,
                _ => text,
            };
            lf::lua_pushlstring(l, v.as_ptr() as *const c_char, v.len());
            lf::lua_rawset(l, -3);
        }
        lf::lua_rawseti(l, -2, (n + 1) as _);
    }
    1
}

/// A file that is no longer a database, after a full disk or a power cut, would make every query of every addon fail
/// until somebody notices. It keeps its content under another name.
fn set_broken_aside(path: &std::path::Path) {
    let Ok(conn) = rusqlite::Connection::open(path) else { return };
    let check = conn.query_row("PRAGMA schema_version", [], |_| Ok(()));
    drop(conn);
    match check.as_ref().err().and_then(|e| e.sqlite_error_code()) {
        Some(rusqlite::ErrorCode::NotADatabase) => {}
        Some(_) => return tracing::error!("{} does not open correctly: {}", path.display(), check.unwrap_err()),
        None => return,
    }
    let name = |n: u32| std::path::PathBuf::from(format!("{}.broken{n}", path.display()));
    let aside = name((1..1000).find(|n| !name(*n).exists()).unwrap_or(1000));
    match std::fs::rename(path, &aside) {
        Ok(()) => tracing::error!("{} is not a database any more. It is now {}, and the sql library starts with an empty one", path.display(), aside.display()),
        Err(e) => tracing::error!("{} is not a database any more, and it cannot be renamed: {e}", path.display()),
    }
}

/// A query that never ends freezes the server, and the watchdog can only stop Lua.
extern "C" fn stop_when_too_long(_: *mut c_void) -> c_int {
    crate::OVERTIME.load(std::sync::atomic::Ordering::Relaxed) as c_int
}

fn set_error(lua: &Lua, e: Option<&str>) {
    if let Ok(t) = lua.globals().get::<mlua::Table>("sql") {
        let _ = t.raw_set("m_strError", e);
    }
}

pub fn install(rt: &Runtime) -> mlua::Result<()> {
    let lua = &rt.lua;
    let db_path = {
        let sh = rt.shared.lock();
        sh.data_dir.parent().map(|p| p.join("sv.db")).unwrap_or_else(|| std::path::PathBuf::from("sv.db"))
    };
    set_broken_aside(&db_path);
    let conn = rusqlite::Connection::open(&db_path)
        .or_else(|e| {
            tracing::error!("cannot open {}: {e}. The sql library keeps its data in memory only, it will be lost on restart", db_path.display());
            rusqlite::Connection::open_in_memory()
        })
        .map_err(mlua::Error::external)?;
    unsafe {
        ffi::sqlite3_set_authorizer(conn.handle(), Some(deny_attach), std::ptr::null_mut());
        ffi::sqlite3_progress_handler(conn.handle(), 100_000, Some(stop_when_too_long), std::ptr::null_mut());
    }
    let _ = conn.execute_batch("PRAGMA journal_mode=DELETE; PRAGMA synchronous=NORMAL;");
    let conn = Arc::new(Mutex::new(Db::new(conn)));
    let last_error: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let t = lua.create_table()?;

    *SQLQ.lock() = Some((conn.clone(), last_error.clone()));
    t.set("Query", unsafe { lua.create_c_function(sql_query_raw)? })?;
    let c3 = conn.clone();
    let le = last_error.clone();
    t.set(
        "QueryTyped",
        lua.create_function(move |lua: &Lua, (q, args): (mlua::String, Variadic<Value>)| {
            let mut params = Vec::with_capacity(args.len());
            for (i, a) in args.iter().enumerate() {
                match to_param(a) {
                    Some(p) => params.push(p),
                    None => {
                        let e = format!("unsupported parameter type at index {}", i + 1);
                        set_error(lua, Some(&e));
                        *le.lock() = Some(e);
                        return Ok(Value::Boolean(false));
                    }
                }
            }
            let rows = {
                let mut conn = c3.lock();
                unsafe { run_db(&mut conn, &q.as_bytes(), Some(&params)) }
            };
            let rows = match rows {
                Ok(r) => r,
                Err(e) => {
                    set_error(lua, Some(&e));
                    *le.lock() = Some(e);
                    return Ok(Value::Boolean(false));
                }
            };
            if rows.is_empty() && unsafe { no_statements(&mut c3.lock(), &q.as_bytes()) } {
                let e = unsafe { errmsg(c3.lock().conn.handle()) };
                set_error(lua, Some(&e));
                *le.lock() = Some(e);
                return Ok(Value::Boolean(false));
            }
            let out = lua.create_table_with_capacity(rows.len(), 0)?;
            for (n, row) in rows.into_iter().enumerate() {
                let r = lua.create_table()?;
                for (name, cell, _) in row {
                    match cell {
                        Cell::Null => {}
                        Cell::Int(i) => {
                            if i.unsigned_abs() > 9_007_199_254_740_991 {
                                r.set(name, i.to_string())?
                            } else {
                                r.set(name, i as f64)?
                            }
                        }
                        Cell::Real(f) => r.set(name, f)?,
                        Cell::Text(b) => r.set(name, lua.create_string(&b)?)?,
                    }
                }
                out.raw_set(n + 1, r)?;
            }
            Ok(Value::Table(out))
        })?,
    )?;
    let le = last_error.clone();
    t.set("LastError", lua.create_function(move |_, ()| Ok(le.lock().clone()))?)?;
    lua.globals().set("sql", t)?;
    let _ = ctx(lua);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{run_db, Cell, Db, Param};

    /// A database with a table, and another program that reads it.
    struct Bench {
        dir: std::path::PathBuf,
        db: Db,
        other: rusqlite::Connection,
    }

    impl Bench {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("rusty-sql-{}-{name}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let open = || {
                let conn = rusqlite::Connection::open(dir.join("sv.db")).unwrap();
                conn.busy_timeout(std::time::Duration::from_millis(20)).unwrap();
                conn
            };
            let mut b = Bench { db: Db::new(open()), other: open(), dir };
            b.run("CREATE TABLE t(a INTEGER PRIMARY KEY, b TEXT)").unwrap();
            b
        }

        fn run(&mut self, sql: &str) -> Result<usize, String> {
            unsafe { run_db(&mut self.db, sql.as_bytes(), None) }.map(|rows| rows.len())
        }

        /// The rows that are in the file.
        fn saved(&self) -> Vec<i64> {
            self.other.prepare("SELECT a FROM t ORDER BY a").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
        }
    }

    impl Drop for Bench {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn the_writes_of_a_tick_are_saved_together() {
        let mut b = Bench::new("together");
        b.run("INSERT INTO t VALUES(1, 'x')").unwrap();
        b.run(" replace into t VALUES(2, 'x')").unwrap();
        unsafe { run_db(&mut b.db, b"INSERT INTO t VALUES(?, ?)", Some(&[Param::Int(3), Param::Text(b"y".to_vec())])) }.unwrap();
        b.run("UPDATE t SET b = 'z' WHERE a = 1").unwrap();
        b.run("DELETE FROM t WHERE a = 2").unwrap();
        assert_eq!(b.run("SELECT * FROM t"), Ok(2), "the script sees what it wrote");
        assert_eq!(b.saved(), [0i64; 0]);
        b.db.commit();
        assert_eq!(b.saved(), [1, 3]);
        // A tick that lasts, as the loading of a map, is saved on the way.
        b.run("INSERT INTO t VALUES(4, 'x')").unwrap();
        b.db.since -= super::LONGEST * 2;
        b.run("INSERT INTO t VALUES(5, 'x')").unwrap();
        assert_eq!(b.saved(), [1, 3, 4]);
    }

    #[test]
    fn a_script_keeps_its_own_transactions() {
        let mut b = Bench::new("own");
        b.run("INSERT INTO t VALUES(1, 'x')").unwrap();
        b.run("BEGIN;").unwrap();
        b.run("INSERT INTO t VALUES(2, 'x')").unwrap();
        b.db.commit();
        assert_eq!(b.saved(), [1], "the end of a tick does not close what the script opened");
        b.run("ROLLBACK").unwrap();
        b.run("INSERT INTO t VALUES(3, 'x')").unwrap();
        b.run("INSERT INTO t VALUES(4, 'x'); INSERT INTO t VALUES(5, 'x')").unwrap();
        assert_eq!(b.saved(), [1, 3, 4, 5]);
        b.run("INSERT INTO t VALUES(6, 'x')").unwrap();
        b.run("PRAGMA foreign_keys = OFF").unwrap();
        let rows = unsafe { run_db(&mut b.db, b"PRAGMA foreign_keys", None) }.unwrap();
        assert!(matches!(rows[0][0].1, Cell::Int(0)), "it does nothing inside a transaction");
        b.run("INSERT INTO t VALUES(7, 'x')").unwrap();
        b.run("VACUUM").unwrap();
        assert_eq!(b.saved(), [1, 3, 4, 5, 6, 7]);
    }

    #[test]
    fn an_error_loses_no_other_write() {
        let mut b = Bench::new("error");
        b.run("INSERT INTO t VALUES(1, 'x')").unwrap();
        assert!(b.run("INSERT INTO t VALUES(1, 'again')").is_err());
        b.run("INSERT INTO t VALUES(2, 'x')").unwrap();
        // This one cancels the whole transaction.
        assert!(b.run("INSERT OR ROLLBACK INTO t VALUES(1, 'again')").is_err());
        b.run("INSERT INTO t VALUES(3, 'x')").unwrap();
        b.db.commit();
        assert_eq!(b.saved(), [1, 2, 3]);
        // No room left.
        b.run("PRAGMA max_page_count = 1").unwrap();
        b.run("INSERT INTO t VALUES(4, 'x')").unwrap();
        assert!(b.run("INSERT INTO t VALUES(5, zeroblob(100000))").is_err());
        b.run("INSERT INTO t VALUES(6, 'x')").unwrap();
        b.db.commit();
        assert_eq!(b.saved(), [1, 2, 3, 4, 6]);
        // An error that only shows when the transaction ends.
        b.run("PRAGMA max_page_count = 1000").unwrap();
        b.run("PRAGMA foreign_keys = ON").unwrap();
        b.run("CREATE TABLE u(a INTEGER REFERENCES t(a) DEFERRABLE INITIALLY DEFERRED)").unwrap();
        b.run("INSERT INTO t VALUES(7, 'x')").unwrap();
        b.run("INSERT INTO u VALUES(99)").unwrap();
        b.run("INSERT INTO t VALUES(8, 'x')").unwrap();
        b.db.commit();
        assert!(!b.db.open);
        assert_eq!(b.saved(), [1, 2, 3, 4, 6, 7, 8]);
    }

    #[test]
    fn a_locked_file_is_written_later() {
        let mut b = Bench::new("locked");
        b.run("INSERT INTO t VALUES(1, 'x')").unwrap();
        b.other.execute_batch("BEGIN; SELECT * FROM t;").unwrap();
        b.db.commit();
        assert!(b.run("BEGIN").is_err(), "a script must not end our transaction in place of its own");
        b.run("INSERT INTO t VALUES(2, 'x')").unwrap();
        b.other.execute_batch("COMMIT").unwrap();
        b.db.commit();
        assert_eq!(b.saved(), [1, 2]);
    }

    #[test]
    fn only_a_file_that_is_no_database_is_set_aside() {
        let dir = std::env::temp_dir().join(format!("rusty-sql-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sv.db");
        super::set_broken_aside(&path);
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch("CREATE TABLE t(a); INSERT INTO t VALUES(7);").unwrap();
        drop(conn);
        super::set_broken_aside(&path);
        let conn = rusqlite::Connection::open(&path).unwrap();
        assert_eq!(conn.query_row("SELECT a FROM t", [], |r| r.get::<_, i64>(0)).unwrap(), 7);
        drop(conn);
        std::fs::write(&path, [0x5a; 9000]).unwrap();
        super::set_broken_aside(&path);
        assert!(!path.exists());
        assert_eq!(std::fs::read(dir.join("sv.db.broken1")).unwrap(), [0x5a; 9000]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
