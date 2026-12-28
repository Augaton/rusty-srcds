use crate::{lua_tostring, Runtime};
use mlua::{Function, Lua, RegistryKey, Table, Value};
use parking_lot::{Condvar, Mutex};
use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};
use ureq::RequestExt;

const USER_AGENT: &str = "Valve/Steam HTTP Client 1.0 (4000)";
/// A request keeps its thread until the answer or the timeout, so the limit is per host: one that does not answer
/// only delays its own requests.
const MAX_WORKERS: usize = 32;
const MAX_PER_HOST: usize = 4;
const BODY_LIMIT: u64 = 256 * 1024 * 1024;

struct Job {
    id: u64,
    host: String,
    method: String,
    url: String,
    headers: Vec<(String, String)>,
    body: Option<Vec<u8>>,
    timeout: f64,
}

enum Outcome {
    Ok { code: u16, body: Vec<u8>, headers: Vec<(String, String)> },
    Err(String),
}

struct Callbacks {
    success: Option<RegistryKey>,
    failed: Option<RegistryKey>,
}

pub static HTTP_READY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub static DEFER_PENDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[derive(Default)]
struct Host {
    /// Requests of this host in `ready` or in progress.
    active: usize,
    waiting: VecDeque<Job>,
}

#[derive(Default)]
struct Queue {
    ready: VecDeque<Job>,
    hosts: HashMap<String, Host>,
    workers: usize,
    idle: usize,
    closed: bool,
}

struct Pool {
    queue: Mutex<Queue>,
    wake: Condvar,
    done: Mutex<Vec<(u64, Outcome)>>,
    agent: ureq::Agent,
}

impl Pool {
    fn new() -> Self {
        Self { queue: Default::default(), wake: Condvar::new(), done: Default::default(), agent: make_agent() }
    }

    fn submit(self: &Arc<Self>, job: Job) {
        let mut q = self.queue.lock();
        let host = q.hosts.entry(job.host.clone()).or_default();
        if host.active >= MAX_PER_HOST {
            host.waiting.push_back(job);
            return;
        }
        host.active += 1;
        q.ready.push_back(job);
        if q.idle < q.ready.len() && q.workers < MAX_WORKERS {
            let pool = self.clone();
            let name = format!("lemni-http-{}", q.workers);
            if std::thread::Builder::new().name(name).spawn(move || pool.work()).is_ok() {
                q.workers += 1;
            }
        }
        self.wake.notify_one();
    }

    fn work(&self) {
        let mut q = self.queue.lock();
        loop {
            let Some(job) = q.ready.pop_front() else {
                if q.closed {
                    return;
                }
                q.idle += 1;
                self.wake.wait(&mut q);
                q.idle -= 1;
                continue;
            };
            drop(q);
            let (id, name) = (job.id, job.host.clone());
            let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| perform(&self.agent, job))).unwrap_or_else(|_| Outcome::Err("unsuccessful".into()));
            self.done.lock().push((id, out));
            HTTP_READY.store(true, std::sync::atomic::Ordering::Release);
            q = self.queue.lock();
            let Some(host) = q.hosts.get_mut(&name) else { continue };
            // Behind the other hosts, so that a long list for one does not hold them back.
            if let Some(next) = host.waiting.pop_front() {
                q.ready.push_back(next);
            } else {
                host.active -= 1;
                if host.active == 0 {
                    q.hosts.remove(&name);
                }
            }
        }
    }
}

struct HttpState {
    pool: Arc<Pool>,
    pending: HashMap<u64, Callbacks>,
    next_id: u64,
}

impl Drop for HttpState {
    /// The threads finish the requests already made, then end.
    fn drop(&mut self) {
        self.pool.queue.lock().closed = true;
        self.pool.wake.notify_all();
    }
}

impl Runtime {
    pub fn http_pending(&self) -> usize {
        self.lua.app_data_ref::<Mutex<HttpState>>().map(|s| s.lock().pending.len()).unwrap_or(0)
    }
}

fn title_case(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut up = true;
    for ch in name.chars() {
        if up {
            out.extend(ch.to_uppercase());
        } else {
            out.push(ch);
        }
        up = ch == '-';
    }
    out
}

fn url_encode(s: &[u8]) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for &b in s {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn encode_params(lua: &Lua, t: &Table) -> String {
    let mut parts: Vec<String> = Vec::new();
    for (k, v) in t.clone().pairs::<Value, Value>().flatten() {
        let ks = lua_tostring(lua, &k);
        let vs: Vec<u8> = match &v {
            Value::String(s) => s.as_bytes().to_vec(),
            other => lua_tostring(lua, other).into_bytes(),
        };
        parts.push(format!("{}={}", url_encode(ks.as_bytes()), url_encode(&vs)));
    }
    parts.join("&")
}

/// An address of this machine or of its local network.
fn is_local(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v) => {
            let [a, b, ..] = v.octets();
            // 100.64.0.0/10 is the inside of a provider, and of tunnels such as Tailscale.
            a == 0 || v.is_loopback() || v.is_private() || v.is_link_local() || v.is_broadcast() || (a == 100 && b & 0xc0 == 64)
        }
        IpAddr::V6(v) => v.is_loopback() || v.is_unspecified() || v.segments()[0] & 0xfe00 == 0xfc00 || v.segments()[0] & 0xffc0 == 0xfe80,
    }
}

/// Leaves out local addresses, as srcds does: an addon that loads a URL chosen by a player must not reach the services
/// behind the firewall. Done here rather than on the URL, so that it also covers redirections and the names that lead
/// to a local address.
#[derive(Debug, Default)]
struct PublicOnly(DefaultResolver);

impl Resolver for PublicOnly {
    fn resolve(&self, uri: &ureq::http::Uri, config: &ureq::config::Config, timeout: NextTimeout) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let all = self.0.resolve(uri, config, timeout)?;
        if crate::LOCAL_HTTP.load(std::sync::atomic::Ordering::Relaxed) {
            return Ok(all);
        }
        let mut public = self.empty();
        for a in all.iter().filter(|a| !is_local(a.ip())) {
            public.push(*a);
        }
        if public.is_empty() {
            static TOLD: std::sync::Once = std::sync::Once::new();
            TOLD.call_once(|| tracing::warn!("Refused a web request to {}: local addresses need the launch option -allowlocalhttp", uri.host().unwrap_or("?")));
            return Err(ureq::Error::HostNotFound);
        }
        Ok(public)
    }
}

fn make_agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .user_agent(USER_AGENT)
        .max_redirects(10)
        .input_buffer_size(32 * 1024)
        .output_buffer_size(16 * 1024)
        .max_idle_connections(2)
        .max_idle_connections_per_host(1)
        .max_idle_age(Duration::from_secs(10))
        .build();
    ureq::Agent::with_parts(config, DefaultConnector::default(), PublicOnly::default())
}

fn perform(agent: &ureq::Agent, job: Job) -> Outcome {
    let has_body = job.body.is_some();
    let mut b = ureq::http::Request::builder().method(job.method.as_str()).uri(job.url.as_str());
    for (k, v) in &job.headers {
        b = b.header(k.as_str(), v.as_str());
    }
    let timeout = (job.timeout > 0.0).then(|| Duration::from_secs_f64(job.timeout.min(3600.0)));
    macro_rules! run {
        ($req:expr) => {
            $req.with_agent(agent)
                .configure()
                .timeout_resolve(timeout)
                .timeout_connect(timeout)
                .timeout_send_request(timeout)
                .timeout_send_body(timeout)
                .timeout_recv_response(timeout)
                .timeout_recv_body(timeout)
                .build()
                .run()
        };
    }
    let result = if has_body {
        let req = match b.body(job.body.unwrap_or_default()) {
            Ok(r) => r,
            Err(_) => return Outcome::Err("invalid request".into()),
        };
        run!(req)
    } else {
        let req = match b.body(()) {
            Ok(r) => r,
            Err(_) => return Outcome::Err("invalid request".into()),
        };
        run!(req)
    };
    match result {
        Ok(mut resp) => {
            let code = resp.status().as_u16();
            let headers: Vec<(String, String)> = resp.headers().iter().map(|(k, v)| (title_case(k.as_str()), String::from_utf8_lossy(v.as_bytes()).into_owned())).collect();
            let body = if job.method.eq_ignore_ascii_case("HEAD") {
                Vec::new()
            } else {
                match resp.body_mut().with_config().limit(BODY_LIMIT).read_to_vec() {
                    Ok(b) => b,
                    Err(_) => return Outcome::Err("unsuccessful".into()),
                }
            };
            Outcome::Ok { code, body, headers }
        }
        Err(ureq::Error::Timeout(_)) => Outcome::Err("unsuccessful".into()),
        Err(ureq::Error::BadUri(_)) | Err(ureq::Error::Http(_)) => Outcome::Err("invalid url".into()),
        Err(_) => Outcome::Err("unsuccessful".into()),
    }
}

pub fn install(rt: &Runtime) -> mlua::Result<()> {
    let lua = &rt.lua;
    lua.set_app_data(Mutex::new(HttpState { pool: Arc::new(Pool::new()), pending: HashMap::new(), next_id: 0 }));
    lua.globals().set(
        "HTTP",
        lua.create_function(|lua, req: Value| {
            let Value::Table(req) = req else { return Ok(false) };
            let success: Option<Function> = req.get("success").ok().flatten();
            let failed: Option<Function> = req.get("failed").ok().flatten();
            let url: Option<String> = req.get::<Value>("url").ok().and_then(|v| if let Value::String(s) = v { Some(s.to_string_lossy()) } else { None });
            let method = req.get::<Option<String>>("method").ok().flatten().unwrap_or_else(|| "GET".into()).to_ascii_uppercase();
            let fail_now = |reason: &str| -> mlua::Result<bool> {
                if let Some(f) = &failed {
                    let defer: Option<Function> = crate::ienv(&lua).get("__lemni_defer").ok();
                    if let Some(d) = defer {
                        d.call::<()>((f.clone(), reason))?;
                    }
                }
                Ok(false)
            };
            if !matches!(method.as_str(), "GET" | "POST" | "HEAD" | "PUT" | "DELETE" | "PATCH" | "OPTIONS") {
                return fail_now("invalid request");
            }
            let Some(mut url) = url else { return fail_now("invalid url") };
            url = url.trim().to_string();
            let lower = url.to_ascii_lowercase();
            if !(lower.starts_with("http://") || lower.starts_with("https://")) || url.len() <= 8 {
                return fail_now("invalid url");
            }
            let params: Option<Table> = req.get("parameters").ok().flatten();
            let body_v: Option<mlua::String> = req.get("body").ok().flatten();
            let ctype: Option<String> = req.get("type").ok().flatten();
            let timeout: f64 = req.get::<Option<f64>>("timeout").ok().flatten().unwrap_or(60.0);
            let mut headers: Vec<(String, String)> = Vec::new();
            if let Some(h) = req.get::<Option<Table>>("headers").ok().flatten() {
                for (k, v) in h.pairs::<Value, Value>().flatten() {
                    headers.push((lua_tostring(lua, &k), lua_tostring(lua, &v)));
                }
            }
            let has_header = |hs: &Vec<(String, String)>, n: &str| hs.iter().any(|(k, _)| k.eq_ignore_ascii_case(n));
            let mut body: Option<Vec<u8>> = None;
            if let Some(b) = body_v {
                body = Some(b.as_bytes().to_vec());
                if !has_header(&headers, "content-type") {
                    headers.push(("Content-Type".into(), ctype.clone().unwrap_or_else(|| "text/plain; charset=utf-8".into())));
                }
            } else if let Some(p) = &params {
                let enc = encode_params(lua, p);
                if method == "POST" {
                    body = Some(enc.into_bytes());
                    if !has_header(&headers, "content-type") {
                        headers.push(("Content-Type".into(), "application/x-www-form-urlencoded".into()));
                    }
                } else if (method == "GET" || method == "HEAD") && !enc.is_empty() {
                    url.push(if url.contains('?') { '&' } else { '?' });
                    url.push_str(&enc);
                }
            }
            if body.is_none() && matches!(method.as_str(), "POST" | "PUT" | "PATCH") {
                body = Some(Vec::new());
            }
            let Ok(uri) = ureq::http::Uri::try_from(url.as_str()) else { return fail_now("invalid url") };
            let host = uri.host().unwrap_or_default().to_ascii_lowercase();
            let success_key = success.map(|f| lua.create_registry_value(f)).transpose()?;
            let failed_key = failed.map(|f| lua.create_registry_value(f)).transpose()?;
            let st_ref = lua.app_data_ref::<Mutex<HttpState>>().ok_or_else(|| mlua::Error::runtime("http state missing"))?;
            let mut st = st_ref.lock();
            st.next_id += 1;
            let id = st.next_id;
            st.pending.insert(id, Callbacks { success: success_key, failed: failed_key });
            st.pool.submit(Job { id, host, method, url, headers, body, timeout });
            Ok(true)
        })?,
    )?;
    Ok(())
}

pub fn pump(rt: &Runtime) {
    let lua = &rt.lua;
    if HTTP_READY.swap(false, std::sync::atomic::Ordering::AcqRel) {
        pump_http(rt);
    }
    super::game::flush_cvar_changes(lua);
    if DEFER_PENDING.swap(false, std::sync::atomic::Ordering::AcqRel) {
        let run: Option<Function> = crate::ienv(lua).get("__lemni_run_deferred").ok();
        if let Some(f) = run {
            if let Err(e) = f.call::<()>(()) {
                rt.report_error(&e);
            }
        }
    }
}

fn pump_http(rt: &Runtime) {
    let lua = &rt.lua;
    let ready: Vec<(Callbacks, Outcome)> = {
        let Some(st_ref) = lua.app_data_ref::<Mutex<HttpState>>() else { return };
        let mut st = st_ref.lock();
        let done: Vec<(u64, Outcome)> = std::mem::take(&mut *st.pool.done.lock());
        done.into_iter().filter_map(|(id, o)| st.pending.remove(&id).map(|cb| (cb, o))).collect()
    };
    for (cb, outcome) in ready {
        let r: mlua::Result<()> = (|| {
            match outcome {
                Outcome::Ok { code, body, headers } => {
                    if let Some(k) = &cb.success {
                        let f: Function = lua.registry_value(k)?;
                        let ht = lua.create_table()?;
                        for (k, v) in headers {
                            ht.set(k, v)?;
                        }
                        f.call::<()>((code, lua.create_string(&body)?, ht))?;
                    }
                }
                Outcome::Err(reason) => {
                    if let Some(k) = &cb.failed {
                        let f: Function = lua.registry_value(k)?;
                        f.call::<()>(reason)?;
                    }
                }
            }
            Ok(())
        })();
        if let Some(k) = cb.success {
            let _ = lua.remove_registry_value(k);
        }
        if let Some(k) = cb.failed {
            let _ = lua.remove_registry_value(k);
        }
        if let Err(e) = r {
            rt.report_error(&e);
        }
    }
}
