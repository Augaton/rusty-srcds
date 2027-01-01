use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use super::{hidx, ordered, HashSet, PhysWorld, INCHES_TO_METERS};
use rapier3d::prelude::*;

/// A body that is inside this many others is in a crowd. At rest, even in a heap, a body is inside none.
const CROWD: u32 = 8;
/// How deep two bodies must be in each other to count.
const DEEP: f32 = 1.0 * INCHES_TO_METERS;
/// In a crowd, how many of the others keep pushing a body out.
const KEPT: u8 = 4;
/// A pair of a crowd that was left out is looked at again once in this many steps.
const RETRY: usize = 32;
/// With fewer pairs in the whole world, nothing is worth leaving out.
const FEWEST_PAIRS: usize = 200;
/// How long a step may spend on pairs that start to touch, in about a microsecond; the others wait for the next step.
const NEW_WORK: u32 = 15_000;
/// How often to look for a crowd while there is none.
const LOOK_EVERY: usize = 4;

/// Props packed in one another, as players do to stop a server: each of N props touches all the others, and a step
/// computes N * N / 2 pairs. Here a few neighbours are enough to push a prop out, and the others wait.
/// Nothing changes for bodies that only touch.
#[derive(Default)]
pub(super) struct Crowd {
    /// In how many others each body is, and how many of these keep pushing it.
    inside: Vec<(u32, u8)>,
    any: bool,
    /// How many pairs of each body were left out in this step.
    waiting: Vec<AtomicU32>,
    left_out: HashSet<(RigidBodyHandle, RigidBodyHandle)>,
    /// The bodies whose contacts go through `leaves_out`.
    filtered: HashSet<RigidBodyHandle>,
    work: AtomicU32,
    turn: usize,
}

impl Crowd {
    pub(super) fn filters(&self, h: RigidBodyHandle) -> bool {
        self.filtered.contains(&h)
    }

    pub(super) fn crowded(&self, h: RigidBodyHandle) -> bool {
        self.inside.get(hidx(h)).is_some_and(|i| i.0 >= CROWD)
    }

    pub(super) fn leaves_out(&self, a: RigidBodyHandle, b: RigidBodyHandle) -> bool {
        !self.left_out.is_empty() && self.left_out.contains(&ordered(a, b))
    }

    /// May a pair of which nothing is known yet be computed in this step? `parts` is its number of pairs of convexes, and
    /// `near` tells that one center is well inside the other body: looking for the way out then takes most of the time.
    pub(super) fn starts(&self, a: RigidBodyHandle, b: RigidBodyHandle, parts: u32, near: bool) -> bool {
        let (i, j) = (hidx(a).min(hidx(b)), hidx(a).max(hidx(b)));
        if self.crowded(a) && self.crowded(b) && (i * 31 + j + self.turn) % RETRY != 0 {
            self.waiting[i].fetch_add(1, Relaxed);
            self.waiting[j].fetch_add(1, Relaxed);
            return false;
        }
        let left = self.work.load(Relaxed);
        self.work.store(left.saturating_sub(if near { 10 + parts } else { 1 + parts / 10 }), Relaxed);
        left > 0
    }
}

impl PhysWorld {
    /// Chooses the pairs to leave out in the next of the `parts` of a step, from the contacts of the last one.
    pub(super) fn update_crowd(&mut self, parts: usize) {
        let Self { crowd, world, players, extra, .. } = self;
        crowd.turn = crowd.turn.wrapping_add(1);
        let work = NEW_WORK / parts as u32;
        let busy = crowd.work.swap(work, Relaxed) < work / 2;
        if !crowd.any && !busy && crowd.turn % LOOK_EVERY != 0 {
            return;
        }
        crowd.left_out.clear();
        if world.narrow_phase.contact_graph().raw_graph().raw_edges().len() < FEWEST_PAIRS {
            crowd.inside.clear();
            crowd.any = false;
            self.filter_crowd(HashSet::default());
            return;
        }
        crowd.inside.clear();
        crowd.inside.extend(crowd.waiting.iter().map(|n| (n.swap(0, Relaxed), 0)));
        let prop = |h: RigidBodyHandle| !players.contains_key(&h) && !extra.get(hidx(h)).is_some_and(|e| e.character);
        let mut deep = Vec::new();
        for h in world.islands.active_bodies() {
            let Some(b) = world.bodies.get(h).filter(|b| b.is_dynamic() && prop(h)) else { continue };
            for pair in b.colliders().iter().flat_map(|c| world.narrow_phase.contact_pairs_with(*c)) {
                let Some(rigid) = pair.rigid() else { continue };
                if !rigid.manifolds.iter().any(|m| m.points.iter().any(|p| p.dist < -DEEP)) {
                    continue;
                }
                let parent = |c| world.colliders.get(c).and_then(|c| c.parent());
                let (Some(h1), Some(h2)) = (parent(pair.collider1), parent(pair.collider2)) else { continue };
                let other = if h1 == h { h2 } else { h1 };
                let Some(ob) = world.bodies.get(other).filter(|_| other != h && other != self.world_body && prop(other)) else { continue };
                // Two bodies that move both show their pair.
                if ob.is_dynamic() && !ob.is_sleeping() && hidx(other) < hidx(h) {
                    continue;
                }
                deep.push((h, other));
                for i in [hidx(h), hidx(other)] {
                    if crowd.inside.len() <= i {
                        crowd.inside.resize(i + 1, (0, 0));
                    }
                    crowd.inside[i].0 += 1;
                }
            }
        }
        if crowd.waiting.len() < crowd.inside.len() {
            crowd.waiting.resize_with(crowd.inside.len(), AtomicU32::default);
        }
        crowd.any = crowd.inside.iter().any(|i| i.0 >= CROWD);
        let mut filtered = HashSet::default();
        for (a, b) in deep {
            if !crowd.crowded(a) || !crowd.crowded(b) {
                continue;
            }
            filtered.extend([a, b]);
            if crowd.inside[hidx(a)].1 < KEPT && crowd.inside[hidx(b)].1 < KEPT {
                crowd.inside[hidx(a)].1 += 1;
                crowd.inside[hidx(b)].1 += 1;
            } else {
                crowd.left_out.insert(ordered(a, b));
            }
        }
        self.filter_crowd(filtered);
    }

    fn filter_crowd(&mut self, filtered: HashSet<RigidBodyHandle>) {
        let before = std::mem::replace(&mut self.crowd.filtered, filtered);
        let changed: Vec<_> = before.symmetric_difference(&self.crowd.filtered).copied().collect();
        for h in changed {
            self.refresh_collider_flags(h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BodyId, CollisionShape};

    const DT: f32 = 1.0 / 66.0;

    fn floor() -> PhysWorld {
        let mut w = PhysWorld::new();
        w.add_static(&CollisionShape::cuboid([-4000.0, -4000.0, -64.0], [4000.0, 4000.0, 0.0]), [0.0; 3], [0.0; 3], 0);
        w
    }

    fn drop_box(w: &mut PhysWorld, half: [f32; 3], pos: [f32; 3], id: u32) -> BodyId {
        w.add_body(&CollisionShape::cuboid(half.map(|v| -v), half), 20.0, pos, [0.0; 3], id).unwrap()
    }

    /// The pairs whose contacts a step computes, and those of them that are deep in each other.
    fn pairs(w: &PhysWorld) -> (usize, usize) {
        let points = |p: &ContactPair, d: f32| p.rigid().is_some_and(|r| r.manifolds.iter().any(|m| m.points.iter().any(|p| p.dist < d)));
        let all = || w.world.narrow_phase.contact_pairs();
        (all().filter(|p| points(p, f32::MAX)).count(), all().filter(|p| points(p, -DEEP)).count())
    }

    #[test]
    fn props_packed_in_one_another_come_apart_for_little_work() {
        const N: usize = 100;
        let mut w = floor();
        let at = |i: usize, k: usize| ((i * k) % 23) as f32 - 11.0;
        let bodies: Vec<BodyId> = (0..N).map(|i| drop_box(&mut w, [20.0; 3], [at(i, 7), at(i, 11), 200.0 + at(i, 17)], i as u32 + 1)).collect();
        let mut most = 0;
        for step in 0..66 * 4 {
            w.step(DT);
            if step == 10 {
                assert!(!w.crowd.filtered.is_empty(), "no crowd was seen");
            }
            if (10..30).contains(&step) {
                most = most.max(pairs(&w).0);
            }
        }
        // All of them would be N * N / 2 = 5000.
        assert!(most < 1000, "{most} pairs computed in one step");
        assert_eq!(pairs(&w).1, 0, "some props are still in one another");
        assert!(w.crowd.filtered.is_empty() && w.crowd.left_out.is_empty());
        for b in &bodies {
            let p = w.get_pos(*b).unwrap();
            assert!(p[2] > 0.0, "a prop went through the ground: {p:?}");
        }
    }

    #[test]
    fn props_that_only_touch_keep_all_their_contacts() {
        let mut w = floor();
        let mut id = 0;
        let mut next = || {
            id += 1;
            id
        };
        // A heap that falls, and a pile of plates whose centers are close to each other.
        for i in 0..96 {
            drop_box(&mut w, [12.0; 3], [(i % 4) as f32 * 25.0, (i / 4 % 4) as f32 * 25.0, 14.0 + (i / 16) as f32 * 30.0], next());
        }
        for i in 0..24 {
            drop_box(&mut w, [90.0, 90.0, 1.5], [600.0, 0.0, 1.6 + i as f32 * 3.1], next());
        }
        for _ in 0..66 * 3 {
            w.step(DT);
            assert!(w.world.narrow_phase.contact_graph().raw_graph().raw_edges().len() >= FEWEST_PAIRS, "the scene is too small to prove anything");
            assert!(w.crowd.filtered.is_empty() && w.crowd.left_out.is_empty());
            assert!(w.crowd.waiting.iter().all(|n| n.load(Relaxed) == 0));
            assert!(w.crowd.work.load(Relaxed) > 0, "a contact had to wait");
        }
    }
}
