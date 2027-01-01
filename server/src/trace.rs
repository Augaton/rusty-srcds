use crate::game::{Game, EHANDLE_INVALID, TABLE_MODELPRECACHE};
use crate::ragdoll::{FSOLID_CUSTOMBOXTEST, FSOLID_CUSTOMRAYTEST};
use gmod::engine::{TraceHit, TraceQuery};
use sendtable::Value;

pub const CONTENTS_SOLID: i32 = 0x1;
pub const CONTENTS_MONSTER: i32 = 0x2000000;
pub const CONTENTS_DEBRIS: i32 = 0x4000000;
pub const CONTENTS_MOVEABLE: i32 = 0x4000;
pub const CONTENTS_HITBOX: i32 = 0x40000000;

/// How far the hitboxes of a character can reach out of its collision box: an arm, a weapon, the head of a crouched
/// player.
const HITBOX_REACH: f32 = 48.0;
pub const SURF_SKY: i32 = 0x4;
pub const SURF_HITBOX: i32 = 0x8000;
pub const FSOLID_NOT_SOLID: i32 = 0x4;
pub const FSOLID_TRIGGER: i32 = 0x8;

pub fn is_npc_class(sc: &str) -> bool {
    sc == "CAI_BaseNPC" || sc.starts_with("CNPC_") || sc == "CSENT_AI" || sc == "CLuaNextBot" || sc == "NextBotCombatCharacter"
}

pub struct ClassIdx {
    origin: Option<usize>,
    mins: Option<usize>,
    maxs: Option<usize>,
    moveparent: Option<usize>,
    solid_type: Option<usize>,
    solid_flags: Option<usize>,
    ragdoll: bool,
    life_state: Option<usize>,
    movetype: Option<usize>,
    collision_group: Option<usize>,
    npc: bool,
}

fn bounds_index(g: &Game) -> &'static Vec<ClassIdx> {
    static BIDX: std::sync::OnceLock<Vec<ClassIdx>> = std::sync::OnceLock::new();
    BIDX.get_or_init(|| {
        g.world
            .reg
            .classes
            .iter()
            .map(|c| ClassIdx {
                origin: c.index.get("m_vecOrigin").copied(),
                mins: c.index.get("m_vecMins").copied(),
                maxs: c.index.get("m_vecMaxs").copied(),
                moveparent: c.index.get("moveparent").copied(),
                solid_type: c.index.get("m_nSolidType").copied(),
                solid_flags: c.index.get("m_usSolidFlags").copied(),
                ragdoll: c.name.contains("Ragdoll"),
                life_state: c.index.get("m_lifeState").copied(),
                movetype: c.index.get("movetype").copied(),
                collision_group: c.index.get("m_CollisionGroup").copied(),
                npc: is_npc_class(&c.name),
            })
            .collect()
    })
}

fn fi(e: &world::Ent, p: Option<usize>) -> i32 {
    match p.and_then(|p| e.values.get(p)) {
        Some(Value::Int(v)) => *v,
        Some(Value::Float(v)) => *v as i32,
        _ => 0,
    }
}

fn fv(e: &world::Ent, p: Option<usize>) -> [f32; 3] {
    match p.and_then(|p| e.values.get(p)) {
        Some(Value::Vector(v)) => *v,
        _ => [0.0; 3],
    }
}

fn geti(g: &Game, idx: usize, n: &str) -> i32 {
    match g.world.get(idx, n) {
        Some(Value::Int(v)) => *v,
        _ => 0,
    }
}

fn rotated_aabb(mins: [f32; 3], maxs: [f32; 3], ang: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    if ang == [0.0; 3] {
        return (mins, maxs);
    }
    let mut lo = [f32::MAX; 3];
    let mut hi = [f32::MIN; 3];
    for i in 0..8 {
        let c = [if i & 1 == 0 { mins[0] } else { maxs[0] }, if i & 2 == 0 { mins[1] } else { maxs[1] }, if i & 4 == 0 { mins[2] } else { maxs[2] }];
        let w = crate::game::local_to_world(c, [0.0; 3], ang);
        for k in 0..3 {
            lo[k] = lo[k].min(w[k]);
            hi[k] = hi[k].max(w[k]);
        }
    }
    (lo, hi)
}

pub fn sweep_box_obb(start: [f32; 3], end: [f32; 3], hmin: [f32; 3], hmax: [f32; 3], origin: [f32; 3], ax: [[f32; 3]; 3], bmin: [f32; 3], bmax: [f32; 3]) -> Option<(f32, [f32; 3], bool)> {
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let ha = [(hmax[0] - hmin[0]) * 0.5, (hmax[1] - hmin[1]) * 0.5, (hmax[2] - hmin[2]) * 0.5];
    let ca = [start[0] + (hmax[0] + hmin[0]) * 0.5, start[1] + (hmax[1] + hmin[1]) * 0.5, start[2] + (hmax[2] + hmin[2]) * 0.5];
    let hb = [(bmax[0] - bmin[0]) * 0.5, (bmax[1] - bmin[1]) * 0.5, (bmax[2] - bmin[2]) * 0.5];
    let lc = [(bmax[0] + bmin[0]) * 0.5, (bmax[1] + bmin[1]) * 0.5, (bmax[2] + bmin[2]) * 0.5];
    let cb = [origin[0] + ax[0][0] * lc[0] + ax[1][0] * lc[1] + ax[2][0] * lc[2], origin[1] + ax[0][1] * lc[0] + ax[1][1] * lc[1] + ax[2][1] * lc[2], origin[2] + ax[0][2] * lc[0] + ax[1][2] * lc[1] + ax[2][2] * lc[2]];
    let d = [end[0] - start[0], end[1] - start[1], end[2] - start[2]];
    let world = [[1.0f32, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let mut axes: Vec<[f32; 3]> = Vec::with_capacity(15);
    axes.extend_from_slice(&world);
    axes.extend_from_slice(&ax);
    for w in world {
        for o in ax {
            let c = cross(w, o);
            let l = dot(c, c).sqrt();
            if l > 1e-4 {
                axes.push([c[0] / l, c[1] / l, c[2] / l]);
            }
        }
    }
    let rel = [ca[0] - cb[0], ca[1] - cb[1], ca[2] - cb[2]];
    let mut enter = f32::MIN;
    let mut exit = f32::MAX;
    let mut normal = [0.0f32; 3];
    let mut inside = true;
    for l in axes {
        let ra = l[0].abs() * ha[0] + l[1].abs() * ha[1] + l[2].abs() * ha[2];
        let rb = dot(l, ax[0]).abs() * hb[0] + dot(l, ax[1]).abs() * hb[1] + dot(l, ax[2]).abs() * hb[2];
        let r = ra + rb;
        let s0 = dot(l, rel);
        let v = dot(l, d);
        if s0.abs() >= r {
            inside = false;
        }
        if v.abs() < 1e-9 {
            if s0.abs() >= r {
                return None;
            }
            continue;
        }
        let (mut t1, mut t2) = ((-r - s0) / v, (r - s0) / v);
        if t1 > t2 {
            std::mem::swap(&mut t1, &mut t2);
        }
        if t1 > enter {
            enter = t1;
            let sg = if v > 0.0 { -1.0 } else { 1.0 };
            normal = [l[0] * sg, l[1] * sg, l[2] * sg];
        }
        exit = exit.min(t2);
        if enter > exit {
            return None;
        }
    }
    if inside {
        // As on stock: the X axis of the box for a line, and of the map for a hull.
        return Some((0.0, if ha == [0.0; 3] { ax[0] } else { world[0] }, true));
    }
    if enter < 0.0 || enter > 1.0 || exit < 0.0 {
        return None;
    }
    let len = dot(d, d).sqrt();
    let eps = if len > 0.0 { 0.03125 / len } else { 0.0 };
    Some(((enter - eps).max(0.0), normal, false))
}

#[inline]
fn seg_overlaps(start: [f32; 3], end: [f32; 3], bmin: [f32; 3], bmax: [f32; 3]) -> Option<f32> {
    seg_overlaps_inv(start, seg_inv(start, end), bmin, bmax)
}

/// One over the direction of a segment, for `seg_overlaps_inv`; 0 on an axis along which it does not move.
fn seg_inv(start: [f32; 3], end: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|k| {
        let d = end[k] - start[k];
        if d.abs() < 1e-7 { 0.0 } else { 1.0 / d }
    })
}

/// Where a segment enters a box, as a fraction of its length.
#[inline]
fn seg_overlaps_inv(start: [f32; 3], inv: [f32; 3], bmin: [f32; 3], bmax: [f32; 3]) -> Option<f32> {
    let mut t0 = 0.0f32;
    let mut t1 = 1.0f32;
    for k in 0..3 {
        if inv[k] == 0.0 {
            if start[k] < bmin[k] || start[k] > bmax[k] {
                return None;
            }
            continue;
        }
        let a = (bmin[k] - start[k]) * inv[k];
        let b = (bmax[k] - start[k]) * inv[k];
        t0 = t0.max(a.min(b));
        t1 = t1.min(a.max(b));
        if t0 > t1 + 1e-4 {
            return None;
        }
    }
    Some(t0)
}

pub fn ray_box(start: [f32; 3], end: [f32; 3], bmin: [f32; 3], bmax: [f32; 3]) -> Option<(f32, [f32; 3], bool)> {
    let inside = (0..3).all(|k| start[k] > bmin[k] && start[k] < bmax[k]);
    if inside {
        return Some((0.0, [0.0; 3], true));
    }
    let mut tmin = 0.0f32;
    let mut tmax = 1.0f32;
    let mut normal = [0.0f32; 3];
    for k in 0..3 {
        let d = end[k] - start[k];
        if d.abs() < 1e-9 {
            if start[k] < bmin[k] || start[k] > bmax[k] {
                return None;
            }
            continue;
        }
        let inv = 1.0 / d;
        let (mut t1, mut t2) = ((bmin[k] - start[k]) * inv, (bmax[k] - start[k]) * inv);
        let mut n = -1.0;
        if t1 > t2 {
            std::mem::swap(&mut t1, &mut t2);
            n = 1.0;
        }
        if t1 > tmin {
            tmin = t1;
            normal = [0.0; 3];
            normal[k] = n;
        }
        tmax = tmax.min(t2);
        if tmin > tmax {
            return None;
        }
    }
    if normal == [0.0; 3] {
        return None;
    }
    let len = ((end[0] - start[0]).powi(2) + (end[1] - start[1]).powi(2) + (end[2] - start[2]).powi(2)).sqrt();
    let eps = if len > 0.0 { 0.03125 / len } else { 0.0 };
    Some(((tmin - eps).max(0.0), normal, false))
}

fn hitbox_studio(g: &Game, idx: usize) -> Option<(std::sync::Arc<mdl::studio::Studio>, usize)> {
    if g.is_ragdoll(idx) {
        return None;
    }
    if !g.is_player_index(idx) && geti(g, idx, "m_nSolidType") == 6 {
        return None;
    }
    let st = g.studio_for(idx)?;
    let set = geti(g, idx, "m_nHitboxSet").max(0) as usize;
    if st.root().hitbox_sets.get(set).map(|s| s.boxes.is_empty()).unwrap_or(true) {
        return None;
    }
    Some((st, set))
}

/// A line, or the hull of an entity whose solid flags ask for it, against the hitboxes. The other hulls stop at the
/// collision box instead.
fn test_hitboxes(g: &Game, idx: usize, st: &mdl::studio::Studio, set: usize, q: &TraceQuery) -> Option<mdl::studio::StudioTrace> {
    let bones = g.setup_bones(idx)?;
    let delta = [q.end[0] - q.start[0], q.end[1] - q.start[1], q.end[2] - q.start[2]];
    let (origin, _) = g.anim_origin_angles(idx);
    let line = q.mins == [0.0; 3] && q.maxs == [0.0; 3];
    let start = std::array::from_fn(|k| q.start[k] + (q.mins[k] + q.maxs[k]) * 0.5);
    let extents = std::array::from_fn(|k| (q.maxs[k] - q.mins[k]) * 0.5);
    mdl::studio::trace_to_studio(st, set, &bones, start, delta, extents, line, q.mask, origin, g.anim_model_scale(idx))
}

/// The nearest hit on the body of a large unit: its hitboxes, and the solids that follow its bones.
fn test_large_unit(g: &Game, idx: usize, q: &TraceQuery) -> Option<mdl::studio::StudioTrace> {
    let (st, set) = hitbox_studio(g, idx)?;
    let mut best = test_hitboxes(g, idx, &st, set, q);
    let bones = g.setup_bones(idx)?;
    for f in g.followers(idx, &st).iter() {
        let Some(m) = bones.get(f.bone) else { continue };
        let Some(hull) = physics::BodyHull::at(&f.shape, [m[0][3], m[1][3], m[2][3]], crate::ragdoll::matrix_quat(m)) else { continue };
        let Some((fraction, normal, startsolid)) = hull.sweep(q.start, q.end, q.mins, q.maxs) else { continue };
        if best.as_ref().is_none_or(|b| fraction < b.fraction || startsolid && !b.startsolid) {
            best = Some(mdl::studio::StudioTrace { fraction, normal: if startsolid { [0.0; 3] } else { normal }, startsolid, allsolid: startsolid, hitgroup: f.group, physicsbone: f.solid, bone: f.bone as i32, contents: CONTENTS_SOLID, ..Default::default() });
        }
    }
    best
}

/// What traces have to look at, by entity number. It follows the entities that change instead of being built again.
#[derive(Default)]
pub struct TraceCands {
    list: std::sync::Arc<Vec<Cand>>,
    /// Entities without bounds of their own. Their radius comes from their physics body, which changes without a word
    /// to the world, so it is read again with every update.
    unbounded: Vec<u32>,
    changes: Option<u64>,
    players: usize,
}

/// Past this many changes, looking at every entity costs less.
const MAX_CAND_CHANGES: usize = 256;

fn trace_candidates(g: &Game, bidx: &[ClassIdx]) -> std::sync::Arc<Vec<Cand>> {
    let mut c = g.tcache.lock();
    let (end, players) = (g.world.trace_changes.end(), g.players.len());
    if c.changes == Some(end) && c.players == players {
        return c.list.clone();
    }
    let changed = c.changes.filter(|_| c.players == players).and_then(|n| g.world.trace_changes.since(n)).filter(|l| l.len() <= MAX_CAND_CHANGES);
    if let Some(changed) = changed {
        let mut look: Vec<u32> = changed.iter().chain(&c.unbounded).copied().collect();
        look.sort_unstable();
        look.dedup();
        for idx in look {
            let (cand, bounded) = trace_candidate(g, bidx, idx as usize).unzip();
            let at = c.list.binary_search_by_key(&idx, |e| e.0);
            // Only written when it is different: the grid takes a list at the same address for the same list.
            match (at, cand) {
                (Ok(p), Some(new)) if c.list[p] != new => std::sync::Arc::make_mut(&mut c.list)[p] = new,
                (Ok(p), None) => { std::sync::Arc::make_mut(&mut c.list).remove(p); }
                (Err(p), Some(new)) => std::sync::Arc::make_mut(&mut c.list).insert(p, new),
                _ => {}
            }
            match (c.unbounded.binary_search(&idx), bounded) {
                (Ok(p), Some(true) | None) => { c.unbounded.remove(p); }
                (Err(p), Some(false)) => c.unbounded.insert(p, idx),
                _ => {}
            }
        }
    } else {
        let (list, unbounded) = all_candidates(g, bidx);
        (c.list, c.unbounded) = (std::sync::Arc::new(list), unbounded);
    }
    (c.changes, c.players) = (Some(end), players);
    c.list.clone()
}

fn all_candidates(g: &Game, bidx: &[ClassIdx]) -> (Vec<Cand>, Vec<u32>) {
    let (mut list, mut unbounded) = (Vec::with_capacity(512), Vec::new());
    for idx in 1..g.world.edict_high {
        if let Some((cand, bounded)) = trace_candidate(g, bidx, idx) {
            list.push(cand);
            if !bounded {
                unbounded.push(idx as u32);
            }
        }
    }
    (list, unbounded)
}

/// The entity as traces see it, and whether its radius comes from its own bounds; `None` when they never hit it.
/// What this reads from the entity has to be noted in `World::trace_changes`.
fn trace_candidate(g: &Game, bidx: &[ClassIdx], idx: usize) -> Option<(Cand, bool)> {
    if idx == 0 || idx >= world::MAX_EDICTS {
        return None;
    }
    let e = g.world.ents[idx].as_ref().filter(|e| !e.dontsend)?;
    if idx <= g.players.len() {
        return Some(((idx as u32, 0, -1.0), true));
    }
    let mut radius = -1.0f32;
    let mut bounded = false;
    if let Some(ci) = bidx.get(e.class) {
        if ci.solid_type.is_none() || ci.origin.is_none() {
            return None;
        }
        if let (Some(po), Some(pmn), Some(pmx)) = (ci.origin, ci.mins, ci.maxs) {
            let parented = ci.moveparent.and_then(|i| e.values.get(i)).map(|v| matches!(v, Value::Int(h) if *h != 0 && (*h as i64 & EHANDLE_INVALID) != EHANDLE_INVALID)).unwrap_or(false);
            if parented {
                return None;
            }
            let st = ci.solid_type.and_then(|i| e.values.get(i)).map(|v| matches!(v, Value::Int(0))).unwrap_or(false);
            let sf = ci.solid_flags.and_then(|i| e.values.get(i)).map(|v| matches!(v, Value::Int(f) if *f & (FSOLID_NOT_SOLID | FSOLID_TRIGGER) != 0)).unwrap_or(false);
            if st || sf {
                return None;
            }
            if !ci.ragdoll {
                if let (Some(Value::Vector(mn)), Some(Value::Vector(mx))) = (e.values.get(pmn), e.values.get(pmx)) {
                    if mn != mx {
                        radius = box_radius(*mn, *mx) + 2.0;
                        bounded = true;
                    }
                }
                if !bounded {
                    if let (Some(Value::Vector(o)), Some(body), Some(p)) = (e.values.get(po), g.phys_body(idx), g.phys.as_ref()) {
                        if let Some((mut amn, mut amx)) = p.world.get_aabb(body) {
                            if p.world.is_sphere_body(body) {
                                if let Some(h) = g.phys_model_trace_hull(idx, body) {
                                    for k in 0..3 {
                                        amn[k] = amn[k].min(h.mins[k]);
                                        amx[k] = amx[k].max(h.maxs[k]);
                                    }
                                }
                            }
                            let mut r2 = 0.0f32;
                            for corner in 0..8 {
                                let c = [if corner & 1 == 0 { amn[0] } else { amx[0] }, if corner & 2 == 0 { amn[1] } else { amx[1] }, if corner & 4 == 0 { amn[2] } else { amx[2] }];
                                let d = (c[0] - o[0]).powi(2) + (c[1] - o[1]).powi(2) + (c[2] - o[2]).powi(2);
                                r2 = r2.max(d);
                            }
                            radius = r2.sqrt() + 4.0;
                        }
                    }
                }
            }
            // The hitboxes of these are the target, and they go far out of the box.
            if ci.npc && fi(e, ci.solid_flags) & (FSOLID_CUSTOMRAYTEST | FSOLID_CUSTOMBOXTEST) != 0 {
                if let Some(st) = g.studio_for(idx) {
                    radius = radius.max(st.reach() * g.anim_model_scale(idx) + HITBOX_REACH);
                    bounded = false;
                }
            }
        }
    }
    let brush_slot = g
        .world
        .model_index(idx)
        .filter(|mi| *mi > 0)
        .and_then(|mi| g.tables.tables.get(TABLE_MODELPRECACHE).and_then(|t| t.get(mi as usize)).and_then(|e| e.string.strip_prefix('*').and_then(|n| n.parse::<u32>().ok())))
        .map(|n| n + 1)
        .unwrap_or(0);
    Some(((idx as u32, brush_slot, radius), bounded))
}

const PLAYER_REJECT_RADIUS: f32 = 400.0;

const GRID_CELL: f32 = 256.0;
const GRID_MARGIN: f32 = 48.0;
const GRID_LARGE: f32 = 4096.0;
/// The grid covers the largest map the engine can load, 16384 units each way from the origin.
const GRID_MIN: f32 = -16384.0;
const GRID_AXIS: i32 = 128;

/// Entity, brush model + 1 or 0, radius around the origin or -1 when it is not known.
type Cand = (u32, u32, f32);

/// A candidate, and where the line enters the box around its body, from 0 to 1, or -1 when only its radius is known.
type Found = (Cand, f32);

/// Cells an entity covers, `[x0, y0, x1, y1]`; `None` for the entities every trace has to look at.
type Place = Option<[i32; 4]>;

/// The entities other than players, by place on the map. It follows the entities that move instead of being built again.
pub struct TraceGrid {
    cells: Vec<Vec<Cand>>,
    large: Vec<Cand>,
    at: Vec<Option<(Cand, Place)>>,
    cands: std::sync::Arc<Vec<Cand>>,
    moves: u64,
    around: Vec<Option<Around>>,
}

/// The box around the body of a prop, for as long as the prop does not change and its body stays where it is.
#[derive(Clone, Copy)]
struct Around {
    changes: u32,
    body: Option<(physics::BodyId, u64)>,
    lo: [f32; 3],
    hi: [f32; 3],
}

/// The box that holds all that a trace can meet of a prop; `None` when it is not known. The radius around the origin of
/// a prop is far larger, and among props that touch each other a line that hits one of them is in the radius of a hundred.
fn around(known: &mut Vec<Option<Around>>, g: &Game, idx: usize) -> Option<([f32; 3], [f32; 3])> {
    let (changes, phys) = (*g.world.changes.get(idx)?, &g.phys.as_ref()?.world);
    if known.len() <= idx {
        known.resize(idx + 1, None);
    }
    if let Some(a) = known[idx].filter(|a| a.changes == changes && a.body.is_none_or(|(b, key)| phys.pose_key(b) == Some(key))) {
        return a.body.map(|_| (a.lo, a.hi));
    }
    let e = g.world.ents[idx].as_ref()?;
    let ci = &bounds_index(g)[e.class];
    // Only what a trace looks for in the body itself: a sphere is met by the shape of its model.
    let body = g.phys_body(idx).filter(|b| fi(e, ci.solid_type) == 6 && !ci.npc && !g.is_ragdoll(idx) && !phys.is_sphere_body(*b));
    let found = body.and_then(|b| Some(((b, phys.pose_key(b)?), phys.get_aabb(b)?)));
    let (lo, hi) = found.map_or(Default::default(), |f| f.1);
    known[idx] = Some(Around { changes, body: found.map(|f| f.0), lo, hi });
    found.map(|f| f.1)
}

/// Radius around the origin that holds a box however it is turned: the distance of its farthest corner.
fn box_radius(mins: [f32; 3], maxs: [f32; 3]) -> f32 {
    (0..3).map(|k| mins[k].abs().max(maxs[k].abs()).powi(2)).sum::<f32>().sqrt()
}

/// By entity number, so the order does not depend on who moved last.
fn insert_sorted(list: &mut Vec<Cand>, c: Cand) {
    let p = list.partition_point(|e| e.0 < c.0);
    list.insert(p, c);
}

fn remove_sorted(list: &mut Vec<Cand>, idx: u32) {
    if let Ok(p) = list.binary_search_by_key(&idx, |e| e.0) {
        list.remove(p);
    }
}

fn brush_radius(g: &Game, idx: usize) -> Option<f32> {
    let mi = g.world.model_index(idx)?;
    if mi <= 0 {
        return None;
    }
    let name = &g.tables.tables.get(TABLE_MODELPRECACHE)?.get(mi as usize)?.string;
    let n: usize = name.strip_prefix('*')?.parse().ok()?;
    let m = g.collision.as_ref()?.models.get(n)?;
    Some(box_radius(m.mins, m.maxs) + 8.0)
}

impl TraceGrid {
    pub fn new() -> TraceGrid {
        TraceGrid { cells: vec![Vec::new(); (GRID_AXIS * GRID_AXIS) as usize], large: Vec::new(), at: Vec::new(), cands: Default::default(), moves: 0, around: Vec::new() }
    }

    /// Catches up with the entities that appeared, went away, changed or moved since the last trace.
    fn sync(&mut self, g: &Game, cands: &std::sync::Arc<Vec<Cand>>) {
        let split = |list: &[Cand]| list.partition_point(|c| c.0 as usize <= g.world.np_split);
        if !std::sync::Arc::ptr_eq(&self.cands, cands) {
            let old = std::mem::replace(&mut self.cands, cands.clone());
            let mut old = old[split(&old)..].iter().peekable();
            for c in &cands[split(cands)..] {
                while let Some(gone) = old.next_if(|o| o.0 < c.0) {
                    self.remove(gone.0);
                }
                if old.next_if(|o| o.0 == c.0) != Some(c) {
                    self.put(g, *c);
                }
            }
            for gone in old {
                self.remove(gone.0);
            }
        }
        match g.world.moves.since(self.moves) {
            Some(moved) => {
                for idx in moved {
                    if let Ok(p) = cands.binary_search_by_key(idx, |c| c.0) {
                        self.put(g, cands[p]);
                    }
                }
            }
            None => cands[split(cands)..].iter().for_each(|c| self.put(g, *c)),
        }
        self.moves = g.world.moves.end();
    }

    fn put(&mut self, g: &Game, mut c: Cand) {
        let idx = c.0 as usize;
        if c.2 < 0.0 {
            c.2 = brush_radius(g, idx).unwrap_or(c.2);
        }
        let place = g.world.pos.get(idx).and_then(|o| Self::place(*o, c.2));
        if self.at.len() <= idx {
            self.at.resize(idx + 1, None);
        }
        if self.at[idx] == Some((c, place)) {
            return;
        }
        self.remove(c.0);
        self.lists(place, |list| insert_sorted(list, c));
        self.at[idx] = Some((c, place));
    }

    fn remove(&mut self, idx: u32) {
        if let Some((_, place)) = self.at.get_mut(idx as usize).and_then(|a| a.take()) {
            self.lists(place, |list| remove_sorted(list, idx));
        }
    }

    fn lists(&mut self, place: Place, mut f: impl FnMut(&mut Vec<Cand>)) {
        let Some([x0, y0, x1, y1]) = place else { return f(&mut self.large) };
        for y in y0..=y1 {
            for x in x0..=x1 {
                f(&mut self.cells[(y * GRID_AXIS + x) as usize]);
            }
        }
    }

    fn place(o: [f32; 3], radius: f32) -> Place {
        if !(0.0..GRID_LARGE).contains(&radius) || !o.iter().all(|v| v.is_finite()) {
            return None;
        }
        let r = radius + GRID_MARGIN;
        let cell = |v: f32| ((v - GRID_MIN) / GRID_CELL).floor() as i32;
        let b = [cell(o[0] - r), cell(o[1] - r), cell(o[0] + r), cell(o[1] + r)];
        b.iter().all(|c| (0..GRID_AXIS).contains(c)).then_some(b)
    }

    /// The entities near the way of a trace, up to `b`. Those whose radius stays out of the box from `lo` to `hi` are left
    /// out, and those whose body it does not meet: a crowded cell holds hundreds of them, and most traces only go by a few.
    fn collect(&mut self, g: &Game, q: &TraceQuery, b: [f32; 3], (lo, hi): ([f32; 3], [f32; 3]), out: &mut Vec<Found>, seen: &mut Vec<u32>, stamp: u32) {
        let (a, inv, pos) = (q.start, seg_inv(q.start, q.end), &g.world.pos);
        let Self { cells, large, around: known, .. } = self;
        let mut push = |c: Cand, out: &mut Vec<Found>| {
            let i = c.0 as usize;
            // Without this flag the trace only stops at brush entities.
            if c.1 == 0 && q.mask & CONTENTS_MONSTER == 0 {
                return;
            }
            if let (true, Some(o)) = (c.2 >= 0.0, pos.get(i)) {
                if o[0] + c.2 < lo[0] || o[0] - c.2 > hi[0] || o[1] + c.2 < lo[1] || o[1] - c.2 > hi[1] || o[2] + c.2 < lo[2] || o[2] - c.2 > hi[2] {
                    return;
                }
            }
            if i < seen.len() && seen[i] != stamp {
                seen[i] = stamp;
                let mut enters = -1.0;
                if let Some((mn, mx)) = around(known, g, i).filter(|_| c.1 == 0) {
                    let (mn, mx) = (std::array::from_fn(|k| mn[k] - q.maxs[k] - 4.0), std::array::from_fn(|k| mx[k] - q.mins[k] + 4.0));
                    let Some(t) = seg_overlaps_inv(q.start, inv, mn, mx) else { return };
                    enters = t;
                }
                out.push((c, enters));
            }
        };
        for &c in large.iter() {
            push(c, out);
        }
        let fx = (a[0] - GRID_MIN) / GRID_CELL;
        let fy = (a[1] - GRID_MIN) / GRID_CELL;
        let tx = (b[0] - GRID_MIN) / GRID_CELL;
        let ty = (b[1] - GRID_MIN) / GRID_CELL;
        let mut cx = fx.floor() as i32;
        let mut cy = fy.floor() as i32;
        let ex = tx.floor() as i32;
        let ey = ty.floor() as i32;
        let dx = tx - fx;
        let dy = ty - fy;
        let sx = if dx > 0.0 { 1 } else if dx < 0.0 { -1 } else { 0 };
        let sy = if dy > 0.0 { 1 } else if dy < 0.0 { -1 } else { 0 };
        let tdx = if sx != 0 { (1.0 / dx).abs() } else { f32::INFINITY };
        let tdy = if sy != 0 { (1.0 / dy).abs() } else { f32::INFINITY };
        let mut tmx = if sx > 0 { ((cx as f32 + 1.0) - fx) * tdx } else if sx < 0 { (fx - cx as f32) * tdx } else { f32::INFINITY };
        let mut tmy = if sy > 0 { ((cy as f32 + 1.0) - fy) * tdy } else if sy < 0 { (fy - cy as f32) * tdy } else { f32::INFINITY };
        let steps = (ex - cx).abs() + (ey - cy).abs() + 2;
        for _ in 0..steps.min(4096) {
            if cx >= 0 && cy >= 0 && cx < GRID_AXIS && cy < GRID_AXIS {
                for &c in &cells[(cy * GRID_AXIS + cx) as usize] {
                    push(c, out);
                }
            }
            if cx == ex && cy == ey {
                break;
            }
            if (cx < 0 && sx <= 0) || (cx >= GRID_AXIS && sx >= 0) || (cy < 0 && sy <= 0) || (cy >= GRID_AXIS && sy >= 0) {
                break;
            }
            if tmx < tmy {
                cx += sx;
                tmx += tdx;
            } else {
                cy += sy;
                tmy += tdy;
            }
        }
    }
}

thread_local! {
    static NEAR: std::cell::Cell<Vec<(f32, u32)>> = const { std::cell::Cell::new(Vec::new()) };
    static WORK: std::cell::RefCell<(Vec<Found>, Vec<u32>, u32)> = std::cell::RefCell::new((Vec::new(), Vec::new(), 0));
}

/// Whether anything can meet a living player with these `m_nSolidType` and `m_usSolidFlags`. One who spectates is not solid.
pub fn solid_player(solid_type: i32, solid_flags: i32) -> bool {
    solid_type != 0 && solid_flags & FSOLID_NOT_SOLID == 0
}

fn should_collide(a: i32, b: i32) -> bool {
    physics::trace_groups_collide(a, b)
}

fn tex_disp() -> std::sync::Arc<str> {
    static T: std::sync::OnceLock<std::sync::Arc<str>> = std::sync::OnceLock::new();
    T.get_or_init(|| std::sync::Arc::from("**displacement**")).clone()
}

fn tex_empty() -> std::sync::Arc<str> {
    static T: std::sync::OnceLock<std::sync::Arc<str>> = std::sync::OnceLock::new();
    T.get_or_init(|| std::sync::Arc::from("**empty**")).clone()
}

fn tex_studio() -> std::sync::Arc<str> {
    static T: std::sync::OnceLock<std::sync::Arc<str>> = std::sync::OnceLock::new();
    T.get_or_init(|| std::sync::Arc::from("**studio**")).clone()
}

pub fn trace(g: &Game, q: &TraceQuery) -> TraceHit {
    trace_among(g, q, true)
}

/// A trace that passes through players and NPCs. It never needs their bones, so it can serve to compute them.
pub fn trace_past_characters(g: &Game, q: &TraceQuery) -> TraceHit {
    trace_among(g, q, false)
}

fn trace_among(g: &Game, q: &TraceQuery, characters: bool) -> TraceHit {
    let mut best = TraceHit { fraction: 1.0, endpos: q.end, entity: -1, ..Default::default() };
    if !q.ignore_world {
        if let Some(cm) = &g.collision {
            let r = cm.trace_query(q.start, q.end, q.mins, q.maxs, q.mask);
            if r.fraction < 1.0 || r.startsolid {
                best.fraction = r.fraction;
                best.normal = r.normal;
                best.entity = 0;
                best.startsolid = r.startsolid;
                best.allsolid = r.allsolid;
                best.fraction_left_solid = r.fraction_left_solid;
                best.contents = r.contents;
                if let Some((flags, name)) = cm.surface(r.texinfo) {
                    best.surface_flags = *flags;
                    best.texture = name.clone();
                }
                best.surface_props = g.phys.as_ref().map(|p| p.world.texinfo_surface(r.texinfo) as i32).unwrap_or(0);
            }
        }
    }
    let point = q.mins == [0.0; 3] && q.maxs == [0.0; 3];
    if !q.ignore_world && !point && best.allsolid && best.entity == 0 && q.start != q.end && q.mask & (CONTENTS_SOLID | bsp::CONTENTS_WINDOW) != 0 {
        if let Some(d) = g.dispcol.as_ref() {
            if let Some(h) = crate::dispcol::with_mask(q.mask, || d.trace_max(q.start, q.end, q.mins, q.maxs, 1.0)) {
                if !h.startsolid && !h.studio && h.fraction < 1.0 {
                    best.normal = h.normal;
                }
            }
        }
    }
    if !q.ignore_world && q.mask & CONTENTS_SOLID != 0 && best.startsolid && point && !best.allsolid {
        if let Some(d) = g.dispcol.as_ref() {
            if let Some(h) = crate::dispcol::with_mask(q.mask, || d.trace_max(q.start, q.end, q.mins, q.maxs, 1.0)) {
                if h.allsolid {
                    best.allsolid = true;
                    best.fraction = 0.0;
                    best.normal = [0.0; 3];
                } else if h.startsolid {
                    if let Some(r) = crate::dispcol::with_mask(q.mask, || d.trace_max(q.end, q.start, q.mins, q.maxs, 1.0)) {
                        let c = 1.0 - r.fraction;
                        if !r.startsolid && c > best.fraction_left_solid {
                            best.fraction_left_solid = c;
                            if best.fraction <= c {
                                best.fraction = 1.0;
                                best.normal = [0.0; 3];
                                best.texture = Default::default();
                                best.surface_flags = 0;
                                best.contents = CONTENTS_SOLID;
                            }
                        }
                    }
                }
            }
        }
    }
    if !q.ignore_world && q.mask & (CONTENTS_SOLID | bsp::CONTENTS_WINDOW) != 0 && !best.startsolid {
        if let Some(d) = g.dispcol.as_ref() {
            if let Some(h) = crate::dispcol::with_mask(q.mask, || d.trace_max(q.start, q.end, q.mins, q.maxs, if best.startsolid { 1.0 } else { best.fraction })) {
                if h.startsolid || h.fraction < best.fraction {
                    if h.startsolid {
                        best.startsolid = true;
                        best.allsolid = best.allsolid || h.allsolid;
                    }
                    if h.fraction < best.fraction || h.allsolid || (h.startsolid && h.studio) {
                        best.fraction = h.fraction;
                        best.normal = h.normal;
                        best.entity = 0;
                        best.contents = h.contents;
                        best.surface_flags = 0;
                        best.texture = if h.studio { tex_studio() } else { tex_disp() };
                        best.surface_props = if h.texinfo >= 0 { g.phys.as_ref().map(|p| p.world.texinfo_surface(h.texinfo) as i32).unwrap_or(0) } else { 0 };
                    }
                }
            }
        }
    }
    if !q.world_only && best.fraction > 0.0 && !(best.startsolid && best.entity == 0) {
        let nplayers = g.players.len();
        let bidx = bounds_index(g);
        let mut tlo = [0.0f32; 3];
        let mut thi = [0.0f32; 3];
        let seg_len = ((q.end[0] - q.start[0]).powi(2) + (q.end[1] - q.start[1]).powi(2) + (q.end[2] - q.start[2]).powi(2)).sqrt();
        let reach = if best.startsolid || seg_len <= 0.0 { 1.0 } else { (best.fraction + 8.0 / seg_len).min(1.0) };
        for k in 0..3 {
            let e = q.start[k] + (q.end[k] - q.start[k]) * reach;
            tlo[k] = q.start[k].min(e) + q.mins[k] - 4.0;
            thi[k] = q.start[k].max(e) + q.maxs[k] + 4.0;
        }
        let cands = trace_candidates(g, bidx);
        let pos = &g.world.pos;
        let ext = q.mins[0].abs().max(q.mins[1].abs()).max(q.maxs[0].abs()).max(q.maxs[1].abs());
        let use_grid = ext + 4.0 <= GRID_MARGIN;
        let work_list: Vec<Found> = if use_grid {
            let split = cands.partition_point(|c| c.0 as usize <= g.world.np_split);
            let mut grid = g.tgrid.lock();
            grid.sync(g, &cands);
            let seg_end = [q.start[0] + (q.end[0] - q.start[0]) * reach, q.start[1] + (q.end[1] - q.start[1]) * reach, q.start[2] + (q.end[2] - q.start[2]) * reach];
            WORK.with(|w| {
                let mut w = w.borrow_mut();
                let (ref mut buf, ref mut seen, ref mut stamp) = *w;
                buf.clear();
                if seen.len() < g.world.ents.len() {
                    seen.resize(g.world.ents.len(), 0);
                }
                *stamp = stamp.wrapping_add(1);
                if *stamp == 0 {
                    seen.iter_mut().for_each(|v| *v = 0);
                    *stamp = 1;
                }
                buf.extend(cands[..split].iter().map(|c| (*c, -1.0)));
                grid.collect(g, q, seg_end, (tlo, thi), buf, seen, *stamp);
                std::mem::take(buf)
            })
        } else {
            cands.iter().map(|c| (*c, -1.0)).collect()
        };
        let inv = seg_inv(q.start, q.end);
        // Where the line enters the surroundings of each entity, and its place in the list. The exact test of a prop
        // costs far more than this, and most of those behind the nearest hit do not need it.
        let mut near = NEAR.take();
        near.clear();
        for (at, &((cidx, coi, cr), tight)) in work_list.iter().enumerate() {
            if (coi == 0 && q.mask & CONTENTS_MONSTER == 0) || q.filter.contains(&cidx) || (q.sight && (cidx as usize <= nplayers || g.see_past.contains(&cidx))) {
                continue;
            }
            let mut enters = tight.max(0.0);
            if enters > best.fraction + 1e-3 && !best.startsolid {
                continue;
            }
            if let (true, Some(o)) = (cr >= 0.0 && tight < 0.0, pos.get(cidx as usize)) {
                if o[0] + cr < tlo[0] || o[0] - cr > thi[0] || o[1] + cr < tlo[1] || o[1] - cr > thi[1] || o[2] + cr < tlo[2] || o[2] - cr > thi[2] {
                    continue;
                }
                let bmin = [o[0] - cr - q.maxs[0] - 4.0, o[1] - cr - q.maxs[1] - 4.0, o[2] - cr - q.maxs[2] - 4.0];
                let bmax = [o[0] + cr - q.mins[0] + 4.0, o[1] + cr - q.mins[1] + 4.0, o[2] + cr - q.mins[2] + 4.0];
                match seg_overlaps_inv(q.start, inv, bmin, bmax) {
                    None => continue,
                    Some(t0) if t0 > best.fraction + 1e-3 && !best.startsolid => continue,
                    // Adding 0 turns -0 into 0, which would be sorted before it.
                    Some(t0) => enters = t0 + 0.0,
                }
            }
            near.push((enters, at as u32));
        }
        near.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        // Of several hits at the same distance, the first of the list wins, whatever the order they are tested in.
        let mut best_at = 0;
        for &(enters, at) in &near {
            // An entity around the start enters at 0, so those come first, and nothing is closer than one of them.
            if (best.startsolid && best.entity > 0) || enters > best.fraction + 1e-3 && !best.startsolid {
                break;
            }
            let (cidx, coi, cr) = work_list[at as usize].0;
            let idx = cidx as usize;
            let Some(e) = g.world.ents[idx].as_ref() else { continue };
            if idx <= nplayers && g.world.pos_flags_of(idx) & 3 == 1 {
                if let Some(o) = pos.get(idx) {
                    let r = match g.players.get(idx - 1).and_then(|p| p.as_ref()) {
                        Some(p) => {
                            let h = p.mv.hulls;
                            let mut m = 0.0f32;
                            for k in 0..3 {
                                m = m.max(h[0][k].abs()).max(h[1][k].abs()).max(h[2][k].abs()).max(h[3][k].abs());
                            }
                            m * 1.7321 + 8.0
                        }
                        None => PLAYER_REJECT_RADIUS,
                    };
                    if o[0] + r < tlo[0] || o[0] - r > thi[0] || o[1] + r < tlo[1] || o[1] - r > thi[1] || o[2] + r < tlo[2] || o[2] - r > thi[2] {
                        continue;
                    }
                }
            }
            if e.dontsend {
                continue;
            }
            // With a radius, the same was seen when the list was made and the line entered its surroundings.
            if let Some(ci) = bidx.get(e.class).filter(|_| cr < 0.0) {
                if let (Some(po), Some(pmn), Some(pmx)) = (ci.origin, ci.mins, ci.maxs) {
                    let parented = ci.moveparent.and_then(|i| e.values.get(i)).map(|v| matches!(v, Value::Int(h) if *h != 0 && (*h as i64 & EHANDLE_INVALID) != EHANDLE_INVALID)).unwrap_or(false);
                    if parented && idx > nplayers {
                        continue;
                    }
                    if idx > nplayers {
                        let st = ci.solid_type.and_then(|i| e.values.get(i)).map(|v| matches!(v, Value::Int(0))).unwrap_or(false);
                        let sf = ci.solid_flags.and_then(|i| e.values.get(i)).map(|v| matches!(v, Value::Int(f) if *f & (FSOLID_NOT_SOLID | FSOLID_TRIGGER) != 0)).unwrap_or(false);
                        if st || sf {
                            continue;
                        }
                    }
                    if !parented && !ci.ragdoll {
                        if let (Some(Value::Vector(o)), Some(Value::Vector(mn)), Some(Value::Vector(mx))) = (e.values.get(po), e.values.get(pmn), e.values.get(pmx)) {
                            if mn != mx || idx <= nplayers {
                                let mut r = if idx <= nplayers { 96.0f32 } else { 0.0 };
                                for k in 0..3 {
                                    r = r.max(mn[k].abs()).max(mx[k].abs());
                                }
                                r = r * 1.7321 + 2.0;
                                if o[0] + r < tlo[0] || o[0] - r > thi[0] || o[1] + r < tlo[1] || o[1] - r > thi[1] || o[2] + r < tlo[2] || o[2] - r > thi[2] {
                                    continue;
                                }
                                let bmin = [o[0] - r - q.maxs[0] - 4.0, o[1] - r - q.maxs[1] - 4.0, o[2] - r - q.maxs[2] - 4.0];
                                let bmax = [o[0] + r - q.mins[0] + 4.0, o[1] + r - q.mins[1] + 4.0, o[2] + r - q.mins[2] + 4.0];
                                match seg_overlaps(q.start, q.end, bmin, bmax) {
                                    None => continue,
                                    Some(t0) if t0 > best.fraction + 1e-3 && !best.startsolid => continue,
                                    _ => {}
                                }
                            }
                        }
                    }
                }
            }
            if q.filter.contains(&(idx as u32)) {
                continue;
            }
            let cix = &bidx[e.class];
            if !characters && (idx <= nplayers || cix.npc) {
                continue;
            }
            let egroup = fi(e, cix.collision_group) as i32;
            if !should_collide(q.collision_group.max(0), egroup) {
                continue;
            }
            if egroup == 1 && q.mask & CONTENTS_DEBRIS == 0 {
                continue;
            }
            if !(coi > 0 && matches!(fi(e, cix.solid_type), 1 | 6)) && q.mask & CONTENTS_MONSTER == 0 {
                continue;
            }
            if q.mask & CONTENTS_MOVEABLE == 0 && fi(e, cix.movetype) == 7 {
                continue;
            }
            let is_player = idx <= nplayers;
            if is_player {
                // A player in noclip is met like any other: only its solidity counts, not how it moves.
                if g.players[idx - 1].is_none() || fi(e, cix.life_state) != 0 || !solid_player(fi(e, cix.solid_type), fi(e, cix.solid_flags)) {
                    continue;
                }
            } else {
                let mp = fi(e, cix.moveparent);
                if mp != 0 && (mp as i64 & EHANDLE_INVALID) != EHANDLE_INVALID {
                    continue;
                }
                if fi(e, cix.solid_type) == 0 {
                    continue;
                }
                let sf = fi(e, cix.solid_flags);
                if sf & (FSOLID_NOT_SOLID | FSOLID_TRIGGER) != 0 {
                    continue;
                }
            }
            let npc = !is_player && cix.npc;
            let contents = if is_player || npc { CONTENTS_MONSTER } else if fi(e, cix.collision_group) == 1 { CONTENTS_DEBRIS | CONTENTS_SOLID } else { CONTENTS_SOLID };
            if q.mask & contents == 0 {
                continue;
            }
            let origin = if is_player { crate::vehicle::abs_origin(&g.world, idx) } else if idx < world::MAX_EDICTS { g.world.pos[idx] } else { fv(e, cix.origin) };
            let mi = g.world.model_index(idx).unwrap_or(0);
            let brush = if !is_player && mi > 0 && coi > 0 { Some((coi - 1) as usize) } else { None };
            let line = q.mins == [0.0; 3] && q.maxs == [0.0; 3];
            let mut physics_bone = 0;
            let mut studio: Option<mdl::studio::StudioTrace> = None;
            let custom = if line { FSOLID_CUSTOMRAYTEST } else { FSOLID_CUSTOMBOXTEST };
            let hit = if npc && brush.is_none() && fi(e, cix.solid_flags) & custom != 0 {
                // The box of a large unit is only a part of its body: neither lines nor hulls look at it.
                let Some(tr) = test_large_unit(g, idx, q) else { continue };
                let h = (tr.fraction, tr.normal, tr.startsolid);
                studio = Some(tr);
                Some(h)
            } else if !is_player && line && g.is_ragdoll(idx) {
                let o = fv(e, cix.origin);
                let (a, b) = (fv(e, cix.mins), fv(e, cix.maxs));
                let bmin = [a[0] + o[0] - 1.0, a[1] + o[1] - 1.0, a[2] + o[2] - 1.0];
                let bmax = [b[0] + o[0] + 1.0, b[1] + o[1] + 1.0, b[2] + o[2] + 1.0];
                if ray_box(q.start, q.end, bmin, bmax).is_none() {
                    continue;
                }
                match g.ragdoll_trace(idx, q.start, q.end) {
                    Some((f, n, el)) => {
                        physics_bone = el as i32;
                        Some((f, n, f <= 0.0))
                    }
                    None => None,
                }
            } else if let (Some(n), Some(cm)) = (brush, g.collision.as_ref()) {
                let ang = g.get_angles(idx);
                if let Some(m) = cm.models.get(n) {
                    let (mut a, mut b) = rotated_aabb(m.mins, m.maxs, ang);
                    for k in 0..3 {
                        a[k] += origin[k] - q.maxs[k] - 1.0;
                        b[k] += origin[k] - q.mins[k] + 1.0;
                    }
                    if ray_box(q.start, q.end, a, b).is_none() {
                        continue;
                    }
                }
                let r = movement::trace_rotated_brush(cm, n, origin, ang, q.start, q.end, q.mins, q.maxs, q.mask | CONTENTS_SOLID);
                let mut f = r.fraction;
                if !r.startsolid && f < 1.0 && fi(e, cix.solid_type) == 6 && (q.mins != [0.0; 3] || q.maxs != [0.0; 3]) {
                    let dv = [q.end[0] - q.start[0], q.end[1] - q.start[1], q.end[2] - q.start[2]];
                    let c = (dv[0] * r.normal[0] + dv[1] * r.normal[1] + dv[2] * r.normal[2]).abs();
                    if c > 1e-6 {
                        f += 0.5 / c;
                    }
                }
                if f < 1.0 || r.startsolid {
                    Some((f, r.normal, r.startsolid))
                } else {
                    None
                }
            } else if let (false, false, true, Some(body), Some(p)) = (is_player, npc, fi(e, cix.solid_type) == 6, g.phys_body(idx), g.phys.as_ref()) {
                if p.world.is_sphere_body(body) {
                    g.phys_model_trace_hull(idx, body).and_then(|hull| hull.sweep(q.start, q.end, q.mins, q.maxs)).map(|(f, n, ss)| (f, if ss { [0.0; 3] } else { n }, ss))
                } else {
                    let len = ((q.end[0] - q.start[0]).powi(2) + (q.end[1] - q.start[1]).powi(2) + (q.end[2] - q.start[2]).powi(2)).sqrt();
                    let eps = if len > 0.0 { 0.03125 / len } else { 0.0 };
                    let boxq = q.mins != [0.0; 3] || q.maxs != [0.0; 3];
                    let brush = boxq && g.brush_of(idx).is_some();
                    let dv = [q.end[0] - q.start[0], q.end[1] - q.start[1], q.end[2] - q.start[2]];
                    p.world.sweep_box_body_within(body, q.start, q.end, q.mins, q.maxs, best.fraction + eps + 1e-3).and_then(|(f, n, ss)| {
                        if ss {
                            return Some((0.0, n, ss));
                        }
                        let mut f = (f - eps).max(0.0);
                        if brush {
                            let c = (dv[0] * n[0] + dv[1] * n[1] + dv[2] * n[2]).abs();
                            if c > 1e-6 {
                                f += 0.5 / c;
                            }
                            if f >= 1.0 {
                                return None;
                            }
                        }
                        Some((f, n, ss))
                    })
                }
            } else {
                let ang = if is_player || npc { [0.0; 3] } else { g.get_angles(idx) };
                if !is_player && !npc && fi(e, cix.solid_type) != 2 && (ang != [0.0; 3] || g.classname(idx).starts_with("prop_vehicle")) {
                    let (a, b) = (fv(e, cix.mins), fv(e, cix.maxs));
                    if a == b {
                        continue;
                    }
                    let ax = [crate::game::local_to_world([1.0, 0.0, 0.0], [0.0; 3], ang), crate::game::local_to_world([0.0, 1.0, 0.0], [0.0; 3], ang), crate::game::local_to_world([0.0, 0.0, 1.0], [0.0; 3], ang)];
                    let veh = g.classname(idx).starts_with("prop_vehicle");
                    match (veh, g.phys_body(idx), g.phys.as_ref()) {
                        (true, Some(body), Some(p)) => {
                            let len = ((q.end[0] - q.start[0]).powi(2) + (q.end[1] - q.start[1]).powi(2) + (q.end[2] - q.start[2]).powi(2)).sqrt();
                            let eps = if len > 0.0 { 0.03125 / len } else { 0.0 };
                            p.world.sweep_box_body(body, q.start, q.end, q.mins, q.maxs).map(|(f, n, ss)| (if ss { 0.0 } else { (f - eps).max(0.0) }, n, ss))
                        }
                        _ => sweep_box_obb(q.start, q.end, q.mins, q.maxs, origin, ax, a, b),
                    }
                } else {
                let (mut mins, mut maxs) = if is_player {
                    g.lag_size(idx)
                } else {
                    let (a, b) = (fv(e, cix.mins), fv(e, cix.maxs));
                    if npc || fi(e, cix.solid_type) == 2 {
                        (a, b)
                    } else {
                        rotated_aabb(a, b, g.get_angles(idx))
                    }
                };
                if mins == maxs {
                    continue;
                }
                for k in 0..3 {
                    mins[k] += origin[k] - q.maxs[k];
                    maxs[k] += origin[k] - q.mins[k];
                }
                let hitboxes = (line && q.mask & CONTENTS_HITBOX != 0).then(|| hitbox_studio(g, idx)).flatten();
                // The hitboxes of a player or of an NPC count outside of the collision box too. Those of a scripted entity do not.
                if (is_player || npc) && hitboxes.is_some() {
                    mins = mins.map(|v| v - HITBOX_REACH);
                    maxs = maxs.map(|v| v + HITBOX_REACH);
                }
                let broad = ray_box(q.start, q.end, mins, maxs);
                match hitboxes {
                    Some((st, set)) => {
                        if broad.is_none() {
                            continue;
                        }
                        match test_hitboxes(g, idx, &st, set, q) {
                            Some(tr) => {
                                let f = tr.fraction;
                                let n = tr.normal;
                                let ss = tr.startsolid;
                                studio = Some(tr);
                                Some((f, n, ss))
                            }
                            None => continue,
                        }
                    }
                    None => broad,
                }
                }
            };
            if let Some((f, n, startsolid)) = hit {
                if f < best.fraction || (startsolid && !best.startsolid) || (f == best.fraction && at < best_at) {
                    best_at = at;
                    best.fraction = f;
                    best.normal = n;
                    best.entity = idx as i32;
                    best.startsolid = startsolid;
                    best.allsolid = startsolid;
                    best.contents = contents;
                    best.surface_flags = 0;
                    best.texture = if g.brush_of(idx).is_some() { tex_empty() } else { tex_studio() };
                    best.surface_props = g.phys_surface_index(idx);
                    if startsolid && best.allsolid {
                        best.fraction = 0.0;
                    }
                    best.hitgroup = 0;
                    best.hitbox = 0;
                    best.physics_bone = physics_bone;
                    if let Some(tr) = &studio {
                        best.allsolid = tr.allsolid;
                        best.contents = tr.contents;
                        best.surface_flags = if tr.contents & CONTENTS_HITBOX != 0 { SURF_HITBOX } else { 0 };
                        best.hitgroup = tr.hitgroup;
                        best.hitbox = tr.hitbox;
                        best.physics_bone = tr.physicsbone;
                        best.surface_props = g.studio_for(idx).and_then(|st| st.root().bones.get(tr.bone.max(0) as usize).map(|b| b.surfaceprop.clone())).and_then(|name| g.phys.as_ref().map(|p| p.world.surfaces().index_of(&name) as i32)).unwrap_or(0);
                    }
                }
            }
        }
        NEAR.set(near);
        if use_grid {
            let mut v = work_list;
            v.clear();
            WORK.with(|w| {
                let mut w = w.borrow_mut();
                if w.0.capacity() < v.capacity() {
                    w.0 = v;
                }
            });
        }
    }
    for k in 0..3 {
        best.endpos[k] = q.start[k] + (q.end[k] - q.start[k]) * best.fraction;
    }
    best.game_material = g.phys.as_ref().map(|p| p.world.surfaces().get(best.surface_props.max(0) as u16).game_material as i32).unwrap_or(67);
    best
}

pub fn movement_solids_cached(g: &mut Game) -> std::sync::Arc<movement::Solids> {
    if let Some((t, v)) = &g.solid_cache {
        if *t == g.world.tick {
            return v.clone();
        }
    }
    let v = std::sync::Arc::new(movement_solids(g));
    g.solid_cache = Some((g.world.tick, v.clone()));
    v
}

/// What `movement_solids` knows of an entity other than a player.
#[derive(Clone, Default)]
struct KnownSolid {
    /// From the state of its body and its angles.
    phys_key: u64,
    solid: Option<movement::Solid>,
    /// Its place in the grid of those that do not move, if it has one.
    place: Option<usize>,
}

/// What `movement_solids` keeps from one call to the next, to only look at the entities that changed.
#[derive(Default)]
pub struct SolidMemo {
    /// `World::changes` of each entity when it was last looked at.
    seen: Vec<u32>,
    known: Vec<KnownSolid>,
    still: std::sync::Arc<movement::Grid>,
    gone: std::sync::Arc<Vec<bool>>,
    /// Entities whose solid is not the one in the grid.
    moving: std::collections::BTreeSet<usize>,
}

impl SolidMemo {
    fn set(&mut self, idx: usize, solid: Option<movement::Solid>) {
        let same = |a: &movement::Solid, b: &movement::Solid| {
            let shapes = match (&a.shape, &b.shape) {
                (Some(x), Some(y)) => std::sync::Arc::ptr_eq(x, y),
                (x, y) => x.is_none() && y.is_none(),
            };
            shapes && (a.mins, a.maxs, a.brush, a.phys) == (b.mins, b.maxs, b.brush, b.phys)
        };
        let known = &mut self.known[idx];
        if match (&known.solid, &solid) {
            (Some(a), Some(b)) => same(a, b),
            (a, b) => a.is_none() && b.is_none(),
        } {
            return;
        }
        if let Some(place) = known.place.take() {
            std::sync::Arc::make_mut(&mut self.gone)[place] = true;
        }
        if solid.is_some() {
            self.moving.insert(idx);
        } else {
            self.moving.remove(&idx);
        }
        known.solid = solid;
    }

    /// Puts everything in a new grid.
    fn settle(&mut self) {
        let mut list = Vec::new();
        for known in &mut self.known {
            known.place = known.solid.is_some().then_some(list.len());
            list.extend(known.solid.clone());
        }
        self.gone = std::sync::Arc::new(vec![false; list.len()]);
        self.still = std::sync::Arc::new(list.into());
        self.moving.clear();
    }
}

struct SolidIdx {
    life: usize,
    flags: usize,
    moveparent: usize,
    solid_type: usize,
    solid_flags: usize,
    group: usize,
    model: usize,
    origin: usize,
    mins: usize,
    maxs: usize,
}

fn solid_index(g: &Game) -> &'static Vec<SolidIdx> {
    static SIDX: std::sync::OnceLock<Vec<SolidIdx>> = std::sync::OnceLock::new();
    SIDX.get_or_init(|| {
        g.world
            .reg
            .classes
            .iter()
            .map(|c| {
                let f = |n: &str| c.index.get(n).copied().unwrap_or(usize::MAX);
                SolidIdx {
                    life: f("m_lifeState"),
                    flags: f("m_fFlags"),
                    moveparent: f("moveparent"),
                    solid_type: f("m_nSolidType"),
                    solid_flags: f("m_usSolidFlags"),
                    group: f("m_CollisionGroup"),
                    model: f("m_nModelIndex"),
                    origin: f("m_vecOrigin"),
                    mins: f("m_vecMins"),
                    maxs: f("m_vecMaxs"),
                }
            })
            .collect()
    })
}

#[inline]
fn vi(e: &world::Ent, p: usize) -> i32 {
    match e.values.get(p) {
        Some(Value::Int(v)) => *v,
        _ => 0,
    }
}

#[inline]
fn vv(e: &world::Ent, p: usize) -> [f32; 3] {
    match e.values.get(p) {
        Some(Value::Vector(v)) => *v,
        _ => [0.0; 3],
    }
}

pub fn movement_solids(g: &Game) -> movement::Solids {
    let nplayers = g.players.len();
    let sidx = solid_index(g);
    let mut players = Vec::new();
    for idx in 1..g.world.high_water.min(nplayers + 1) {
        let Some(e) = g.world.ents[idx].as_ref().filter(|e| !e.dontsend) else { continue };
        let si = &sidx[e.class];
        if g.players[idx - 1].is_none() || vi(e, si.life) != 0 || !solid_player(vi(e, si.solid_type), vi(e, si.solid_flags)) || crate::pvphys::ignores_players(vi(e, si.group)) {
            continue;
        }
        if crate::vehicle::parent_of(&g.world, idx).is_some() {
            continue;
        }
        let o = vv(e, si.origin);
        let h = if vi(e, si.flags) & 2 != 0 { 36.0 } else { 72.0 };
        players.push(movement::Solid { mins: [o[0] - 16.0, o[1] - 16.0, o[2]], maxs: [o[0] + 16.0, o[1] + 16.0, o[2] + h], brush: None, id: idx as u32, shape: None, phys: false });
    }
    let mut memo = g.solid_memo.lock().unwrap_or_else(|e| e.into_inner());
    let memo = &mut *memo;
    let hw = g.world.high_water.max(memo.seen.len());
    memo.seen.resize(hw, 0);
    memo.known.resize(hw, Default::default());
    let mut changed: Vec<usize> = (nplayers + 1..hw).filter(|&i| memo.seen[i] != g.world.changes[i]).collect();
    if let Some(ph) = g.phys.as_ref() {
        // Its body or its angles may have changed.
        ph.world.drain_touched(|idx| {
            if idx > nplayers && idx < hw && memo.seen[idx] == g.world.changes[idx] && g.world.ents[idx].as_ref().is_some_and(|e| memo.known[idx].phys_key != solid_phys_key(g, idx, e.serial)) {
                changed.push(idx);
            }
        });
    }
    if crate::game::nocache_k("solid") {
        changed = (nplayers + 1..hw).collect();
    }
    for &idx in &changed {
        memo.seen[idx] = g.world.changes[idx];
        let e = g.world.ents[idx].as_ref().filter(|e| !e.dontsend);
        memo.known[idx].phys_key = e.map_or(0, |e| solid_phys_key(g, idx, e.serial));
        memo.set(idx, e.and_then(|e| solid_for(g, idx, e, &sidx[e.class])));
    }
    debug_assert!((nplayers + 1..hw).all(|i| g.world.ents[i].as_ref().is_none_or(|e| e.dontsend || memo.known[i].phys_key == solid_phys_key(g, i, e.serial))), "an entity changed without being touched");
    // Those that came to rest go back to the grid, once there are enough of them.
    if memo.moving.len() > 64 + changed.len() * 2 {
        memo.settle();
    }
    players.extend(memo.moving.iter().filter_map(|&i| memo.known[i].solid.clone()));
    movement::Solids::new(memo.still.clone(), memo.gone.clone(), players)
}

fn solid_phys_key(g: &Game, idx: usize, serial: u32) -> u64 {
    let mut key: u64 = 0x9e37_79b9_7f4a_7c15 ^ serial as u64;
    if let Some(ph) = g.phys.as_ref() {
        let mut mix = |b: physics::BodyId| {
            key = (key ^ ph.world.pose_key(b).unwrap_or(0)).wrapping_mul(0x0100_0000_01b3);
            let f = (ph.world.is_motion_enabled(b) as u64) | ((ph.world.motion_type(b) == Some(physics::MotionType::Dynamic)) as u64) << 1 | (ph.world.is_asleep(b) as u64) << 2;
            key = (key ^ f).wrapping_mul(0x0100_0000_01b3);
        };
        if let Some(r) = ph.ragdolls.get(&idx) {
            for b in &r.bodies {
                mix(*b);
            }
        } else if let Some((b, _)) = ph.bodies.get(&idx) {
            mix(*b);
        }
    }
    // Without an entry, the angles are 0, like those of the entry that a position makes.
    for v in g.ent_pos.get(&idx).map_or([0.0; 3], |p| p[1]) {
        key = (key ^ v.to_bits() as u64).wrapping_mul(0x0100_0000_01b3);
    }
    key
}

fn solid_for(g: &Game, idx: usize, e: &world::Ent, si: &SolidIdx) -> Option<movement::Solid> {
    let mp = vi(e, si.moveparent);
    if mp != 0 && (mp as i64 & EHANDLE_INVALID) != EHANDLE_INVALID {
        return None;
    }
    if vi(e, si.solid_type) == 0 || vi(e, si.solid_flags) & (FSOLID_NOT_SOLID | FSOLID_TRIGGER) != 0 {
        return None;
    }
    if crate::pvphys::ignores_players(vi(e, si.group)) {
        return None;
    }
    let origin = vv(e, si.origin);
    let mi = vi(e, si.model);
    let brush = if mi > 0 {
        g.tables.tables.get(TABLE_MODELPRECACHE).and_then(|t| t.get(mi as usize)).and_then(|e| e.string.strip_prefix('*').and_then(|n| n.parse::<usize>().ok()))
    } else {
        None
    };
    if brush.is_none() {
        if let Some(ph) = g.phys.as_ref() {
            let bodies: Vec<physics::BodyId> = if let Some(r) = ph.ragdolls.get(&idx) {
                r.bodies.clone()
            } else if let Some((b, _)) = ph.bodies.get(&idx) {
                vec![*b]
            } else {
                Vec::new()
            };
            let sphere = bodies.len() == 1 && ph.world.is_sphere_body(bodies[0]);
            let trace_sphere_model = sphere && vi(e, si.solid_type) == 6;
            let mut key: u64 = e.serial as u64;
            if sphere {
                key = (key ^ mi as u64).wrapping_mul(0x0100_0000_01b3);
                key = (key ^ vi(e, si.solid_type) as u64).wrapping_mul(0x0100_0000_01b3);
            }
            for b in &bodies {
                key = (key ^ ph.world.pose_key(*b).unwrap_or(0)).wrapping_mul(0x0100_0000_01b3);
            }
            let cached = if bodies.is_empty() || crate::game::nocache_k("hull") { None } else { g.hull_cache.lock().unwrap_or_else(|e| e.into_inner()).get(&idx).filter(|c| c.0 == key).map(|c| (c.1, c.2, c.3.clone())) };
            let built = match cached {
                Some(c) => Some(c),
                None => {
                    let hulls: Vec<physics::BodyHull> = if trace_sphere_model {
                        vec![g.phys_model_trace_hull(idx, bodies[0])?]
                    } else if sphere {
                        Vec::new()
                    } else {
                        bodies.iter().filter_map(|b| ph.world.body_hull(*b)).collect()
                    };
                    if hulls.is_empty() {
                        None
                    } else {
                        let mut lo = [f32::MAX; 3];
                        let mut hi = [f32::MIN; 3];
                        for h in &hulls {
                            for k in 0..3 {
                                lo[k] = lo[k].min(h.mins[k]);
                                hi[k] = hi[k].max(h.maxs[k]);
                            }
                        }
                        let shape: std::sync::Arc<dyn movement::SolidShape> = std::sync::Arc::new(crate::pvphys::HullSolid(hulls));
                        g.hull_cache.lock().unwrap_or_else(|e| e.into_inner()).insert(idx, (key, lo, hi, shape.clone()));
                        Some((lo, hi, shape))
                    }
                }
            };
            if let Some((lo, hi, shape)) = built {
                let b0 = bodies[0];
                let heavy_rest = ph.world.get_mass(b0).unwrap_or(0.0) > 350.0 && ph.world.get_velocity(b0).map(|v| v[0] * v[0] + v[1] * v[1] + v[2] * v[2] < 25.0).unwrap_or(true);
                let moveable = ph.world.motion_type(b0) == Some(physics::MotionType::Dynamic) && ph.world.is_motion_enabled(b0) && !heavy_rest && !g.vehicles.map.contains_key(&idx);
                return Some(movement::Solid { mins: lo, maxs: hi, brush: None, id: idx as u32, shape: Some(shape), phys: moveable });
            }
        }
    }
    let (a, b) = (vv(e, si.mins), vv(e, si.maxs));
    if brush.is_none() && a == b {
        return None;
    }
    let flat = brush.is_some() || vi(e, si.solid_type) == 2 || is_npc_class(&g.world.reg.classes[e.class].name);
    let ang = g.get_angles(idx);
    let (mins, maxs) = rotated_aabb(a, b, if flat && brush.is_none() { [0.0; 3] } else { ang });
    Some(movement::Solid {
        mins: [mins[0] + origin[0], mins[1] + origin[1], mins[2] + origin[2]],
        maxs: [maxs[0] + origin[0], maxs[1] + origin[1], maxs[2] + origin[2]],
        brush: brush.map(|n| (n, origin, ang)),
        id: idx as u32,
        shape: None,
        phys: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trace_finds_the_first_of_all_entities() {
        let reg = sendtable::Registry::load_json(include_str!("../../data/sendtables.json")).unwrap();
        let mut g = Game::new(world::World::new(std::sync::Arc::new(reg)), 1);
        let class = g.world.class_index("CPhysicsProp").unwrap();
        let mut seed = 5u32;
        let mut random = move |n: u32| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) % n
        };
        // Few distinct places and sizes, for many hits at exactly the same distance; all in one cell of the grid.
        let ids: Vec<usize> = (100..160).collect();
        for &idx in &ids {
            g.world.spawn_at(idx, class, None);
            let half = [2.0, 4.0, 6.0][random(3) as usize];
            g.world.set(idx, "m_vecOrigin", Value::Vector([random(12) as f32 * 8.0, random(12) as f32 * 8.0, random(4) as f32 * 8.0]));
            g.world.set(idx, "m_vecMins", Value::Vector([-half; 3]));
            g.world.set(idx, "m_vecMaxs", Value::Vector([half; 3]));
            g.world.set(idx, "m_nSolidType", Value::Int(2));
        }
        let (mut hits, mut inside) = (0, 0);
        for round in 0..400 {
            let mut point = || [random(200) as f32 - 50.0, random(200) as f32 - 50.0, random(4) as f32 * 8.0];
            let (start, end) = (point(), point());
            let hull = [0.0, 3.0][round % 2];
            let ask = |filter: Vec<u32>| trace(&g, &TraceQuery { collision_group: 0, start, end, mins: [-hull; 3], maxs: [hull; 3], mask: 0x200400B, filter, ignore_world: true, world_only: false, sight: false });
            let mut want = (1.0, -1, false);
            for &idx in &ids {
                let r = ask(ids.iter().filter(|&&i| i != idx).map(|&i| i as u32).collect());
                if r.entity > 0 && (r.fraction < want.0 || (r.startsolid && !want.2)) {
                    want = (r.fraction, r.entity, r.startsolid);
                }
            }
            let r = ask(Vec::new());
            assert_eq!((r.fraction, r.entity, r.startsolid), want, "round {round}");
            hits += (want.1 > 0) as usize;
            inside += want.2 as usize;
        }
        assert!(hits > 100 && inside > 10, "{hits} hits, {inside} from the inside");
    }

    /// What an NPC sees: everything stops its line, except what does not hide.
    #[test]
    fn sight_passes_what_does_not_hide() {
        let reg = sendtable::Registry::load_json(include_str!("../../data/sendtables.json")).unwrap();
        let mut g = Game::new(world::World::new(std::sync::Arc::new(reg)), 1);
        let class = g.world.class_index("CPhysicsProp").unwrap();
        for (idx, x) in [(100, 100.0), (101, 200.0)] {
            g.world.spawn_at(idx, class, None);
            g.world.set(idx, "m_vecOrigin", Value::Vector([x, 0.0, 0.0]));
            g.world.set(idx, "m_vecMins", Value::Vector([-10.0; 3]));
            g.world.set(idx, "m_vecMaxs", Value::Vector([10.0; 3]));
            g.world.set(idx, "m_nSolidType", Value::Int(2));
        }
        g.see_past.insert(100);
        let hit = |g: &Game, sight| trace(g, &TraceQuery { end: [300.0, 0.0, 0.0], mask: 0x2004041, ignore_world: true, sight, ..Default::default() }).entity;
        assert_eq!((hit(&g, false), hit(&g, true)), (100, 101));
        g.see_past.insert(101);
        assert_eq!(hit(&g, true), -1);
    }

    #[test]
    fn a_turned_box_gives_its_x_axis_to_a_line_that_starts_inside() {
        let ax = [[0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
        let hit = |half: f32, end| sweep_box_obb([1.0; 3], end, [-half; 3], [half; 3], [0.0; 3], ax, [-8.0; 3], [8.0; 3]);
        for end in [[1.0; 3], [50.0, 3.0, 2.0]] {
            assert_eq!(hit(0.0, end), Some((0.0, ax[0], true)));
            assert_eq!(hit(2.0, end), Some((0.0, [1.0, 0.0, 0.0], true)));
        }
    }

    #[test]
    fn a_long_box_is_hit_however_it_is_turned() {
        let reg = sendtable::Registry::load_json(include_str!("../../data/sendtables.json")).unwrap();
        let mut g = Game::new(world::World::new(std::sync::Arc::new(reg)), 1);
        let class = g.world.class_index("CPhysicsProp").unwrap();
        let mut seed = 11u32;
        let mut random = move |n: u32| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            ((seed >> 16) % n) as f32
        };
        // Its origin at one end, as far as can be from the other.
        let (mins, maxs, idx) = ([-2.0, -3.0, 0.0], [90.0, 3.0, 4.0], 100);
        g.world.spawn_at(idx, class, None);
        g.world.set(idx, "m_vecMins", Value::Vector(mins));
        g.world.set(idx, "m_vecMaxs", Value::Vector(maxs));
        g.world.set(idx, "m_nSolidType", Value::Int(6));
        let (mut hits, mut far) = (0, 0);
        for round in 0..4000 {
            let ang = [random(359) + 1.0, random(360), random(360)];
            g.world.set(idx, "m_angRotation", Value::Vector(ang));
            // Through a point of the box, more often than not near the far end.
            let along = 90.0 - random(30);
            let through = crate::game::local_to_world([along, random(9) - 4.0, random(9) - 3.0], [0.0; 3], ang);
            let way = [random(200) - 100.0, random(200) - 100.0, random(200) - 100.0];
            let (start, end) = (std::array::from_fn(|k| through[k] - way[k]), std::array::from_fn(|k| through[k] + way[k]));
            let half = [0.0, 5.0][round % 2];
            let ax = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|a| crate::game::local_to_world(a, [0.0; 3], ang));
            let want = sweep_box_obb(start, end, [-half; 3], [half; 3], [0.0; 3], ax, mins, maxs).filter(|h| h.0 < 1.0 || h.2);
            let r = trace(&g, &TraceQuery { collision_group: 0, start, end, mins: [-half; 3], maxs: [half; 3], mask: 0x200400B, filter: Vec::new(), ignore_world: true, world_only: false, sight: false });
            assert_eq!(want.is_some(), r.entity == idx as i32, "round {round}: {want:?}, {:?}", r.fraction);
            hits += want.is_some() as usize;
            far += (want.is_some() && along > 85.0) as usize;
        }
        assert!(hits > 1000 && hits < 3900 && far > 100, "{hits} hits, {far} at the far end");
    }

    #[test]
    fn a_grid_that_followed_the_entities_is_the_same_as_a_new_one() {
        let reg = sendtable::Registry::load_json(include_str!("../../data/sendtables.json")).unwrap();
        let mut g = Game::new(world::World::new(std::sync::Arc::new(reg)), 1);
        let class = g.world.class_index("CPhysicsProp").unwrap();
        // Models 1 and 2 are brushes of the map.
        for id in 0..=TABLE_MODELPRECACHE {
            g.tables.create("", 16, None);
            for model in ["", "*1", "*2"] {
                g.tables.tables[id].add(model, None, 0).unwrap();
            }
        }
        let mut seed = 7u32;
        let mut random = move |n: u32| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) % n
        };
        let (mut unknown_moves, mut found, mut brushes) = (0, 0, 0);
        for round in 0..600 {
            // Now and then more moves than the world remembers.
            let changes = if round % 100 == 99 { 9000 } else { random(12) };
            for _ in 0..changes {
                let idx = 100 + random(80) as usize;
                if g.world.ents[idx].is_none() {
                    g.world.spawn_at(idx, class, None);
                    g.world.set(idx, "m_nSolidType", Value::Int(2));
                }
                match random(16) {
                    12 => g.world.set_dontsend(idx, random(2) == 0),
                    13 => { g.world.set(idx, "moveparent", Value::Int(random(2) as i32 * 5)); }
                    14 => { g.world.set(idx, "m_CollisionGroup", Value::Int(random(2) as i32 * 12)); }
                    15 => { g.world.set(idx, "m_nModelIndex", Value::Int(random(3) as i32)); }
                    0 => g.world.remove(idx),
                    1 => {
                        let half = [0.0, 8.0, 200.0, 3000.0][random(4) as usize];
                        g.world.set(idx, "m_vecMins", Value::Vector([-half; 3]));
                        g.world.set(idx, "m_vecMaxs", Value::Vector([half; 3]));
                    }
                    2 => { g.world.set(idx, "m_nSolidType", Value::Int(random(2) as i32 * 2)); }
                    // Another entity with the same number and size, left at the middle of the map.
                    4 => {
                        let size = ["m_vecMins", "m_vecMaxs"].map(|n| (n, g.world.get(idx, n).cloned().unwrap()));
                        g.world.remove(idx);
                        g.world.spawn_at(idx, class, None);
                        g.world.set(idx, "m_nSolidType", Value::Int(2));
                        for (name, v) in size {
                            g.world.set(idx, name, v);
                        }
                    }
                    // Up to the edges of the map and past them.
                    3 => { g.world.set(idx, "m_vecOrigin", Value::Vector([random(36000) as f32 - 18000.0, random(36000) as f32 - 18000.0, 0.0])); }
                    _ => { g.world.set(idx, "m_vecOrigin", Value::Vector([random(2000) as f32, random(2000) as f32, 0.0])); }
                }
            }
            let cands = trace_candidates(&g, bounds_index(&g));
            let (list, unbounded) = all_candidates(&g, bounds_index(&g));
            assert!(*cands == list && g.tcache.lock().unbounded == unbounded, "round {round}");
            brushes += cands.iter().filter(|c| c.1 > 0).count();
            let mut grid = g.tgrid.lock();
            unknown_moves += g.world.moves.since(grid.moves).is_none() as usize;
            grid.sync(&g, &cands);
            let mut new = TraceGrid::new();
            new.sync(&g, &cands);
            assert!(grid.cells == new.cells && grid.large == new.large, "round {round}");
            assert!((0..200).all(|i| grid.at.get(i).copied().flatten() == new.at.get(i).copied().flatten()), "round {round}");

            // Each entity a line crosses is among those the grid gives for it.
            for stamp in 1..20 {
                let mut point = || [random(36000) as f32 - 18000.0, random(36000) as f32 - 18000.0, 0.0];
                let (start, end) = (point(), point());
                let (mut near, mut seen) = (Vec::new(), vec![0; g.world.ents.len()]);
                let sides = |f: fn(f32, f32) -> f32| std::array::from_fn(|i| f(start[i], end[i]));
                let q = TraceQuery { collision_group: 0, start, end, mins: [0.0; 3], maxs: [0.0; 3], mask: CONTENTS_MONSTER, filter: Vec::new(), ignore_world: true, world_only: false, sight: false };
                grid.collect(&g, &q, end, (sides(f32::min), sides(f32::max)), &mut near, &mut seen, stamp);
                for c in cands.iter() {
                    let (o, r) = (g.world.pos[c.0 as usize], c.2.max(0.0));
                    if ray_box(start, end, [o[0] - r, o[1] - r, -r], [o[0] + r, o[1] + r, r]).is_some() {
                        assert!(near.iter().any(|n| n.0.0 == c.0), "round {round}: entity {} at {o:?}", c.0);
                        found += 1;
                    }
                }
            }
        }
        assert!(unknown_moves > 2 && found > 1000 && brushes > 1000, "{unknown_moves} rounds with unknown moves, {found} found, {brushes} brushes");
    }

    /// The rule of the stock server: a line looks at the hitboxes, a hull at the collision box.
    #[test]
    fn a_line_stops_at_the_hitboxes_and_a_hull_at_the_box() {
        use mdl::studio::{Bone, Hdr, HdrSource, HitBox, HitboxSet, Studio};
        struct NoFiles;
        impl HdrSource for NoFiles {
            fn hdr(&mut self, _: &str) -> Option<std::sync::Arc<Hdr>> {
                None
            }
        }
        let reg = sendtable::Registry::load_json(include_str!("../../data/sendtables.json")).unwrap();
        let mut g = Game::new(world::World::new(std::sync::Arc::new(reg)), 1);
        for id in 0..=TABLE_MODELPRECACHE {
            g.tables.create("", 16, None);
            for model in ["", "a.mdl"] {
                g.tables.tables[id].add(model, None, 0).unwrap();
            }
        }
        // Crouched: the head is over the collision box, which is 36 high, and an arm is in front of it.
        let hitbox = |group, bbmin, bbmax| HitBox { bone: 0, group, bbmin, bbmax, ..Default::default() };
        let boxes = vec![hitbox(1, [-4.0, -4.0, 40.0], [4.0, 4.0, 52.0]), hitbox(2, [-6.0, -6.0, 10.0], [6.0, 6.0, 34.0]), hitbox(4, [20.0, -2.0, 20.0], [28.0, 2.0, 24.0])];
        let bones = vec![Bone { parent: -1, contents: 1, ..Default::default() }];
        let hdr = Hdr { bones, hitbox_sets: vec![HitboxSet { boxes, ..Default::default() }], ..Default::default() };
        g.anim.by_mi.lock().insert(1, Some(std::sync::Arc::new(Studio::build(std::sync::Arc::new(hdr), &mut NoFiles))));
        g.players[0] = Some(crate::game::PlayerSlot::new(Default::default()));
        // A player, then a scripted entity and an NPC as large, each 500 units further.
        for (idx, class, x) in [(1, "CGMOD_Player", 0.0), (100, "CPhysicsProp", 500.0), (200, "CAI_BaseNPC", 1000.0)] {
            let class = g.world.class_index(class).unwrap();
            g.world.spawn_at(idx, class, None);
            for (name, v) in [("m_vecOrigin", [x, 0.0, 0.0]), ("m_vecMins", [-16.0, -16.0, 0.0]), ("m_vecMaxs", [16.0, 16.0, 36.0])] {
                g.world.set(idx, name, Value::Vector(v));
            }
            g.world.set(idx, "m_nModelIndex", Value::Int(1));
            g.world.set(idx, "m_nSolidType", Value::Int(2));
        }
        g.world.set(1, "m_fFlags", Value::Int(2));
        // From the side, at this distance from the middle and at this height: the entity hit and its hitgroup.
        let shoot = |x: f32, z: f32, half: f32, mask: i32| {
            let r = trace(&g, &TraceQuery { collision_group: 0, start: [x, -100.0, z], end: [x, 100.0, z], mins: [-half; 3], maxs: [half; 3], mask, filter: Vec::new(), ignore_world: true, world_only: false, sight: false });
            (r.entity, r.hitgroup)
        };
        const NOTHING: (i32, i32) = (-1, 0);
        let (shot, solid) = (0x4600_4003, 0x200_400B);
        for (at, x) in [(1, 0.0), (100, 500.0), (200, 1000.0)] {
            assert_eq!(shoot(x, 20.0, 0.0, shot), (at, 2), "the chest");
            assert_eq!(shoot(x + 12.0, 20.0, 0.0, shot), NOTHING, "the empty corner of the box");
            assert_eq!(shoot(x + 12.0, 20.0, 0.0, solid), (at, 0), "the box, when hitboxes are not asked for");
            for mask in [shot, solid] {
                assert_eq!(shoot(x + 12.0, 20.0, 2.0, mask), (at, 0), "a hull and the corner of the box");
                assert_eq!(shoot(x, 46.0, 2.0, mask), NOTHING, "a hull over the box");
            }
        }
        assert_eq!((shoot(0.0, 46.0, 0.0, shot), shoot(24.0, 22.0, 0.0, shot)), ((1, 1), (1, 4)), "the head and the arm of the player");
        assert_eq!((shoot(1000.0, 46.0, 0.0, shot), shoot(1024.0, 22.0, 0.0, shot)), ((200, 1), (200, 4)), "those of the NPC");
        assert_eq!((shoot(500.0, 46.0, 0.0, shot), shoot(524.0, 22.0, 0.0, shot)), (NOTHING, NOTHING), "those of the entity");
        // From inside a hitbox, the normal is the X axis of the box.
        let inside = trace(&g, &TraceQuery { collision_group: 0, start: [1000.0, 0.0, 20.0], end: [1000.0, 100.0, 20.0], mins: [0.0; 3], maxs: [0.0; 3], mask: shot, filter: Vec::new(), ignore_world: true, world_only: false, sight: false });
        assert_eq!((inside.entity, inside.startsolid, inside.allsolid), (200, true, false));
        assert!((inside.normal[0] - 1.0).abs() < 1e-5 && inside.normal[1].abs() < 1e-5 && inside.normal[2].abs() < 1e-5, "{:?}", inside.normal);
        // The trace for the feet passes through the player and the NPC, but not through the entity.
        let along = |start: f32, end: f32| trace_past_characters(&g, &TraceQuery { collision_group: 0, start: [start, 0.0, 20.0], end: [end, 0.0, 20.0], mins: [0.0; 3], maxs: [0.0; 3], mask: shot, filter: Vec::new(), ignore_world: true, world_only: false, sight: false }).entity;
        assert_eq!((along(-100.0, 1100.0), along(700.0, 1100.0)), (100, -1));
    }

    #[test]
    fn the_solids_that_are_remembered_follow_every_change() {
        let reg = sendtable::Registry::load_json(include_str!("../../data/sendtables.json")).unwrap();
        let mut g = Game::new(world::World::new(std::sync::Arc::new(reg)), 2);
        g.players[0] = Some(crate::game::PlayerSlot::new(Default::default()));
        let (player, prop) = (g.world.class_index("CGMOD_Player").unwrap(), g.world.class_index("CPhysicsProp").unwrap());
        let mut seed = 3u32;
        let mut random = move |n: u32| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) % n
        };
        let place = |g: &mut Game, idx: usize, x: f32| {
            for (name, v) in [("m_vecOrigin", [x, 0.0, 0.0]), ("m_vecMins", [-16.0; 3]), ("m_vecMaxs", [16.0; 3])] {
                g.world.set(idx, name, Value::Vector(v));
            }
            g.world.set(idx, "m_nSolidType", Value::Int(2));
        };
        g.world.spawn_at(1, player, None);
        place(&mut g, 1, 0.0);
        for idx in 10..400 {
            g.world.spawn_at(idx, prop, None);
            place(&mut g, idx, random(4000) as f32);
        }
        let mut settled = 0;
        for round in 0..400 {
            // Few changes, then many at once, then none.
            for _ in 0..[random(4), 200, 0, 0][(round / 10) % 4] {
                let idx = 10 + random(400) as usize;
                match random(10) {
                    0 => g.world.remove(idx),
                    1 if g.world.ents[idx].is_none() => { g.world.spawn_at(idx, prop, None); }
                    2 => g.world.set_dontsend(idx, random(2) == 0),
                    3 => { g.world.set(idx, "m_usSolidFlags", Value::Int([0, FSOLID_NOT_SOLID][random(2) as usize])); }
                    4 => { g.world.set(idx, "m_CollisionGroup", Value::Int([0, 1][random(2) as usize])); }
                    5 => { g.world.set(idx, "m_angRotation", Value::Vector([0.0, random(360) as f32, 0.0])); }
                    _ if g.world.ents[idx].is_some() => place(&mut g, idx, random(4000) as f32),
                    _ => {}
                }
            }
            place(&mut g, 1, round as f32);
            let list = |s: movement::Solids| s.all().iter().map(|s| (s.id, s.mins, s.maxs, s.phys)).collect::<Vec<_>>();
            let kept = list(movement_solids(&g));
            settled += (g.solid_memo.lock().unwrap().moving.is_empty()) as usize;
            // The same question with nothing remembered must give the same answer.
            let memo = std::mem::take(&mut *g.solid_memo.lock().unwrap());
            assert_eq!(kept, list(movement_solids(&g)), "round {round}");
            *g.solid_memo.lock().unwrap() = memo;
            assert!(kept.len() > 50 && kept[0].0 == 1, "round {round}: {} solids", kept.len());
        }
        assert!(settled > 0, "nothing ever came to rest");
    }

    /// Each case is what stock does: how a player moves does not matter, only whether it is solid.
    #[test]
    fn a_player_in_noclip_is_met_like_any_other() {
        let reg = sendtable::Registry::load_json(include_str!("../../data/sendtables.json")).unwrap();
        let mut g = Game::new(world::World::new(std::sync::Arc::new(reg)), 1);
        g.players[0] = Some(crate::game::PlayerSlot::new(Default::default()));
        let class = g.world.class_index("CGMOD_Player").unwrap();
        g.world.spawn_at(1, class, None);
        g.world.set(1, "m_vecMins", Value::Vector([-16.0, -16.0, 0.0]));
        g.world.set(1, "m_vecMaxs", Value::Vector([16.0, 16.0, 72.0]));
        const BBOX: i32 = 2;
        let (walk, noclip, observer) = (2, 8, 10);
        let (player, in_vehicle) = (5, 10);
        let not_standable = 16;
        for (movetype, solid, flags, group, met) in [
            (walk, BBOX, not_standable, player, true),
            (noclip, BBOX, not_standable, player, true),
            (observer, BBOX, not_standable, player, true),
            // What `Spectate` does, and noclip after it.
            (observer, BBOX, not_standable | FSOLID_NOT_SOLID, player, false),
            (noclip, BBOX, not_standable | FSOLID_NOT_SOLID, player, false),
            (walk, BBOX, not_standable | FSOLID_NOT_SOLID, player, false),
            (walk, 0, not_standable, player, false),
            (noclip, 0, not_standable, player, false),
            (noclip, BBOX, not_standable | FSOLID_TRIGGER, player, true),
            // In a seat.
            (noclip, BBOX, not_standable, in_vehicle, false),
        ] {
            for (name, v) in [("movetype", movetype), ("m_nSolidType", solid), ("m_usSolidFlags", flags), ("m_CollisionGroup", group)] {
                g.world.set(1, name, Value::Int(v));
            }
            let state = (movetype, solid, flags, group);
            for half in [0.0, 8.0] {
                let r = trace(&g, &TraceQuery { start: [0.0, -100.0, 40.0], end: [0.0, 100.0, 40.0], mins: [-half; 3], maxs: [half; 3], mask: 0x200_400B, ignore_world: true, ..Default::default() });
                assert_eq!(r.entity == 1, met, "a trace {half} wide, {state:?}");
            }
            assert_eq!(movement_solids(&g).all().len(), met as usize, "somebody who walks, {state:?}");
        }
    }

    #[test]
    fn the_hitboxes_of_a_large_unit_stop_lines_and_hulls_out_of_its_box() {
        use mdl::studio::{Bone, Hdr, HdrSource, HitBox, HitboxSet, SeqDesc, Studio};
        struct NoFiles;
        impl HdrSource for NoFiles {
            fn hdr(&mut self, _: &str) -> Option<std::sync::Arc<Hdr>> {
                None
            }
        }
        let reg = sendtable::Registry::load_json(include_str!("../../data/sendtables.json")).unwrap();
        let mut g = Game::new(world::World::new(std::sync::Arc::new(reg)), 1);
        for id in 0..=TABLE_MODELPRECACHE {
            g.tables.create("", 16, None);
            for model in ["", "large.mdl"] {
                g.tables.tables[id].add(model, None, 0).unwrap();
            }
        }
        // Nothing in the middle, and a tail 300 units away.
        let boxes = vec![HitBox { bone: 0, group: 3, bbmin: [-10.0, 280.0, -10.0], bbmax: [10.0, 320.0, 10.0], ..Default::default() }];
        let bones = vec![Bone { parent: -1, contents: 1, ..Default::default() }];
        let seqs = vec![SeqDesc { bbmin: [-10.0, -10.0, -10.0], bbmax: [10.0, 320.0, 10.0], ..Default::default() }];
        let hdr = Hdr { bones, seqs, hitbox_sets: vec![HitboxSet { boxes, ..Default::default() }], ..Default::default() };
        g.anim.by_mi.lock().insert(1, Some(std::sync::Arc::new(Studio::build(std::sync::Arc::new(hdr), &mut NoFiles))));
        let class = g.world.class_index("CAI_BaseNPC").unwrap();
        g.world.spawn_at(100, class, None);
        for (name, v) in [("m_vecOrigin", [0.0; 3]), ("m_vecMins", [-38.0; 3]), ("m_vecMaxs", [38.0; 3])] {
            g.world.set(100, name, Value::Vector(v));
        }
        g.world.set(100, "m_nModelIndex", Value::Int(1));
        g.world.set(100, "m_nSolidType", Value::Int(2));
        let shoot = |g: &Game, y: f32, half: f32| {
            let r = trace(g, &TraceQuery { collision_group: 0, start: [-600.0, y, 0.0], end: [600.0, y, 0.0], mins: [-half; 3], maxs: [half; 3], mask: 0x200_400B, filter: Vec::new(), ignore_world: true, world_only: false, sight: false });
            (r.entity, r.hitgroup)
        };
        // And a solid that follows the bone, on the other side.
        let shape = physics::CollisionShape::cuboid([-5.0, -205.0, -5.0], [5.0, -195.0, 5.0]);
        let follower = crate::ragdoll::Follower { solid: 4, bone: 0, group: 7, shape };
        crate::ragdoll::FOLLOWERS.lock().insert("large.mdl".into(), std::sync::Arc::new(vec![follower]));
        const NOTHING: (i32, i32) = (-1, 0);
        assert_eq!((shoot(&g, 0.0, 0.0), shoot(&g, 300.0, 0.0)), ((100, 0), NOTHING), "an ordinary unit is its box");
        g.world.set(100, "m_usSolidFlags", Value::Int(3));
        assert_eq!((shoot(&g, 0.0, 0.0), shoot(&g, 300.0, 0.0)), (NOTHING, (100, 3)), "a line");
        assert_eq!((shoot(&g, 0.0, 16.0), shoot(&g, 270.0, 0.0), shoot(&g, 270.0, 16.0)), (NOTHING, NOTHING, (100, 3)), "a hull");
        assert_eq!((shoot(&g, -200.0, 0.0), shoot(&g, -215.0, 0.0), shoot(&g, -215.0, 16.0)), ((100, 7), NOTHING, (100, 7)), "the solid of a bone");
        g.world.set(100, "m_usSolidFlags", Value::Int(1));
        assert_eq!((shoot(&g, 0.0, 16.0), shoot(&g, 300.0, 0.0)), ((100, 0), (100, 3)), "only lines ask for the hitboxes");
    }
}
