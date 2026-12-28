use crate::query::QueryState;
use crossbeam_channel::{Receiver, Sender};
use parking_lot::RwLock;
use proto::{classify, split, PacketKind};
use std::collections::HashMap;
use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};

const P2P_PREFIX: u64 = 0xfd70_3270_0000_0000;

pub fn p2p_addr(steam_id: u64) -> SocketAddr {
    let ip = std::net::Ipv6Addr::from(((P2P_PREFIX as u128) << 64) | steam_id as u128);
    SocketAddr::new(std::net::IpAddr::V6(ip), 0)
}

pub fn p2p_id(a: &SocketAddr) -> Option<u64> {
    match a {
        SocketAddr::V6(v) if a.port() == 0 => {
            let n = u128::from(*v.ip());
            ((n >> 64) as u64 == P2P_PREFIX).then_some(n as u64)
        }
        _ => None,
    }
}

pub fn display_addr(a: &SocketAddr) -> String {
    match p2p_id(a) {
        Some(id) => format!("p2p:{id}"),
        None => a.to_string(),
    }
}

fn raw_send(socket: &UdpSocket, data: &[u8], to: SocketAddr) {
    match p2p_id(&to) {
        Some(id) => crate::steam::send_p2p(id, data),
        None => {
            let _ = socket.send_to(data, to);
        }
    }
}

pub enum Inbound {
    Connectionless { from: SocketAddr, data: Vec<u8> },
    Netchan { from: SocketAddr, data: Vec<u8> },
}

impl Inbound {
    fn data(&self) -> &[u8] {
        match self {
            Inbound::Connectionless { data, .. } | Inbound::Netchan { data, .. } => data,
        }
    }
}

#[derive(Clone)]
pub struct NetHandle {
    socket: Arc<UdpSocket>,
    out: Sender<Outbound>,
    split_rate: Arc<std::sync::atomic::AtomicU64>,
}

enum Outbound {
    One(SocketAddr, Vec<u8>),
    Split(SocketAddr, Vec<Vec<u8>>),
}

struct Dest {
    queue: std::collections::VecDeque<Vec<u8>>,
    next: Instant,
}

fn send_loop(socket: Arc<UdpSocket>, rx: Receiver<Outbound>, rate: Arc<std::sync::atomic::AtomicU64>) {
    let mut dests: HashMap<SocketAddr, Dest> = HashMap::new();
    loop {
        let job = if dests.is_empty() {
            match rx.recv() {
                Ok(j) => Some(j),
                Err(_) => return,
            }
        } else {
            match rx.recv_timeout(Duration::from_micros(250)) {
                Ok(j) => Some(j),
                Err(crossbeam_channel::RecvTimeoutError::Timeout) => None,
                Err(_) => return,
            }
        };
        let mut jobs: Vec<Outbound> = job.into_iter().collect();
        while let Ok(j) = rx.try_recv() {
            jobs.push(j);
        }
        let now = Instant::now();
        for j in jobs {
            match j {
                Outbound::One(to, data) => match dests.get_mut(&to) {
                    Some(d) => d.queue.push_back(data),
                    None => raw_send(&socket, &data, to),
                },
                Outbound::Split(to, parts) => {
                    let d = dests.entry(to).or_insert_with(|| Dest { queue: std::collections::VecDeque::new(), next: now });
                    d.queue.extend(parts);
                }
            }
        }
        let bps = rate.load(std::sync::atomic::Ordering::Relaxed).max(1000) as f64;
        let now = Instant::now();
        dests.retain(|to, d| {
            if d.next < now - Duration::from_millis(2) {
                d.next = now;
            }
            while d.next <= now {
                let Some(p) = d.queue.pop_front() else { break };
                raw_send(&socket, &p, *to);
                d.next += Duration::from_secs_f64(p.len() as f64 / bps);
            }
            !d.queue.is_empty()
        });
    }
}

impl NetHandle {
    pub fn send(&self, to: SocketAddr, data: &[u8]) {
        let _ = self.out.send(Outbound::One(to, data.to_vec()));
    }

    /// Sends from the calling thread. For the answers to queries: in a flood of them, waking the sender thread for
    /// each costs more than the answer.
    fn send_now(&self, to: SocketAddr, data: &[u8]) {
        raw_send(&self.socket, data, to);
    }

    pub fn send_split(&self, to: SocketAddr, parts: Vec<Vec<u8>>) {
        let _ = self.out.send(Outbound::Split(to, parts));
    }

    pub fn set_split_rate(&self, bps: f32) {
        self.split_rate.store(bps.max(1000.0) as u64, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.socket.local_addr().unwrap()
    }
}

pub fn bind(addr: SocketAddr) -> std::io::Result<UdpSocket> {
    let sock = socket2::Socket::new(socket2::Domain::for_address(addr), socket2::Type::DGRAM, Some(socket2::Protocol::UDP))?;
    let _ = sock.set_recv_buffer_size(8 << 20);
    let _ = sock.set_send_buffer_size(8 << 20);
    // After _restart the previous process may still be closing.
    let mut tries = if cfg!(windows) { 20 } else { 0 };
    while let Err(e) = sock.bind(&addr.into()) {
        if tries == 0 || e.kind() != std::io::ErrorKind::AddrInUse {
            return Err(e);
        }
        tries -= 1;
        std::thread::sleep(Duration::from_millis(250));
    }
    let s: UdpSocket = sock.into();
    #[cfg(windows)]
    disable_connreset(&s);
    Ok(s)
}

#[cfg(windows)]
fn disable_connreset(s: &UdpSocket) {
    use std::os::windows::io::AsRawSocket;
    const SIO_UDP_CONNRESET: u32 = 0x9800_000C;
    let mut enable: u32 = 0;
    let mut ret: u32 = 0;
    unsafe {
        windows_sys::Win32::Networking::WinSock::WSAIoctl(
            s.as_raw_socket() as _,
            SIO_UDP_CONNRESET,
            &mut enable as *mut _ as *mut _,
            4,
            std::ptr::null_mut(),
            0,
            &mut ret,
            std::ptr::null_mut(),
            None,
        );
    }
}

/// Without its network threads the server hears and answers nobody: a panic in one costs a packet, not the thread.
pub fn keep_running(f: impl Fn()) {
    while std::panic::catch_unwind(std::panic::AssertUnwindSafe(&f)).is_err() {
        tracing::error!("internal error in the network thread, it goes on: please report the lines above");
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub fn spawn(socket: UdpSocket, query: Arc<RwLock<QueryState>>) -> (NetHandle, Receiver<Inbound>) {
    let socket = Arc::new(socket);
    let (tx, rx) = crossbeam_channel::bounded(65536);
    let (otx, orx) = crossbeam_channel::unbounded();
    let split_rate = Arc::new(std::sync::atomic::AtomicU64::new(1_048_576));
    let handle = NetHandle { socket: socket.clone(), out: otx, split_rate: split_rate.clone() };
    let s2 = socket.clone();
    std::thread::Builder::new()
        .name("net-send".into())
        .spawn(move || {
            crate::settings::pin_helper(0);
            keep_running(|| send_loop(s2.clone(), orx.clone(), split_rate.clone()))
        })
        .unwrap();
    let h2 = handle.clone();
    let (tx2, q2, h3) = (tx.clone(), query.clone(), handle.clone());
    std::thread::Builder::new()
        .name("net-recv".into())
        .spawn(move || {
            crate::settings::pin_helper(0);
            keep_running(|| recv_loop(socket.clone(), tx.clone(), query.clone(), h2.clone()))
        })
        .unwrap();
    std::thread::Builder::new()
        .name("net-p2p".into())
        .spawn(move || {
            crate::settings::pin_helper(0);
            keep_running(|| p2p_loop(tx2.clone(), q2.clone(), h3.clone()))
        })
        .unwrap();
    (handle, rx)
}

/// Memory for packets whose parts are still arriving, all senders together.
const MAX_SPLIT_BYTES: usize = 64 << 20;

struct RecvState {
    splits: HashMap<SocketAddr, (split::Reassembler, Instant)>,
    split_bytes: usize,
    last_gc: Instant,
    responder: a2s::Responder,
}

impl RecvState {
    fn new() -> Self {
        RecvState { splits: HashMap::new(), split_bytes: 0, last_gc: Instant::now(), responder: a2s::Responder::default() }
    }

    /// Keeps a part of a split packet. Gives the whole packet with its last part.
    fn reassemble(&mut self, from: SocketAddr, part: &[u8]) -> Option<Vec<u8>> {
        // A flood of forged first parts: start over rather than keep them or refuse everybody else.
        if self.splits.len() > 4096 || self.split_bytes + part.len() > MAX_SPLIT_BYTES {
            self.splits.clear();
            self.split_bytes = 0;
        }
        let (parts, last) = self.splits.entry(from).or_insert_with(|| (split::Reassembler::default(), Instant::now()));
        *last = Instant::now();
        let before = parts.held();
        let full = parts.push(part);
        self.split_bytes = self.split_bytes - before + parts.held();
        full.ok().flatten()
    }

    fn forget_splits(&mut self, older_than: Duration) {
        let bytes = &mut self.split_bytes;
        self.splits.retain(|_, (parts, last)| {
            let keep = last.elapsed() < older_than;
            if !keep {
                *bytes -= parts.held();
            }
            keep
        });
    }
}

fn p2p_loop(tx: Sender<Inbound>, query: Arc<RwLock<QueryState>>, out: NetHandle) {
    let mut st = RecvState::new();
    let mut buf = Vec::with_capacity(65536);
    loop {
        if !crate::steam::p2p_active() {
            std::thread::sleep(Duration::from_millis(250));
            continue;
        }
        let mut any = false;
        while let Some(id) = crate::steam::read_p2p(&mut buf) {
            any = true;
            handle_packet(&mut st, buf.clone(), p2p_addr(id), &tx, &query, &out);
        }
        if !any {
            std::thread::sleep(Duration::from_micros(500));
        }
    }
}

/// Whether a packet waits in the socket.
#[cfg(target_os = "linux")]
fn readable(socket: &UdpSocket) -> bool {
    use std::os::fd::AsRawFd;
    let mut p = libc::pollfd { fd: socket.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    unsafe { libc::poll(&mut p, 1, 0) != 0 }
}

/// Elsewhere the timers may be too coarse for a pause, so there is always one more packet to read.
#[cfg(not(target_os = "linux"))]
fn readable(_: &UdpSocket) -> bool {
    true
}

fn recv_loop(socket: Arc<UdpSocket>, tx: Sender<Inbound>, query: Arc<RwLock<QueryState>>, out: NetHandle) {
    let mut buf = vec![0u8; 65536];
    let mut st = RecvState::new();
    let (mut count, mut since) = (0, Instant::now());
    loop {
        // In a flood, sleeping and waking up for each packet costs more than the packet. Past 32 000 packets per
        // second a short pause lets them gather in the socket; 128 players send less than half of that. Never while
        // some still wait: reading them late would fill the socket, and it would drop those of the players too.
        count += 1;
        if count == 16 {
            if since.elapsed() < Duration::from_micros(500) && !readable(&socket) {
                std::thread::sleep(Duration::from_micros(300));
            }
            (count, since) = (0, Instant::now());
        }
        let (n, from) = match socket.recv_from(&mut buf) {
            Ok(v) => v,
            Err(_) => continue,
        };
        if crate::bans::ip_filtered(from.ip()) {
            continue;
        }
        handle_packet(&mut st, buf[..n].to_vec(), from, &tx, &query, &out);
    }
}

/// Memory for the packets that wait for the next tick. A map change can take many seconds, and a flood of large
/// packets during it must not fill the memory of the machine.
const MAX_WAITING_BYTES: usize = 64 << 20;
static WAITING_BYTES: AtomicUsize = AtomicUsize::new(0);

fn deliver(tx: &Sender<Inbound>, p: Inbound) {
    let n = p.data().len();
    if WAITING_BYTES.fetch_add(n, Relaxed) + n > MAX_WAITING_BYTES || tx.try_send(p).is_err() {
        WAITING_BYTES.fetch_sub(n, Relaxed);
    }
}

/// The next packet that arrived.
pub fn next_packet(rx: &Receiver<Inbound>) -> Option<Inbound> {
    let p = rx.try_recv().ok()?;
    WAITING_BYTES.fetch_sub(p.data().len(), Relaxed);
    Some(p)
}

pub static INFO_SERVED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn handle_packet(st: &mut RecvState, mut data: Vec<u8>, from: SocketAddr, tx: &Sender<Inbound>, query: &Arc<RwLock<QueryState>>, out: &NetHandle) {
    {
        if st.last_gc.elapsed() > Duration::from_secs(5) {
            st.forget_splits(Duration::from_secs(10));
            st.last_gc = Instant::now();
        }
        if classify(&data) == Some(PacketKind::Split) {
            let Some(full) = st.reassemble(from, &data) else { return };
            data = full;
        }
        let responder = &mut st.responder;
        match classify(&data) {
            Some(PacketKind::Connectionless) => {
                if matches!(data.get(4), Some(b'T' | b'U' | b'V' | b'W')) {
                    let q = query.read();
                    if let Some(resp) = responder.handle(from.ip(), &data, &*q) {
                        if data.get(4) == Some(&b'T') && resp.get(4) == Some(&0x49) {
                            INFO_SERVED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        }
                        if resp.len() > split::MAX_ROUTABLE_PAYLOAD && p2p_id(&from).is_none() {
                            if let Ok(parts) = split::split(&resp, rand::random::<i32>() & 0x7fff_ffff, split::DEFAULT_SPLIT_SIZE) {
                                for p in parts {
                                    out.send_now(from, &p);
                                }
                            }
                        } else {
                            out.send_now(from, &resp);
                        }
                    }
                    return;
                }
                if !matches!(data.get(4), Some(&proto::connless::A2S_GETCHALLENGE | &proto::connless::C2S_CONNECT)) {
                    crate::steam::handle_incoming(&data, from);
                    return;
                }
                deliver(tx, Inbound::Connectionless { from, data });
            }
            Some(PacketKind::Compressed) | Some(PacketKind::Netchan) => {
                deliver(tx, Inbound::Netchan { from, data });
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packets_that_wait_for_a_tick_have_a_limit_in_memory() {
        let (tx, rx) = crossbeam_channel::bounded(65536);
        let from = SocketAddr::from(([127, 0, 0, 1], 1));
        for _ in 0..100 {
            deliver(&tx, Inbound::Netchan { from, data: vec![0; 1 << 20] });
        }
        assert_eq!(rx.len(), 64);
        assert!(next_packet(&rx).is_some());
        deliver(&tx, Inbound::Netchan { from, data: vec![0; 1 << 20] });
        assert_eq!(rx.len(), 64, "a packet that was read leaves its place");
        while next_packet(&rx).is_some() {}
        assert_eq!(WAITING_BYTES.load(Relaxed), 0);
    }

    #[test]
    fn split_packets_are_counted_until_they_are_complete_or_forgotten() {
        let mut st = RecvState::new();
        let from = |port| SocketAddr::from(([127, 0, 0, 1], port));
        let payload = vec![7u8; 5000];
        let parts = split::split(&payload, 1, split::DEFAULT_SPLIT_SIZE).unwrap();
        let body = |part: &[u8]| part.len() - split::SPLIT_HEADER_SIZE;

        for (i, part) in parts.iter().enumerate() {
            let full = st.reassemble(from(1), part);
            assert_eq!(full.is_some(), i + 1 == parts.len());
            assert!(full.is_none_or(|f| f == payload));
        }
        assert_eq!(st.split_bytes, 0, "nothing is held once the packet is complete");

        st.reassemble(from(1), &parts[0]);
        st.reassemble(from(1), &parts[0]);
        st.reassemble(from(2), &parts[1]);
        assert_eq!(st.split_bytes, body(&parts[0]) + body(&parts[1]), "a repeated part counts once");
        // The sender gave up on that packet and starts another.
        let next = split::split(&payload, 2, split::DEFAULT_SPLIT_SIZE).unwrap();
        st.reassemble(from(1), &next[4]);
        assert_eq!(st.split_bytes, body(&next[4]) + body(&parts[1]));

        st.forget_splits(Duration::from_secs(10));
        assert_eq!(st.splits.len(), 2);
        st.forget_splits(Duration::ZERO);
        assert_eq!((st.splits.len(), st.split_bytes), (0, 0));

        st.split_bytes = MAX_SPLIT_BYTES;
        st.reassemble(from(3), &parts[0]);
        assert_eq!((st.splits.len(), st.split_bytes), (1, body(&parts[0])), "past the limit it starts over");
    }
}
