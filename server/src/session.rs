use crate::net::NetHandle;
use bitbuf::{BitReader, BitWriter};
use netchan::{NetChannel, Received};
use proto::msg::{self, Bits, Msg};
use proto::{lzss, split};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::Instant;

pub const SIGNON_CONNECTED: u8 = 2;
pub const SIGNON_NEW: u8 = 3;
pub const SIGNON_PRESPAWN: u8 = 4;
pub const SIGNON_SPAWN: u8 = 5;
pub const SIGNON_FULL: u8 = 6;

/// Client settings kept per player. A stock client sends about 100; the rest is somebody filling our memory.
const MAX_USERINFO_KEYS: usize = 512;

/// Reliable messages that may wait for a player in game before the server drops them. The stock server gives up
/// at 240 kB, so an addon that works there never comes near.
const MAX_RELIABLE_BACKLOG: usize = 1 << 20;

/// The same while the player still loads: string tables, sounds and entity baselines go through the same queue.
const MAX_SIGNON_BACKLOG: usize = 16 << 20;

/// Names reach the console, the logs, RCON and server queries, where a control character would forge output.
/// 127 bytes is what the userinfo string table can carry.
pub fn clean_name(s: &str) -> String {
    let mut n: String = s.chars().filter(|c| !c.is_control()).collect();
    n.truncate(n.floor_char_boundary(127));
    if n.is_empty() {
        n.push_str("unnamed");
    }
    n
}

/// Whether a client in signon state `current` may announce `state`. The client drives the handshake, so without
/// this it could skip the steps that create its player or run the spawn hooks again and again.
/// `idle` is true when everything queued for it was delivered: only then is a restarted handshake honoured.
pub fn signon_allowed(current: u8, state: u8, same_map: bool, idle: bool) -> bool {
    match state {
        SIGNON_CONNECTED => current < SIGNON_CONNECTED || current < SIGNON_SPAWN && idle,
        SIGNON_NEW..=SIGNON_FULL => state == current + 1 && same_map,
        _ => false,
    }
}

pub struct Client {
    pub slot: usize,
    pub addr: SocketAddr,
    pub challenge: u32,
    pub client_challenge: u32,
    pub name: String,
    pub steam_id: u64,
    pub chan: NetChannel,
    pub signon: u8,
    pub connected_at: Instant,
    pub last_packet: Instant,
    pub userinfo: HashMap<String, String>,
    pub userinfo_dirty: bool,
    pub userinfo_gen: u64,
    pub lag_key: (u64, i32, i32, u32, u32),
    pub lag_val: (f32, bool),
    pub tx_tick: i32,
    pub tx_bits: Option<std::sync::Arc<Vec<u64>>>,
    pub listen_events: [u32; 16],
    pub next_name_change: f64,
    pub acked_tick: i32,
    pub nw_sync_at: Option<std::time::Instant>,
    pub resync_at: Option<std::time::Instant>,
    pub keys_down: Vec<u8>,
    pub recreate_pending: bool,
    pub hold_scripted: Option<std::time::Instant>,
    pub view_ent: u32,
    pub full_wait: Option<(u32, std::time::Instant)>,
    pub keys_cmd: i32,
    pub snapshot_tick: Option<i32>,
    pub signon_rec: Option<u32>,
    pub snapshot_max_entries: u32,
    pub send_table_crc: Option<u32>,
    pub split_seq: i32,
    pub traffic: [u64; 4],
    pub pending_events: Vec<ClientEvent>,
    pub user_id: i32,
    pub frames: world::ClientFrames,
    pub tables_tick: u64,
    pub last_full: u32,
    pub table_acked: u64,
    pub nopack: bool,
    pub sent_stamps: std::collections::VecDeque<(u32, u64)>,
    pub unreliable: Vec<Msg>,
    pub snd_q: Vec<proto::sound::SoundInfo>,
    pub te_q: Vec<std::sync::Arc<tempent::SharedTe>>,
    pub next_send: Instant,
    pub rate: f32,
    pub update_rate: f32,
    pub overflowed: bool,
}

#[derive(Debug, Clone)]
pub enum ClientEvent {
    Signon(u8, i32),
    StringCmd(String),
    Disconnect(String),
    UserCmds { new: u32, backup: u32, data: Bits },
    GMod(Bits),
    ClientInfo(u32),
    Voice(Bits),
    NameChange(String, String),
    FileRequest(u32, u32),
}

impl Client {
    pub fn new(slot: usize, addr: SocketAddr, name: String, steam_id: u64, challenge: u32) -> Self {
        let mut chan = NetChannel::new(challenge);
        if crate::net::p2p_id(&addr).is_some() {
            chan.frag_size = netchan::P2P_FRAG_SIZE;
            chan.max_fragments_per_packet = 8;
        }
        Self {
            slot,
            addr,
            challenge,
            client_challenge: 0,
            name,
            steam_id,
            chan,
            signon: 0,
            connected_at: Instant::now(),
            last_packet: Instant::now(),
            userinfo: HashMap::new(),
            userinfo_dirty: true,
            userinfo_gen: 1,
            lag_key: (0, 0, 0, 0, 0),
            lag_val: (0.0, false),
            tx_tick: i32::MIN,
            tx_bits: None,
            listen_events: [0; 16],
            next_name_change: 0.0,
            acked_tick: -1,
            nw_sync_at: None,
            resync_at: None,
            keys_down: Vec::new(),
            recreate_pending: false,
            hold_scripted: None,
            view_ent: 0,
            full_wait: None,
            keys_cmd: i32::MIN,
            snapshot_tick: None,
            signon_rec: None,
            snapshot_max_entries: 0,
            send_table_crc: None,
            split_seq: 1,
            traffic: [0; 4],
            pending_events: Vec::new(),
            user_id: 0,
            frames: world::ClientFrames::default(),
            tables_tick: 0,
            last_full: 0,
            table_acked: 0,
            nopack: false,
            sent_stamps: std::collections::VecDeque::new(),
            unreliable: Vec::new(),
            snd_q: Vec::new(),
            te_q: Vec::new(),
            next_send: Instant::now(),
            rate: 1_048_576.0,
            update_rate: 66.0,
            overflowed: false,
        }
    }

    pub fn entity_index(&self) -> u32 {
        self.slot as u32 + 1
    }

    /// Queues messages that must arrive. A player who does not keep up is marked as overflowed, and the server
    /// drops them on its next tick: without a limit, one player who stops acknowledging holds all that the
    /// server broadcasts in memory.
    pub fn queue_reliable(&mut self, msgs: &[Msg]) {
        if self.overflowed {
            return;
        }
        let mut w = BitWriter::with_capacity(1024);
        for m in msgs {
            msg::encode(m, &mut w);
        }
        self.chan.queue_reliable_bits(&w);
        let limit = if self.signon >= SIGNON_FULL { MAX_RELIABLE_BACKLOG } else { MAX_SIGNON_BACKLOG };
        self.overflowed = self.chan.pending_message_bytes() > limit;
    }

    pub fn process_packet(&mut self, data: &[u8]) -> Result<(), netchan::NetError> {
        self.traffic[2] += data.len() as u64 + 28;
        self.traffic[3] += 1;
        let inc = self.chan.process(data)?;
        self.last_packet = Instant::now();
        for r in &inc.reliable {
            if let Received::Messages(m) = r {
                let mut rd = BitReader::new(m);
                self.consume(&mut rd);
            }
        }
        let mut rd = inc.unreliable_reader();
        self.consume(&mut rd);
        Ok(())
    }

    fn consume(&mut self, r: &mut BitReader) {
        while r.remaining() >= msg::NETMSG_TYPE_BITS as usize {
            let m = match msg::decode(r, msg::Dir::ClientToServer) {
                Ok(m) => m,
                Err(e) => {
                    tracing::debug!("client {} bad message: {e}", self.name);
                    return;
                }
            };
            match m {
                Msg::ListenEvents(mask) => self.listen_events = mask,
                Msg::SetConVar(vars) => {
                    self.userinfo_dirty = true;
                    for (k, mut v) in vars {
                        if self.userinfo.len() >= MAX_USERINFO_KEYS && !self.userinfo.contains_key(&k) {
                            continue;
                        }
                        if k.eq_ignore_ascii_case("name") {
                            v = clean_name(&v);
                            if !self.name.is_empty() && self.name != *v {
                                self.pending_events.push(ClientEvent::NameChange(self.name.clone(), v.clone()));
                            }
                            self.name = v.clone();
                        }
                        if k.eq_ignore_ascii_case("rate") {
                            if let Ok(r) = v.trim().parse::<f32>() {
                                self.rate = r;
                            }
                        }
                        if k.eq_ignore_ascii_case("cl_updaterate") {
                            if let Ok(r) = v.trim().parse::<f32>() {
                                self.update_rate = r;
                            }
                        }
                        self.userinfo.insert(k, v);
                        self.userinfo_gen += 1;
                    }
                }
                Msg::SignonState { state, spawn_count } => self.pending_events.push(ClientEvent::Signon(state, spawn_count)),
                Msg::Tick { tick, .. } => self.acked_tick = tick,
                Msg::StringCmd(s) => self.pending_events.push(ClientEvent::StringCmd(s)),
                Msg::Disconnect(s) => self.pending_events.push(ClientEvent::Disconnect(s)),
                Msg::Move { new_commands, backup_commands, data } => {
                    self.pending_events.push(ClientEvent::UserCmds { new: new_commands, backup: backup_commands, data })
                }
                Msg::GModClientToServer(b) => self.pending_events.push(ClientEvent::GMod(b)),
                Msg::ClcVoiceData(b) => self.pending_events.push(ClientEvent::Voice(b)),
                Msg::File { transfer_id, request: Some((_, idx)) } => self.pending_events.push(ClientEvent::FileRequest(transfer_id, idx)),
                Msg::ClientInfo(ci) => {
                    self.send_table_crc = Some(ci.send_table_crc);
                    self.pending_events.push(ClientEvent::ClientInfo(ci.send_table_crc));
                }
                _ => {}
            }
        }
    }

    pub fn transmit(&mut self, net: &NetHandle, unreliable: Option<&BitWriter>) -> usize {
        let pkt = self.chan.transmit(unreliable);
        self.traffic[0] += pkt.len() as u64 + 28;
        self.traffic[1] += 1;
        send_framed(net, self.addr, &pkt, &mut self.split_seq);
        pkt.len()
    }
}

pub fn send_framed(net: &NetHandle, to: SocketAddr, pkt: &[u8], split_seq: &mut i32) {
    if pkt.len() <= split::MAX_ROUTABLE_PAYLOAD {
        net.send(to, pkt);
        return;
    }
    let p2p = crate::net::p2p_id(&to).is_some();
    let body = match if pkt.len() >= 4096 && !p2p { lzss::compress(pkt) } else { None } {
        Some(c) if c.len() + 4 < pkt.len() => {
            let mut v = Vec::with_capacity(c.len() + 4);
            v.extend_from_slice(&proto::COMPRESSED_HEADER.to_le_bytes());
            v.extend_from_slice(&c);
            v
        }
        _ => pkt.to_vec(),
    };
    if body.len() <= split::MAX_ROUTABLE_PAYLOAD || p2p {
        net.send(to, &body);
        return;
    }
    *split_seq = split_seq.wrapping_add(1) & 0x7fff_ffff;
    match split::split(&body, *split_seq, split::DEFAULT_SPLIT_SIZE) {
        Ok(parts) => net.send_split(to, parts),
        Err(_) => tracing::warn!("packet to {to} too large to split: {} bytes ({} raw)", body.len(), pkt.len()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_cannot_forge_output() {
        assert_eq!(clean_name("Bob\n\"x\" entered\u{7f}"), "Bob\"x\" entered");
        assert_eq!(clean_name("\u{1}"), "unnamed");
        let long = clean_name(&"é".repeat(200));
        assert_eq!(long.len(), 126);
        assert!(long.chars().all(|c| c == 'é'));
    }

    #[test]
    fn a_player_who_acknowledges_nothing_overflows() {
        let kilobyte = [Msg::StringCmd("x".repeat(1000))];
        let mut c = Client::new(0, "127.0.0.1:27005".parse().unwrap(), "a".into(), 0, 1);
        for _ in 0..2000 {
            c.queue_reliable(&kilobyte);
        }
        assert!(!c.overflowed, "a player who loads may have more to receive");
        c.signon = SIGNON_FULL;
        c.queue_reliable(&kilobyte);
        assert!(c.overflowed);
        let held = c.chan.pending_message_bytes();
        c.queue_reliable(&kilobyte);
        assert_eq!(c.chan.pending_message_bytes(), held, "nothing more is stored for a player about to be dropped");
    }

    #[test]
    fn signon_follows_the_handshake() {
        for (from, to) in [(0, 2), (2, 3), (3, 4), (4, 5), (5, 6)] {
            assert!(signon_allowed(from, to, true, false), "{from} -> {to}");
        }
        assert!(signon_allowed(4, 2, false, true));
        assert!(!signon_allowed(2, 2, false, false));
        for (from, to) in [(0, 3), (2, 5), (5, 5), (6, 5), (6, 2), (5, 2), (6, 7), (0, 0), (2, 255)] {
            assert!(!signon_allowed(from, to, true, true), "{from} -> {to}");
        }
        assert!(!signon_allowed(4, 5, false, true));
    }
}
