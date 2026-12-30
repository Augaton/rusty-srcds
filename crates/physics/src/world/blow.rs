//! Blows on a character. The physics of stock resolve a blow one contact after the other, and report each of them: a box that
//! hits an NPC flat touches it with one corner, turns, then touches it with the opposite one. Rapier resolves all of them at once.

use super::*;

/// A character is lightly bouncy whatever the material that hits it.
const REBOUND: f32 = 0.05;
/// Friction of the materials that stock gives to the body of an NPC, then to the one of a player.
pub(super) const NPC_FRICTION: f32 = 0.8;
pub(super) const PLAYER_FRICTION: f32 = 0.5;
const STEPS: f32 = 24.0;
const MAX_BLOWS: usize = 4;
const MAX_PUSHES: usize = 16;
/// Contacts this near to each other in time, in metres of travel, are one flat contact.
const FLAT: f32 = 0.05 * INCHES_TO_METERS;
/// The corners of a face lie within this distance, in metres, of the one that comes first.
const FACE_DEPTH: f32 = 0.25 * INCHES_TO_METERS;

/// A body in a blow. The box of a character never turns: its inverse inertia is zero.
#[derive(Clone, Copy)]
pub(super) struct Striker {
    pub inv_mass: f32,
    pub inv_inertia: AngularInertia,
    pub com: Vector,
    pub lin: Vector,
    pub ang: Vector,
}

impl Striker {
    pub fn at(&self, p: Vector) -> Vector {
        self.lin + self.ang.cross(p - self.com)
    }

    fn push(&mut self, p: Vector, impulse: Vector) {
        self.lin += impulse * self.inv_mass;
        self.ang += self.inv_inertia * (p - self.com).cross(impulse);
    }

    /// How much an impulse along `n` changes the speed of the point `p` along `n`.
    fn softness(&self, p: Vector, n: Vector) -> f32 {
        let lever = (p - self.com).cross(n);
        self.inv_mass + lever.dot(self.inv_inertia * lever)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Touch {
    pub p: Vector,
    /// From the first body to the second.
    pub n: Vector,
    pub gap: f32,
}

/// The corners of the area where a flat side of `part` meets a side of the box of a character. Empty when they do not meet flat.
/// `n` goes from the part to the box, and `gap` is the distance that is left between them.
pub(super) fn corners(part: &dyn Shape, pose: &Pose, lo: Vector, hi: Vector, n: Vector, gap: f32) -> Vec<(Vector, f32)> {
    let points: Vec<Vector> = if let Some(hull) = part.as_convex_polyhedron() {
        hull.points().iter().map(|p| pose * *p).collect()
    } else if let Some(cuboid) = part.as_cuboid() {
        let h = cuboid.half_extents;
        (0..8).map(|i| pose * Vector::new(if i & 1 == 0 { h.x } else { -h.x }, if i & 2 == 0 { h.y } else { -h.y }, if i & 4 == 0 { h.z } else { -h.z })).collect()
    } else {
        return Vec::new();
    };
    let Some(axis) = (0..3).find(|&k| n[k].abs() > 0.99) else { return Vec::new() };
    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
    let front = points.iter().map(|p| p.dot(n)).fold(f32::MIN, f32::max);
    let mut face: Vec<Vector> = points.into_iter().filter(|p| front - p.dot(n) < FACE_DEPTH).collect();
    if face.len() < 2 {
        return Vec::new();
    }
    let middle = face.iter().copied().sum::<Vector>() / face.len() as f32;
    let angle = |p: &Vector| (p[v] - middle[v]).atan2(p[u] - middle[u]);
    face.sort_by(|a, b| angle(a).total_cmp(&angle(b)));
    // Sutherland-Hodgman, against the four edges of the side of the box.
    for (k, edge, sign) in [(u, lo[u], 1.0), (u, hi[u], -1.0), (v, lo[v], 1.0), (v, hi[v], -1.0)] {
        let inside = |p: Vector| (p[k] - edge) * sign;
        let mut kept = Vec::with_capacity(face.len() + 1);
        for i in 0..face.len() {
            let (a, b) = (face[i], face[(i + 1) % face.len()]);
            let (da, db) = (inside(a), inside(b));
            if da >= 0.0 {
                kept.push(a);
            }
            if (da >= 0.0) != (db >= 0.0) {
                kept.push(a + (b - a) * (da / (da - db)));
            }
        }
        face = kept;
    }
    face.into_iter().map(|p| (p, gap + front - p.dot(n))).collect()
}

/// One reported contact: the bodies just before and just after it.
pub(super) struct Blow {
    pub touch: Touch,
    pub speed: f32,
    pub before: [Striker; 2],
    pub after: [Striker; 2],
}

fn closing(b: &[Striker; 2], t: &Touch) -> f32 {
    (b[0].at(t.p) - b[1].at(t.p)).dot(t.n)
}

/// Stops the approach of one contact. The friction works against the slide that the blow itself causes, inside the friction cone.
fn resolve(b: &mut [Striker; 2], t: &Touch, friction: f32) {
    let speed = closing(b, t);
    let end = -REBOUND * speed;
    let softness = (b[0].softness(t.p, t.n) + b[1].softness(t.p, t.n)).max(1e-9);
    for _ in 0..(STEPS as usize * 8) {
        let rel = b[0].at(t.p) - b[1].at(t.p);
        let along = rel.dot(t.n);
        if along - end < speed * 1e-3 {
            break;
        }
        let j = (speed / STEPS).min(along - end) / softness;
        let slide = rel - t.n * along;
        let length = slide.length();
        let rub = if length > 1e-6 { slide / length * friction.min(length / along.max(1e-6)) } else { Vector::ZERO };
        let impulse = (t.n + rub) * j;
        b[0].push(t.p, -impulse);
        b[1].push(t.p, impulse);
    }
}

/// The blows of one step, in order. `slowest` is the speed under which a contact is not reported.
pub(super) fn blows(mut b: [Striker; 2], touches: &[Touch], friction: f32, dt: f32, slowest: f32) -> Vec<Blow> {
    let mut out = Vec::new();
    let mut left: Vec<Touch> = touches.to_vec();
    let mut made: Vec<Touch> = Vec::new();
    let mut when = 0.0;
    while out.len() < MAX_BLOWS {
        let time = |b: &[Striker; 2], t: &Touch| t.gap / closing(b, t).max(1e-6);
        let next = if made.is_empty() {
            let fastest = left.iter().map(|t| closing(&b, t)).fold(0.0, f32::max);
            when = left.iter().filter(|t| closing(&b, t) >= slowest).map(|t| time(&b, t)).fold(f32::MAX, f32::min);
            let softness = |t: &Touch| b[0].softness(t.p, t.n) + b[1].softness(t.p, t.n);
            (0..left.len())
                .filter(|&i| closing(&b, &left[i]) >= slowest && (time(&b, &left[i]) - when) * fastest < FLAT)
                .min_by(|&x, &y| softness(&left[x]).total_cmp(&softness(&left[y])))
        } else {
            (0..left.len())
                .filter(|&i| closing(&b, &left[i]) >= slowest && time(&b, &left[i]) - when < dt)
                .max_by(|&x, &y| closing(&b, &left[x]).total_cmp(&closing(&b, &left[y])))
        };
        let Some(i) = next else { break };
        let touch = left.swap_remove(i);
        let (before, speed) = (b, closing(&b, &touch));
        resolve(&mut b, &touch, friction);
        made.push(touch);
        // The contacts already made still hold, but stock does not report them again.
        for _ in 0..MAX_PUSHES {
            let Some(t) = made.iter().filter(|t| closing(&b, t) > slowest).max_by(|x, y| closing(&b, x).total_cmp(&closing(&b, y))).copied() else { break };
            resolve(&mut b, &t, friction);
        }
        out.push(Blow { touch, speed, before, after: b });
    }
    out
}
