use crate::server::Server;
use crate::session::SIGNON_FULL;
use crate::voicefx::{audible, in_reach, merge_sounds, next_step, sound, MUTED};
use crate::voicemod::{changes, VoiceStyle};
use proto::msg::{Bits, Msg};
use std::collections::HashMap;

pub const VOICE_MAX_BITS: usize = 8 * 4096;
const HEAR_TTL_TICKS: u64 = 20;

/// Asks whether `l` hears `t`: whether they do, in 3D or not, and whether an addon says so, not the gamemode. 'reach' is
/// nil when the distance does not count, else whether `l` is close enough. The gamemode is not asked about those who are
/// too far: only an addon, like a radio, makes them hear.
const ASK: &str = "
local EVENT = 'PlayerCanHearPlayersVoice'
return function(l, t, reach)
	l, t = Entity(l), Entity(t)
	if reach == nil then
		local a, b = hook.Run(EVENT, l, t)
		return a ~= false, b == true, false
	end
	local a, b = hook.Call(EVENT, nil, l, t)
	if a ~= nil then return a ~= false, b == true, a ~= false end
	if not reach then return false, false, false end
	local gm = gmod.GetGamemode()
	if gm and gm[EVENT] then a, b = gm[EVENT](gm, l, t) end
	return a ~= false, b == true, false
end";

/// The last answer about a listener and a talker.
#[derive(Clone, Copy)]
pub struct Hears {
    can: bool,
    in_3d: bool,
    by_addon: bool,
    reach: Option<bool>,
    tick: u64,
}

#[derive(Default)]
pub struct VoiceState {
    pub hear: HashMap<(usize, usize), Hears>,
    pub last_spoke: HashMap<usize, u64>,
    pub budget: HashMap<usize, (u64, usize)>,
    /// How much quieter each voice is with the distance, by talker and listener.
    pub steps: HashMap<(usize, usize), u8>,
    pub hook: Option<mlua::Function>,
}

fn style_of(talker: usize) -> VoiceStyle {
    gmod::native::api::VOICE_STYLES.lock().get(&talker).copied().unwrap_or_default()
}

impl Server {
    /// How far the voice of a player goes, in units, or nothing when the distance does not count.
    pub fn voice_reach(&self, talker: usize) -> Option<f32> {
        if self.cvars.int("lemni_voice_distance") == 0 {
            return None;
        }
        let style = style_of(talker);
        let of_mode = ["lemni_voice_whisper", "lemni_voice_talk", "lemni_voice_shout"][style.mode.min(2) as usize];
        Some(if style.range > 0.0 { style.range } else { self.cvars.float(of_mode).max(1.0) })
    }

    pub fn handle_voice(&mut self, talker: usize, data: Bits) {
        if self.cvars.float("sv_voiceenable") < 0.5 || data.bits == 0 || data.bits > VOICE_MAX_BITS {
            return;
        }
        let tick = self.real_tick();
        let max_bytes_per_sec = (self.cvars.float("sv_voice_maxrate").max(1000.0)) as usize;
        {
            let b = self.voice.budget.entry(talker).or_insert((tick, 0));
            let window = (self.cfg.tickrate as u64).max(1);
            if tick >= b.0 + window {
                *b = (tick, 0);
            }
            // Each message is a packet for every listener, however short it is.
            b.1 += data.bits.div_ceil(8) + 28;
            if b.1 > max_bytes_per_sec {
                return;
            }
        }
        let Some(tc) = self.clients[talker].as_ref() else { return };
        if tc.signon < SIGNON_FULL {
            return;
        }
        if self.cvars.int("lemni_voice_capture") > 0 {
            let path = self.cfg.game_dir.join("data").join("lemni_voice_capture.bin");
            if std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0) < 4 << 20 {
                use std::io::Write as _;
                if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
                    let _ = f.write_all(&(self.tick as u32).to_le_bytes());
                    let _ = f.write_all(&(talker as u32).to_le_bytes());
                    let _ = f.write_all(&(data.bits as u32).to_le_bytes());
                    let _ = f.write_all(&data.data[..data.bits.div_ceil(8).min(data.data.len())]);
                }
            }
        }
        let loopback = tc.userinfo.get("voice_loopback").map(|v| v == "1").unwrap_or(false);
        let before = self.voice.last_spoke.insert(talker, tick);
        // The levels of a player who was silent are old: their first words would go through walls.
        if self.ac.enabled && before.is_none_or(|t| tick >= t + self.ac_period()) {
            self.ac_update(&[talker]);
        }
        if let Some(rt) = &self.lua {
            let now = rt.shared.lock().curtime;
            rt.shared.lock().ext.voice_last.insert(talker as u32 + 1, now);
        }
        let listeners: Vec<usize> = self.clients.iter().flatten().filter(|c| c.signon >= SIGNON_FULL).map(|c| c.slot).collect();
        if self.voice.hook.is_none() {
            self.voice.hook = self.lua.as_ref().and_then(|rt| rt.lua.load(ASK).eval().ok());
        }
        let hook = self.voice.hook.clone();
        let overrides = crate::napi_host::has_voice_overrides();
        let reach = self.voice_reach(talker);
        let away: Vec<f32> = reach.map_or(Vec::new(), |r| {
            let g = self.game.lock();
            let a = g.viewer_eye(talker + 1);
            let part = |l: &usize| {
                let b = g.viewer_eye(l + 1);
                (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt() / r
            };
            listeners.iter().map(part).collect()
        });
        let mut targets: Vec<(usize, bool, u8, bool)> = Vec::with_capacity(listeners.len());
        for (i, l) in listeners.into_iter().enumerate() {
            if l == talker {
                if loopback {
                    targets.push((l, false, 0, false));
                }
                continue;
            }
            let set = overrides && crate::napi_host::voice_override(l, talker).is_some();
            let old = self.voice.steps.get(&(talker, l)).copied();
            // A level set by an addon goes before the distance.
            let reach = away.get(i).map(|&part| set || in_reach(old.is_some(), part));
            let fresh = self.voice.hear.get(&(talker, l)).filter(|h| h.reach == reach && tick < h.tick + HEAR_TTL_TICKS).copied();
            let h = fresh.unwrap_or_else(|| {
                let (can, in_3d, by_addon) = match (&hook, &self.lua) {
                    (Some(f), Some(rt)) => f.call((l as u32 + 1, talker as u32 + 1, reach)).unwrap_or_else(|e| {
                        rt.report_error(&e);
                        (reach != Some(false), false, false)
                    }),
                    _ => (reach != Some(false), false, false),
                };
                let h = Hears { can, in_3d, by_addon, reach, tick };
                self.voice.hear.insert((talker, l), h);
                h
            });
            let step = away.get(i).filter(|_| h.can && !h.by_addon && !set).map(|&part| next_step(old, part, h.in_3d));
            match step {
                Some(s) => self.voice.steps.insert((talker, l), s),
                None => self.voice.steps.remove(&(talker, l)),
            };
            if h.can && (h.by_addon || !self.ac_muted(l, talker)) {
                targets.push((l, h.in_3d, step.unwrap_or(0), h.by_addon));
            }
        }
        let immediate = self.cvars.float("sv_voice_immediate") >= 0.5;
        let net = self.net.clone();
        let mut per_target: Vec<(usize, bool, u8)> = Vec::with_capacity(targets.len());
        let style = style_of(talker);
        // Then nobody hears the voice as it came.
        let changed = changes(&style) || gmod::native::api::VOICE_HOOK_ON.load(std::sync::atomic::Ordering::Acquire);
        for (l, prox, step, by_addon) in targets {
            let ov = if overrides { crate::napi_host::voice_override(l, talker) } else { None };
            let lv = match ov {
                Some(v) => v,
                None if self.ac.enabled && !by_addon => self.ac.sent.get(&(l, talker)).copied().unwrap_or(0),
                None => 0,
            };
            if lv < MUTED && audible(lv, step) {
                per_target.push((l, prox, sound(lv, step)));
            }
        }
        let mut sounds: Vec<u8> = per_target.iter().map(|t| t.2).collect();
        merge_sounds(&mut sounds);
        per_target.iter_mut().zip(&sounds).for_each(|(t, s)| t.2 = *s);
        sounds.sort_unstable();
        sounds.dedup();
        sounds.retain(|&s| s > 0 || changed);
        if !sounds.is_empty() {
            if self.voicefx.is_none() {
                self.voicefx = crate::voicefx::Worker::start();
            }
            let n = data.bits.div_ceil(8).min(data.data.len());
            let targets: Vec<(usize, bool, u8)> = per_target.iter().filter(|t| t.2 > 0 || changed).copied().collect();
            let job = crate::voicefx::Job::Voice { talker, tick, data: data.data[..n].to_vec(), style, sounds, targets };
            // The real voice of a player who changed it is never sent, even when there is too much to do.
            if self.voicefx.as_ref().is_some_and(|w| w.submit(job)) || changes(&style) {
                per_target.retain(|t| t.2 == 0 && !changed);
            }
        }
        for (l, prox, _) in per_target {
            if let Some(c) = self.clients[l].as_mut() {
                let m = Msg::VoiceData { client: talker as u8, proximity: prox as u8, data: data.clone() };
                if immediate {
                    let mut w = bitbuf::BitWriter::with_capacity(data.bits / 8 + 16);
                    proto::msg::encode(&m, &mut w);
                    c.transmit(&net, Some(&w));
                } else {
                    c.unreliable.push(m);
                }
            }
        }
    }

    pub fn traffic_publish(&self) {
        let mut t = crate::napi_host::TRAFFIC.lock();
        t.clear();
        t.extend(self.clients.iter().map(|c| c.as_ref().map(|c| c.traffic)));
    }

    pub fn voicefx_pump(&mut self) {
        let Some(w) = self.voicefx.as_ref() else { return };
        let done: Vec<crate::voicefx::Done> = w.rx.try_iter().collect();
        for d in done {
            for (l, prox, lv) in d.targets {
                let bytes = d.outs.iter().find(|(x, _)| *x == lv).map(|(_, b)| b).unwrap_or(&d.orig);
                if let Some(c) = self.clients[l].as_mut() {
                    if c.signon >= SIGNON_FULL {
                        c.unreliable.push(Msg::VoiceData { client: d.talker as u8, proximity: prox as u8, data: Bits { bits: bytes.len() * 8, data: bytes.clone() } });
                    }
                }
            }
        }
    }

    pub fn voice_forget(&mut self, slot: usize) {
        self.voice.hear.retain(|&(a, b), _| a != slot && b != slot);
        self.voice.last_spoke.remove(&slot);
        self.voice.budget.remove(&slot);
        self.voice.steps.retain(|&(a, b), _| a != slot && b != slot);
        self.ac.forget(slot);
        if let Some(w) = self.voicefx.as_ref() {
            w.submit(crate::voicefx::Job::Forget(slot));
        }
    }

    pub fn voice_init_msg(&self) -> Msg {
        let codec = self.cvars.string("sv_voicecodec");
        let quality = self.cvars.float("sv_voicequality").clamp(0.0, 255.0) as u8;
        Msg::VoiceInit { codec, quality }
    }
}

impl Server {
    pub fn replicated_cvars(&self, stock: &[(String, String)]) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::with_capacity(stock.len() + 64);
        let mut seen = std::collections::HashSet::new();
        for (k, v) in stock {
            let val = self.cvars.get(k).map(|c| c.value).unwrap_or_else(|| v.clone());
            seen.insert(k.to_ascii_lowercase());
            out.push((k.clone(), val));
        }
        for c in self.cvars.with_flag(cvar::flags::REPLICATED) {
            if seen.insert(c.name.to_ascii_lowercase()) {
                out.push((c.name.clone(), c.value.clone()));
            }
        }
        out
    }

    pub fn broadcast_cvar_changes(&mut self) {
        let names: Vec<String> = std::mem::take(&mut *self.cvar_changes.lock());
        if names.is_empty() {
            return;
        }
        if names.iter().any(|name| name.eq_ignore_ascii_case("sv_skyname")) {
            self.register_sky_downloads();
        }
        let mut vars: Vec<(String, String)> = Vec::new();
        for n in names.iter() {
            if let Some(c) = self.cvars.get(n) {
                if c.flags & cvar::flags::NOTIFY != 0 {
                    let shown = if c.flags & cvar::flags::PROTECTED != 0 { "***PROTECTED***".to_string() } else { c.value.clone() };
                    self.log_printf(&format!("server_cvar: \"{}\" \"{}\"", c.name, shown));
                    if let Some(rt) = &self.lua {
                        use gmod::EventValue as Ev;
                        rt.fire_game_event("server_cvar", &[("cvarname", Ev::Str(c.name.clone())), ("cvarvalue", Ev::Str(shown))]);
                    }
                }
            }
        }
        for n in names {
            if let Some(c) = self.cvars.get(&n) {
                if c.flags & cvar::flags::REPLICATED != 0 && !vars.iter().any(|(k, _)| k.eq_ignore_ascii_case(&c.name)) {
                    vars.push((c.name.clone(), c.value.clone()));
                }
            }
        }
        if vars.is_empty() {
            return;
        }
        let m = Msg::SetConVar(vars);
        for c in self.clients.iter_mut().flatten() {
            if c.signon >= crate::session::SIGNON_CONNECTED {
                c.queue_reliable(std::slice::from_ref(&m));
            }
        }
    }
}
