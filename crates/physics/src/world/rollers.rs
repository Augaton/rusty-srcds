//! Wheels that bear a load through their hinge.
//!
//! A wheel has flat sides, here and on stock. On its own, it rolls from one to the next as on stock. Under a plate of 3000 kg,
//! each side lifts the plate by a tenth of a unit, and what this takes from the wheel is lost when the plate comes down: the car
//! soon stops, and its motors are too weak to lift it over the first edge. On stock, the axle and the ground give sideways, and the
//! car goes on. So here the load bears right under the axle, as on a round wheel, and only the wheel's own weight on its sides.
use super::*;

/// How close to a circle the outline of a wheel is: its least reach from the axle, as a share of its greatest. On stock, cars of
/// 128 to 3000 kg go down a slope of 3 degrees on wheels of 32 and of 16 sides (0.98), and stop on wheels of ten (0.95).
const ROUND: f32 = 0.975;
/// How far from level the axle of a wheel that bears its load can be: the sine of the angle.
const LEVEL: f32 = 0.3;
/// How far from straight under the axle a contact can be, as a share of its height: the half of a side of a wheel of sixteen
/// sides is 0.2. The tooth of a gear pushes from aside, and has to keep its lever.
const UNDER: f32 = 0.3;
/// The load that still bears on the sides of the wheel, as a multiple of its weight: up to there, carts roll as on stock.
const LIGHT: f32 = 1.0;

struct Roller {
    hinge: ImpulseJointHandle,
    /// A point of the axle and its direction, in the frame of the wheel.
    axle: (Vector, Vector),
    /// The load, as a multiple of the weight of the wheel.
    load: f32,
}

#[derive(Default)]
pub(super) struct Rollers(HashMap<RigidBodyHandle, Roller>);

impl Rollers {
    pub(super) fn contains(&self, h: RigidBodyHandle) -> bool {
        self.0.contains_key(&h)
    }

    /// Notes a body that a hinge holds, when it is a wheel on this axle.
    pub(super) fn add(&mut self, h: RigidBodyHandle, hinge: ImpulseJointHandle, axle: (Vector, Vector), bodies: &RigidBodySet, colliders: &ColliderSet) {
        let known = self.0.get(&h).is_some_and(|r| r.hinge == hinge);
        if !known && bodies.get(h).is_some_and(|b| is_round(b, axle, colliders)) {
            self.0.insert(h, Roller { hinge, axle, load: 0.0 });
        }
    }

    pub(super) fn remove(&mut self, h: RigidBodyHandle, hinge: ImpulseJointHandle) {
        if self.0.get(&h).is_some_and(|r| r.hinge == hinge) {
            self.0.remove(&h);
        }
    }

    /// Reads what each wheel bore in the last step.
    pub(super) fn weigh(&mut self, bodies: &RigidBodySet, joints: &ImpulseJointSet, gravity: f32) {
        for (h, r) in &mut self.0 {
            let (Some(body), Some(joint)) = (bodies.get(*h), joints.get(r.hinge)) else { continue };
            if body.is_sleeping() || joint.solver_substep_dt <= 0.0 || gravity <= 0.0 {
                continue;
            }
            let i = joint.impulses;
            r.load = Vector::new(i[0], i[1], i[2]).length() / (joint.solver_substep_dt * body.mass() * gravity);
        }
    }

    /// Brings the contacts of a wheel under its axle, by the share of a heavy load in what it bears.
    pub(super) fn bear(&self, ctx: &mut ContactModificationContext) {
        for h in [ctx.rigid_body1, ctx.rigid_body2].into_iter().flatten() {
            let (Some(r), Some(body)) = (self.0.get(&h), ctx.bodies.get(h)) else { continue };
            let heavy = r.load - LIGHT;
            if heavy <= 0.0 {
                continue;
            }
            let (center, axis) = (body.position() * r.axle.0, body.rotation() * r.axle.1);
            let Some(m) = ctx.rigid_mut() else { return };
            if axis.dot(*m.normal).abs() > LEVEL {
                continue;
            }
            let way = axis.cross(*m.normal).normalize();
            let share = heavy / (1.0 + heavy);
            for c in m.solver_contacts.iter_mut() {
                let arm = c.anchor1 - center;
                let aside = arm.dot(way);
                if aside.abs() < arm.dot(*m.normal).abs() * UNDER {
                    c.anchor1 -= way * (aside * share);
                    c.anchor2 -= way * (aside * share);
                }
            }
        }
    }
}

/// Whether a body is round about an axle: as far in all directions, but for its flat sides.
fn is_round(body: &RigidBody, (center, axis): (Vector, Vector), colliders: &ColliderSet) -> bool {
    let (u, v) = axis.any_orthonormal_pair();
    let reach = |dir: Vector| {
        let mut far = f32::MIN;
        for c in body.colliders().iter().filter_map(|c| colliders.get(*c)) {
            let pose = c.position_wrt_parent().copied().unwrap_or_default();
            let mut part = |shape: &dyn Shape, pose: Pose| {
                if let Some(s) = shape.as_support_map() {
                    far = far.max((pose * s.local_support_point(pose.rotation.inverse() * dir) - center).dot(dir));
                }
            };
            match c.shape().as_compound() {
                Some(whole) => whole.shapes().iter().for_each(|(p, s)| part(&**s, pose * *p)),
                None => part(c.shape(), pose),
            }
        }
        far
    };
    let (mut least, mut most) = (f32::MAX, 0.0f32);
    (0..48).all(|k| {
        let (sin, cos) = (k as f32 * std::f32::consts::TAU / 48.0).sin_cos();
        let r = reach(u * cos + v * sin);
        (least, most) = (least.min(r), most.max(r));
        least > most * ROUND
    })
}
