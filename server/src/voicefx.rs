use opus_pure::{Application, Bandwidth, OpusDecoder, OpusEncoder, MAX_PACKET_BYTES};
use crate::voicemod::{changes, Changer, VoiceStyle};
use std::collections::btree_map::{BTreeMap, Entry};
use std::collections::HashMap;

pub const LEVELS: usize = 6;
pub const MUTED: u8 = 6;
pub const DEC_RATE: i32 = 16000;
const DEC_FRAME: usize = 320;
/// Frames of 20 ms that one player may send in `WINDOW` ticks. Speech is 50 per second; a few bytes are enough for a
/// frame, so without a limit one player could keep this thread busy and delay the voice of all.
const MAX_FRAMES: usize = 200;
const WINDOW: u64 = 66;
const PRESETS: [(f32, f32, bool); LEVELS] = [(1.0, 0.0, false), (0.92, 6000.0, false), (0.8, 3800.0, false), (0.66, 2500.0, false), (0.5, 1600.0, true), (0.36, 950.0, true)];

/// A voice gets quieter with the distance by steps of this many dB, down to the last step at the end of its range.
const STEP_DB: f32 = 3.0;
const STEPS: u8 = 7;
/// Up to this part of its range, a voice is at its full volume.
const CLOSE: f32 = 0.25;
/// The same for a voice in 3D, that the game of the listener already lowers with the distance.
const CLOSE_3D: f32 = 0.75;
/// Versions of one voice encoded at the same time. With more, the closest ones are heard as one.
const MAX_SOUNDS: usize = 8;

/// How a listener hears a voice: muffled by walls (level) and quieter with the distance (step), as one number. 0 is the
/// voice as it came.
pub fn sound(level: u8, step: u8) -> u8 {
    level + step * LEVELS as u8
}

fn parts(sound: u8) -> (usize, u8) {
    (sound as usize % LEVELS, sound / LEVELS as u8)
}

fn step_volume(step: u8) -> f32 {
    10f32.powf(-STEP_DB * step as f32 / 20.0)
}

/// Whether anything is left to hear.
pub fn audible(level: u8, step: u8) -> bool {
    level_volume(level) * step_volume(step) > 0.05
}

/// Whether a voice at this part of its range is heard, given whether it was. The edge is not the same both ways, or it
/// would come and go.
pub fn in_reach(before: bool, part: f32) -> bool {
    part <= if before { 1.05 } else { 1.0 }
}

/// How much quieter a voice is at this part of its range. The step before stays as long as the new one is so close that
/// it would keep changing.
pub fn next_step(old: Option<u8>, part: f32, in_3d: bool) -> u8 {
    let close = if in_3d { CLOSE_3D } else { CLOSE };
    let exact = ((part - close) / (1.0 - close) * STEPS as f32).clamp(0.0, STEPS as f32);
    old.filter(|&o| (exact - o as f32).abs() < 0.7).unwrap_or(exact.round() as u8)
}

/// Makes the closest sounds one until few enough are left to encode.
pub fn merge_sounds(sounds: &mut [u8]) {
    let mut count: Vec<(u8, usize)> = Vec::new();
    for &s in sounds.iter().filter(|&&s| s != 0) {
        match count.iter_mut().find(|c| c.0 == s) {
            Some(c) => c.1 += 1,
            None => count.push((s, 1)),
        }
    }
    let apart = |a: u8, b: u8| {
        let ((la, sa), (lb, sb)) = (parts(a), parts(b));
        la.abs_diff(lb) * 2 + sa.abs_diff(sb) as usize
    };
    while count.len() > MAX_SOUNDS {
        let pairs = (0..count.len()).flat_map(|i| (0..i).map(move |j| (i, j)));
        let Some((i, j)) = pairs.min_by_key(|&(i, j)| (apart(count[i].0, count[j].0), count[i].1.min(count[j].1))) else { return };
        // The one that fewer listeners hear goes away.
        let (gone, kept) = if count[i].1 < count[j].1 { (i, j) } else { (j, i) };
        let (from, to) = (count[gone].0, count[kept].0);
        sounds.iter_mut().filter(|s| **s == from).for_each(|s| *s = to);
        count[kept].1 += count[gone].1;
        count.remove(gone);
    }
}

/// Loss in dB from which a voice is not sent at all.
pub const MUTED_LOSS: f32 = 48.0;

/// The level for this loss, unless it is so close to that of the previous one that it would keep changing.
pub fn next_level(old: Option<u8>, loss: f32) -> u8 {
    const MARGIN: f32 = 1.0;
    let new = level_for_loss(loss);
    match old {
        Some(old) if new > old && level_for_loss(loss - MARGIN) <= old => old,
        Some(old) if new < old && level_for_loss(loss + MARGIN) >= old => old,
        _ => new,
    }
}

pub fn level_for_loss(loss: f32) -> u8 {
    if loss <= 1.0 {
        0
    } else if loss < 6.0 {
        1
    } else if loss < 12.0 {
        2
    } else if loss < 20.0 {
        3
    } else if loss < 30.0 {
        4
    } else if loss < MUTED_LOSS {
        5
    } else {
        MUTED
    }
}

pub fn level_volume(level: u8) -> f32 {
    if level >= MUTED {
        0.0
    } else {
        PRESETS[level as usize].0
    }
}

#[derive(Clone, Copy, Default)]
pub struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    pub fn lowpass(cutoff: f32) -> Self {
        Self::new(cutoff, false)
    }
    pub fn highpass(cutoff: f32) -> Self {
        Self::new(cutoff, true)
    }
    fn new(cutoff: f32, high: bool) -> Self {
        let w = 2.0 * std::f32::consts::PI * (cutoff / DEC_RATE as f32).min(0.45);
        let (s, c) = w.sin_cos();
        let alpha = s / (2.0 * std::f32::consts::FRAC_1_SQRT_2);
        let a0 = 1.0 + alpha;
        let b1 = if high { -1.0 - c } else { 1.0 - c } / a0;
        Biquad { b0: b1.abs() / 2.0, b1, b2: b1.abs() / 2.0, a1: -2.0 * c / a0, a2: (1.0 - alpha) / a0, z1: 0.0, z2: 0.0 }
    }
    pub fn run(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

struct Chain {
    enc: OpusEncoder,
    f1: Biquad,
    f2: Biquad,
    gain: f32,
    cascade: bool,
    half: bool,
    filter: bool,
    /// Number of the last frame that went through.
    last: u64,
}

impl Chain {
    fn new(sound: u8) -> Option<Self> {
        let (level, step) = parts(sound);
        let (gain, cutoff, cascade) = PRESETS[level];
        let gain = gain * step_volume(step);
        let half = level >= 5;
        let (rate, bw, bps) = if half { (8000, Bandwidth::Narrowband, 12000) } else { (16000, Bandwidth::Wideband, 16000) };
        let mut enc = OpusEncoder::new(rate, 1, Application::Voip).ok()?;
        enc.bitrate_bps = bps;
        enc.complexity = 1;
        enc.max_bandwidth = bw;
        enc.force_bandwidth = Some(bw);
        Some(Chain { enc, f1: Biquad::lowpass(cutoff.max(1.0)), f2: Biquad::lowpass(cutoff.max(1.0)), gain, cascade: cascade || half, half, filter: cutoff > 0.0, last: 0 })
    }
    /// Forgets the sound before. An encoder describes each frame from the one before, which must be the one that the
    /// listeners have heard.
    fn restart(&mut self) {
        let _ = self.enc.reset_state();
        for f in [&mut self.f1, &mut self.f2] {
            (f.z1, f.z2) = (0.0, 0.0);
        }
    }
    fn process(&mut self, pcm: &[f32], out: &mut [u8]) -> Option<usize> {
        let mut buf = [0f32; DEC_FRAME];
        let mut n = 0;
        for (i, s) in pcm.iter().take(DEC_FRAME).enumerate() {
            let mut y = if self.filter { self.f1.run(*s) } else { *s };
            if self.cascade {
                y = self.f2.run(y);
            }
            if !self.half || i & 1 == 0 {
                buf[n] = y * self.gain;
                n += 1;
            }
        }
        self.enc.encode(&buf[..n], n, out).ok()
    }
}

struct Talker {
    dec: OpusDecoder,
    changer: Changer,
    chains: BTreeMap<u8, Chain>,
    last_tick: u64,
    frames: (u64, usize),
    frame: u64,
}

pub struct VoiceFx {
    talkers: HashMap<usize, Talker>,
    enc_buf: Vec<u8>,
}

impl Default for VoiceFx {
    fn default() -> Self {
        VoiceFx { talkers: HashMap::new(), enc_buf: vec![0u8; MAX_PACKET_BYTES] }
    }
}

/// A packet of the Steam voice codec, cut around its sound.
struct Parsed<'a> {
    head: &'a [u8],
    frames: Vec<(u16, Option<&'a [u8]>)>,
    tail: &'a [u8],
}

fn parse(data: &[u8]) -> Option<Parsed<'_>> {
    if data.len() < 8 + 4 {
        return None;
    }
    let body = &data[..data.len() - 4];
    let crc = u32::from_le_bytes(data[data.len() - 4..].try_into().ok()?);
    if crc32fast::hash(body) != crc {
        return None;
    }
    let mut i = 8;
    let mut opus: Option<(usize, usize)> = None;
    while i < body.len() {
        let t = body[i];
        i += 1;
        match t {
            // The sample rate, or a number of silent samples.
            0x0B | 0x00 => i += 2,
            0x06 => {
                if i + 2 > body.len() {
                    return None;
                }
                let n = u16::from_le_bytes([body[i], body[i + 1]]) as usize;
                i += 2;
                if i + n > body.len() || opus.is_some() {
                    return None;
                }
                opus = Some((i, n));
                i += n;
            }
            _ => return None,
        }
    }
    let (start, n) = opus?;
    if i != body.len() {
        return None;
    }
    let p = &body[start..start + n];
    let mut frames = Vec::new();
    let mut j = 0;
    while j + 4 <= p.len() {
        let flen = u16::from_le_bytes([p[j], p[j + 1]]);
        let seq = u16::from_le_bytes([p[j + 2], p[j + 3]]);
        j += 4;
        if flen == 0xffff {
            frames.push((seq, None));
            continue;
        }
        let flen = flen as usize;
        if j + flen > p.len() {
            return None;
        }
        frames.push((seq, Some(&p[j..j + flen])));
        j += flen;
    }
    if j != p.len() {
        return None;
    }
    Some(Parsed { head: &body[..start - 3], frames, tail: &body[start + n..] })
}

impl VoiceFx {
    pub fn forget(&mut self, slot: usize) {
        self.talkers.remove(&slot);
    }

    pub fn process(&mut self, talker: usize, tick: u64, data: &[u8], style: &VoiceStyle, sounds: &[u8]) -> Option<Vec<(u8, Vec<u8>)>> {
        let parsed = parse(data)?;
        let t = match self.talkers.entry(talker) {
            std::collections::hash_map::Entry::Occupied(o) => o.into_mut(),
            std::collections::hash_map::Entry::Vacant(v) => v.insert(Talker { dec: OpusDecoder::new(DEC_RATE, 1).ok()?, changer: Changer::default(), chains: BTreeMap::new(), last_tick: tick, frames: (tick, 0), frame: 0 }),
        };
        if tick >= t.frames.0 + WINDOW {
            t.frames = (tick, 0);
        }
        t.frames.1 += parsed.frames.len();
        if t.frames.1 > MAX_FRAMES {
            return None;
        }
        if tick > t.last_tick + WINDOW {
            let _ = t.dec.reset_state();
            t.chains.clear();
            t.changer = Changer::default();
        }
        t.last_tick = tick;
        let mut outs: Vec<(u8, Vec<u8>)> = sounds.iter().map(|&s| (s, Vec::with_capacity(data.len()))).collect();
        for (_, p) in outs.iter_mut() {
            p.extend_from_slice(parsed.head);
            p.push(0x06);
            p.extend_from_slice(&[0, 0]);
        }
        let mut pcm = [0f32; DEC_FRAME];
        let enc = &mut self.enc_buf;
        for (seq, frame) in &parsed.frames {
            let Some(frame) = frame else {
                let _ = t.dec.reset_state();
                t.chains.values_mut().for_each(Chain::restart);
                for (_, p) in outs.iter_mut() {
                    p.extend_from_slice(&0xffffu16.to_le_bytes());
                    p.extend_from_slice(&seq.to_le_bytes());
                }
                continue;
            };
            let n = t.dec.decode(frame, DEC_FRAME, &mut pcm).ok()?;
            if n != DEC_FRAME {
                return None;
            }
            gmod::native::api::run_voice_hook(talker, &mut pcm, DEC_RATE);
            t.changer.run(style, &mut pcm);
            t.frame += 1;
            for (s, p) in outs.iter_mut() {
                let c = match t.chains.entry(*s) {
                    Entry::Occupied(o) => o.into_mut(),
                    Entry::Vacant(v) => v.insert(Chain::new(*s)?),
                };
                // Nobody heard this sound for a while.
                if c.last + 1 != t.frame {
                    c.restart();
                }
                c.last = t.frame;
                let len = c.process(&pcm, enc)?;
                p.extend_from_slice(&(len as u16).to_le_bytes());
                p.extend_from_slice(&seq.to_le_bytes());
                p.extend_from_slice(&enc[..len]);
            }
        }
        let hl = parsed.head.len();
        for (_, p) in outs.iter_mut() {
            let n = p.len() - hl - 3;
            if n > u16::MAX as usize {
                return None;
            }
            p[hl + 1..hl + 3].copy_from_slice(&(n as u16).to_le_bytes());
            p.extend_from_slice(parsed.tail);
            let crc = crc32fast::hash(p);
            p.extend_from_slice(&crc.to_le_bytes());
        }
        Some(outs)
    }
}

pub enum Job {
    Voice { talker: usize, tick: u64, data: Vec<u8>, style: VoiceStyle, sounds: Vec<u8>, targets: Vec<(usize, bool, u8)> },
    Forget(usize),
}

pub struct Done {
    pub talker: usize,
    pub targets: Vec<(usize, bool, u8)>,
    pub outs: Vec<(u8, Vec<u8>)>,
    pub orig: Vec<u8>,
}

pub struct Worker {
    tx: crossbeam_channel::Sender<Job>,
    pub rx: crossbeam_channel::Receiver<Done>,
}

impl Worker {
    pub fn start() -> Option<Self> {
        let (tx, jrx) = crossbeam_channel::bounded::<Job>(256);
        let (dtx, rx) = crossbeam_channel::bounded::<Done>(256);
        std::thread::Builder::new()
            .name("voicefx".into())
            .spawn(move || {
                let mut fx = VoiceFx::default();
                while let Ok(j) = jrx.recv() {
                    match j {
                        Job::Forget(s) => fx.forget(s),
                        Job::Voice { talker, tick, data, style, sounds, targets } => {
                            // The decoder reads what a player sent: a panic there must not end the voice of all.
                            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fx.process(talker, tick, &data, &style, &sounds)));
                            let outs = r.unwrap_or_else(|_| {
                                fx.forget(talker);
                                None
                            });
                            let outs = outs.unwrap_or_default();
                            // Their real voice is not for the others to hear.
                            if outs.is_empty() && changes(&style) {
                                continue;
                            }
                            if dtx.send(Done { talker, targets, outs, orig: data }).is_err() {
                                break;
                            }
                        }
                    }
                }
            })
            .ok()?;
        Some(Worker { tx, rx })
    }

    pub fn submit(&self, job: Job) -> bool {
        self.tx.try_send(job).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: i32 = 24000;
    const FRAME: usize = 480;

    fn energy(packet: &[u8], dec: &mut OpusDecoder) -> (f32, f32) {
        let p = parse(packet).expect("valid output packet");
        let mut pcm = [0f32; FRAME];
        let (mut e, mut hf) = (0f32, 0f32);
        for (_, f) in p.frames {
            if let Some(f) = f {
                dec.decode(f, FRAME, &mut pcm).unwrap();
                let mut prev = 0f32;
                for s in pcm {
                    e += s * s;
                    hf += (s - prev) * (s - prev);
                    prev = s;
                }
            }
        }
        (e, hf)
    }

    #[test]
    fn bench_pipeline() {
        let Ok(d) = std::fs::read("D:/LemniColl/garrysmod/data/lemni_voice_capture.bin") else { return };
        let mut pk: Vec<(u64, Vec<u8>)> = Vec::new();
        let mut i = 0;
        let mut frames = 0usize;
        while i + 12 <= d.len() {
            let tick = u32::from_le_bytes(d[i..i + 4].try_into().unwrap()) as u64;
            let bits = u32::from_le_bytes(d[i + 8..i + 12].try_into().unwrap()) as usize;
            i += 12;
            let p = d[i..i + bits.div_ceil(8)].to_vec();
            i += bits.div_ceil(8);
            if let Some(x) = parse(&p) {
                frames += x.frames.len();
                pk.push((tick, p));
            }
        }
        let audio = frames as f64 * 0.02;
        for levels in [vec![2u8], vec![4u8], vec![1u8, 2, 3, 4, 5]] {
            let mut fx = VoiceFx::default();
            let t = std::time::Instant::now();
            for (tick, p) in &pk {
                fx.process(0, *tick, p, &VoiceStyle::default(), &levels).unwrap();
            }
            eprintln!("pipeline levels {:?}: {:.3}% of a core per talker", levels, t.elapsed().as_secs_f64() / audio * 100.0);
        }
    }

    /// A Steam voice packet with these Opus frames.
    fn packet(frames: &[&[u8]]) -> Vec<u8> {
        let mut p = vec![0u8; 8];
        p.extend_from_slice(&[0x0B, 0x80, 0x3e, 0x06]);
        p.extend_from_slice(&(frames.iter().map(|f| f.len() + 4).sum::<usize>() as u16).to_le_bytes());
        for (i, f) in frames.iter().enumerate() {
            p.extend_from_slice(&(f.len() as u16).to_le_bytes());
            p.extend_from_slice(&(i as u16).to_le_bytes());
            p.extend_from_slice(f);
        }
        let crc = crc32fast::hash(&p);
        p.extend_from_slice(&crc.to_le_bytes());
        p
    }

    #[test]
    fn tiny_frames_cannot_keep_the_thread_busy() {
        let mut enc = OpusEncoder::new(DEC_RATE, 1, Application::Voip).unwrap();
        let mut buf = vec![0u8; MAX_PACKET_BYTES];
        let n = enc.encode(&[0f32; DEC_FRAME], DEC_FRAME, &mut buf).unwrap();
        let frame = &buf[..n];
        let mut fx = VoiceFx::default();
        // Speech: 5 frames each tenth of a second, for 10 seconds.
        for i in 0..100u64 {
            assert!(fx.process(0, i * 66 / 10, &packet(&[frame; 5]), &VoiceStyle::default(), &[1]).is_some(), "packet {i}");
        }
        // One player sends 100 frames per packet, 10 packets in the same second.
        let sent = packet(&[frame; 100]);
        let ok = (0..10).filter(|i| fx.process(1, 1000 + i, &sent, &VoiceStyle::default(), &[1]).is_some()).count();
        assert_eq!(ok, 2);
        // The others still speak, and so does this one later.
        assert!(fx.process(0, 1010, &packet(&[frame; 5]), &VoiceStyle::default(), &[1]).is_some());
        assert!(fx.process(1, 1100, &packet(&[frame; 5]), &VoiceStyle::default(), &[1]).is_some());
    }

    #[test]
    fn bench_costs() {
        let Ok(d) = std::fs::read("D:/LemniColl/garrysmod/data/lemni_voice_capture.bin") else { return };
        let mut frames: Vec<Vec<u8>> = Vec::new();
        let mut i = 0;
        while i + 12 <= d.len() {
            let bits = u32::from_le_bytes(d[i + 8..i + 12].try_into().unwrap()) as usize;
            i += 12;
            let pkt = &d[i..i + bits.div_ceil(8)];
            i += bits.div_ceil(8);
            if let Some(p) = parse(pkt) {
                for (_, f) in p.frames {
                    if let Some(f) = f {
                        frames.push(f.to_vec());
                    }
                }
            }
        }
        let audio = frames.len() as f64 * 0.02;
        let mut dec = OpusDecoder::new(RATE, 1).unwrap();
        let mut pcm = vec![[0f32; FRAME]; frames.len()];
        let t = std::time::Instant::now();
        for (k, f) in frames.iter().enumerate() {
            dec.decode(f, FRAME, &mut pcm[k]).unwrap();
        }
        eprintln!("decode: {:.3}% of a core", t.elapsed().as_secs_f64() / audio * 100.0);
        let mut out = vec![0u8; MAX_PACKET_BYTES];
        for (bw, name) in [(Bandwidth::Superwideband, "swb"), (Bandwidth::Wideband, "wb"), (Bandwidth::Narrowband, "nb")] {
            for cx in [0, 1, 2, 4] {
                let mut enc = OpusEncoder::new(RATE, 1, Application::Voip).unwrap();
                enc.complexity = cx;
                enc.max_bandwidth = bw;
                enc.force_bandwidth = Some(bw);
                enc.bitrate_bps = 16000;
                let t = std::time::Instant::now();
                for p in &pcm {
                    enc.encode(p, FRAME, &mut out).unwrap();
                }
                eprintln!("encode {name} complexity {cx}: {:.3}% of a core", t.elapsed().as_secs_f64() / audio * 100.0);
            }
        }
    }

    /// Packets of a voice-like sound, three frames each: many harmonics of 140 Hz and some noise.
    fn voice(packets: usize) -> Vec<Vec<u8>> {
        let mut enc = OpusEncoder::new(RATE, 1, Application::Voip).unwrap();
        enc.bitrate_bps = 32000;
        let (mut t, mut seed, mut seq) = (0usize, 1u32, 0u16);
        let mut out = vec![0u8; MAX_PACKET_BYTES];
        (0..packets)
            .map(|_| {
                let mut opus = Vec::new();
                for _ in 0..3 {
                    let pcm: Vec<f32> = (0..FRAME)
                        .map(|_| {
                            t += 1;
                            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                            let at = t as f32 / RATE as f32;
                            let tone: f32 = (1..50).map(|h| (at * 140.0 * h as f32 * std::f32::consts::TAU).sin() / h as f32).sum();
                            tone * 0.2 + ((seed >> 16) as f32 / 32768.0 - 1.0) * 0.05
                        })
                        .collect();
                    let n = enc.encode(&pcm, FRAME, &mut out).unwrap();
                    opus.extend((n as u16).to_le_bytes());
                    opus.extend(seq.to_le_bytes());
                    opus.extend(&out[..n]);
                    seq += 1;
                }
                steam_packet(&[&[0x0B, 0xC0, 0x5D]], &opus, &[])
            })
            .collect()
    }

    fn steam_packet(before: &[&[u8]], opus: &[u8], after: &[u8]) -> Vec<u8> {
        let mut p = vec![1, 2, 3, 4, 1, 0, 16, 1];
        p.extend(before.concat());
        p.push(0x06);
        p.extend((opus.len() as u16).to_le_bytes());
        p.extend(opus);
        p.extend(after);
        p.extend(crc32fast::hash(&p).to_le_bytes());
        p
    }

    #[test]
    fn each_level_is_quieter_and_duller() {
        let mut fx = VoiceFx::default();
        let mut decs: Vec<OpusDecoder> = (0..LEVELS).map(|_| OpusDecoder::new(RATE, 1).unwrap()).collect();
        let mut sum = [(0f32, 0f32); LEVELS];
        for (i, pkt) in voice(40).iter().enumerate() {
            let mut all = fx.process(0, i as u64 * 4, pkt, &VoiceStyle::default(), &[1, 2, 3, 4, 5]).expect("processed");
            all.push((0, pkt.clone()));
            for (l, p) in all {
                let (e, h) = energy(&p, &mut decs[l as usize]);
                sum[l as usize].0 += e;
                sum[l as usize].1 += h;
            }
        }
        for w in sum.windows(2) {
            assert!(w[1].0 < w[0].0 && w[1].1 / w[1].0 < w[0].1 / w[0].0, "{sum:?}");
        }
    }

    #[test]
    fn a_level_heard_again_starts_afresh() {
        let pk = voice(12);
        let run = |level_of: &dyn Fn(usize) -> u8| {
            let mut fx = VoiceFx::default();
            pk.iter().enumerate().map(|(i, p)| fx.process(0, i as u64 * 4, p, &VoiceStyle::default(), &[level_of(i)]).unwrap().remove(0).1).last().unwrap()
        };
        let first_time = run(&|i| if i == 11 { 3 } else { 1 });
        let again = run(&|i| if i == 11 || i < 4 { 3 } else { 1 });
        assert!(first_time == again, "the encoder went on from a sound that the listener did not hear");
    }

    #[test]
    fn silence_does_not_let_the_voice_through() {
        let plain = &voice(1)[0];
        let frames = &plain[8 + 3 + 3..plain.len() - 4];
        let (rate, quiet): (&[u8], &[u8]) = (&[0x0B, 0xC0, 0x5D], &[0x00, 0x80, 0x07]);
        let out = VoiceFx::default().process(0, 0, &steam_packet(&[rate, quiet], frames, quiet), &VoiceStyle::default(), &[4]).expect("processed").remove(0).1;
        let p = parse(&out).expect("valid packet");
        assert_eq!((&p.head[8..], p.tail, p.frames.len()), (&[rate, quiet].concat()[..], quiet, 3));
        assert!(parse(&steam_packet(&[&[0x0B]], frames, &[])).is_none() && parse(&steam_packet(&[], frames, &[0x00])).is_none());
    }

    #[test]
    fn a_voice_fades_until_the_end_of_its_range() {
        for (in_3d, close) in [(false, CLOSE), (true, CLOSE_3D)] {
            assert_eq!([0.0, close, 1.0].map(|p| next_step(None, p, in_3d)), [0, 0, STEPS]);
            let all: Vec<u8> = (0..=100).map(|i| next_step(None, i as f32 / 100.0, in_3d)).collect();
            assert!(all.windows(2).all(|w| w[1] == w[0] || w[1] == w[0] + 1), "{all:?}");
        }
        assert_eq!((in_reach(false, 1.01), in_reach(true, 1.01), in_reach(true, 1.1)), (false, true, false));
        // Half a step farther is not enough to change, a whole one is.
        let one = (1.0 - CLOSE) / STEPS as f32;
        assert_eq!((next_step(Some(2), CLOSE + 2.6 * one, false), next_step(Some(2), CLOSE + 3.0 * one, false)), (2, 3));
        assert!(audible(0, STEPS) && audible(5, 0) && !audible(5, STEPS));
    }

    #[test]
    fn a_quieter_step_is_really_quieter() {
        let mut fx = VoiceFx::default();
        let sounds: Vec<u8> = (0..=STEPS).map(|s| sound(0, s)).collect();
        let mut decs: Vec<OpusDecoder> = sounds.iter().map(|_| OpusDecoder::new(RATE, 1).unwrap()).collect();
        let mut sum = vec![0f32; sounds.len()];
        for (i, pkt) in voice(30).iter().enumerate() {
            for (k, (_, p)) in fx.process(0, i as u64 * 4, pkt, &VoiceStyle::default(), &sounds).expect("processed").iter().enumerate() {
                sum[k] += energy(p, &mut decs[k]).0;
            }
        }
        for w in sum.windows(2) {
            let db = 10.0 * (w[0] / w[1]).log10();
            assert!((STEP_DB - 1.0..STEP_DB + 1.0).contains(&db), "{db} dB, {sum:?}");
        }
    }

    #[test]
    fn walking_away_does_not_click() {
        let pk = voice(60);
        // The largest jumps from one sample to the next, as heard by somebody whose step changes every 6 packets.
        let jumps = |step_of: &dyn Fn(usize) -> u8| {
            let (mut fx, mut dec, mut prev) = (VoiceFx::default(), OpusDecoder::new(RATE, 1).unwrap(), 0f32);
            let mut all: Vec<f32> = Vec::new();
            for (i, p) in pk.iter().enumerate() {
                let out = fx.process(0, i as u64 * 4, p, &VoiceStyle::default(), &[sound(0, step_of(i))]).unwrap().remove(0).1;
                for f in parse(&out).unwrap().frames.into_iter().filter_map(|f| f.1) {
                    let mut pcm = [0f32; FRAME];
                    dec.decode(f, FRAME, &mut pcm).unwrap();
                    for s in pcm {
                        all.push((s - prev).abs());
                        prev = s;
                    }
                }
            }
            let skip = all.len() / 10;
            all.into_iter().skip(skip).fold(0f32, f32::max)
        };
        let (steady, walking) = (jumps(&|_| 1), jumps(&|i| 1 + (i / 6 % 2) as u8));
        assert!(walking < steady * 1.2, "{walking} against {steady}");
    }

    #[test]
    fn few_enough_sounds_are_encoded() {
        let mut few = vec![0, sound(0, 1), sound(2, 3), sound(0, 1)];
        merge_sounds(&mut few);
        assert_eq!(few, [0, sound(0, 1), sound(2, 3), sound(0, 1)]);
        let before: Vec<u8> = (0..40).map(|i| sound(i % 6, i % 8)).collect();
        let mut after = before.clone();
        merge_sounds(&mut after);
        let mut left: Vec<u8> = after.iter().copied().filter(|&s| s != 0).collect();
        left.sort_unstable();
        left.dedup();
        assert_eq!(left.len(), MAX_SOUNDS);
        for (b, a) in before.iter().zip(&after) {
            assert_eq!(*b == 0, *a == 0, "only the voice as it came is free");
            assert!(parts(*b).0.abs_diff(parts(*a).0) <= 2 && parts(*b).1.abs_diff(parts(*a).1) <= 4, "{b} heard as {a}");
        }
    }

    #[test]
    fn the_level_does_not_flicker() {
        assert_eq!(next_level(None, 12.5), 3);
        assert_eq!(next_level(Some(2), 12.5), 2, "barely over the limit");
        assert_eq!(next_level(Some(3), 11.5), 3, "barely under it");
        assert_eq!(next_level(Some(2), 13.5), 3);
        assert_eq!(next_level(Some(3), 10.5), 2);
        assert_eq!(next_level(Some(0), 60.0), MUTED);
        assert_eq!(next_level(Some(MUTED), 0.0), 0);
    }
}
