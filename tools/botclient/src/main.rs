use anyhow::{bail, Result};
use bitbuf::{BitReader, BitWriter};
use netchan::{NetChannel, Received};
use proto::connless;
use proto::msg::{self, Bits, ClientInfo, Msg};
use proto::usercmd::UserCmd;
use proto::{classify, lzss, split, PacketKind};
use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

static CAPTURE: std::sync::Mutex<Option<(std::fs::File, Option<Instant>)>> = std::sync::Mutex::new(None);

fn cap(dir: u8, data: &[u8]) {
    use std::io::Write;
    let Ok(mut g) = CAPTURE.lock() else { return };
    let Some((f, start)) = g.as_mut() else { return };
    let t0 = *start.get_or_insert_with(Instant::now);
    let mut rec = Vec::with_capacity(13 + data.len());
    rec.extend_from_slice(&(t0.elapsed().as_micros() as u64).to_le_bytes());
    rec.push(dir);
    rec.extend_from_slice(&(data.len() as u32).to_le_bytes());
    rec.extend_from_slice(data);
    let _ = f.write_all(&rec);
}

fn send_cap(sock: &UdpSocket, data: &[u8], to: SocketAddr) -> std::io::Result<usize> {
    cap(0, data);
    sock.send_to(data, to)
}

/// Faults a bot adds to its own traffic, to test how the server copes. BOT_CHAOS is a comma separated list:
/// loss (30 % of packets dropped both ways), dup (packets sent twice and out of order), corrupt (bits flipped in
/// 10 % of packets), garbage (random messages in a valid packet), spam (20 commands per tick), cmds (a burst of
/// user commands per tick), nan (NaN and infinite movement), vanish (leaves without saying so).
#[derive(Default)]
struct Chaos {
    loss: bool,
    dup: bool,
    corrupt: bool,
    garbage: bool,
    spam: bool,
    cmds: bool,
    nan: bool,
    vanish: bool,
}

fn chaos() -> &'static Chaos {
    static C: std::sync::OnceLock<Chaos> = std::sync::OnceLock::new();
    C.get_or_init(|| {
        let v = std::env::var("BOT_CHAOS").unwrap_or_default();
        let on = |n: &str| v.split(',').any(|p| p.trim() == n);
        Chaos { loss: on("loss"), dup: on("dup"), corrupt: on("corrupt"), garbage: on("garbage"), spam: on("spam"), cmds: on("cmds"), nan: on("nan"), vanish: on("vanish") }
    })
}

/// What a hostile player can send once in game: BOT_FLOOD=<kind>:<messages per packet>:<milliseconds between packets>.
/// Big packets are compressed and split, as the game does. The kinds are listed in `flood_msg`.
struct Flood {
    kind: String,
    count: usize,
    every: Duration,
}

fn flood() -> Option<&'static Flood> {
    static F: std::sync::OnceLock<Option<Flood>> = std::sync::OnceLock::new();
    F.get_or_init(|| {
        let v = std::env::var("BOT_FLOOD").ok()?;
        let mut it = v.split(':');
        let kind = it.next()?.to_string();
        let count = it.next().and_then(|n| n.parse().ok()).unwrap_or(1);
        let every = Duration::from_millis(it.next().and_then(|n| n.parse().ok()).unwrap_or(15));
        Some(Flood { kind, count, every })
    })
    .as_ref()
}

fn flood_msg(kind: &str, i: usize) -> Msg {
    match kind {
        // Asks for files of the download list, the same ones again and again.
        "files" => Msg::File { transfer_id: i as u32, request: Some((false, (i % 16) as u32)) },
        "names" => Msg::SetConVar(vec![("name".into(), format!("n{}", i % 10))]),
        "info" => Msg::ClientInfo(Box::new(ClientInfo { server_count: 0, send_table_crc: 1, is_hltv: false, friends_id: 0, friends_name: String::new(), custom_files: [None; 4] })),
        "luaerr" => Msg::GModClientToServer(Bits::from_bytes(b"\x02error\0".to_vec())),
        "luafiles" => Msg::GModClientToServer(proto::gmod::encode_file_request(&[(i % 5) as u16 + 1])),
        "voice" => Msg::ClcVoiceData(Bits { data: vec![1], bits: 1 }),
        "opus" => Msg::ClcVoiceData(Bits::from_bytes(steam_voice())),
        "say" => Msg::StringCmd("say x".into()),
        "unknown" => Msg::StringCmd("x".into()),
        k if k.starts_with("cmd=") => Msg::StringCmd(k[4..].into()),
        "kill" => Msg::StringCmd("kill".into()),
        // Net messages for every network string, with random contents.
        "nets" => {
            let mut b = vec![0u8];
            b.extend_from_slice(&(1 + rand::random::<u16>() % 400).to_le_bytes());
            b.extend(fuzz_bytes(300));
            Msg::GModClientToServer(Bits::from_bytes(b))
        }
        // An empty net message. The number of the network string follows the name: net9.
        k if k.starts_with("net") => Msg::GModClientToServer(Bits::from_bytes(vec![0, k[3..].parse().unwrap_or(1), 0])),
        "move" => Msg::Move { new_commands: 15, backup_commands: 7, data: Bits { data: vec![0; 64], bits: 512 } },
        // Forged log lines and terminal escapes.
        "inject" => Msg::StringCmd("say hi\nL 01/01/2026 - 00:00:00: forged line\u{1b}[31mred".into()),
        // Well-formed messages of every type with hostile values.
        "fuzz" => fuzz_msg(),
        // The commands of the file BOT_CMDS, one per line, with hostile arguments.
        "cmds" => {
            static L: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
            let l = L.get_or_init(|| std::env::var("BOT_CMDS").ok().and_then(|p| std::fs::read_to_string(p).ok()).map(|s| s.lines().map(String::from).collect()).unwrap_or_default());
            let mut c = l.get(rand::random::<usize>() % l.len().max(1)).cloned().unwrap_or_default();
            for _ in 0..rand::random::<u8>() % 6 {
                c.push(' ');
                c.push_str(&fuzz_word());
            }
            c.truncate(c.char_indices().map(|(i, _)| i).take_while(|&i| i < 500).last().unwrap_or(0));
            Msg::StringCmd(c)
        }
        _ => Msg::Nop,
    }
}

/// A packet of the Steam voice codec that is well formed around random Opus frames, most of them of the length that the server reads.
fn steam_voice() -> Vec<u8> {
    let mut frames = Vec::new();
    let mut seq: u16 = rand::random();
    for _ in 0..rand::random::<usize>() % 9 {
        seq = if rand::random::<u8>() < 10 { rand::random() } else { seq.wrapping_add(1) };
        let mut f = fuzz_bytes(120);
        if let Some(toc) = f.first_mut().filter(|_| rand::random::<u8>() < 230) {
            // 20 ms: wide band speech, or music.
            *toc = [0x48, 0x08, 0x28, 0x68, 0x98, 0xf8][rand::random::<usize>() % 6];
        }
        let len = if rand::random::<u8>() < 12 { u16::MAX } else { f.len() as u16 };
        frames.extend(len.to_le_bytes());
        frames.extend(seq.to_le_bytes());
        if len != u16::MAX {
            frames.extend(f);
        }
    }
    let mut p = rand::random::<u64>().to_le_bytes().to_vec();
    p.extend([0x0b, 0xc0, 0x5d, 0x06]);
    p.extend((frames.len() as u16).to_le_bytes());
    p.extend(frames);
    p.extend(crc32fast::hash(&p).to_le_bytes());
    p
}

/// Up to `max` bytes: random ones, or all the same.
fn fuzz_bytes(max: usize) -> Vec<u8> {
    let n = rand::random::<usize>() % (max + 1);
    match rand::random::<u8>() % 4 {
        0 => vec![0xff; n],
        1 => vec![0; n],
        2 => (0..n).map(|_| [0u8, 1, 0x7f, 0x80, 0xff][rand::random::<usize>() % 5]).collect(),
        _ => (0..n).map(|_| rand::random()).collect(),
    }
}

fn fuzz_word() -> String {
    const W: [&str; 28] = [
        "0", "-1", "1", "nan", "inf", "-inf", "1e308", "2147483647", "-2147483648", "4294967296", "9007199254740993", "\"\"", "\"", "models/props_c17/oildrum001.mdl", "../../../../etc/passwd",
        "models/../../cfg/server.cfg", "%s%n%d", "*", "!self", "worldspawn", "player", "weapon_crowbar", "\u{202e}\u{1b}[31m", "\u{0}", "[[]]", "%p(%b()", "prop_physics", "lua_run",
    ];
    if rand::random::<u8>() < 20 {
        return "A".repeat(rand::random::<usize>() % 480);
    }
    W[rand::random::<usize>() % W.len()].to_string()
}

fn fuzz_int() -> i32 {
    const V: [i32; 12] = [0, 1, -1, 2, 127, 255, 65535, 1 << 20, i32::MAX, i32::MIN, i32::MAX - 1, i32::MIN + 1];
    if rand::random() { V[rand::random::<usize>() % V.len()] } else { rand::random() }
}

fn fuzz_msg() -> Msg {
    let bits = |max| {
        let data = fuzz_bytes(max);
        let bits = (data.len() * 8).saturating_sub(rand::random::<usize>() % 8);
        Bits { data, bits }
    };
    match rand::random::<u8>() % 17 {
        0 => Msg::File { transfer_id: fuzz_int() as u32, request: rand::random::<bool>().then(|| (rand::random(), fuzz_int() as u32)) },
        1 => Msg::Tick { tick: fuzz_int(), frametime: rand::random(), frametime_stddev: rand::random() },
        2 => Msg::StringCmd(format!("{} {}", fuzz_word(), fuzz_word())),
        3 => {
            const N: [&str; 9] = ["name", "rate", "cl_updaterate", "cl_cmdrate", "cl_interp", "cl_playermodel", "gmod_toolmode", "cl_playercolor", "voice_loopback"];
            Msg::SetConVar((0..rand::random::<u8>() % 12).map(|_| (if rand::random() { N[rand::random::<usize>() % N.len()].to_string() } else { fuzz_word() }, fuzz_word())).map(|(a, b)| (a.chars().take(200).collect(), b.chars().take(200).collect())).collect())
        }
        4 if rand::random::<u8>() < 8 => Msg::SignonState { state: rand::random::<u8>() % 9, spawn_count: fuzz_int() },
        5 => Msg::ClientInfo(Box::new(ClientInfo { server_count: fuzz_int(), send_table_crc: rand::random(), is_hltv: rand::random(), friends_id: rand::random(), friends_name: fuzz_word().chars().take(30).collect(), custom_files: std::array::from_fn(|_| rand::random::<bool>().then(rand::random)) })),
        6..=8 => Msg::Move { new_commands: rand::random::<u32>() % 16, backup_commands: rand::random::<u32>() % 8, data: bits(400) },
        9 => Msg::ClcVoiceData(bits(400)),
        10 => Msg::BaselineAck { tick: fuzz_int(), nr: rand::random() },
        11 => Msg::ListenEvents(std::array::from_fn(|_| fuzz_int() as u32)),
        12 => Msg::RespondCvarValue { cookie: fuzz_int(), status: fuzz_int(), name: fuzz_word().chars().take(200).collect(), value: fuzz_word().chars().take(200).collect() },
        13 => Msg::FileCrcCheck(bits(60)),
        14 => Msg::ClcCmdKeyValues(fuzz_bytes(300)),
        _ => {
            let mut b = bits(300);
            if let Some(t) = b.data.first_mut() {
                *t %= 6;
            }
            Msg::GModClientToServer(b)
        }
    }
}

#[derive(Default)]
struct Stats {
    connected: AtomicUsize,
    full: AtomicUsize,
    packets_in: AtomicU64,
    bytes_in: AtomicU64,
    entity_msgs: AtomicU64,
    lua_requested: AtomicUsize,
    lua_ok: AtomicUsize,
    lua_bad: AtomicUsize,
    lua_bytes: AtomicU64,
    lua_done: AtomicUsize,
    lua_ms_max: AtomicU64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LuaMode {
    Cached,
    All,
}

struct LuaState {
    mode: LuaMode,
    tables_seen: usize,
    table_id: Option<usize>,
    table: Option<stringtable::StringTable>,
    pending: usize,
    started: Instant,
    dump: Option<std::path::PathBuf>,
    watch: Option<(usize, stringtable::StringTable)>,
}

static MSTAT_N: [AtomicU64; 64] = [const { AtomicU64::new(0) }; 64];
static MSTAT_ITEMS: [AtomicU64; 64] = [const { AtomicU64::new(0) }; 64];
static MSTAT_BITS: [AtomicU64; 64] = [const { AtomicU64::new(0) }; 64];

static SIGNON_TABLES: std::sync::Mutex<Vec<stringtable::StringTable>> = std::sync::Mutex::new(Vec::new());

fn stall() -> u8 {
    static STALL: std::sync::OnceLock<u8> = std::sync::OnceLock::new();
    *STALL.get_or_init(|| std::env::var("BOT_STALL").ok().and_then(|v| v.parse().ok()).unwrap_or(u8::MAX))
}

fn signon_dump(m: &Msg, signon: u8) {
    let Some(p) = std::env::var_os("BOT_SIGNON_DUMP") else { return };
    use std::io::Write;
    let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) else { return };
    let hex = |b: &Bits| -> String {
        let bytes = b.data.len().min(b.bits.div_ceil(8));
        let mut s = format!("{}b:", b.bits);
        for x in &b.data[..bytes] {
            s.push_str(&format!("{:02x}", x));
        }
        s
    };
    let line = match m {
        Msg::Tick { .. } | Msg::PacketEntities { .. } => return,
        Msg::SendTable { needs_decoder, data } => format!("SendTable dec={} {}", needs_decoder, hex(data)),
        Msg::GameEventList { count, data } => format!("GameEventList {} {}", count, hex(data)),
        Msg::UserMessage { msg_type, data } => format!("UserMessage {} {}", msg_type, hex(data)),
        Msg::GModServerToClient(data) => format!("GMod {}", hex(data)),
        Msg::TempEntities { num, data } => format!("TempEntities {} {}", num, hex(data)),
        Msg::Sounds { reliable, num_sounds, data } => format!("Sounds {} {} {}", reliable, num_sounds, hex(data)),
        Msg::GameEvent(data) => format!("GameEvent {}", hex(data)),
        Msg::CreateStringTable(c) => {
            let mut tabs = SIGNON_TABLES.lock().unwrap();
            let id = tabs.len();
            let mut s = format!("CreateStringTable {} max={} udfixed={:?}", c.name, c.max_entries_log2, c.userdata_fixed);
            if let Ok(t) = stringtable::StringTable::from_create(id, c) {
                for (i, e) in t.entries.iter().enumerate() {
                    let ud = e.userdata.as_deref().map(|u| u.iter().map(|x| format!("{:02x}", x)).collect::<String>()).unwrap_or_default();
                    s.push_str(&format!("\n  [{}] {} = {}", i, e.string, ud));
                }
                tabs.push(t);
            }
            s
        }
        Msg::UpdateStringTable { table_id, changed, data } => {
            let mut tabs = SIGNON_TABLES.lock().unwrap();
            let mut s = format!("UpdateStringTable {} changed={}", table_id, changed);
            if let Some(t) = tabs.get_mut(*table_id as usize) {
                let before = t.entries.len();
                let _ = t.parse_update(&mut data.reader(), *changed as usize);
                s.push_str(&format!(" ({})", t.name));
                for (i, e) in t.entries.iter().enumerate().skip(before.min(t.entries.len())) {
                    let ud = e.userdata.as_deref().map(|u| u.iter().map(|x| format!("{:02x}", x)).collect::<String>()).unwrap_or_default();
                    s.push_str(&format!("\n  [{}] {} = {}", i, e.string, ud));
                }
            }
            s
        }
        other => format!("{:?}", other),
    };
    let _ = writeln!(f, "S{} {}", signon, line);
}

fn mstat_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("BOT_MSTAT").is_some())
}

fn mstat_dump() {
    let mut line = String::from("MSTAT");
    for i in 0..64 {
        let n = MSTAT_N[i].swap(0, Ordering::Relaxed);
        if n > 0 {
            let it = MSTAT_ITEMS[i].swap(0, Ordering::Relaxed);
            let b = MSTAT_BITS[i].swap(0, Ordering::Relaxed);
            line.push_str(&format!(" t{i}:n={n},items={it},kb={}", b / 8192));
        }
    }
    println!("{line}");
}

struct Bot {
    id: usize,
    sock: UdpSocket,
    server: SocketAddr,
    chan: Option<NetChannel>,
    reasm: split::Reassembler,
    signon: u8,
    last_tick: i32,
    snap_tick: i32,
    cmd: UserCmd,
    spawn_count: i32,
    lua: LuaState,
    full_at: Option<f32>,
    held: Option<Vec<u8>>,
    next_flood: Instant,
}

impl Bot {
    fn send_flood(&mut self, f: &Flood) {
        if self.signon < 6 || Instant::now() < self.next_flood {
            return;
        }
        self.next_flood = Instant::now() + f.every;
        let Some(c) = self.chan.as_mut() else { return };
        if f.kind == "frag" {
            // Announces a transfer of 256 MB in a packet of a few bytes.
            for _ in 0..f.count {
                let head = c.transmit(None);
                let mut w = BitWriter::new();
                w.write_ubits(0, netchan::SUBCHANNEL_BITS);
                w.write_bit(true);
                w.write_bit(true);
                w.write_ubits(0, netchan::START_FRAGMENT_BITS);
                w.write_ubits(0, netchan::NUM_FRAGMENT_BITS);
                w.write_bit(false);
                w.write_bit(false);
                w.write_ubits(netchan::MAX_TRANSFER_SIZE as u32, netchan::SIZE_BITS);
                let mut pkt = head[..17].to_vec();
                pkt[8] = netchan::FLAG_CHALLENGE | netchan::FLAG_RELIABLE;
                pkt.extend_from_slice(w.as_bytes());
                let sum = proto::checksum::short_checksum(&pkt[11..]);
                pkt[9..11].copy_from_slice(&sum.to_le_bytes());
                let _ = self.sock.send_to(&pkt, self.server);
            }
            return;
        }
        let mut w = BitWriter::new();
        for i in 0..f.count {
            msg::encode(&flood_msg(&f.kind, i), &mut w);
        }
        let mut pkt = c.transmit(Some(&w));
        if pkt.len() > split::MAX_ROUTABLE_PAYLOAD {
            if let Some(z) = lzss::compress(&pkt) {
                pkt = [&proto::COMPRESSED_HEADER.to_le_bytes()[..], &z].concat();
            }
        }
        if pkt.len() <= split::MAX_ROUTABLE_PAYLOAD {
            let _ = self.sock.send_to(&pkt, self.server);
            return;
        }
        match split::split(&pkt, rand::random::<i32>() & 0x7fff_ffff, split::DEFAULT_SPLIT_SIZE) {
            Ok(parts) => {
                for p in parts {
                    let _ = self.sock.send_to(&p, self.server);
                }
            }
            Err(e) => eprintln!("flood packet of {} bytes: {e}", pkt.len()),
        }
    }

    fn handle_gmod(&mut self, b: &Bits, stats: &Stats) {
        if self.id == 0 && std::env::var_os("BOT_NETDUMP").is_some() {
            let hex: String = b.data.iter().map(|x| format!("{x:02x}")).collect();
            println!("NETDUMP {} {}", b.bits, hex);
        }
        match b.data.first().copied() {
            Some(proto::gmod::TYPE_DATAPACK_READY) => {
                let n = self.lua.table.as_ref().map(|t| t.len()).unwrap_or(0).min(u16::MAX as usize);
                let indices: Vec<u16> = if self.lua.mode == LuaMode::All { (1..n as u16).collect() } else { Vec::new() };
                self.lua.pending = indices.len();
                self.lua.started = Instant::now();
                stats.lua_requested.fetch_add(indices.len(), Ordering::Relaxed);
                self.send_reliable(&[Msg::GModClientToServer(proto::gmod::encode_file_request(&indices))]);
            }
            Some(proto::gmod::TYPE_DATAPACK) => {
                let ok = self.verify_file(b);
                stats.lua_bytes.fetch_add(b.data.len() as u64, Ordering::Relaxed);
                if ok {
                    stats.lua_ok.fetch_add(1, Ordering::Relaxed);
                } else {
                    stats.lua_bad.fetch_add(1, Ordering::Relaxed);
                }
                if self.lua.pending > 0 {
                    self.lua.pending -= 1;
                    if self.lua.pending == 0 {
                        stats.lua_done.fetch_add(1, Ordering::Relaxed);
                        stats.lua_ms_max.fetch_max(self.lua.started.elapsed().as_millis() as u64, Ordering::Relaxed);
                    }
                }
            }
            _ => {}
        }
    }

    fn verify_file(&mut self, b: &Bits) -> bool {
        use sha2::Digest;
        let Ok(f) = proto::gmod::decode_file(b) else { return false };
        let Some(t) = self.lua.table.as_mut() else { return false };
        let Some(e) = t.entries.get(f.index as usize) else { return false };
        if e.userdata.as_ref().map(|u| &u[..u.len().min(32)]) != Some(&f.hash[..]) {
            eprintln!("bot {}: hash for #{} {} differs from client_lua_files", self.id, f.index, e.string);
            return false;
        }
        let Ok(data) = proto::gmod::lzma_decompress(f.lzma, 64 << 20) else {
            eprintln!("bot {}: #{} {} does not decompress", self.id, f.index, e.string);
            return false;
        };
        let h: [u8; 32] = sha2::Sha256::digest(&data).into();
        if h != f.hash || data.last() != Some(&0) {
            eprintln!("bot {}: #{} {} content hash mismatch", self.id, f.index, e.string);
            return false;
        }
        if let Some(dir) = &self.lua.dump {
            let p = dir.join(&e.string);
            if let Some(parent) = p.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(p, &data[..data.len() - 1]);
        }
        true
    }

    fn send_reliable(&mut self, msgs: &[Msg]) {
        let mut w = BitWriter::new();
        for m in msgs {
            msg::encode(m, &mut w);
        }
        if let Some(c) = self.chan.as_mut() {
            c.queue_reliable_bits(&w);
        }
    }

    fn transmit(&mut self, unreliable: Option<&BitWriter>) {
        if let Some(c) = self.chan.as_mut() {
            let mut pkt = c.transmit(unreliable);
            let ch = chaos();
            // Only once in game: the point is to disturb a session, not to fail to open one.
            if self.signon >= 6 {
                if ch.loss && rand::random::<u8>() < 77 {
                    return;
                }
                if ch.corrupt && rand::random::<u8>() < 26 {
                    for _ in 0..4 {
                        let i = rand::random::<usize>() % pkt.len();
                        pkt[i] ^= 1 << (rand::random::<u8>() % 8);
                    }
                }
                if ch.dup {
                    if let Some(old) = self.held.replace(pkt.clone()) {
                        let _ = send_cap(&self.sock, &pkt, self.server);
                        let _ = send_cap(&self.sock, &old, self.server);
                    }
                }
            }
            let _ = send_cap(&self.sock, &pkt, self.server);
        }
    }

    fn handshake(&mut self) -> Result<()> {
        let client_challenge: u32 = rand::random();
        self.sock.set_read_timeout(Some(Duration::from_secs(3)))?;
        send_cap(&self.sock, &connless::encode_get_challenge(client_challenge), self.server)?;
        let mut buf = vec![0u8; 65536];
        let (n, _) = self.sock.recv_from(&mut buf)?;
        cap(1, &buf[..n]);
        let ch = connless::parse_challenge(&buf[..n])?;
        let steam_id = 76561197960265728u64 + 1_000_000 + self.id as u64;
        let c = connless::Connect {
            protocol: 24,
            auth_protocol: connless::PROTOCOL_STEAM,
            server_challenge: ch.server_challenge,
            client_challenge,
            client_token: 0xa2b0_cde7,
            name: format!("lemni_bot_{:03}", self.id),
            password: String::new(),
            product_version: "2026.04.29".into(),
            steam_id,
            auth_ticket: vec![0u8; 16],
        };
        send_cap(&self.sock, &connless::encode_connect(&c), self.server)?;
        let (n, _) = self.sock.recv_from(&mut buf)?;
        cap(1, &buf[..n]);
        if buf.get(4) != Some(&connless::S2C_CONNECTION) {
            bail!("rejected: {}", String::from_utf8_lossy(&buf[9..n]));
        }
        self.chan = Some(NetChannel::new(ch.server_challenge));
        self.send_reliable(&[
            Msg::SetConVar(vec![
                ("name".into(), format!("lemni_bot_{:03}", self.id)),
                ("cl_updaterate".into(), "66".into()),
                ("cl_cmdrate".into(), "66".into()),
                ("rate".into(), std::env::var("BOT_RATE").unwrap_or_else(|_| "1048576".into())),
                ("cl_interp_ratio".into(), "2".into()),
                ("cl_predict".into(), "1".into()),
                ("cl_lagcompensation".into(), "1".into()),
                ("cl_interpolate".into(), "1".into()),
                ("cl_interp".into(), "0.1".into()),
            ]),
            Msg::SignonState { state: 2, spawn_count: -1 },
        ]);
        self.transmit(None);
        self.sock.set_nonblocking(true)?;
        Ok(())
    }

    fn handle_msgs(&mut self, data: &[u8], end: usize, start: usize, stats: &Stats) {
        let mut r = BitReader::with_bits(data, end);
        if r.seek(start).is_err() {
            return;
        }
        while r.remaining() >= 6 {
            let p0 = r.pos();
            let Ok(t) = r.read_ubits(msg::NETMSG_TYPE_BITS) else { return };
            let m = match msg::decode_body(t, &mut r, msg::Dir::ServerToClient) {
                Ok(m) => m,
                Err(_) => return,
            };
            if mstat_on() {
                let extra = match &m {
                    Msg::TempEntities { num, .. } => *num as u64,
                    Msg::Sounds { num_sounds, .. } => *num_sounds as u64,
                    _ => 1,
                };
                let i = (t as usize).min(63);
                MSTAT_N[i].fetch_add(1, Ordering::Relaxed);
                MSTAT_ITEMS[i].fetch_add(extra, Ordering::Relaxed);
                MSTAT_BITS[i].fetch_add((r.pos() - p0) as u64, Ordering::Relaxed);
            }
            if self.id == 0 && self.signon < 6 {
                signon_dump(&m, self.signon);
            }
            match m {
                Msg::Tick { tick, .. } => self.last_tick = tick,
                Msg::ServerInfo(si) => self.spawn_count = si.server_count,
                Msg::CreateStringTable(c) => {
                    let id = self.lua.tables_seen;
                    self.lua.tables_seen += 1;
                    if c.name == "client_lua_files" {
                        self.lua.table_id = Some(id);
                        self.lua.table = stringtable::StringTable::from_create(id, &c).ok();
                    }
                    if self.id == 0 && std::env::var("BOT_DUMP_TABLE").is_ok_and(|n| n == c.name) {
                        if let Ok(t) = stringtable::StringTable::from_create(id, &c) {
                            for e in &t.entries {
                                if e.string == "paths" {
                                    println!("[{}] paths = {}", t.name, String::from_utf8_lossy(e.userdata.as_deref().unwrap_or(&[])));
                                } else {
                                    println!("[{}] {}", t.name, e.string);
                                }
                            }
                            self.lua.watch = Some((id, t));
                        }
                    }
                }
                Msg::UpdateStringTable { table_id, changed, data } => {
                    if let Some((wid, t)) = self.lua.watch.as_mut() {
                        if *wid == table_id as usize {
                            let before = t.entries.len();
                            let _ = t.parse_update(&mut data.reader(), changed as usize);
                            for e in &t.entries[before.min(t.entries.len())..] {
                                println!("[{}] {}", t.name, e.string);
                            }
                        }
                    }
                    if Some(table_id as usize) == self.lua.table_id {
                        if let Some(t) = self.lua.table.as_mut() {
                            let _ = t.parse_update(&mut data.reader(), changed as usize);
                        }
                    }
                }
                Msg::GModServerToClient(b) => self.handle_gmod(&b, stats),
                Msg::Sounds { .. } if self.id == 0 && std::env::var_os("BOT_SOUNDS").is_some() => {
                    if let Some(Ok(list)) = proto::sound::decode_msg(&m) {
                        for d in list {
                            println!("SOUND {:?}", d);
                        }
                    }
                }
                Msg::PacketEntities { .. } => {
                    if self.id == 0 && std::env::var_os("BOT_DEBUG").is_some() {
                        eprintln!("DBG entities at tick {}", self.last_tick);
                    }
                    stats.entity_msgs.fetch_add(1, Ordering::Relaxed);
                    self.snap_tick = self.last_tick;
                    if self.signon == 5 {
                        self.signon = 6;
                        self.send_reliable(&[Msg::SignonState { state: 6, spawn_count: self.spawn_count }]);
                        stats.full.fetch_add(1, Ordering::Relaxed);
                    }
                }
                Msg::SignonState { state, spawn_count } => {
                    self.spawn_count = spawn_count;
                    match state {
                        // The server changed map: start over, as the game does.
                        2 => {
                            self.send_reliable(&[Msg::SignonState { state: 2, spawn_count: -1 }]);
                            self.signon = 2;
                            self.last_tick = 0;
                            self.snap_tick = 0;
                        }
                        3 => {
                            self.send_reliable(&[
                                Msg::ClientInfo(Box::new(ClientInfo {
                                    server_count: spawn_count,
                                    send_table_crc: 0x546b_7a01,
                                    is_hltv: false,
                                    friends_id: self.id as u32,
                                    friends_name: String::new(),
                                    custom_files: [None; 4],
                                })),
                                Msg::SignonState { state: 3, spawn_count },
                            ]);
                            self.signon = 3;
                        }
                        4 => {
                            self.send_reliable(&[Msg::SignonState { state: 4, spawn_count }]);
                            self.signon = 4;
                        }
                        5 => {
                            self.send_reliable(&[Msg::SignonState { state: 5, spawn_count }]);
                            self.signon = 5;
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }

    fn pump(&mut self, stats: &Stats) {
        let mut buf = vec![0u8; 65536];
        while let Ok((n, _)) = self.sock.recv_from(&mut buf) {
            if self.id == 0 {
                cap(1, &buf[..n]);
            }
            if chaos().loss && self.signon >= 6 && rand::random::<u8>() < 77 {
                continue;
            }
            // BOT_STALL=<state>: from this step of the join, read nothing more but keep sending.
            if self.signon >= stall() {
                continue;
            }
            stats.packets_in.fetch_add(1, Ordering::Relaxed);
            stats.bytes_in.fetch_add(n as u64, Ordering::Relaxed);
            let mut data = buf[..n].to_vec();
            let dbg = self.id == 0 && std::env::var_os("BOT_DEBUG").is_some();
            if classify(&data) == Some(PacketKind::Split) {
                match self.reasm.push(&data) {
                    Ok(Some(full)) => {
                        if dbg {
                            eprintln!("DBG split done {}", full.len());
                        }
                        data = full
                    }
                    Ok(None) => continue,
                    Err(e) => {
                        if dbg {
                            eprintln!("DBG split err {e:?}");
                        }
                        continue;
                    }
                }
            }
            if classify(&data) == Some(PacketKind::Compressed) {
                match lzss::decompress(&data[4..], 1 << 24) {
                    Ok(d) => data = d,
                    Err(_) => continue,
                }
            }
            if classify(&data) != Some(PacketKind::Netchan) {
                continue;
            }
            let Some(chan) = self.chan.as_mut() else { continue };
            let inc = match chan.process(&data) {
                Ok(i) => i,
                Err(e) => {
                    if dbg {
                        eprintln!("DBG chan err {e:?} len {}", data.len());
                    }
                    continue;
                }
            };
            for r in &inc.reliable {
                match r {
                    Received::Messages(m) => {
                        let m = m.clone();
                        self.handle_msgs(&m, m.len() * 8, 0, stats);
                    }
                    // BOT_SAVE=<folder> keeps the files that the server sends.
                    Received::File { info, data } => {
                        eprintln!("bot {}: received {} ({} bytes)", self.id, info.name, data.len());
                        if let Some(dir) = std::env::var_os("BOT_SAVE") {
                            let _ = std::fs::write(std::path::Path::new(&dir).join(info.name.replace(['/', '\\'], "_")), data);
                        }
                    }
                }
            }
            let u = inc.unreliable.clone();
            self.handle_msgs(&u, inc.unreliable_end_bit, inc.unreliable_start_bit, stats);
        }
    }

    fn send_move(&mut self, t: f32) {
        let mut w = BitWriter::new();
        let ack = if self.snap_tick > 0 { self.snap_tick } else { self.last_tick };
        msg::encode(&Msg::Tick { tick: ack, frametime: 1500, frametime_stddev: 0 }, &mut w);
        if self.signon >= 6 {
            let prev = UserCmd::default();
            self.cmd.command_number += 1;
            self.cmd.tick_count = self.last_tick - std::env::var("BOT_TICK_DELAY").ok().and_then(|v| v.parse::<i32>().ok()).unwrap_or(0);
            if let Ok(sched) = std::env::var("BOT_SCHED") {
                let full = *self.full_at.get_or_insert(t);
                let rel = t - full;
                self.cmd.viewangles = [std::env::var("BOT_PITCH").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0), 0.0, 0.0];
                self.cmd.forwardmove = 0.0;
                self.cmd.sidemove = 0.0;
                let mut b = 0;
                for part in sched.split(',') {
                    let mut it = part.split(':');
                    let (Some(range), Some(btn)) = (it.next(), it.next()) else { continue };
                    let mut r = range.split('-');
                    let (Some(a), Some(z)) = (r.next().and_then(|v| v.parse::<f32>().ok()), r.next().and_then(|v| v.parse::<f32>().ok())) else { continue };
                    if rel >= a && rel < z {
                        b |= btn.parse::<i32>().unwrap_or(0);
                    }
                }
                self.cmd.buttons = b;
            } else if std::env::var_os("BOT_STILL").is_some() {
                self.cmd.viewangles = [0.0, 0.0, 0.0];
                self.cmd.forwardmove = 0.0;
                self.cmd.buttons = 0;
            } else {
                let tt = t + self.id as f32 * 0.37;
                self.cmd.viewangles = [(tt * 0.7).sin() * 15.0, (tt * 40.0 + self.id as f32 * 25.0) % 360.0, 0.0];
                self.cmd.forwardmove = 400.0;
                self.cmd.sidemove = (tt * 1.3).sin() * 300.0;
                let mut b = 0;
                if ((tt * 2.0) as i64) % 7 == 0 {
                    b |= 2;
                }
                if ((tt * 1.5) as i64) % 9 == 0 {
                    b |= 4;
                }
                if std::env::var_os("BOT_ATTACK").is_some() && ((tt * 3.0) as i64) % 4 == 0 {
                    b |= 1;
                }
                self.cmd.buttons = b;
            }
            let ch = chaos();
            if ch.nan {
                let bad = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1e38, -1e38][rand::random::<usize>() % 5];
                self.cmd.viewangles = [bad, bad, bad];
                self.cmd.forwardmove = bad;
                self.cmd.sidemove = bad;
                self.cmd.upmove = bad;
                self.cmd.impulse = rand::random();
                self.cmd.weaponselect = rand::random::<u32>() % 8192;
            }
            let burst = if ch.cmds { 15 } else { 1 };
            let mut cw = BitWriter::new();
            let mut from = prev;
            for _ in 0..burst {
                self.cmd.write(&mut cw, &from);
                from = self.cmd;
                if ch.cmds {
                    self.cmd.command_number += 1;
                }
            }
            msg::encode(&Msg::Move { new_commands: burst, backup_commands: 0, data: Bits::from_writer(&cw) }, &mut w);
            if ch.garbage {
                let junk: Vec<u8> = (0..rand::random::<usize>() % 200).map(|_| rand::random()).collect();
                let kind = rand::random::<u32>() % 5;
                let bits = Bits::from_bytes(junk.clone());
                match kind {
                    0 => bits.write(&mut w),
                    1 => msg::encode(&Msg::GModClientToServer(bits), &mut w),
                    2 => msg::encode(&Msg::ClcCmdKeyValues(junk), &mut w),
                    3 => msg::encode(&Msg::Move { new_commands: 15, backup_commands: 7, data: bits }, &mut w),
                    _ => msg::encode(&Msg::ClcVoiceData(bits), &mut w),
                }
            }
            if ch.spam {
                for i in 0..20 {
                    let c = match i % 5 {
                        0 => "say flood flood flood".to_string(),
                        1 => "kill".to_string(),
                        2 => format!("zz_unknown_{}", rand::random::<u32>()),
                        3 => "status".to_string(),
                        _ => format!("gm_spawn {}", "../".repeat(20)),
                    };
                    msg::encode(&Msg::StringCmd(c), &mut w);
                }
            }
        }
        self.transmit(Some(&w));
    }
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let server: SocketAddr = args.get(1).map(|s| s.as_str()).unwrap_or("127.0.0.1:27015").parse()?;
    let count: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
    let secs: u64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(20);
    let lua_all = std::env::var("BOT_LUA").is_ok_and(|v| v == "all");
    let spread = std::env::var_os("BOT_SPREAD").is_some();
    let lua_dump = std::env::var("BOT_LUA_DUMP").ok().map(std::path::PathBuf::from);
    if let Ok(p) = std::env::var("BOT_CAPTURE") {
        use std::io::Write;
        let mut f = std::fs::File::create(p)?;
        f.write_all(b"GMRSCAP1")?;
        *CAPTURE.lock().unwrap() = Some((f, None));
    }
    let stats = Arc::new(Stats::default());
    let threads = count.div_ceil(16).max(1);
    let mut handles = Vec::new();
    for t in 0..threads {
        let stats = stats.clone();
        let lua_dump = lua_dump.clone();
        let ids: Vec<usize> = (t * 16..((t + 1) * 16).min(count)).collect();
        handles.push(std::thread::spawn(move || {
            let mut bots: Vec<Bot> = Vec::new();
            for id in ids {
                let raw = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::DGRAM, Some(socket2::Protocol::UDP)).unwrap();
                let _ = raw.set_recv_buffer_size(4 << 20);
                // One loopback address per bot, so that limits per address see them as separate players.
                let from = if spread { SocketAddr::from(([127, 10, (id / 250) as u8, (id % 250) as u8 + 1], 0)) } else { SocketAddr::from(([0, 0, 0, 0], 0)) };
                raw.bind(&from.into()).unwrap();
                let sock: UdpSocket = raw.into();
                let lua = LuaState {
                    mode: if lua_all { LuaMode::All } else { LuaMode::Cached },
                    tables_seen: 0,
                    table_id: None,
                    table: None,
                    pending: 0,
                    started: Instant::now(),
                    dump: if id == 0 { lua_dump.clone() } else { None },
                    watch: None,
                };
                let mut b = Bot { id, sock, server, chan: None, reasm: split::Reassembler::default(), signon: 2, last_tick: 0, snap_tick: 0, cmd: UserCmd::default(), spawn_count: 0, lua, full_at: None, held: None, next_flood: Instant::now() };
                let mut r = b.handshake();
                for _ in 0..3 {
                    if r.is_ok() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(500));
                    r = b.handshake();
                }
                match r {
                    Ok(()) => {
                        stats.connected.fetch_add(1, Ordering::Relaxed);
                        bots.push(b);
                    }
                    Err(e) => eprintln!("bot {id}: {e}"),
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            let start = Instant::now();
            let tick = Duration::from_micros(15_000);
            let mut next = Instant::now();
            while start.elapsed() < Duration::from_secs(secs) {
                let t = start.elapsed().as_secs_f32();
                for b in bots.iter_mut() {
                    b.pump(&stats);
                    b.send_move(t);
                    if let Some(f) = flood() {
                        b.send_flood(f);
                    }
                }
                next += tick;
                let now = Instant::now();
                if next > now {
                    std::thread::sleep(next - now);
                } else {
                    next = now;
                }
            }
            for b in bots.iter_mut().filter(|_| !chaos().vanish) {
                b.send_reliable(&[Msg::Disconnect("bot done".into())]);
                b.transmit(None);
            }
        }));
    }
    let start = Instant::now();
    let reporter = {
        let stats = stats.clone();
        std::thread::spawn(move || {
            while start.elapsed() < Duration::from_secs(secs + 2) {
                std::thread::sleep(Duration::from_secs(2));
                println!(
                    "t={:>4.0}s connected={} full={} packets_in={} kB_in={} entity_msgs={} lua_req={} lua_ok={} lua_bad={} lua_kB={} lua_done={} lua_ms_max={}",
                    start.elapsed().as_secs_f32(),
                    stats.connected.load(Ordering::Relaxed),
                    stats.full.load(Ordering::Relaxed),
                    stats.packets_in.load(Ordering::Relaxed),
                    stats.bytes_in.load(Ordering::Relaxed) / 1024,
                    stats.entity_msgs.load(Ordering::Relaxed),
                    stats.lua_requested.load(Ordering::Relaxed),
                    stats.lua_ok.load(Ordering::Relaxed),
                    stats.lua_bad.load(Ordering::Relaxed),
                    stats.lua_bytes.load(Ordering::Relaxed) / 1024,
                    stats.lua_done.load(Ordering::Relaxed),
                    stats.lua_ms_max.load(Ordering::Relaxed)
                );
                if mstat_on() {
                    mstat_dump();
                }
            }
        })
    };
    for h in handles {
        let _ = h.join();
    }
    let _ = reporter.join();
    Ok(())
}
