use crate::esp::{Kind, Occluder};
use crate::game::Game;
use crate::server::Server;
use crate::session::SIGNON_FULL;
use std::cell::Cell;
use std::collections::HashMap;

const SURF_TRANS: i32 = 0x0010;
const WALLS: i32 = bsp::CONTENTS_SOLID | bsp::CONTENTS_WINDOW;
/// No turn costs less.
const MIN_TURN_LOSS: f32 = 3.0;

/// Times per second that the voice of a talker, and whether a player is indoors, are worked out again.
const RATE: u64 = 5;
/// How far a voice may go before it turns, in units.
const TURN_RANGE: f32 = 900.0;
/// Turning points tried against doors and props, for each pair: with many props around, each try is long.
const TURN_TRIES: usize = 40;

#[derive(Default)]
pub struct AcState {
    pub sent: HashMap<(usize, usize), u8>,
    pub indoor: HashMap<usize, bool>,
    pub enabled: bool,
    /// What stands on the map, and the tick at which it is looked at again.
    occ: (u64, Vec<Occluder>),
    /// The points in sight of each player, for the place where they stood. Only the map counts, so they stay valid.
    turns: HashMap<usize, Turns>,
}

impl AcState {
    /// The next player in this slot starts afresh.
    pub fn forget(&mut self, slot: usize) {
        self.sent.retain(|&(l, t), _| l != slot && t != slot);
        self.indoor.remove(&slot);
        self.turns.remove(&slot);
    }
}

/// Points in sight of a head, where its voice may turn once to reach somebody who is not in sight.
struct Turns {
    eye: [f32; 3],
    points: Vec<Point>,
}

struct Point {
    at: [f32; 3],
    /// Whether no door nor prop stands between the head and this point, once it is known. The same for each listener.
    open: Cell<Option<bool>>,
}

impl Turns {
    /// `free` gives how far one can see from a point, in units, towards another.
    fn find(eye: [f32; 3], free: impl Fn([f32; 3], [f32; 3]) -> f32) -> Self {
        let ring = |count: usize, up: f32| -> Vec<([f32; 3], f32)> {
            let flat = (1.0 - up * up).sqrt();
            let dirs = (0..count).map(|i| (i as f32 / count as f32 * std::f32::consts::TAU).sin_cos());
            dirs.map(|(sin, cos)| [cos * flat, sin * flat, up]).map(|dir| (dir, free(eye, add_scaled(eye, dir, TURN_RANGE)))).collect()
        };
        // All around, and upwards: over walls, and through stairwells.
        let (flat, high) = (ring(64, 0.0), ring(8, 0.7));
        let mut points = Vec::new();
        let mut add = |dir: [f32; 3], d: f32, beside: f32, inside: bool| {
            let mut at = |s: f32| points.push(Point { at: add_scaled(eye, dir, s), open: Cell::new(None) });
            if inside && d >= 32.0 {
                at(d - 8.0);
                at(d * 0.5);
            }
            // One sees farther here than right beside: the edge of a door, a corner or a wall, where the turn is the
            // shortest. Just past it, and a little farther, for a thick wall seen at an angle.
            if d > beside + 24.0 {
                at((beside + 16.0).min(d - 8.0));
                at((beside + 32.0).min(d - 8.0));
            }
        };
        for (i, &(dir, d)) in flat.iter().enumerate() {
            add(dir, d, flat[(i + 1) % 64].1.min(flat[(i + 63) % 64].1), i % 4 == 0);
        }
        for (i, &(dir, d)) in high.iter().enumerate() {
            add(dir, d, flat[i * 8].1, true);
        }
        Turns { eye, points }
    }

    /// To call when doors or props have moved.
    fn look_again(&self) {
        self.points.iter().for_each(|p| p.open.set(None));
    }
}

/// Loss in dB of a voice that goes from `a` to `b` by way of `p`: the sharper the turn, the more is lost.
fn turn_loss(a: [f32; 3], p: [f32; 3], b: [f32; 3]) -> f32 {
    let (u, v) = (sub(p, a), sub(b, p));
    let (lu, lv) = (len(u).max(1.0), len(v).max(1.0));
    let cos = (u[0] * v[0] + u[1] * v[1] + u[2] * v[2]) / (lu * lv);
    MIN_TURN_LOSS + 8.0 * (1.0 - cos.clamp(-1.0, 1.0)) + (lu + lv - len(sub(b, a))).max(0.0) / 150.0
}

/// The least loss below `limit` of a voice that turns once. `sees` tells whether nothing of the map is between two
/// points, `clear` whether nothing else is.
fn around(a: &Turns, b: &Turns, limit: f32, sees: impl Fn([f32; 3], [f32; 3]) -> bool, clear: impl Fn([f32; 3], [f32; 3]) -> bool) -> Option<f32> {
    let mut ways: Vec<(f32, &Point, [f32; 3], [f32; 3])> = Vec::new();
    for (own, far) in [(a, b.eye), (b, a.eye)] {
        ways.extend(own.points.iter().map(|p| (turn_loss(a.eye, p.at, b.eye), p, own.eye, far)).filter(|w| w.0 < limit));
    }
    ways.sort_unstable_by(|x, y| x.0.total_cmp(&y.0));
    let open = |p: &Point, own| {
        let v = p.open.get().unwrap_or_else(|| clear(own, p.at));
        p.open.set(Some(v));
        v
    };
    // The map lets the head it comes from see the point: only the way to the other head is left to check.
    let ways = ways.into_iter().filter(|(_, p, own, far)| p.open.get() != Some(false) && sees(p.at, *far) && open(p, *own));
    ways.take(TURN_TRIES).find(|(_, p, _, far)| clear(p.at, *far)).map(|w| w.0)
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add_scaled(a: [f32; 3], d: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] + d[0] * s, a[1] + d[1] * s, a[2] + d[2] * s]
}

fn len(v: [f32; 3]) -> f32 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

impl Game {
    pub fn ac_indoors(&self, eye: [f32; 3]) -> bool {
        let Some(cm) = self.collision.as_ref() else { return false };
        let dirs: [[f32; 3]; 5] = [[0.0, 0.0, 1.0], [0.6, 0.0, 0.8], [-0.6, 0.0, 0.8], [0.0, 0.6, 0.8], [0.0, -0.6, 0.8]];
        let mut open = 0;
        for d in dirs {
            let b = add_scaled(eye, d, 16384.0);
            let r = cm.trace(eye, b, [0.0; 3], [0.0; 3], bsp::CONTENTS_SOLID);
            if r.startsolid {
                continue;
            }
            if r.fraction >= 1.0 || cm.surface(r.texinfo).is_some_and(|(f, _)| f & crate::trace::SURF_SKY != 0) {
                open += 1;
            }
        }
        open == 0
    }

    /// Loss through the walls of the map in a straight line, up to `limit`.
    fn ac_wall_loss(&self, a: [f32; 3], b: [f32; 3], limit: f32) -> f32 {
        let Some(cm) = self.collision.as_ref() else { return 0.0 };
        let mut loss = 0.0f32;
        let total = len(sub(b, a)).max(1e-3);
        let dir = { let d = sub(b, a); [d[0] / total, d[1] / total, d[2] / total] };
        let mut s = a;
        let mut travelled = 0.0f32;
        for _ in 0..8 {
            let r = cm.trace(s, b, [0.0; 3], [0.0; 3], WALLS);
            if r.fraction >= 1.0 && !r.startsolid {
                break;
            }
            let seg = len(sub(b, s)) * r.fraction;
            let hit = add_scaled(s, dir, seg);
            let glass = r.contents & bsp::CONTENTS_WINDOW != 0 || cm.surface(r.texinfo).is_some_and(|(f, _)| f & SURF_TRANS != 0);
            let (first, more) = if glass { (4.0, 0.05) } else { (9.0, 0.2) };
            // Not farther into the wall than what already reaches the limit.
            let left = limit - loss;
            let deepest = if left < 32.0 { ((left - first) / more).min(160.0) } else { 160.0 };
            let mut t = 1.0f32;
            while t < deepest && cm.point_contents(add_scaled(hit, dir, t)) & WALLS != 0 {
                t += 4.0;
            }
            loss += (first + t * more).min(32.0);
            travelled += seg + t + 1.0;
            if travelled >= total || loss >= limit {
                break;
            }
            s = add_scaled(a, dir, travelled);
        }
        loss
    }

    /// Loss through a door or a prop in a straight line.
    fn ac_occluder_loss(&self, o: &Occluder, a: [f32; 3], b: [f32; 3]) -> f32 {
        // Most of them are nowhere near the line.
        let apart = |k: usize| (o.lo[k] > a[k].max(b[k])) | (o.hi[k] < a[k].min(b[k]));
        if apart(0) | apart(1) | apart(2) || crate::trace::ray_box(a, b, o.lo, o.hi).is_none() {
            return 0.0;
        }
        let (hit, loss) = match &o.kind {
            Kind::Body(body) => {
                let hit = self.phys.as_ref().and_then(|p| p.world.sweep_box_body(*body, a, b, [0.0; 3], [0.0; 3]));
                (hit.is_some_and(|(f, _, ss)| !ss && f < 0.999), 5.0)
            }
            Kind::Brush(n, org, ang) => {
                let hit = self.collision.as_ref().map(|cm| movement::trace_rotated_brush(cm, *n, *org, *ang, a, b, [0.0; 3], [0.0; 3], bsp::CONTENTS_SOLID));
                (hit.is_some_and(|r| r.fraction < 0.999 && !r.startsolid), 12.0)
            }
        };
        if hit { loss } else { 0.0 }
    }

    fn ac_terrain(&self, a: [f32; 3], b: [f32; 3]) -> bool {
        self.dispcol.as_ref().is_some_and(|d| d.trace_max(a, b, [0.0; 3], [0.0; 3], 1.0).is_some())
    }

    /// Loss through terrain, doors and props in a straight line, up to `limit`.
    fn ac_other_loss(&self, occ: &[Occluder], a: [f32; 3], b: [f32; 3], limit: f32) -> f32 {
        let mut loss = if self.ac_terrain(a, b) { 24.0 } else { 0.0 };
        for o in occ {
            if loss >= limit {
                break;
            }
            loss += self.ac_occluder_loss(o, a, b);
        }
        loss
    }

    /// Loss straight through whatever stands between two heads.
    fn ac_through(&self, occ: &[Occluder], talker: [f32; 3], listener: [f32; 3]) -> f32 {
        let d = sub(listener, talker);
        let flat = (d[0] * d[0] + d[1] * d[1]).sqrt().max(1e-3);
        let side = [-d[1] / flat * 20.0, d[0] / flat * 20.0, 0.0];
        let rays = [
            (talker, listener),
            (add_scaled(talker, side, 1.0), add_scaled(listener, side, 1.0)),
            (add_scaled(talker, side, -1.0), add_scaled(listener, side, -1.0)),
            ([talker[0], talker[1], talker[2] + 24.0], [listener[0], listener[1], listener[2] + 24.0]),
        ];
        let mut best = f32::MAX;
        for (i, (a, b)) in rays.iter().enumerate() {
            let aside = if i == 0 { 0.0 } else { 3.0 };
            // A ray that already loses more than the best one is not followed to its end.
            let limit = (best - aside).min(60.0);
            let walls = self.ac_wall_loss(*a, *b, limit);
            let l = walls + if walls < limit { self.ac_other_loss(occ, *a, *b, limit - walls) } else { 0.0 } + aside;
            best = best.min(l);
            if best <= 0.0 {
                break;
            }
        }
        best
    }

    fn ac_sees(&self, a: [f32; 3], b: [f32; 3]) -> bool {
        self.collision.as_ref().is_none_or(|cm| {
            let r = cm.trace(a, b, [0.0; 3], [0.0; 3], WALLS);
            r.fraction >= 1.0 && !r.startsolid
        })
    }

    fn ac_turns(&self, eye: [f32; 3]) -> Turns {
        Turns::find(eye, |a, b| self.collision.as_ref().map_or(0.0, |cm| {
            let r = cm.trace(a, b, [0.0; 3], [0.0; 3], WALLS);
            if r.startsolid { 0.0 } else { len(sub(b, a)) * r.fraction }
        }))
    }

    /// Loss of a voice that goes around what stands between two heads, when it is less than `limit`.
    fn ac_around(&self, occ: &[Occluder], a: &Turns, b: &Turns, limit: f32) -> Option<f32> {
        // What stood in the last way often stands in the next one too: it is tried first.
        let last = Cell::new(0);
        let clear = |p, q| {
            let blocks = |o: &Occluder| self.ac_occluder_loss(o, p, q) > 0.0;
            if occ.get(last.get()).is_some_and(blocks) || self.ac_terrain(p, q) {
                return false;
            }
            let found = occ.iter().position(blocks);
            last.set(found.unwrap_or(last.get()));
            found.is_none()
        };
        around(a, b, limit, |p, q| self.ac_sees(p, q), clear)
    }

    /// Loss in dB between two heads, by the way where the voice loses the least.
    pub fn ac_pair_loss(&self, occ: &[Occluder], talker: [f32; 3], listener: [f32; 3]) -> f32 {
        let through = self.ac_through(occ, talker, listener);
        if through <= MIN_TURN_LOSS {
            return through;
        }
        self.ac_around(occ, &self.ac_turns(talker), &self.ac_turns(listener), through).unwrap_or(through)
    }
}

impl Server {
    pub fn acoustics_tick(&mut self) {
        let on = self.cvars.int("lemni_acoustics") > 0;
        if !on {
            if self.ac.enabled {
                self.ac.enabled = false;
                *crate::napi_host::VOICE_LEVELS.lock() = None;
                let pairs: Vec<((usize, usize), u8)> = self.ac.sent.drain().filter(|(_, v)| *v != 0).collect();
                self.ac.indoor.clear();
                let mut per: HashMap<usize, Vec<(usize, u8)>> = HashMap::new();
                for ((l, t), _) in pairs {
                    per.entry(l).or_default().push((t, 0));
                }
                self.ac_send(per, &HashMap::new());
            }
            return;
        }
        self.ac.enabled = true;
        let rate = self.ac_period();
        let turn = |slot: usize| slot as u64 % rate == self.tick % rate;
        let window = (self.cfg.tickrate as u64).max(1);
        let talkers: Vec<usize> = self.voice.last_spoke.iter().filter(|(s, t)| turn(**s) && self.tick < **t + window).map(|(s, _)| *s).collect();
        let mut indoor: HashMap<usize, bool> = HashMap::new();
        {
            let g = self.game.lock();
            for s in self.clients.iter().flatten().filter(|c| c.signon >= SIGNON_FULL && turn(c.slot)).map(|c| c.slot) {
                let v = g.ac_indoors(g.viewer_eye(s + 1));
                if self.ac.indoor.insert(s, v) != Some(v) {
                    indoor.insert(s, v);
                }
            }
        }
        if !indoor.is_empty() {
            self.ac_send(HashMap::new(), &indoor);
        }
        if !talkers.is_empty() {
            self.ac_update(&talkers);
        }
    }

    /// Ticks between two updates of the same player. Players take turns, so that the work is not all in one tick.
    pub fn ac_period(&self) -> u64 {
        (self.cfg.tickrate as u64 / RATE).max(1)
    }

    /// Works out how each listener hears these players.
    pub fn ac_update(&mut self, talkers: &[usize]) {
        let range = self.cvars.float("lemni_acoustics_range").max(100.0);
        let listeners: Vec<usize> = self.clients.iter().flatten().filter(|c| c.signon >= SIGNON_FULL).map(|c| c.slot).collect();
        let mut per: HashMap<usize, Vec<(usize, u8)>> = HashMap::new();
        let reaches: Vec<Option<f32>> = talkers.iter().map(|&t| self.voice_reach(t)).collect();
        {
            let mut g = self.game.lock();
            if self.tick >= self.ac.occ.0 {
                let np = g.players.len();
                self.ac.occ = (self.tick + self.ac_period(), g.esp_occluders(np));
                self.ac.turns.values().for_each(Turns::look_again);
            }
            let AcState { sent, indoor, occ: (_, all), turns, .. } = &mut self.ac;
            let place = |turns: &mut HashMap<usize, Turns>, slot: usize, eye: [f32; 3]| {
                if turns.get(&slot).is_none_or(|t| len(sub(t.eye, eye)) > 4.0) {
                    turns.insert(slot, g.ac_turns(eye));
                }
            };
            for (&t, reach) in talkers.iter().zip(reaches) {
                let a = g.viewer_eye(t + 1);
                let far = range + TURN_RANGE;
                let near = |o: &&Occluder| (0..3).all(|k| o.lo[k] <= a[k] + far && o.hi[k] >= a[k] - far);
                let occ: Vec<Occluder> = all.iter().filter(near).copied().collect();
                for &l in listeners.iter().filter(|&&l| l != t) {
                    let b = g.viewer_eye(l + 1);
                    let away = len(sub(a, b));
                    let loss = if reach.is_some_and(|r| away > r * 1.1 + 100.0) {
                        // Not heard at all. A little farther than that, to know before they come into reach.
                        f32::MAX
                    } else if away > range {
                        // Too far for the details, but not a reason to hear through walls, nor to lose a voice.
                        g.ac_wall_loss(a, b, 60.0).min(crate::voicefx::MUTED_LOSS - 1.0)
                    } else {
                        let mut through = g.ac_through(&occ, a, b);
                        if through > 0.0 && indoor.get(&t) != indoor.get(&l) {
                            through += 6.0;
                        }
                        if through > MIN_TURN_LOSS {
                            place(turns, t, a);
                            place(turns, l, b);
                            g.ac_around(&occ, &turns[&t], &turns[&l], through).unwrap_or(through)
                        } else {
                            through
                        }
                    };
                    let old = sent.get(&(l, t)).copied();
                    let v = crate::voicefx::next_level(old, loss);
                    if old != Some(v) {
                        sent.insert((l, t), v);
                        per.entry(l).or_default().push((t, v));
                    }
                }
            }
        }
        if per.is_empty() {
            return;
        }
        *crate::napi_host::VOICE_LEVELS.lock() = Some(self.ac.sent.clone());
        self.ac_send(per, &HashMap::new());
    }

    fn ac_send(&self, per: HashMap<usize, Vec<(usize, u8)>>, indoor: &HashMap<usize, bool>) {
        let Some(rt) = &self.lua else { return };
        let lua = &rt.lua;
        let Ok(t) = lua.create_table() else { return };
        let mut i = 1;
        for (l, list) in per {
            for (talker, v) in list {
                let _ = t.raw_set(i, l as i64 + 1);
                let _ = t.raw_set(i + 1, talker as i64 + 1);
                let _ = t.raw_set(i + 2, crate::voicefx::level_volume(v) as f64);
                i += 3;
            }
        }
        let Ok(ind) = lua.create_table() else { return };
        for (s, v) in indoor {
            let _ = ind.raw_set(*s as i64 + 1, *v);
        }
        let _ = rt.call_global("__lemni_acoustics_send", (t, ind));
    }

    pub fn cmd_acoustics_test(&mut self) {
        let range = self.cvars.float("lemni_acoustics_range").max(100.0);
        let mut lines = Vec::new();
        {
            let mut g = self.game.lock();
            let np = g.players.len();
            let slots: Vec<usize> = (0..np).filter(|&s| g.world.ents.get(s + 1).is_some_and(|e| e.is_some()) && g.players.get(s).is_some_and(|p| p.is_some())).collect();
            let eyes: Vec<(usize, [f32; 3])> = slots.iter().map(|&s| (s, g.viewer_eye(s + 1))).collect();
            let occ = g.esp_occluders(np);
            for &(s, e) in &eyes {
                lines.push(format!("player {} indoors {}", s + 1, g.ac_indoors(e)));
            }
            let t0 = std::time::Instant::now();
            let mut n = 0;
            for &(a, ea) in &eyes {
                for &(b, eb) in &eyes {
                    if a >= b || len(sub(ea, eb)) > range {
                        continue;
                    }
                    let loss = g.ac_pair_loss(&occ, ea, eb);
                    n += 1;
                    let level = crate::voicefx::level_for_loss(loss);
                    lines.push(format!("player {} <-> player {}: distance {:.0}, loss {:.1} dB ({:.1} straight through), level {level}, volume {:.0}%", a + 1, b + 1, len(sub(ea, eb)), loss, g.ac_through(&occ, ea, eb), crate::voicefx::level_volume(level) * 100.0));
                }
            }
            lines.push(format!("{n} pairs in {:.2} ms", t0.elapsed().as_secs_f64() * 1000.0));
        }
        for l in lines {
            crate::conln!("{}", l);
        }
    }

    pub fn ac_muted(&self, listener: usize, talker: usize) -> bool {
        if let Some(v) = crate::napi_host::voice_override(listener, talker) {
            return v >= crate::voicefx::MUTED;
        }
        self.ac.enabled && self.ac.sent.get(&(listener, talker)) == Some(&crate::voicefx::MUTED)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Distance to a wall along x = 0, 16 units thick, up to a height, with or without a door between y = 0 and y = 48.
    fn free(a: [f32; 3], b: [f32; 3], (height, door): (f32, bool)) -> f32 {
        let d = sub(b, a);
        let total = len(d);
        for k in 0..=4000 {
            let p = add_scaled(a, d, k as f32 / 4000.0);
            if p[0].abs() < 8.0 && p[2] < height && !(door && (0.0..48.0).contains(&p[1])) {
                return total * k as f32 / 4000.0;
            }
        }
        total
    }

    fn heard(a: [f32; 3], b: [f32; 3], wall: (f32, bool), clear: bool) -> Option<f32> {
        let turns = |eye| Turns::find(eye, |p, q| free(p, q, wall));
        around(&turns(a), &turns(b), 60.0, |p, q| free(p, q, wall) >= len(sub(q, p)), |_, _| clear)
    }

    #[test]
    fn a_voice_goes_through_an_open_door() {
        // On both sides of the wall, beside the door: neither sees the other through it.
        let (a, b) = ([-100.0, 150.0, 64.0], [100.0, 150.0, 64.0]);
        let (closed, open) = ((f32::MAX, false), (f32::MAX, true));
        assert!(free(a, b, open) < len(sub(b, a)));
        let near = heard(a, b, open, true).expect("by the door");
        // A sharp turn: 12.4 dB by the edge of the door, a little more by the nearest point tried.
        assert!((12.0..15.0).contains(&near), "{near}");
        // In front of the door, on one side only: a smaller turn.
        let front = heard([-200.0, 24.0, 64.0], [60.0, 120.0, 64.0], open, true).expect("by the door");
        assert!(front < near, "{front} < {near}");
        assert_eq!(heard(a, b, closed, true), None, "no way around");
        assert_eq!(heard(a, b, open, false), None, "something stands in each way");
        // Over a wall twice as high as their heads.
        let over = heard(a, b, (128.0, false), true).expect("over the wall");
        assert!((8.0..12.0).contains(&over), "{over}");
    }

    #[test]
    fn a_sharper_turn_loses_more() {
        let loss = |deg: f32| {
            let r = deg.to_radians();
            turn_loss([-100.0, 0.0, 0.0], [0.0; 3], [100.0 * r.cos(), 100.0 * r.sin(), 0.0])
        };
        let all: Vec<f32> = (0..=6).map(|i| loss(i as f32 * 30.0)).collect();
        assert!(all.windows(2).all(|w| w[0] < w[1]), "{all:?}");
        assert!((all[0] - MIN_TURN_LOSS).abs() < 0.01, "{all:?}");
    }
}
