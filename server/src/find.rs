//! The searches of entities by place: ents.FindInSphere, FindInBox, FindInCone and FindInPVS, and the children of an entity.
//!
//! As on stock, none of the searches by place finds what has no edict (lights, AI nodes, logic entities).
use crate::game::{idx_of_handle, Game};
use crate::ragdoll::{angle_matrix, matrix_angles};
use mdl::anim::{concat, Mat34};
use sendtable::Value;

const CELL: f64 = 256.0;
/// Entities that touch more clusters than this are taken as seen from everywhere.
const MAX_CLUSTERS: usize = 32;

type Box3 = ([f64; 3], [f64; 3]);

#[derive(Clone, Copy)]
enum Place {
    Fixed(Box3),
    /// Players move without a word to the index: their box is worked out at each search.
    Player,
    /// Attached to a player: its place relative to that player, and how far from the player it can reach.
    On { player: usize, place: Mat34, reach: f64 },
}

struct Entry {
    idx: u32,
    place: Place,
    /// A weapon that somebody holds. The engine takes it out of the areas of the map: only the sphere, which goes through the
    /// list of all entities, finds it.
    held: bool,
    /// The cells it is filed in, from the first to the last on each axis; `None` in `always`.
    cells: Option<[i32; 4]>,
    /// The areas of the map at the middle of its box, then in the whole box: read at the first search that needs them, and kept
    /// for what does not move with a player.
    middle: Option<i32>,
    clusters: Option<Vec<i32>>,
}

/// What `Game::find_ents` keeps from one search to the next, as long as nothing moves.
#[derive(Default)]
pub struct FindIndex {
    gen: u64,
    /// `World::changes` of each entity when its entry was made. One that hangs on something else than a player has another number
    /// there, since its place can change without a word about it.
    known: Vec<u32>,
    entries: Vec<Entry>,
    cells: rustc_hash::FxHashMap<(i32, i32), Vec<u32>>,
    /// Entries that are in no cell: they move with a player, or cover too many cells.
    always: Vec<u32>,
    marks: Vec<u64>,
    /// (parent, child) of all attached entities, in the order of `ents.GetAll`, and the generation they were read at.
    attached: (u64, Vec<(u32, u32)>),
}

pub fn parent_index(g: &Game, idx: usize) -> Option<usize> {
    match g.world.get(idx, "moveparent") {
        Some(Value::Int(h)) if *h != 0 => idx_of_handle(*h).map(|i| i as usize),
        _ => None,
    }
}

fn is_player(g: &Game, idx: usize) -> bool {
    idx >= 1 && idx <= g.players.len() && g.world.ents[idx].as_ref().is_some_and(|e| g.world.reg.classes[e.class].name == "CGMOD_Player")
}

fn bounds(g: &Game, idx: usize) -> Box3 {
    match g.world.mins_maxs_ang(idx) {
        (Some(a), Some(b), _) => (a.map(f64::from), b.map(f64::from)),
        _ => ([0.0; 3], [0.0; 3]),
    }
}

fn angles(g: &Game, idx: usize) -> [f32; 3] {
    g.world.mins_maxs_ang(idx).2.unwrap_or_else(|| g.get_angles(idx))
}

fn length(v: [f64; 3]) -> f64 {
    v.iter().map(|x| x * x).sum::<f64>().sqrt()
}

fn overlap(a: &Box3, b: &Box3) -> bool {
    (0..3).all(|k| a.1[k] >= b.0[k] && a.0[k] <= b.1[k])
}

/// The box in the world of a box placed there.
fn world_box(origin: [f32; 3], ang: [f32; 3], (mn, mx): Box3) -> Box3 {
    let o = origin.map(f64::from);
    if ang == [0.0; 3] {
        return (std::array::from_fn(|k| o[k] + mn[k]), std::array::from_fn(|k| o[k] + mx[k]));
    }
    let [(sp, cp), (sy, cy), (sr, cr)] = ang.map(|a| (a as f64).to_radians().sin_cos());
    let m = [[cp * cy, sr * sp * cy - cr * sy, cr * sp * cy + sr * sy], [cp * sy, sr * sp * sy + cr * cy, cr * sp * sy - sr * cy], [-sp, sr * cp, cr * cp]];
    let half: [f64; 3] = std::array::from_fn(|k| (mx[k] - mn[k]) * 0.5);
    let centre: [f64; 3] = std::array::from_fn(|k| (mn[k] + mx[k]) * 0.5);
    let c: [f64; 3] = std::array::from_fn(|i| o[i] + m[i][0] * centre[0] + m[i][1] * centre[1] + m[i][2] * centre[2]);
    let e: [f64; 3] = std::array::from_fn(|i| m[i][0].abs() * half[0] + m[i][1].abs() * half[1] + m[i][2].abs() * half[2]);
    (std::array::from_fn(|k| c[k] - e[k]), std::array::from_fn(|k| c[k] + e[k]))
}

fn matrix_box(m: &Mat34, b: Box3) -> Box3 {
    world_box([m[0][3], m[1][3], m[2][3]], matrix_angles(m), b)
}

fn player_origin(g: &Game, idx: usize) -> [f32; 3] {
    match g.players.get(idx - 1).and_then(|p| p.as_ref()) {
        Some(p) => p.mv.origin,
        None => g.world.pos[idx],
    }
}

/// Where an entity is, and whether that depends on another one that is no player.
fn place_of(g: &Game, idx: usize) -> (Place, bool) {
    // View models have neither a place nor a parent among the network variables, only an owner.
    let above = |i: usize| match g.world.origin_and_parent(i) {
        Some((_, Some(p))) if p != 0 => Some(p),
        _ if g.world.has_origin(i) => None,
        _ => g.world.owner_of(i).filter(|&o| o != i && g.world.ents[o].is_some()),
    };
    let own = |i: usize| angle_matrix(angles(g, i), g.world.pos[i]);
    let mut chain: Option<Mat34> = None;
    let mut cur = idx;
    for _ in 0..8 {
        let Some(up) = above(cur) else { break };
        let place = chain.unwrap_or_else(|| own(idx));
        if is_player(g, up) {
            let (mn, mx) = bounds(g, idx);
            let reach = length([place[0][3], place[1][3], place[2][3]].map(f64::from)) + length(std::array::from_fn(|k| mn[k].abs().max(mx[k].abs()))) + 1.0;
            return (Place::On { player: up, place, reach }, chain.is_some());
        }
        chain = Some(concat(&own(up), &place));
        cur = up;
    }
    let place = match chain {
        Some(m) => matrix_box(&m, bounds(g, idx)),
        None => world_box(g.world.pos[idx], angles(g, idx), bounds(g, idx)),
    };
    (Place::Fixed(place), chain.is_some())
}

fn box_of(g: &Game, idx: usize, place: &Place) -> Box3 {
    match place {
        Place::Fixed(b) => *b,
        Place::Player => world_box(player_origin(g, idx), [0.0; 3], bounds(g, idx)),
        Place::On { player, place, .. } => matrix_box(&concat(&angle_matrix(g.get_angles(*player), player_origin(g, *player)), place), bounds(g, idx)),
    }
}

impl Entry {
    /// `None` for what no search finds. Also tells whether its place depends on another entity that is no player.
    fn new(g: &Game, idx: usize) -> Option<(Entry, bool)> {
        g.world.ents[idx].as_ref()?;
        let (place, hangs) = if is_player(g, idx) {
            (Place::Player, false)
        } else if g.world.has_origin(idx) {
            place_of(g, idx)
        } else {
            return None;
        };
        let cells = match &place {
            Place::Fixed((lo, hi)) if lo.iter().chain(hi).all(|v| v.is_finite() && v.abs() < 1.0e7) => {
                let c = [lo[0], hi[0], lo[1], hi[1]].map(|v| (v / CELL).floor() as i32);
                Some(c).filter(|c| c[1] - c[0] <= 16 && c[3] - c[2] <= 16)
            }
            _ => None,
        };
        let attached = matches!(g.world.origin_and_parent(idx), Some((_, Some(_))));
        let held = attached && matches!(g.world.get(idx, "m_hOwner"), Some(Value::Int(h)) if idx_of_handle(*h).is_some());
        Some((Entry { idx: idx as u32, place, held, cells, middle: None, clusters: None }, hangs))
    }
}

impl FindIndex {
    fn refresh(&mut self, g: &Game) {
        if self.gen == g.world.spatial_gen {
            return;
        }
        self.gen = g.world.spatial_gen;
        if self.update(g) {
            return;
        }
        self.entries.clear();
        self.cells.clear();
        self.always.clear();
        self.known.clear();
        self.known.resize(g.world.high_water.min(world::MAX_EDICTS), 0);
        for idx in 0..self.known.len() {
            let entry = if idx == 0 { None } else { Entry::new(g, idx) };
            self.note(g, idx, entry.as_ref().is_some_and(|e| e.1));
            if let Some((e, _)) = entry {
                self.file(self.entries.len() as u32, e.cells, true);
                self.entries.push(e);
            }
        }
    }

    /// Makes again the entries of what has changed only. False when one came or went: the others then move in the list.
    fn update(&mut self, g: &Game) -> bool {
        if self.known.len() != g.world.high_water.min(world::MAX_EDICTS) {
            return false;
        }
        let changed: Vec<usize> = (1..self.known.len()).filter(|&i| self.known[i] != g.world.changes[i]).collect();
        for idx in changed {
            let hangs = match (self.entries.binary_search_by_key(&(idx as u32), |e| e.idx), Entry::new(g, idx)) {
                (Ok(at), Some((e, hangs))) => {
                    if self.entries[at].cells != e.cells {
                        self.file(at as u32, self.entries[at].cells, false);
                        self.file(at as u32, e.cells, true);
                    }
                    self.entries[at] = e;
                    hangs
                }
                (Err(_), None) => false,
                _ => return false,
            };
            self.note(g, idx, hangs);
        }
        true
    }

    fn note(&mut self, g: &Game, idx: usize, hangs: bool) {
        self.known[idx] = g.world.changes[idx].wrapping_sub(hangs as u32);
    }

    /// Puts an entry in its cells, or takes it out.
    fn file(&mut self, at: u32, cells: Option<[i32; 4]>, put: bool) {
        let change = |list: &mut Vec<u32>| match put {
            true => list.push(at),
            false => list.retain(|&i| i != at),
        };
        match cells {
            Some([x0, x1, y0, y1]) => (x0..=x1).flat_map(|x| (y0..=y1).map(move |y| (x, y))).for_each(|c| change(self.cells.entry(c).or_default())),
            None => change(&mut self.always),
        }
    }

    /// The entries that can touch this box, in order.
    fn near(&mut self, (lo, hi): &Box3) -> Vec<u32> {
        let all = self.entries.len();
        if !lo.iter().chain(hi).all(|v| v.is_finite() && v.abs() < 1.0e7) {
            return (0..all as u32).collect();
        }
        let [x0, x1, y0, y1] = [lo[0], hi[0], lo[1], hi[1]].map(|v| (v / CELL).floor() as i64);
        if (x1 - x0 + 1).max(0) * (y1 - y0 + 1).max(0) > 256 {
            return (0..all as u32).collect();
        }
        self.marks.clear();
        self.marks.resize(all.div_ceil(64), 0);
        let marks = &mut self.marks;
        let mut mark = |l: &[u32]| l.iter().for_each(|&p| marks[(p >> 6) as usize] |= 1u64 << (p & 63));
        mark(&self.always);
        for x in x0..=x1 {
            for y in y0..=y1 {
                if let Some(l) = self.cells.get(&(x as i32, y as i32)) {
                    mark(l);
                }
            }
        }
        let mut out = Vec::with_capacity(64);
        for (w, &word) in self.marks.iter().enumerate() {
            let mut m = word;
            while m != 0 {
                out.push(w as u32 * 64 + m.trailing_zeros());
                m &= m - 1;
            }
        }
        out
    }

    fn search(&mut self, g: &Game, kind: u32, a: &[f64]) -> Vec<u32> {
        self.refresh(g);
        let arg = |i: usize| a.get(i).copied().unwrap_or(0.0);
        let centre = [arg(0), arg(1), arg(2)];
        let radius = arg(3).max(0.0).sqrt();
        // The range of a cone is a cube around its tip, as on stock.
        let query = if kind == 0 { (centre, [arg(3), arg(4), arg(5)]) } else { (centre.map(|v| v - radius), centre.map(|v| v + radius)) };
        let mut out = Vec::new();
        for at in self.near(&query) {
            let e = &self.entries[at as usize];
            if kind != 1 && e.held {
                continue;
            }
            if let Place::On { player, reach, .. } = e.place {
                let o = player_origin(g, player).map(f64::from);
                if !overlap(&(o.map(|v| v - reach), o.map(|v| v + reach)), &query) {
                    continue;
                }
            }
            let (lo, hi) = box_of(g, e.idx as usize, &e.place);
            let hit = match kind {
                1 => {
                    let away: [f64; 3] = std::array::from_fn(|k| (lo[k] - centre[k]).max(centre[k] - hi[k]).max(0.0));
                    away.iter().map(|d| d * d).sum::<f64>() <= arg(3)
                }
                2 => overlap(&(lo, hi), &query) && {
                    let d: [f64; 3] = std::array::from_fn(|k| (lo[k] + hi[k]) * 0.5 - centre[k]);
                    let l = length(d);
                    l == 0.0 || (d[0] * arg(4) + d[1] * arg(5) + d[2] * arg(6)) / l > arg(7)
                },
                _ => overlap(&(lo, hi), &query),
            };
            if hit {
                out.push(e.idx);
            }
        }
        out
    }

    /// What can be seen from a point, by the areas of the map that the box of each entity touches.
    fn in_pvs(&mut self, g: &Game, from: [f32; 3]) -> Vec<u32> {
        self.refresh(g);
        let row = match (g.vis.as_ref(), g.collision.as_ref()) {
            (Some(vis), Some(map)) => map.leaf_at(from).filter(|l| l.cluster >= 0).and_then(|l| vis.pvs_row(l.cluster as usize)).map(|r| (r, map)),
            _ => None,
        };
        let entries = &mut self.entries;
        let mut seen = |idx: u32| {
            let Some((row, map)) = row else { return true };
            let Ok(at) = entries.binary_search_by_key(&idx, |e| e.idx) else { return true };
            let e = &mut entries[at];
            if !matches!(e.place, Place::Fixed(_)) {
                (e.middle, e.clusters) = (None, None);
            }
            let in_view = |c: i32| c >= 0 && row.get((c / 8) as usize).is_some_and(|b| b & (1 << (c % 8)) != 0);
            // The middle of the box is enough for most of what is seen, and much cheaper.
            let middle = *e.middle.get_or_insert_with(|| {
                let (lo, hi) = box_of(g, idx as usize, &e.place);
                map.leaf_at(std::array::from_fn(|k| ((lo[k] + hi[k]) * 0.5) as f32)).map_or(-1, |l| l.cluster as i32)
            });
            if in_view(middle) {
                return true;
            }
            let clusters = e.clusters.get_or_insert_with(|| {
                let (lo, hi) = box_of(g, idx as usize, &e.place);
                let mut all = Vec::new();
                if !map.clusters_in_box(lo.map(|v| v as f32), hi.map(|v| v as f32), &mut all, MAX_CLUSTERS) {
                    all.clear();
                }
                all
            });
            // None at all: outside of the map, or in too many areas to tell.
            clusters.is_empty() || clusters.iter().any(|&c| in_view(c))
        };
        g.world.order.iter().copied().filter(|&i| (i as usize) < world::MAX_EDICTS && seen(i)).collect()
    }

    fn children(&mut self, g: &Game, parent: u32) -> Vec<u32> {
        if self.attached.0 != g.world.spatial_gen {
            // The first test is only there because it is much cheaper.
            let has_parent = |i: usize| i >= world::MAX_EDICTS || matches!(g.world.origin_and_parent(i), Some((_, Some(_))));
            let of = |&i: &u32| Some((parent_index(g, i as usize).filter(|&p| p != i as usize)? as u32, i));
            self.attached = (g.world.spatial_gen, g.world.order.iter().filter(|&&i| has_parent(i as usize)).filter_map(of).collect());
        }
        self.attached.1.iter().filter(|(p, _)| *p == parent).map(|&(_, i)| i).collect()
    }
}

impl Game {
    pub fn find_ents(&mut self, kind: u32, a: &[f64]) -> Vec<u32> {
        let arg = |i: usize| a.get(i).copied().unwrap_or(0.0);
        let mut index = std::mem::take(&mut self.find);
        let out = match kind {
            gmod::engine::FIND_CHILDREN => index.children(self, arg(0) as u32),
            gmod::engine::FIND_PVS => index.in_pvs(self, [arg(0) as f32, arg(1) as f32, arg(2) as f32]),
            _ => index.search(self, kind, a),
        };
        self.find = index;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(g: &mut Game, idx: usize, class: &str, at: [f32; 3], half: f32) {
        let class = g.world.class_index(class).unwrap();
        g.world.spawn_at(idx, class, None);
        g.world.set(idx, "m_vecOrigin", Value::Vector(at));
        g.world.set(idx, "m_vecMins", Value::Vector([-half; 3]));
        g.world.set(idx, "m_vecMaxs", Value::Vector([half; 3]));
    }

    fn attach(g: &mut Game, idx: usize, to: usize) {
        let h = g.handle(to) as i32;
        assert!(g.world.set(idx, "moveparent", Value::Int(h)));
    }

    /// Attached entities are found where they are in the world, also after what carries them has moved, and held weapons only by
    /// the sphere.
    #[test]
    fn searches_follow_what_is_attached() {
        let reg = sendtable::Registry::load_json(include_str!("../../data/sendtables.json")).unwrap();
        let mut g = Game::new(world::World::new(std::sync::Arc::new(reg)), 2);
        put(&mut g, 1, "CGMOD_Player", [5000.0, 0.0, 0.0], 16.0);
        put(&mut g, 50, "CPhysicsProp", [1000.0, 0.0, 0.0], 10.0);
        put(&mut g, 51, "CPhysicsProp", [200.0, 0.0, 0.0], 10.0);
        put(&mut g, 52, "CPhysicsProp", [0.0, 0.0, 100.0], 10.0);
        put(&mut g, 53, "CWeaponCrowbar", [0.0, 0.0, 0.0], 0.0);
        attach(&mut g, 51, 50);
        attach(&mut g, 52, 1);
        attach(&mut g, 53, 1);
        let owner = g.handle(1) as i32;
        assert!(g.world.set(53, "m_hOwner", Value::Int(owner)));
        let sphere = |g: &mut Game, x: f64, y: f64, z: f64| g.find_ents(1, &[x, y, z, 900.0]);
        let cube = |g: &mut Game, x: f64, y: f64, z: f64| g.find_ents(0, &[x - 30.0, y - 30.0, z - 30.0, x + 30.0, y + 30.0, z + 30.0]);
        assert_eq!(sphere(&mut g, 1200.0, 0.0, 0.0), [51]);
        assert_eq!(sphere(&mut g, 200.0, 0.0, 0.0), [0u32; 0]);
        assert_eq!(sphere(&mut g, 5000.0, 0.0, 100.0), [52]);
        assert_eq!(sphere(&mut g, 5000.0, 0.0, 0.0), [1, 53]);
        assert_eq!(cube(&mut g, 5000.0, 0.0, 0.0), [1]);
        // Turned by a quarter, the parent swings its child to the side.
        assert!(g.set_angles(50, [0.0, 90.0, 0.0]));
        assert_eq!(sphere(&mut g, 1000.0, 200.0, 0.0), [51]);
        // A cone reaches into the corners of the cube of its range, but not behind.
        assert_eq!(g.find_ents(2, &[800.0, 0.0, 0.0, 210.0 * 210.0, 1.0, 0.0, 0.0, 0.6]), [50, 51]);
        assert_eq!(g.find_ents(2, &[1100.0, 0.0, 0.0, 210.0 * 210.0, 1.0, 0.0, 0.0, 0.6]), [0u32; 0]);
        assert_eq!(g.find_ents(gmod::engine::FIND_CHILDREN, &[1.0]), [52, 53]);
        attach(&mut g, 52, 50);
        assert_eq!(g.find_ents(gmod::engine::FIND_CHILDREN, &[1.0]), [53]);
    }

    /// An index kept through thousands of moves, arrivals and removals gives the answers of a new one.
    #[test]
    fn an_index_kept_up_to_date_answers_like_a_new_one() {
        let reg = sendtable::Registry::load_json(include_str!("../../data/sendtables.json")).unwrap();
        let mut g = Game::new(world::World::new(std::sync::Arc::new(reg)), 2);
        let mut seed = 7u32;
        let mut random = move |n: usize| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) as usize % n
        };
        put(&mut g, 1, "CGMOD_Player", [0.0; 3], 16.0);
        let (mut found, mut updated) = (0, 0);
        for step in 0..4000 {
            for _ in 0..random(4) {
                let (idx, x, y) = (2 + random(40), random(4000) as f32 - 2000.0, random(4000) as f32 - 2000.0);
                match (random(12), g.world.ents[idx].is_some()) {
                    (0, true) => g.world.remove(idx),
                    (0..=2, false) => put(&mut g, idx, ["CPhysicsProp", "CPhysicsProp", "CWeaponCrowbar"][random(3)], [x, y, 0.0], [10.0, 200.0][random(2)]),
                    (3..=6, true) => { g.world.set(idx, "m_vecOrigin", Value::Vector([x, y, 0.0])); }
                    (7, true) => { g.set_angles(idx, [0.0, random(360) as f32, 0.0]); }
                    (8, true) => { g.world.set(idx, "m_vecMaxs", Value::Vector([[10.0; 3], [9000.0; 3]][random(2)])); }
                    (9, true) => {
                        let to = 1 + random(41);
                        let h = if to != idx && g.world.ents[to].is_some() { g.handle(to) as i32 } else { 0x7f_ffff };
                        g.world.set(idx, "moveparent", Value::Int(h));
                    }
                    _ => {}
                }
            }
            let mut index = std::mem::take(&mut g.find);
            updated += index.update(&g) as usize;
            g.find = index;
            let (x, y) = (random(4000) as f64 - 2000.0, random(4000) as f64 - 2000.0);
            let args = [x, y, 0.0, 300.0 * 300.0];
            let kept = g.find_ents(1, &args);
            let index = std::mem::take(&mut g.find);
            assert_eq!(kept, g.find_ents(1, &args), "step {step}");
            found += kept.len();
            g.find = index;
        }
        assert!(found > 2000 && updated > 1000, "{found} found, {updated} updates");
    }

    /// On a real map: what is seen from a point, with the areas of each entity kept between two searches, then after a move.
    #[test]
    fn what_is_seen_follows_what_moves() {
        let Some(b) = std::env::var("GMOD_DIR").ok().and_then(|d| bsp::Bsp::open(format!("{d}/maps/gm_construct.bsp")).ok()) else { return };
        let reg = sendtable::Registry::load_json(include_str!("../../data/sendtables.json")).unwrap();
        let mut g = Game::new(world::World::new(std::sync::Arc::new(reg)), 2);
        let map = bsp::CollisionModel::from_bsp(&b).unwrap();
        g.vis = b.visibility().map(std::sync::Arc::new);
        let row_of = |p: [f32; 3]| map.leaf_at(p).filter(|l| l.cluster >= 0).and_then(|l| g.vis.as_ref().unwrap().pvs_row(l.cluster as usize).map(|r| (l.cluster as usize, r.to_vec())));
        let spots: Vec<([f32; 3], usize, Vec<u8>)> = (0..4000).filter_map(|i| { let p = [(i % 20) as f32 * 400.0 - 4000.0, (i / 20 % 20) as f32 * 400.0 - 4000.0, (i / 400) as f32 * 100.0 - 400.0]; row_of(p).map(|(c, r)| (p, c, r)) }).collect();
        let (from, _, row) = spots[0].clone();
        let sees = |c: usize| row[c / 8] & (1 << (c % 8)) != 0;
        let near = spots.iter().find(|s| sees(s.1)).unwrap().0;
        let hidden = spots.iter().find(|s| !sees(s.1)).expect("a place out of sight").0;
        g.collision = Some(std::sync::Arc::new(map));
        put(&mut g, 50, "CPhysicsProp", near, 0.0);
        put(&mut g, 51, "CPhysicsProp", hidden, 0.0);
        let mut seen = |g: &mut Game| g.find_ents(gmod::engine::FIND_PVS, &from.map(f64::from));
        assert_eq!((seen(&mut g), seen(&mut g)), (vec![50], vec![50]));
        g.world.set(50, "m_vecOrigin", Value::Vector(hidden));
        g.world.set(51, "m_vecOrigin", Value::Vector(near));
        assert_eq!((seen(&mut g), seen(&mut g)), (vec![51], vec![51]));
    }
}
