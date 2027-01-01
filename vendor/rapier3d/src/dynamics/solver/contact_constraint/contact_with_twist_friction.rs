use super::{
    ContactConstraintNormalPartSlim, ContactConstraintTangentPartSlim,
    ContactConstraintTwistPartSlim,
};
#[cfg(feature = "block-solver")]
use crate::dynamics::solver::contact_constraint::BLOCK_SOLVER_MIN_CONDITION;
use crate::dynamics::solver::manifold_store::ManifoldStore;
use crate::dynamics::solver::SolverVel;
use crate::dynamics::solver::solver_body::SolverBodies;
use crate::dynamics::solver::solver_contact_graph::ContactRef;
use crate::dynamics::{IntegrationParameters, MultibodyJointSet, RigidBodySet};
use crate::geometry::{ContactManifold, SimdSolverContact, SolverContact};
use crate::math::{DIM, MAX_MANIFOLD_POINTS, Real, SIMD_WIDTH, SimdReal, TangentImpulse};
use crate::utils::{self, AngularInertiaOps, CrossProduct, DotProduct, ScalarType, SimdLength};
use num::Zero;
use simba::simd::{SimdBool, SimdComplexField, SimdPartialOrd, SimdValue};

#[derive(Copy, Clone, Debug)]
pub struct TwistContactPointInfos<N: ScalarType> {
    // This is different from the Coulomb version because it doesn’t
    // have the `tangent_vel` per-contact here.
    /// See [`super::contact_with_coulomb_friction::CoulombContactPointInfos::restitution_seed`].
    pub restitution_seed: N,
    pub restitution_toc: N,
    pub local_p1: N::Vector,
    pub local_p2: N::Vector,
    pub dist: N,
    /// What the point bore in the last substep, where a body rolls on it; zero elsewhere.
    pub bore: N,
    /// One where the point does not let that body down, zero elsewhere.
    pub holds: N,
}

impl<N: ScalarType> Default for TwistContactPointInfos<N> {
    fn default() -> Self {
        Self {
            restitution_seed: N::zero(),
            restitution_toc: N::zero(),
            local_p1: Default::default(),
            local_p2: Default::default(),
            dist: N::zero(),
            bore: N::zero(),
            holds: N::zero(),
        }
    }
}

impl TwistContactPointInfos<SimdReal> {
    /// The distance left after a move: none where the point holds a body that rolls.
    #[inline]
    fn left(&self, moved: SimdReal) -> SimdReal {
        let dist = self.dist + moved;
        dist.simd_min(SimdReal::zero()).select(self.holds.simd_gt(SimdReal::zero()), dist)
    }
}

/*
 * FIXME: this involves a lot of duplicate code wrt. the contact with coulomb friction.
 *        Find a way to refactor so we can at least share the code for the ristution part.
 */
#[derive(Copy, Clone, Debug)]
pub(crate) struct ContactWithTwistFrictionBuilder<N: ScalarType> {
    infos: [TwistContactPointInfos<N>; MAX_MANIFOLD_POINTS],
    local_friction_center1: N::Vector,
    local_friction_center2: N::Vector,
    tangent_vel: N::Vector,
    /// The contact normal in the first body's (com-centered) local frame, so
    /// `update` can re-derive the world normal without touching the manifold.
    local_n1: N::Vector,
    /// The pair's restitution coefficient (needed by `update` to recompute the
    /// restitution rhs seed).
    restitution: N,
    /// The same for the first of several corners that hit.
    corner_restitution: N,
    /// One on the lanes where the bodies collide, zero on the others.
    impact: N,
    /// One on the lanes where a body rolls on the edges of the contact, zero on the others.
    rolls: N,
}

/// Approach speed from which a new contact is a collision, in meters per second.
const IMPACT_SPEED: Real = 0.5;
/// The most hits in one collision.
const IMPACT_ROUNDS: usize = 16;
/// Corners that touch within this time of each other, in seconds, touch together: rounding errors
/// must not choose the corner of a flat face that hits first.
const IMPACT_SAME_TIME: Real = 1.0e-4;
/// Of the corners that touch together, one that goes in at this share of the speed of the fastest
/// can hit.
const IMPACT_AS_FAST: Real = 0.7;
/// The number of pieces of the push that a corner gets.
const IMPACT_PIECES: usize = 10;
// What follows the first hit was measured on stock, from ten shapes (cans, barrel, crate, boxes)
// dropped and thrown flat at 180 speeds, up to 1000 units per second: these values give the speed
// and the spin of all of them.
/// How far a corner goes in, in meters, before it hits after another one.
const IMPACT_DEPTH: Real = 0.0038;
/// A corner that would take longer than this to go that far, in seconds, rests on the ground and does not hit. Without
/// this limit, one that went in at a millimeter per second hit three seconds later, and the body turned for all that
/// time first: a wheel at rest that was pushed lost its whole rotation at once.
const IMPACT_SINKS: Real = 0.015;
/// What a hit after the first one adds to what the material gives back: a speed, in meters per
/// second, a share of the approach speed of the first corner, and the same again for each hit before.
const IMPACT_NEXT_SPEED: Real = 0.432;
const IMPACT_NEXT_BOUNCE: Real = 0.018;
const IMPACT_ADDED_BOUNCE: Real = 0.019;
/// The share of its friction that a hit after the first one has.
const IMPACT_NEXT_FRICTION: Real = 0.8;
/// A corner that has hit does so again until it leaves at this speed, in meters per second, and at
/// this share of the approach speed of the first corner.
const IMPACT_LEAVES: Real = 0.32;
const IMPACT_LEAVES_SHARE: Real = 0.112;
/// How much of the push on a corner moves the body and does not turn it, for a corner right under
/// its center.
const IMPACT_CENTRAL: Real = 0.95;

// A barrel or a wheel rolls from one edge to the next. Three things keep it going on stock,
// measured at every tick on ten round objects at 16 speeds. The body moves straight during a tick
// while it turns, so the edge that bears it climbs a little, and is not let down again. The next
// edge only pushes once it touches, and where it is at the end of the tick. And until that end the
// old edge still bears the weight. Without them each edge takes 10 to 30% of the energy, and a
// barrel stops after a few units instead of rolling on.
/// The speed from which a body that turns on a contact rolls, in radians per second.
const ROLL_TURN: Real = 0.5;
/// How fast the center of a body that rolls goes, as a share of its height times its rotation.
const ROLL_SLOWEST: Real = 0.7;
const ROLL_FASTEST: Real = 1.5;
/// How much of its rotation is across its way: a barrel that staggers on its base turns both ways.
const ROLL_ACROSS: Real = 0.9;
/// How far from straight under the center its edges can be, as a share of its height, besides the
/// way of two steps: 0.2 for a barrel on its side when the next edge touches, 0.6 for one that
/// rocks on its base.
const ROLL_UNDER: Real = 0.4;
/// How high the edge that bears a rolling body can climb, in meters.
const ROLL_CLIMB: Real = 0.005;
/// What the old edge bears in the tick where the next one touches, as a share of what it bore.
const ROLL_BEARS: Real = 1.25;

impl ContactWithTwistFrictionBuilder<SimdReal> {
    pub fn generate(
        manifold_id: [ContactRef; SIMD_WIDTH],
        manifolds: [&ContactManifold; SIMD_WIDTH],
        bodies: &RigidBodySet,
        solver_bodies: &SolverBodies,
        step_dt: Real,
        out_builder: &mut ContactWithTwistFrictionBuilder<SimdReal>,
        out_constraint: &mut ContactWithTwistFriction<SimdReal>,
    ) {
        // The solver-body ids were stamped on the manifolds by the narrow-phase's
        // solver-graph maintenance (`u32::MAX` for world-attached sides: fixed bodies, or a
        // frontier pair's sleeping body acting as a world-attached wall), so the rigid-body
        // set is never read here.
        let _ = bodies;
        let ids1: [u32; SIMD_WIDTH] = array![|ii| if manifolds[ii].data.relative_dominance <= 0
            && !manifold_id[ii].is_padding()
        {
            manifolds[ii].data.solver_body_ids[0]
        } else {
            u32::MAX
        }];
        let ids2: [u32; SIMD_WIDTH] = array![|ii| if manifolds[ii].data.relative_dominance >= 0
            && !manifold_id[ii].is_padding()
        {
            manifolds[ii].data.solver_body_ids[1]
        } else {
            u32::MAX
        }];

        // Optional guard: validate the solver-body ids once here, before the
        // unchecked SIMD gathers below (and every per-iteration gather that
        // reuses them). See `SolverBodies::assert_ids_in_range`.
        #[cfg(feature = "solver-bounds-checks")]
        {
            solver_bodies.assert_ids_in_range(ids1);
            solver_bodies.assert_ids_in_range(ids2);
        }

        let vels1 = solver_bodies.gather_vels(ids1);
        let poses1 = solver_bodies.gather_poses(ids1);
        let vels2 = solver_bodies.gather_vels(ids2);
        let poses2 = solver_bodies.gather_poses(ids2);

        let world_com1 = poses1.translation;
        let world_com2 = poses2.translation;

        // TODO PERF: implement SIMD gather
        let force_dir1 =
            -<SimdReal as ScalarType>::Vector::from(gather![|ii| manifolds[ii].data.normal.into()]);
        // Per-lane active-contact counts (color-only buckets: lanes of a chunk
        // may disagree; see the coulomb twin for the inert-slot encoding).
        let counts: [usize; SIMD_WIDTH] = array![|ii| manifolds[ii]
            .data
            .num_active_contacts()
            .min(MAX_MANIFOLD_POINTS)];
        // Optional guard (see the coulomb twin): the unchecked point gather relies
        // on every lane's count being > 0; a zero means a stale `ContactRef`
        // resolved to a non-active manifold (solver contact graph corruption).
        #[cfg(feature = "solver-bounds-checks")]
        for (ii, &c) in counts.iter().enumerate() {
            assert!(
                c > 0,
                "solver contact chunk lane {ii} resolved to a manifold with no \
                 active contacts — solver contact graph corruption"
            );
        }
        let num_points = counts.iter().copied().max().unwrap_or(1).max(1);
        // Per-lane counts as a wide value for the unconditional `active` selects
        // (no count-uniform fast path — one branchless code path; the selects
        // pass every value through on count-uniform chunks).
        let counts_simd = SimdReal::from(array![|ii| counts[ii] as Real]);

        #[cfg(feature = "dim2")]
        let tangents1 = force_dir1.orthonormal_basis();
        #[cfg(feature = "dim3")]
        let tangents1 = super::compute_tangent_contact_directions::<SimdReal>(
            &force_dir1,
            &vels1.linear,
            &vels2.linear,
        );

        // Friction/restitution are per-manifold (see `ContactManifoldData`).
        let friction = SimdReal::from(array![|ii| manifolds[ii].data.friction]);
        let restitution = SimdReal::from(array![|ii| manifolds[ii].data.restitution]);

        let manifold_points = array![|ii| &manifolds[ii].data.solver_contacts[..counts[ii]]];

        // Per-manifold averages (friction center, warm starts, tangent
        // velocity) weigh each lane by ITS point count, with inactive slots
        // contributing nothing.
        let inv_num_points: [Real; SIMD_WIDTH] = array![|ii| 1.0 / counts[ii] as Real];

        out_constraint.dir1 = force_dir1;
        out_constraint.im1 = poses1.im;
        out_constraint.im2 = poses2.im;
        out_constraint.ii1 = poses1.ii;
        out_constraint.ii2 = poses2.ii;
        out_builder.local_n1 = poses1.rotation.inverse() * force_dir1;
        out_builder.restitution = restitution;
        out_builder.corner_restitution =
            SimdReal::from(array![|ii| manifolds[ii].data.corner_restitution]).simd_min(restitution);
        out_constraint.solver_vel1 = ids1;
        out_constraint.solver_vel2 = ids2;
        out_constraint.manifold_id = manifold_id;
        out_constraint.num_contacts = num_points as u8;
        #[cfg(feature = "dim3")]
        {
            out_constraint.tangent1 = tangents1[0];
        }

        let mut friction_center = Default::default();
        let mut friction_center2: <SimdReal as ScalarType>::Vector = Default::default();
        let mut twist_warmstart = SimdReal::zero();
        let mut tangent_warmstart = Default::default();
        let mut tangent_vel: <SimdReal as ScalarType>::Vector = Default::default();
        let mut impact = SimdReal::zero();
        let rolls = rolling_lanes(&manifolds, &manifold_points, &force_dir1, &vels1, &vels2, step_dt);
        // The reconstructed world points, reused by the twist-distance loop below.
        let mut points: [<SimdReal as ScalarType>::Vector; MAX_MANIFOLD_POINTS] =
            [Default::default(); MAX_MANIFOLD_POINTS];

        for k in 0..num_points {
            // Per-(point, lane) averaging weight: `1/count` for the lane's own points, zero
            // beyond — inactive slots must not feed the per-manifold averages, and unlike the
            // constraint fields this can't be fixed up post-accumulation, so it stays in the loop.
            let weight = SimdReal::from(array![|ii| if k < counts[ii] {
                inv_num_points[ii]
            } else {
                0.0
            }]);
            // Lanes with fewer than `k + 1` active contacts gather their last
            // point instead (finite garbage) and are neutralized by the `active`
            // selects below (zero effective mass / warm-start ⇒ exact no-op).
            let active = counts_simd.simd_gt(SimdReal::splat(k as Real));
            let ks = array![|ii| k.min(counts[ii] - 1)];
            // SAFETY: `ks[ii] < counts[ii]` by construction.
            let solver_contact =
                unsafe { SimdSolverContact::gather_unchecked(&manifold_points, ks) };

            // Warm-start impulses and contact newness read straight off the manifold points
            // (not duplicated on the solver contacts): a zero `impulse` means the contact never
            // bore a load, exactly what the emission-time is-new bit encoded.
            let cids = solver_contact.contact_indices();
            let pt_data = |ii: usize| &manifolds[ii].points[cids[ii] as usize].data;
            let warmstart_impulse = SimdReal::from(gather![|ii| pt_data(ii).warmstart_impulse]);
            #[cfg(feature = "dim2")]
            let warmstart_tangent_impulse =
                TangentImpulse::new(SimdReal::from(gather![|ii| pt_data(ii)
                    .warmstart_tangent_impulse
                    .x]));
            // The friction warm-start is stored as a world-space vector and projected onto the
            // CURRENT tangent basis: reusing raw components silently rotates the
            // friction force whenever the basis changes with a regenerated manifold's normal.
            #[cfg(feature = "dim3")]
            let warmstart_tangent_impulse = {
                let w = <SimdReal as ScalarType>::Vector::from(gather![|ii| pt_data(ii)
                    .warmstart_tangent_world
                    .into()]);
                TangentImpulse::new(w.gdot(tangents1[0]), w.gdot(tangents1[1]))
            };
            #[cfg(feature = "dim3")]
            let warmstart_twist_impulse =
                SimdReal::from(gather![|ii| pt_data(ii).warmstart_twist_impulse]);
            #[cfg(feature = "dim2")]
            let warmstart_twist_impulse = SimdReal::zero();
            let is_new = SimdReal::from(gather![|ii| (pt_data(ii).impulse == 0.0) as u32 as Real]);
            let is_bouncy = crate::geometry::is_bouncy_simd(restitution, is_new);

            // Reconstruct the world contact points and separation from the body-local anchors
            // and solver poses (a world-attached side gathers the identity pose, so its anchor
            // passes through). Recycled contacts are updated here, not per frame by the narrow phase.
            let p1 = poses1.transform_point(solver_contact.anchor1);
            let p2 = poses2.transform_point(solver_contact.anchor2);
            let dist = (p1 - p2).gdot(force_dir1);

            // World-space lever arms frozen at the pair's last full narrow-phase
            // update (anchor freezing, see `ContactData::solver_dp1`),
            // NOT re-derived per step: time-invariance stabilizes large stacks.
            let dp1 =
                <SimdReal as ScalarType>::Vector::from(gather![|ii| pt_data(ii).solver_dp1.into()]);
            let dp2 =
                <SimdReal as ScalarType>::Vector::from(gather![|ii| pt_data(ii).solver_dp2.into()]);
            // The next edge of a body that rolls pushes from where it is at the end of the step.
            let ahead = SimdReal::splat(step_dt)
                .select(rolls & is_new.simd_gt(SimdReal::zero()), SimdReal::zero());
            let dp1 = dp1 + vels1.angular.gcross(dp1) * ahead;
            let dp2 = dp2 + vels2.angular.gcross(dp2) * ahead;

            // Each body's frozen contact point, riding its own rigid motion.
            let point = world_com1 + dp1;
            points[k] = point;

            friction_center += point * weight;
            friction_center2 += (world_com2 + dp2) * weight;

            let vel1 = vels1.linear + vels1.angular.gcross(dp1);
            let vel2 = vels2.linear + vels2.angular.gcross(dp2);

            twist_warmstart += warmstart_twist_impulse * weight;
            tangent_warmstart += warmstart_tangent_impulse * weight;
            tangent_vel += solver_contact.tangent_velocity * weight;

            out_constraint.limit = friction;
            // `u8::MAX` marks an inactive slot: the impulse writeback skips it.
            out_constraint.manifold_contact_id[k] = array![|ii| if k < counts[ii] {
                cids[ii] as u8
            } else {
                u8::MAX
            }];

            // Normal part.
            let restitution_seed;
            let restitution_toc;
            {
                let torque_dir1 = dp1.gcross(force_dir1);
                let torque_dir2 = dp2.gcross(-force_dir1);
                let ii_torque_dir1 = poses1.ii.transform_vector(torque_dir1);
                let ii_torque_dir2 = poses2.ii.transform_vector(torque_dir2);

                let imsum = poses1.im + poses2.im;
                let projected_mass = utils::simd_inv(
                    force_dir1.gdot(imsum.component_mul(&force_dir1))
                        + ii_torque_dir1.gdot(torque_dir1)
                        + ii_torque_dir2.gdot(torque_dir2),
                );

                let projected_velocity = (vel1 - vel2).gdot(force_dir1);
                restitution_seed = is_bouncy * restitution * projected_velocity;
                impact = SimdReal::splat(1.0).select(
                    active
                        & is_new.simd_gt(SimdReal::zero())
                        & projected_velocity.simd_lt(SimdReal::splat(-IMPACT_SPEED)),
                    impact,
                );
                restitution_toc = dist.simd_max(SimdReal::zero())
                    / (-projected_velocity).simd_max(SimdReal::splat(1.0e-6));

                out_constraint.normal_part[k].torque_dir1 = torque_dir1;
                out_constraint.normal_part[k].torque_dir2 = torque_dir2;
                out_constraint.normal_part[k].ii_torque_dir1 = ii_torque_dir1;
                out_constraint.normal_part[k].ii_torque_dir2 = ii_torque_dir2;
                // Inactive slots: zero warm-start impulse and effective mass ⇒
                // the scalar normal solve is an exact no-op.
                out_constraint.normal_part[k].impulse =
                    warmstart_impulse.select(active, SimdReal::zero());
                // Minus the warm-start impulse, so the first substep's `update` cancels it when
                // it folds `impulse` in: that value belongs to the previous step (see the
                // coulomb-friction `generate`).
                out_constraint.normal_part[k].impulse_accumulator =
                    -out_constraint.normal_part[k].impulse;
                out_constraint.normal_part[k].r = projected_mass.select(active, SimdReal::zero());
            }

            // Builder: substep anchors are the frozen per-body arms (fixed-anchor
            // separation tracking); `dist` is rebased so the substep
            // tracking `info.dist + (p1 - p2)·n` is a delta from build-time poses.
            out_builder.infos[k].local_p1 = poses1.inverse_transform_point(point);
            out_builder.infos[k].local_p2 = poses2.inverse_transform_point(world_com2 + dp2);
            out_builder.infos[k].dist = dist - (point - (world_com2 + dp2)).gdot(force_dir1);
            out_builder.infos[k].restitution_seed = restitution_seed;
            out_builder.infos[k].restitution_toc = restitution_toc;
            let bore = warmstart_impulse.select(rolls & active, SimdReal::zero());
            out_builder.infos[k].bore = bore;
            out_builder.infos[k].holds = SimdReal::splat(1.0).select(
                bore.simd_gt(SimdReal::zero()) & dist.simd_lt(SimdReal::splat(ROLL_CLIMB)),
                SimdReal::zero(),
            );
        }

        out_builder.impact = impact;
        out_builder.rolls = SimdReal::splat(1.0).select(rolls, SimdReal::zero());

        /*
         * Tangent/twist part
         */
        out_constraint.tangent_part.impulse = tangent_warmstart;
        out_constraint.tangent_part.impulse_accumulator = -tangent_warmstart;
        // The twist part only acts on lanes with more than one point (a single point offers no
        // lever arm): zero the warm-start of single-point lanes so a lane whose count just
        // dropped to one can't kick with its stale stored twist impulse.
        out_constraint.twist_part.impulse =
            twist_warmstart.select(counts_simd.simd_gt(SimdReal::splat(1.0)), SimdReal::zero());
        out_constraint.twist_part.impulse_accumulator = -out_constraint.twist_part.impulse;

        out_builder.local_friction_center1 = poses1.inverse_transform_point(friction_center);
        out_builder.local_friction_center2 = poses2.inverse_transform_point(friction_center2);

        let dp1 = friction_center - world_com1;
        let dp2 = friction_center2 - world_com2;

        // Twist part. It has no effect when there is only one point.
        if num_points > 1 {
            let mut twist_dists = [SimdReal::zero(); MAX_MANIFOLD_POINTS];
            for (k, point) in points.iter().enumerate().take(num_points) {
                // Inactive slots contribute no twist lever arm.
                let active = counts_simd.simd_gt(SimdReal::splat(k as Real));
                twist_dists[k] = (friction_center - *point)
                    .simd_length()
                    .select(active, SimdReal::zero());
            }

            let ii_twist_dir1 = poses1.ii.transform_vector(force_dir1);
            let ii_twist_dir2 = poses2.ii.transform_vector(-force_dir1);
            out_constraint.twist_part.rhs = SimdReal::zero();
            out_constraint.twist_part.r =
                utils::simd_inv(ii_twist_dir1.gdot(force_dir1) + ii_twist_dir2.gdot(-force_dir1));
            out_constraint.twist_dists = twist_dists;
        }

        // Tangent part.
        out_constraint.tangent_part.dp1 = dp1;
        out_constraint.tangent_part.dp2 = dp2;

        let mut torque_dirs1 = [Default::default(); 2];
        let mut torque_dirs2 = [Default::default(); 2];
        let mut ii_torque_dirs1 = [Default::default(); 2];
        let mut ii_torque_dirs2 = [Default::default(); 2];

        for j in 0..2 {
            let torque_dir1 = dp1.gcross(tangents1[j]);
            let torque_dir2 = dp2.gcross(-tangents1[j]);
            let ii_torque_dir1 = poses1.ii.transform_vector(torque_dir1);
            let ii_torque_dir2 = poses2.ii.transform_vector(torque_dir2);

            let imsum = poses1.im + poses2.im;

            let r = tangents1[j].gdot(imsum.component_mul(&tangents1[j]))
                + ii_torque_dir1.gdot(torque_dir1)
                + ii_torque_dir2.gdot(torque_dir2);

            // TODO: add something similar to tangent velocity to the twist
            //       constraint for the case where the different points don’t
            //       have the same tangent vel?
            let rhs_wo_bias = tangent_vel.gdot(tangents1[j]);

            torque_dirs1[j] = torque_dir1;
            torque_dirs2[j] = torque_dir2;
            ii_torque_dirs1[j] = ii_torque_dir1;
            ii_torque_dirs2[j] = ii_torque_dir2;
            out_constraint.tangent_part.rhs_wo_bias[j] = rhs_wo_bias;
            out_constraint.tangent_part.rhs[j] = rhs_wo_bias;
            out_constraint.tangent_part.r[j] = r;
        }

        out_constraint.tangent_part.torque_dir1 = torque_dirs1;
        out_constraint.tangent_part.torque_dir2 = torque_dirs2;
        out_constraint.tangent_part.ii_torque_dir1 = ii_torque_dirs1;
        out_constraint.tangent_part.ii_torque_dir2 = ii_torque_dirs2;

        out_constraint.tangent_part.r[2] = SimdReal::splat(2.0)
            * (ii_torque_dirs1[0].gdot(torque_dirs1[1]) + ii_torque_dirs2[0].gdot(torque_dirs2[1]));

        #[cfg(feature = "block-solver")]
        {
            // Coupling between consecutive normal-point pairs (see the coulomb builder): the
            // narrow-phase orders 4-point manifolds as two diagonal pairs, so each 2×2 block
            // spans the face in both directions and captures any rocking couple exactly.
            for k in 0..num_points / 2 {
                let k0 = k * 2;
                let k1 = k * 2 + 1;
                let pair_active = counts_simd.simd_gt(SimdReal::splat(k1 as Real));

                let imsum = poses1.im + poses2.im;
                let r0 = out_constraint.normal_part[k0].r;
                let r1 = out_constraint.normal_part[k1].r;

                let torque_dir1_0 = out_constraint.normal_part[k0].torque_dir1;
                let torque_dir2_0 = out_constraint.normal_part[k0].torque_dir2;
                let torque_dir1_1 = out_constraint.normal_part[k1].torque_dir1;
                let torque_dir2_1 = out_constraint.normal_part[k1].torque_dir2;

                let k12 = force_dir1.gdot(imsum.component_mul(&force_dir1))
                    + poses1
                        .ii
                        .transform_vector(torque_dir1_0)
                        .gdot(torque_dir1_1)
                    + poses2
                        .ii
                        .transform_vector(torque_dir2_0)
                        .gdot(torque_dir2_1);
                let (k11, k22) = (utils::simd_inv(r0), utils::simd_inv(r1));
                // See the coulomb builder: near-singular pairs fall back to the sequential path.
                let is_invertible = (k11 * k22 - k12 * k12)
                    .simd_gt(SimdReal::splat(BLOCK_SOLVER_MIN_CONDITION) * k11 * k22);

                // Degenerate or partially-active lanes store `[0, 0]`:
                // `solve_pair` degrades to the scalar soft solve of point k0.
                let block = is_invertible & pair_active;
                // `k12` stays on every lane: the degraded path propagates the first point's
                // impulse change to the second.
                out_constraint.normal_part[k0].r_mat_elts =
                    [k12, SimdReal::splat(1.0).select(block, SimdReal::zero())];
                out_constraint.normal_part[k1].r_mat_elts = [SimdReal::zero(); 2];
            }
        }
    }

    pub fn update(
        &self,
        params: &IntegrationParameters,
        solved_dt: Real,
        bodies: &SolverBodies,
        _multibodies: &MultibodyJointSet,
        constraint: &mut ContactWithTwistFriction<SimdReal>,
    ) {
        // Contacts touching a fixed body (world-attached side ⇒ solver-vel id `u32::MAX`)
        // use a stiffer "static" softness. Blend per lane with a 0/1 mask.
        let lane_static = |ii: usize| -> Real {
            (constraint.solver_vel1[ii] == u32::MAX || constraint.solver_vel2[ii] == u32::MAX)
                as u32 as Real
        };
        let is_static = SimdReal::from(array![lane_static]);
        let dyn_cfm = params.contact_softness.cfm_factor(params.dt);
        let static_cfm = params.static_contact_softness.cfm_factor(params.dt);
        let dyn_erp = params.contact_softness.erp_inv_dt(params.dt);
        let static_erp = params.static_contact_softness.erp_inv_dt(params.dt);
        let cfm_factor =
            SimdReal::splat(dyn_cfm) + is_static * SimdReal::splat(static_cfm - dyn_cfm);
        let inv_dt = SimdReal::splat(params.inv_dt());
        let erp_inv_dt =
            SimdReal::splat(dyn_erp) + is_static * SimdReal::splat(static_erp - dyn_erp);
        let max_corrective_velocity = SimdReal::splat(params.max_corrective_velocity());
        let warmstart_coeff = SimdReal::splat(params.warmstart_coefficient);

        // Only the transform part of the poses is needed here: this gather does
        // half the transposition work of a full pose gather.
        let poses1 = bodies.gather_transforms(constraint.solver_vel1);
        let poses2 = bodies.gather_transforms(constraint.solver_vel2);
        let all_infos = &self.infos[..constraint.num_contacts as usize];
        let normal_parts = &mut constraint.normal_part[..constraint.num_contacts as usize];
        let tangent_part = &mut constraint.tangent_part;
        let twist_part = &mut constraint.twist_part;

        #[cfg(feature = "dim2")]
        let tangents1 = constraint.dir1.orthonormal_basis();
        #[cfg(feature = "dim3")]
        let tangents1 = [
            constraint.tangent1,
            constraint.dir1.gcross(constraint.tangent1),
        ];

        let solved_dt = SimdReal::splat(solved_dt);
        let tangent_delta = self.tangent_vel * solved_dt;

        for (info, normal_part) in all_infos.iter().zip(normal_parts.iter_mut()) {
            // NOTE: the tangent velocity is equivalent to an additional movement of the first body’s surface.
            let p1 = poses1.transform_point(info.local_p1) + tangent_delta;
            let p2 = poses2.transform_point(info.local_p2);
            let dist = info.left((p1 - p2).gdot(constraint.dir1));

            // Normal part.
            {
                // NOTE: `info.restitution_seed` is deliberately NOT part of the substep
                // rhs (the speculative slack would truncate the bounce there):
                // `Self::apply_restitution` applies it once, after all substeps.
                let rhs_wo_bias = dist.simd_max(SimdReal::zero()) * inv_dt;
                // No slop deadzone on the bias:
                // `allowed_linear_error` is geometric slop, not a solver deadzone.
                // A deadzone makes large piles settle deep, wedge, and creep.
                let rhs_bias =
                    (dist * erp_inv_dt).simd_clamp(-max_corrective_velocity, SimdReal::zero());
                let new_rhs = rhs_wo_bias + rhs_bias;

                normal_part.rhs_wo_bias = rhs_wo_bias;
                normal_part.rhs = new_rhs;
                // Separated (speculative) points are solved rigidly: the
                // touchdown is perfectly inelastic, which is what damps stack
                // rocking. Only penetrating points get the soft treatment.
                normal_part.cfm_factor =
                    cfm_factor.select(dist.simd_le(SimdReal::zero()), SimdReal::splat(1.0));
                // Bank the previous substep's impulse before the warm-start scaling (see the
                // coulomb-friction `update`).
                normal_part.impulse_accumulator += normal_part.impulse;
                normal_part.impulse *= warmstart_coeff;
            }
        }

        // tangent parts.
        {
            let p1 = poses1.transform_point(self.local_friction_center1) + tangent_delta;
            let p2 = poses2.transform_point(self.local_friction_center2);

            for j in 0..DIM - 1 {
                let bias = (p1 - p2).gdot(tangents1[j]) * inv_dt;
                tangent_part.rhs[j] = tangent_part.rhs_wo_bias[j] + bias;
            }
            tangent_part.impulse_accumulator += tangent_part.impulse;
            tangent_part.impulse *= warmstart_coeff;
            twist_part.impulse_accumulator += twist_part.impulse;
            twist_part.impulse *= warmstart_coeff;
        }

        constraint.cfm_factor = cfm_factor;
    }

    /// Relax-pass update: recompute the unbiased rhs (speculative term included)
    /// from the CURRENT solver poses, stripping softness and penetration bias. Positions
    /// integrate between the biased and unbiased passes, so the separations `update` baked are
    /// stale by one substep; enforcing them makes a lifted edge read as still touching (its
    /// returning velocity cancelled), driving the rocking mode of tall stacks instead of damping it.
    pub fn update_rhs_wo_bias(
        &self,
        params: &IntegrationParameters,
        solved_dt: Real,
        bodies: &SolverBodies,
        constraint: &mut ContactWithTwistFriction<SimdReal>,
    ) {
        let inv_dt = SimdReal::splat(params.inv_dt());
        let poses1 = bodies.gather_transforms(constraint.solver_vel1);
        let poses2 = bodies.gather_transforms(constraint.solver_vel2);
        let all_infos = &self.infos[..constraint.num_contacts as usize];
        let normal_parts = &mut constraint.normal_part[..constraint.num_contacts as usize];
        let tangent_delta = self.tangent_vel * SimdReal::splat(solved_dt);

        for (info, normal_part) in all_infos.iter().zip(normal_parts.iter_mut()) {
            let p1 = poses1.transform_point(info.local_p1) + tangent_delta;
            let p2 = poses2.transform_point(info.local_p2);
            let dist = info.left((p1 - p2).gdot(constraint.dir1));
            // See `update`: the restitution seed is applied by `apply_restitution`, not here.
            normal_part.rhs = dist.simd_max(SimdReal::zero()) * inv_dt;
            normal_part.cfm_factor = SimdReal::splat(1.0);
        }

        constraint.cfm_factor = SimdReal::splat(1.0);
        constraint.tangent_part.rhs = constraint.tangent_part.rhs_wo_bias;
    }

    /// Does any lane collide or roll, or any active point of this chunk hold a restitution seed (an
    /// approaching bouncy contact captured at prepare time)? Cheap pre-check gating
    /// [`Self::apply_restitution`].
    pub fn has_bouncy_seed(&self, num_contacts: u8) -> bool {
        let num = (num_contacts as usize).min(MAX_MANIFOLD_POINTS);
        self.impact.simd_gt(SimdReal::zero()).any()
            || self.rolls.simd_gt(SimdReal::zero()).any()
            || self.infos[..num]
                .iter()
                .any(|info| info.restitution_seed.simd_lt(SimdReal::zero()).any())
    }

    /// Where the next edge of a body that rolls has touched, the old one still bears the body until
    /// the end of the step, as what it bore in the last one, without the hits: a wheel of many edges
    /// gets one every two or three steps, and would gain speed from them.
    fn bear_until_the_end(
        &self,
        constraint: &mut ContactWithTwistFriction<SimdReal>,
        num_substeps: usize,
        solver_vel1: &mut SolverVel<SimdReal>,
        solver_vel2: &mut SolverVel<SimdReal>,
    ) {
        let zero = SimdReal::zero();
        let bears = SimdReal::splat(ROLL_BEARS * num_substeps as Real);
        let parts = &mut constraint.normal_part[..constraint.num_contacts as usize];
        let next = self.infos.iter().zip(parts.iter()).fold(zero, |next, (info, part)| {
            next.simd_max(part.total_impulse().select(info.bore.simd_le(zero), zero))
        });
        let touched = self.rolls.simd_gt(zero) & next.simd_gt(zero);
        for (info, part) in self.infos.iter().zip(parts) {
            let mut push = *part;
            push.impulse = (info.bore * bears - part.total_impulse())
                .simd_max(zero)
                .select(touched & info.bore.simd_gt(zero), zero);
            push.warmstart(&constraint.dir1, &constraint.im1, &constraint.im2, solver_vel1, solver_vel2);
            part.impulse += push.impulse;
        }
    }

    /// End-of-step restitution pass (box2d-style): after all substeps, drive each bouncy
    /// point's normal velocity to its prepare-time `restitution * approach_velocity`, gated
    /// on the point having applied an impulse. See `ContactConstraintNormalPart::solve_restitution`.
    /// `again` is false on the first sweep of a step.
    pub fn apply_restitution(
        &self,
        constraint: &mut ContactWithTwistFriction<SimdReal>,
        bodies: &mut SolverBodies,
        step_dt: Real,
        num_substeps: usize,
        again: bool,
    ) {
        if !self.has_bouncy_seed(constraint.num_contacts) {
            return;
        }
        let borne = constraint.normal_part.map(|part| part.impulse);
        self.strike(constraint, bodies, step_dt, num_substeps, again);
        // Under a body that rolls, the next step starts from what the edge bore, without the hits.
        let rolls = self.rolls.simd_gt(SimdReal::zero());
        for (part, borne) in constraint.normal_part.iter_mut().zip(borne) {
            let hit = (part.impulse - borne).select(rolls, SimdReal::zero());
            part.impulse_accumulator += hit;
            part.impulse -= hit;
        }
    }

    fn strike(
        &self,
        constraint: &mut ContactWithTwistFriction<SimdReal>,
        bodies: &mut SolverBodies,
        step_dt: Real,
        num_substeps: usize,
        again: bool,
    ) {
        let mut solver_vel1 = bodies.gather_vels(constraint.solver_vel1);
        let mut solver_vel2 = bodies.gather_vels(constraint.solver_vel2);
        let touch_dist = SimdReal::splat(super::RESTITUTION_TOUCH_DIST);
        let step_dt = SimdReal::splat(step_dt);
        let impact = self.impact.simd_gt(SimdReal::zero());
        if impact.any() {
            // The arms of the solver go to the middle of the gap that the bodies had, and not to
            // their surfaces: friction turned a fast body more than twice too much.
            let half = SimdReal::splat(0.5);
            let (dir1, ids1, ids2) =
                (constraint.dir1, constraint.solver_vel1, constraint.solver_vel2);
            let heights = || {
                let poses1 = bodies.gather_transforms(ids1);
                let poses2 = bodies.gather_transforms(ids2);
                self.infos.map(|info| {
                    [
                        (poses1.transform_point(info.local_p1) - poses1.translation).gdot(dir1)
                            + info.dist * half,
                        (poses2.translation - poses2.transform_point(info.local_p2)).gdot(dir1)
                            + info.dist * half,
                    ]
                })
            };
            constraint.collide(
                self.infos.map(|info| info.restitution_toc),
                heights,
                self.restitution,
                self.corner_restitution,
                impact,
                step_dt,
                again,
                &mut solver_vel1,
                &mut solver_vel2,
            );
        }
        let rolls = self.rolls.simd_gt(SimdReal::zero());
        if !again && rolls.any() {
            self.bear_until_the_end(constraint, num_substeps, &mut solver_vel1, &mut solver_vel2);
        }
        // The lanes that collide are done.
        let seeds = self
            .infos
            .map(|info| SimdReal::zero().select(impact, info.restitution_seed));

        let num = constraint.num_contacts as usize;
        if !seeds[..num].iter().any(|seed| seed.simd_lt(SimdReal::zero()).any()) {
            bodies.scatter_vels(constraint.solver_vel1, solver_vel1);
            bodies.scatter_vels(constraint.solver_vel2, solver_vel2);
            return;
        }
        let poses1 = bodies.gather_transforms(constraint.solver_vel1);
        let poses2 = bodies.gather_transforms(constraint.solver_vel2);
        let mut touching = [SimdReal::zero(); MAX_MANIFOLD_POINTS];
        for (info, touch) in self.infos[..num].iter().zip(touching.iter_mut()) {
            let p1 = poses1.transform_point(info.local_p1);
            let p2 = poses2.transform_point(info.local_p2);
            let dist = info.dist + (p1 - p2).gdot(constraint.dir1);
            // The next edge of a body that rolls has to be there: held above the ground, it would
            // fall again and lose what it has.
            let near = (dist.simd_le(touch_dist) | info.restitution_toc.simd_le(step_dt)) & !rolls;
            *touch = SimdReal::splat(1.0)
                .select(near | dist.simd_le(SimdReal::zero()), SimdReal::zero());
        }
        if num > 1 {
            let mut rhs = [SimdReal::zero(); MAX_MANIFOLD_POINTS];
            let mut bouncing = SimdReal::splat(1.0);
            for k in 0..num {
                let part = &constraint.normal_part[k];
                rhs[k] = seeds[k];
                bouncing = bouncing.select(
                    part.r.simd_le(SimdReal::zero())
                        | (rhs[k].simd_lt(SimdReal::zero())
                            & (part.total_impulse().simd_gt(SimdReal::zero())
                                | touching[k].simd_gt(SimdReal::zero()))),
                    SimdReal::zero(),
                );
            }
            solve_face(
                &mut constraint.normal_part[..num],
                rhs,
                bouncing.simd_gt(SimdReal::zero()),
                &constraint.dir1,
                &constraint.im1,
                &constraint.im2,
                &mut solver_vel1,
                &mut solver_vel2,
            );
        }
        for _ in 0..super::RESTITUTION_LOCAL_ITERATIONS {
            for ((seed, normal_part), touch) in seeds[..num]
                .iter()
                .zip(constraint.normal_part[..num].iter_mut())
                .zip(touching.iter())
            {
                normal_part.solve_restitution(
                    *seed,
                    *touch,
                    &constraint.dir1,
                    &constraint.im1,
                    &constraint.im2,
                    &mut solver_vel1,
                    &mut solver_vel2,
                );
            }
        }

        bodies.scatter_vels(constraint.solver_vel1, solver_vel1);
        bodies.scatter_vels(constraint.solver_vel2, solver_vel2);
    }
}

/// The lanes where a body rolls: it turns across its way and goes as fast as it turns, over an edge
/// that bore it in the last step, and all that touches is nearly under its center. A can that rocks
/// on its base stays in place, and a barrel that stands turns around an edge far from its center.
fn rolling_lanes(
    manifolds: &[&ContactManifold; SIMD_WIDTH],
    points: &[&[SolverContact]; SIMD_WIDTH],
    dir1: &<SimdReal as ScalarType>::Vector,
    vels1: &SolverVel<SimdReal>,
    vels2: &SolverVel<SimdReal>,
    step_dt: Real,
) -> <SimdReal as SimdValue>::SimdBool {
    let zero = SimdReal::zero();
    let square = |x: Real| SimdReal::splat(x * x);
    let turns = [vels1.angular, vels2.angular].map(|turn| turn.gdot(turn));
    let fast = turns.map(|turn| turn.simd_gt(square(ROLL_TURN)));
    if !(fast[0] | fast[1]).any() {
        return fast[0] | fast[1];
    }
    let goes = vels1.linear - vels2.linear;
    let goes = goes - *dir1 * goes.gdot(*dir1);
    let speed = goes.gdot(goes);
    let across = dir1.gcross(goes);
    let fast = [(vels1, 0), (vels2, 1)].map(|(vels, i)| {
        let along = vels.angular.gdot(across);
        fast[i] & (along * along).simd_gt(turns[i] * speed * square(ROLL_ACROSS))
    });
    let under = turns.map(|turn| {
        let under = SimdReal::splat(ROLL_UNDER) + turn.simd_sqrt() * SimdReal::splat(2.0 * step_dt);
        under * under
    });
    let mut bears = zero;
    let mut rolls = fast;
    for k in 0..points.iter().map(|points| points.len()).max().unwrap_or(0) {
        let data = |ii: usize| {
            let id = points[ii][k.min(points[ii].len() - 1)].contact_id[0]
                & !crate::geometry::contact_pair::NEW_CONTACT_BIT;
            &manifolds[ii].points[id as usize].data
        };
        bears = bears.simd_max(SimdReal::from(array![|ii| data(ii).impulse]));
        let arms: [<SimdReal as ScalarType>::Vector; 2] = [
            gather![|ii| data(ii).solver_dp1.into()].into(),
            gather![|ii| data(ii).solver_dp2.into()].into(),
        ];
        for i in 0..2 {
            let height = arms[i].gdot(*dir1);
            let height = height * height;
            let aside = arms[i].gdot(goes);
            rolls[i] = rolls[i]
                & speed.simd_gt(turns[i] * height * square(ROLL_SLOWEST))
                & speed.simd_lt(turns[i] * height * square(ROLL_FASTEST))
                & (aside * aside).simd_lt(speed * height * under[i]);
        }
    }
    bears.simd_gt(zero) & (rolls[0] | rolls[1])
}

/// Solves all the normal constraints of a face at once, on the `lanes` asked for; the lanes
/// where no solution is found are left untouched.
///
/// The sweep point by point that follows gives most of an impact to the first point it meets,
/// and one pass is not enough for the others to share it: a body that lands flat left the
/// ground spinning. From the exact solution, the sweep has nothing left to correct.
#[inline]
#[allow(clippy::too_many_arguments)]
fn solve_face(
    parts: &mut [ContactConstraintNormalPartSlim<SimdReal>],
    rhs: [SimdReal; MAX_MANIFOLD_POINTS],
    lanes: <SimdReal as SimdValue>::SimdBool,
    dir1: &<SimdReal as ScalarType>::Vector,
    im1: &<SimdReal as ScalarType>::Vector,
    im2: &<SimdReal as ScalarType>::Vector,
    solver_vel1: &mut SolverVel<SimdReal>,
    solver_vel2: &mut SolverVel<SimdReal>,
) {
    /// Four points of a plane only have three degrees of freedom: this share of the diagonal
    /// makes the system invertible, and spreads the load evenly between the points.
    const REGULARIZATION: Real = 1.0e-3;
    /// Rounds that drop the points found to pull instead of push.
    const ROUNDS: usize = 3;

    let zero = SimdReal::zero();
    let one = SimdReal::splat(1.0);
    let n = parts.len();
    let inv_mass = dir1.gdot((*im1 + *im2).component_mul(dir1));
    let dvel_lin = dir1.gdot(solver_vel1.linear) - dir1.gdot(solver_vel2.linear);

    // `(K + C) impulse = b`, where `C` is the compliance that the softness of each point
    // (`cfm_factor`) stands for, and `b` the velocity to correct without the current impulses.
    let mut k = [[zero; MAX_MANIFOLD_POINTS]; MAX_MANIFOLD_POINTS];
    let mut b = [zero; MAX_MANIFOLD_POINTS];
    let mut diagonal = [one; MAX_MANIFOLD_POINTS];
    // The unused slots of a lane have no effective mass.
    let mut pushing = [zero; MAX_MANIFOLD_POINTS];
    for i in 0..n {
        let part = &parts[i];
        let k_ii = utils::simd_inv(part.r);
        pushing[i] = one.select(part.r.simd_gt(zero), zero);
        diagonal[i] = k_ii * (SimdReal::splat(REGULARIZATION) + one / part.cfm_factor);
        b[i] += k_ii * part.impulse
            - (dvel_lin
                + part.torque_dir1.gdot(solver_vel1.angular)
                + part.torque_dir2.gdot(solver_vel2.angular)
                + rhs[i]);
        for j in 0..i {
            let k_ij = inv_mass
                + part.torque_dir1.gdot(parts[j].ii_torque_dir1)
                + part.torque_dir2.gdot(parts[j].ii_torque_dir2);
            k[i][j] = k_ij;
            // An unused slot has a zero impulse.
            b[i] += k_ij * parts[j].impulse;
            b[j] += k_ij * part.impulse;
        }
    }

    let mut x = [zero; MAX_MANIFOLD_POINTS];
    let mut solved = zero;
    for _ in 0..ROUNDS {
        // Factorization `L D L^T` over the points that push; the others get a zero impulse.
        let mut l = [[zero; MAX_MANIFOLD_POINTS]; MAX_MANIFOLD_POINTS];
        let mut inv_d = [zero; MAX_MANIFOLD_POINTS];
        for i in 0..n {
            let kept = pushing[i].simd_gt(zero);
            let mut d = diagonal[i].select(kept, one);
            let mut x_i = b[i].select(kept, zero);
            for j in 0..i {
                let mut a = k[i][j] * pushing[i] * pushing[j];
                for m in 0..j {
                    a -= l[i][m] * l[j][m];
                }
                // Holds `l * d` until the row is over.
                l[i][j] = a;
            }
            for j in 0..i {
                let l_ij = l[i][j] * inv_d[j];
                d -= l[i][j] * l_ij;
                x_i -= l_ij * x[j];
                l[i][j] = l_ij;
            }
            inv_d[i] = one / d;
            x[i] = x_i;
        }
        for i in (0..n).rev() {
            x[i] *= inv_d[i];
            for j in i + 1..n {
                let l_ji = l[j][i];
                x[i] = x[i] - l_ji * x[j];
            }
        }

        solved = one;
        for i in 0..n {
            let pulls = x[i].simd_lt(zero);
            solved = zero.select(pulls, solved);
            pushing[i] = zero.select(pulls, pushing[i]);
        }
        if solved.simd_ge(one).all() {
            break;
        }
    }

    let accepted = lanes & solved.simd_gt(zero);
    for (part, impulse) in parts.iter_mut().zip(x.iter()) {
        let dlambda = (*impulse - part.impulse).select(accepted, zero);
        part.impulse += dlambda;
        solver_vel1.linear += dir1.component_mul(im1) * dlambda;
        solver_vel1.angular += part.ii_torque_dir1 * dlambda;
        solver_vel2.linear += dir1.component_mul(im2) * -dlambda;
        solver_vel2.angular += part.ii_torque_dir2 * dlambda;
    }
}

#[derive(Copy, Clone, Debug)]
#[repr(C)]
pub(crate) struct ContactWithTwistFriction<N: ScalarType> {
    pub dir1: N::Vector, // Non-penetration force direction for the first body.
    pub im1: N::Vector,
    pub im2: N::Vector,
    // World inverse inertia of both bodies, used to recompute the angular
    // jacobians from the stored lever arms at each use (cheaper than streaming
    // the precomputed jacobians from memory).
    pub ii1: N::AngInertia,
    pub ii2: N::AngInertia,
    pub cfm_factor: N,
    pub limit: N,

    #[cfg(feature = "dim3")]
    pub tangent1: N::Vector, // One of the friction force directions.
    pub normal_part: [ContactConstraintNormalPartSlim<N>; MAX_MANIFOLD_POINTS],
    // The twist friction model emulates coulomb with only one tangent
    // constraint + one twist constraint per manifold.
    pub tangent_part: ContactConstraintTangentPartSlim<N>,
    // Twist constraint (angular-only) to compensate the lack of angular resistance on the tangent plane.
    pub twist_part: ContactConstraintTwistPartSlim<N>,
    // Distances between the friction center and the contact point.
    pub twist_dists: [N; MAX_MANIFOLD_POINTS],

    pub solver_vel1: [u32; SIMD_WIDTH],
    pub solver_vel2: [u32; SIMD_WIDTH],
    pub manifold_id: [ContactRef; SIMD_WIDTH],
    pub num_contacts: u8,
    pub manifold_contact_id: [[u8; SIMD_WIDTH]; MAX_MANIFOLD_POINTS],
}

impl ContactWithTwistFriction<SimdReal> {
    /// Solves again the collisions of a step, on some `lanes`, with their friction and from the
    /// speeds that the bodies had before: one corner after the other, in the order in which they
    /// touch, like vphysics. A body that lands flat hits with one corner, then turns and hits with
    /// the opposite one, and these two push in turn until both leave: the others do not touch.
    /// `tocs` is the time that each point needed to touch, and `heights` gives how far its surface is
    /// from the center of each body along the normal. `corner_restitution` is for the first of
    /// several corners, `restitution` for a body that hits with a single one. `again` is for the
    /// bodies that touch at several places: the impulses stay, and what has touched can hit again.
    ///
    /// The substeps do not know when the bodies met. A body that landed near the end of the step
    /// was not slowed down by the ground, and one that landed at its start bounced too high,
    /// because a bounce could only add to the impulses of the substeps. And with all the corners
    /// solved at once, a body that lands almost flat does not turn, and stays on its edge.
    fn collide(
        &mut self,
        tocs: [SimdReal; MAX_MANIFOLD_POINTS],
        heights: impl Fn() -> [[SimdReal; 2]; MAX_MANIFOLD_POINTS],
        restitution: SimdReal,
        corner_restitution: SimdReal,
        lanes: <SimdReal as SimdValue>::SimdBool,
        step_dt: SimdReal,
        again: bool,
        solver_vel1: &mut SolverVel<SimdReal>,
        solver_vel2: &mut SolverVel<SimdReal>,
    ) {
        let zero = SimdReal::zero();
        let one = SimdReal::splat(1.0);
        let never = SimdReal::splat(Real::MAX);
        let still = SimdReal::splat(-1.0e-4);
        let tiny = SimdReal::splat(1.0e-6);
        let mask = one.select(lanes, zero);
        let num = self.num_contacts as usize;
        let Self { dir1, im1, im2, ii1, ii2, tangent1, tangent_part, twist_part, .. } = self;
        let parts = &mut self.normal_part[..num];
        let tangents1 = [&*tangent1, &dir1.gcross(*tangent1)];

        // Take the impulses of the step back. Those of the other lanes are not touched.
        if !again {
            for part in parts.iter_mut() {
                let mut back = *part;
                back.impulse = -part.total_impulse() * mask;
                back.warmstart(dir1, im1, im2, solver_vel1, solver_vel2);
                part.impulse *= one - mask;
                part.impulse_accumulator *= one - mask;
            }
            let mut back = *tangent_part;
            back.impulse = -(tangent_part.impulse + tangent_part.impulse_accumulator) * mask;
            back.warmstart(tangents1, im1, im2, solver_vel1, solver_vel2);
            tangent_part.impulse *= one - mask;
            tangent_part.impulse_accumulator *= one - mask;
            let mut back = *twist_part;
            back.impulse = -(twist_part.impulse + twist_part.impulse_accumulator) * mask;
            back.warmstart(dir1, ii1, ii2, solver_vel1, solver_vel2);
            twist_part.impulse *= one - mask;
            twist_part.impulse_accumulator *= one - mask;
        }

        let speed = |part: &ContactConstraintNormalPartSlim<SimdReal>,
                     vel1: &SolverVel<SimdReal>,
                     vel2: &SolverVel<SimdReal>| {
            dir1.gdot(vel1.linear) + part.torque_dir1.gdot(vel1.angular) - dir1.gdot(vel2.linear)
                + part.torque_dir2.gdot(vel2.angular)
        };
        let dirs = [*dir1, *tangents1[0], *tangents1[1]];
        // The lever arms of a corner for the normal and for the two directions of friction.
        let arms = |normal: <SimdReal as ScalarType>::AngVector, height: SimdReal| {
            [
                normal,
                dirs[2] * height - dirs[0] * normal.gdot(dirs[1]),
                dirs[1] * -height - dirs[0] * normal.gdot(dirs[2]),
            ]
        };

        let mut gaps = [never; MAX_MANIFOLD_POINTS];
        for ((gap, part), toc) in gaps.iter_mut().zip(parts.iter()).zip(tocs) {
            let approach = (-speed(part, solver_vel1, solver_vel2)).simd_max(tiny);
            *gap = if again {
                zero.select(part.total_impulse().simd_gt(zero), never)
            } else {
                (toc * approach).select(part.r.simd_gt(zero), never)
            };
        }
        let mut left = step_dt;
        let mut first = zero;
        let mut known_heights = None;
        // One for the corners that have hit, and how the bodies have turned since the first hit.
        let mut hit = gaps.map(|gap| if again { one.select(gap.simd_le(zero), zero) } else { zero });
        let mut last = [zero; MAX_MANIFOLD_POINTS];
        let mut turned1 = <SimdReal as ScalarType>::AngVector::default();
        let mut turned2 = <SimdReal as ScalarType>::AngVector::default();
        let depth = SimdReal::splat(IMPACT_DEPTH);
        let mut colliding = lanes;
        for round in 0..IMPACT_ROUNDS {
            let mut next = never;
            let mut others = never;
            let leaves = if again {
                still
            } else {
                (first * SimdReal::splat(IMPACT_LEAVES_SHARE)).simd_max(SimdReal::splat(IMPACT_LEAVES))
            };
            let mut speeds = [zero; MAX_MANIFOLD_POINTS];
            let mut times = [never; MAX_MANIFOLD_POINTS];
            // Of the corners that have hit, only the slowest one can push again, and not twice in a row.
            let mut slowest = never;
            for (k, part) in parts.iter().enumerate() {
                speeds[k] = speed(part, solver_vel1, solver_vel2);
                slowest = slowest.simd_min(speeds[k].select(hit[k].simd_gt(zero), never));
            }
            for (k, part) in parts.iter().enumerate() {
                let has_hit = hit[k].simd_gt(zero);
                // After the first hit, a corner goes in a little before it hits.
                let sinks = if round > 0 && !again { depth } else { zero };
                let falls = -speeds[k].simd_min(still);
                let arrives = ((gaps[k] + sinks) / falls)
                    .select(
                        speeds[k].simd_lt(still)
                            & gaps[k].simd_le(left * falls)
                            & sinks.simd_le(falls * SimdReal::splat(IMPACT_SINKS)),
                        never,
                    );
                let pushes = speeds[k].simd_lt(leaves) & speeds[k].simd_le(slowest) & last[k].simd_le(zero);
                times[k] = zero
                    .select(pushes, never)
                    .select(has_hit, arrives)
                    .select(part.r.simd_gt(zero), never);
                next = next.simd_min(times[k]);
                others = others.simd_min(never.select(has_hit, times[k]));
            }
            // A body that has hit with a single corner is done. When that corner is right under its
            // center, it leaves faster than from the first of several corners.
            let has_hit = hit.iter().fold(zero, |any, hit| any.simd_max(*hit)).simd_gt(zero);
            let single = colliding & has_hit & others.simd_ge(never);
            let single = if round == 1 && !again { single } else { single & !single };
            if single.any() {
                for (time, hit) in times.iter_mut().zip(hit) {
                    *time = zero.select(single & hit.simd_gt(zero), *time);
                }
                next = zero.select(single, next);
            }
            let hits = colliding & next.simd_lt(never);
            if !hits.any() {
                break;
            }
            let heights = *known_heights.get_or_insert_with(&heights);
            left = (left - next.select(hits, zero)).simd_max(zero);
            let soon = next + SimdReal::splat(IMPACT_SAME_TIME);
            if round == 0 {
                // Of the corners that touch first, the one at the front of the lighter body hits.
                let slide = [0, 1].map(|i| {
                    tangents1[i].gdot(solver_vel1.linear - solver_vel2.linear)
                        + tangent_part.torque_dir1[i].gdot(solver_vel1.angular)
                        + tangent_part.torque_dir2[i].gdot(solver_vel2.angular)
                });
                let lighter1 =
                    dir1.gdot(dir1.component_mul(im1)).simd_ge(dir1.gdot(dir1.component_mul(im2)));
                let along = |arm: <SimdReal as ScalarType>::AngVector| {
                    slide[1] * arm.gdot(*tangents1[0]) - slide[0] * arm.gdot(*tangents1[1])
                };
                let mut front = -never;
                let mut places = [-never; MAX_MANIFOLD_POINTS];
                for (k, part) in parts.iter().enumerate() {
                    places[k] = along(part.torque_dir1)
                        .select(lighter1, along(part.torque_dir2))
                        .select(times[k].simd_le(soon), -never);
                    front = front.simd_max(places[k]);
                }
                for k in 0..num {
                    let behind = places[k].simd_lt(front - tiny);
                    times[k] = never.select(behind, times[k]);
                }
            }
            // The corner that hits goes in fast: after a first corner it is the opposite one. Any
            // other order pushes a body that lands flat aside.
            let mut fastest = never;
            for (time, speed) in times.iter().zip(speeds) {
                fastest = fastest.simd_min(speed.select(time.simd_le(soon), never));
            }
            let fast = (fastest * SimdReal::splat(IMPACT_AS_FAST)).simd_max(fastest);
            let mut chosen = [zero; MAX_MANIFOLD_POINTS];
            let mut free = one.select(hits, zero);
            let mut normal1 = <SimdReal as ScalarType>::AngVector::default();
            let mut normal2 = <SimdReal as ScalarType>::AngVector::default();
            let mut height = [zero; 2];
            for (k, part) in parts.iter().enumerate() {
                gaps[k] = (gaps[k] + speeds[k] * next).simd_max(zero).select(hits, gaps[k]);
                chosen[k] = free.select(times[k].simd_le(soon) & speeds[k].simd_le(fast), zero);
                free -= chosen[k];
                hit[k] = hit[k].simd_max(chosen[k]);
                normal1 += part.torque_dir1 * chosen[k];
                normal2 += part.torque_dir2 * chosen[k];
                height[0] += heights[k][0] * chosen[k];
                height[1] += heights[k][1] * chosen[k];
            }
            if round > 0 && !again {
                // The bodies turn until the corner is deep enough to hit, which brings it closer to
                // the center of a high body.
                let turns = next.select(hits, zero);
                turned1 += solver_vel1.angular * turns;
                turned2 += solver_vel2.angular * turns;
                let turn = |normal: &mut <SimdReal as ScalarType>::AngVector,
                            height: &mut SimdReal,
                            turned: <SimdReal as ScalarType>::AngVector| {
                    let lever = dir1.gcross(*normal) + *dir1 * *height;
                    let lever = lever + turned.gcross(lever);
                    *normal = lever.gcross(*dir1);
                    *height = lever.gdot(*dir1);
                };
                turn(&mut normal1, &mut height[0], turned1);
                turn(&mut normal2, &mut height[1], turned2);
            }
            last = chosen;
            let arms1 = arms(normal1, height[0]);
            let arms2 = arms(normal2, height[1]);
            let turns1 = arms1.map(|arm| ii1.transform_vector(arm));
            let turns2 = arms2.map(|arm| ii2.transform_vector(arm));
            let vel: [SimdReal; 3] = core::array::from_fn(|i| {
                dirs[i].gdot(solver_vel1.linear) + arms1[i].gdot(solver_vel1.angular)
                    - dirs[i].gdot(solver_vel2.linear)
                    + arms2[i].gdot(solver_vel2.angular)
            });
            // The change of speed in one direction for an impulse in another.
            let gain = |i: usize, j: usize| {
                dirs[i].gdot(dirs[j].component_mul(im1) + dirs[j].component_mul(im2))
                    + arms1[i].gdot(turns1[j])
                    + arms2[i].gdot(turns2[j])
            };
            let gains: [[SimdReal; 3]; 3] =
                core::array::from_fn(|i| core::array::from_fn(|j| gain(i, j)));
            // The speed that the corner leaves with. Nothing is added for a material that loses no
            // speed, or a box of it would bounce higher each time.
            let back = -vel[0].simd_min(zero) * corner_restitution;
            let (target, friction) = if again {
                (back, self.limit)
            } else if round == 0 {
                first = -vel[0];
                (back, self.limit)
            } else {
                let added = SimdReal::splat(IMPACT_NEXT_SPEED)
                    + first
                        * SimdReal::splat(IMPACT_NEXT_BOUNCE + IMPACT_ADDED_BOUNCE * (round - 1) as Real);
                let friction = self.limit * SimdReal::splat(IMPACT_NEXT_FRICTION);
                // The body has turned instead, unless the corner is right under its center.
                let straight = dir1.gdot(dir1.component_mul(im1) + dir1.component_mul(im2));
                let central = straight.simd_ge(gains[0][0] * SimdReal::splat(IMPACT_CENTRAL));
                let single_target = vel[0].simd_max((first * restitution).select(central, vel[0]));
                (
                    single_target.select(single, back + added * (one - corner_restitution)),
                    self.limit.select(single, friction),
                )
            };
            // The push comes in small pieces, each against the speed that the corner has by then,
            // and friction holds it as much as the material can. So a corner that starts to go
            // aside because the body turns is held too.
            let piece = (target - vel[0]) * SimdReal::splat(1.0 / IMPACT_PIECES as Real);
            let mut vel = vel;
            let mut impulse = [zero; 3];
            for _ in 0..IMPACT_PIECES {
                let slip = (vel[1] * vel[1] + vel[2] * vel[2]).simd_sqrt();
                let share =
                    friction.simd_min(slip / vel[0].simd_abs().simd_max(tiny)) / slip.simd_max(tiny);
                let along = [one, -vel[1] * share, -vel[2] * share];
                let changes =
                    gains.map(|gain| gain[0] + gain[1] * along[1] + gain[2] * along[2]);
                // On a thin edge friction can push the corner in as fast as the normal pushes it out.
                let push = piece / changes[0].simd_max(gains[0][0] * SimdReal::splat(0.3));
                for i in 0..3 {
                    impulse[i] += along[i] * push;
                    vel[i] += changes[i] * push;
                }
            }
            let impulse = impulse.map(|part| part.select(hits, zero));
            for i in 0..3 {
                solver_vel1.linear += dirs[i].component_mul(im1) * impulse[i];
                solver_vel1.angular += turns1[i] * impulse[i];
                solver_vel2.linear -= dirs[i].component_mul(im2) * impulse[i];
                solver_vel2.angular += turns2[i] * impulse[i];
            }
            for (part, chosen) in parts.iter_mut().zip(chosen) {
                part.impulse += impulse[0] * chosen;
            }
            tangent_part.impulse[0] += impulse[1];
            tangent_part.impulse[1] += impulse[2];
            colliding = colliding & !single;
        }

        // What still touches must not go in.
        for _ in 0..2 {
            let mut goes_in = false;
            for (k, part) in parts.iter_mut().enumerate() {
                let holds = lanes & gaps[k].simd_le(SimdReal::splat(super::RESTITUTION_TOUCH_DIST));
                let impulse = (-part.r * speed(part, solver_vel1, solver_vel2))
                    .simd_max(zero)
                    .select(holds, zero);
                if impulse.simd_gt(zero).any() {
                    let mut push = *part;
                    push.impulse = impulse;
                    push.warmstart(dir1, im1, im2, solver_vel1, solver_vel2);
                    part.impulse += impulse;
                    goes_in = true;
                }
            }
            if !goes_in {
                break;
            }
        }

        // What was solved for the whole step must not start the next one.
        for part in parts.iter_mut() {
            part.impulse_accumulator += part.impulse * mask;
            part.impulse *= one - mask;
        }
        tangent_part.impulse_accumulator += tangent_part.impulse * mask;
        tangent_part.impulse *= one - mask;
    }

    pub fn warmstart(&mut self, bodies: &mut SolverBodies) {
        let mut solver_vel1 = bodies.gather_vels(self.solver_vel1);
        let mut solver_vel2 = bodies.gather_vels(self.solver_vel2);

        let normal_parts = &mut self.normal_part[..self.num_contacts as usize];

        /*
         * Warmstart restitution.
         */
        for normal_part in normal_parts.iter_mut() {
            normal_part.warmstart(
                &self.dir1,
                &self.im1,
                &self.im2,
                &mut solver_vel1,
                &mut solver_vel2,
            );
        }

        /*
         * Warmstart friction.
         */
        let tangents1 = [&self.tangent1, &self.dir1.gcross(self.tangent1)];

        self.tangent_part.warmstart(
            tangents1,
            &self.im1,
            &self.im2,
            &mut solver_vel1,
            &mut solver_vel2,
        );
        // NOTE: if there is only 1 contact, the twist part has no effect (its
        //       effective mass isn't even initialized by the builder).
        if self.num_contacts > 1 {
            self.twist_part.warmstart(
                &self.dir1,
                &self.ii1,
                &self.ii2,
                &mut solver_vel1,
                &mut solver_vel2,
            );
        }

        bodies.scatter_vels(self.solver_vel1, solver_vel1);
        bodies.scatter_vels(self.solver_vel2, solver_vel2);
    }

    pub fn solve(
        &mut self,
        bodies: &mut SolverBodies,
        solve_restitution: bool,
        solve_friction: bool,
    ) {
        let mut solver_vel1 = bodies.gather_vels(self.solver_vel1);
        let mut solver_vel2 = bodies.gather_vels(self.solver_vel2);

        let normal_parts = &mut self.normal_part[..self.num_contacts as usize];

        /*
         * Solve restitution.
         */
        if solve_restitution {
            #[cfg(feature = "block-solver")]
            {
                for normal_part in normal_parts.chunks_exact_mut(2) {
                    let [normal_part_a, normal_part_b] = normal_part else {
                        unreachable!()
                    };
                    ContactConstraintNormalPartSlim::solve_pair(
                        normal_part_a,
                        normal_part_b,
                        &self.dir1,
                        &self.im1,
                        &self.im2,
                        &mut solver_vel1,
                        &mut solver_vel2,
                    );
                }
                if normal_parts.len() % 2 == 1 {
                    let normal_part = normal_parts.last_mut().unwrap();
                    normal_part.solve(
                        &self.dir1,
                        &self.im1,
                        &self.im2,
                        &mut solver_vel1,
                        &mut solver_vel2,
                    );
                }
            }
            #[cfg(not(feature = "block-solver"))]
            if normal_parts.len() > 1 {
                let mut rhs = [SimdReal::zero(); MAX_MANIFOLD_POINTS];
                for (rhs, part) in rhs.iter_mut().zip(normal_parts.iter()) {
                    *rhs = part.rhs;
                }
                solve_face(
                    normal_parts,
                    rhs,
                    SimdReal::zero().simd_ge(SimdReal::zero()),
                    &self.dir1,
                    &self.im1,
                    &self.im2,
                    &mut solver_vel1,
                    &mut solver_vel2,
                );
            }
            #[cfg(not(feature = "block-solver"))]
            for normal_part in normal_parts.iter_mut() {
                normal_part.solve(
                    &self.dir1,
                    &self.im1,
                    &self.im2,
                    &mut solver_vel1,
                    &mut solver_vel2,
                );
            }
        }

        /*
         * Solve friction.
         */
        if solve_friction {
            let tangents1 = [&self.tangent1, &self.dir1.gcross(self.tangent1)];

            let mut tangent_limit = SimdReal::zero();
            let mut twist_limit = SimdReal::zero();
            for (normal_part, dist) in normal_parts.iter().zip(self.twist_dists.iter()) {
                tangent_limit += normal_part.impulse;
                // The twist limit is computed as the sum of impulses multiplied by the
                // lever-arm length relative to the friction center. The rational is that
                // the further the point is from the friction center, the stronger angular
                // resistance it can offer.
                twist_limit += normal_part.impulse * *dist;
            }

            // Multiply by the friction coefficient.
            tangent_limit *= self.limit;
            twist_limit *= self.limit;

            // Twist first, then central friction: the twist solve changes the
            // angular velocities the central-friction constraint reads at its lever arms.
            // NOTE: if there is only 1 contact, the twist part has no effect.
            if self.num_contacts > 1 {
                self.twist_part.solve(
                    &self.dir1,
                    &self.ii1,
                    &self.ii2,
                    twist_limit,
                    &mut solver_vel1,
                    &mut solver_vel2,
                );
            }

            self.tangent_part.solve(
                tangents1,
                &self.im1,
                &self.im2,
                tangent_limit,
                &mut solver_vel1,
                &mut solver_vel2,
            );
        }

        bodies.scatter_vels(self.solver_vel1, solver_vel1);
        bodies.scatter_vels(self.solver_vel2, solver_vel2);
    }

    pub fn writeback_impulses(&self, manifolds_all: &ManifoldStore) {
        // The stored impulses are serialized state: canonicalize signed zeros (see
        // `utils::canonicalize_zero`) so snapshots stay cross-platform deterministic.
        let warmstart_tangent_impulses = utils::canonicalize_zero(self.tangent_part.impulse);
        // World-space friction impulse (see `ContactData::warmstart_tangent_world`).
        let tangent2 = self.dir1.gcross(self.tangent1);
        let warmstart_tangent_world = utils::canonicalize_zero(
            self.tangent1 * warmstart_tangent_impulses.x + tangent2 * warmstart_tangent_impulses.y,
        );
        let (wx, wy, wz): ([Real; SIMD_WIDTH], [Real; SIMD_WIDTH], [Real; SIMD_WIDTH]) = (
            warmstart_tangent_world.x.into(),
            warmstart_tangent_world.y.into(),
            warmstart_tangent_world.z.into(),
        );
        let warmstart_twist_impulses: [_; SIMD_WIDTH] =
            utils::canonicalize_zero(self.twist_part.impulse).into();

        for k in 0..self.num_contacts as usize {
            let warmstart_impulses: [_; SIMD_WIDTH] =
                utils::canonicalize_zero(self.normal_part[k].impulse).into();
            let impulses: [_; SIMD_WIDTH] =
                utils::canonicalize_zero(self.normal_part[k].total_impulse()).into();

            for ii in 0..SIMD_WIDTH {
                let contact_id = self.manifold_contact_id[k][ii];
                // `u8::MAX` = inactive slot (this lane's manifold has fewer
                // than `k + 1` active contacts).
                if !self.manifold_id[ii].is_padding() && contact_id != u8::MAX {
                    // SAFETY: each (edge, ordinal) lane belongs to exactly one
                    //         constraint chunk; no other live reference exists.
                    let manifold = unsafe { manifolds_all.get_mut(self.manifold_id[ii]) };
                    let active_contact = &mut manifold.points[contact_id as usize];
                    active_contact.data.warmstart_impulse = warmstart_impulses[ii];
                    active_contact.data.impulse = impulses[ii];
                    active_contact.data.warmstart_tangent_impulse =
                        warmstart_tangent_impulses.extract(ii);
                    {
                        active_contact.data.warmstart_tangent_world =
                            crate::math::Vector::new(wx[ii], wy[ii], wz[ii]);
                    }
                    {
                        active_contact.data.warmstart_twist_impulse = warmstart_twist_impulses[ii];
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::geometry::SolverContact;
    use crate::math::Vector;
    use parry::shape::PackedFeatureId;

    fn vect(x: Real, y: Real) -> Vector {
        Vector::new(x, y, 0.3 * x - 0.1 * y)
    }

    /// See the coulomb kernel's twin: a world-attached manifold with `n`
    /// distinct contacts and non-trivial warm-start data.
    fn test_manifold(n: usize, seed: Real) -> ContactManifold {
        let mut m = ContactManifold::new();
        m.data.normal = Vector::new(0.0, 1.0, 0.0);
        m.data.friction = 0.7;
        m.data.restitution = 0.0;
        m.data.relative_dominance = 0;
        m.data.solver_body_ids = [u32::MAX; 2];
        for k in 0..n {
            let kf = k as Real;
            let mut pt = parry::query::TrackedContact::<crate::geometry::ContactData>::new(
                vect(seed + kf, 0.5),
                vect(seed + kf, -0.5),
                PackedFeatureId::face(k as u32),
                PackedFeatureId::face(k as u32),
                -0.01,
            );
            pt.data.warmstart_impulse = seed + kf + 0.25;
            pt.data.warmstart_tangent_impulse[0] = seed - kf * 0.5;
            pt.data.warmstart_tangent_impulse[1] = seed * 0.5 + kf;
            pt.data.warmstart_twist_impulse = seed * 0.25 + kf;
            pt.data.impulse = 1.0;
            m.points.push(pt);
            m.data.solver_contacts.push(SolverContact {
                anchor1: vect(0.3 * kf + seed, 0.5),
                anchor2: vect(0.3 * kf + seed, -0.5),
                dist: -0.01,
                tangent_velocity: vect(0.0, 0.0) * 0.0,
                contact_id: [k as crate::geometry::ContactId],
                padding: [0.0],
            });
        }
        m
    }

    fn generate_chunk(
        manifolds: [&ContactManifold; SIMD_WIDTH],
    ) -> ContactWithTwistFriction<SimdReal> {
        let bodies = RigidBodySet::new();
        let solver_bodies = SolverBodies::default();
        let mut builder: ContactWithTwistFrictionBuilder<SimdReal> = unsafe { core::mem::zeroed() };
        let mut constraint: ContactWithTwistFriction<SimdReal> = unsafe { core::mem::zeroed() };
        let ids: [ContactRef; SIMD_WIDTH] = core::array::from_fn(|ii| ContactRef {
            edge: ii as u32,
            manifold: 0,
        });
        ContactWithTwistFrictionBuilder::generate(
            ids,
            manifolds,
            &bodies,
            &solver_bodies,
            1.0 / 66.0,
            &mut builder,
            &mut constraint,
        );
        constraint
    }

    /// Mixed-count masking property for the twist kernel: active slots match the uniform
    /// reference lanes bit-exactly (including the count-weighted friction-center aggregates),
    /// inactive slots hold the neutral fill, single-point lanes have no twist warm-start.
    #[test]
    fn mixed_count_generate_matches_uniform_lanes_and_neutral_fill() {
        if SIMD_WIDTH < 2 {
            return;
        }
        let m_full = test_manifold(MAX_MANIFOLD_POINTS, 1.0);
        let m_one = test_manifold(1, 2.0);
        let mixed: [&ContactManifold; SIMD_WIDTH] =
            core::array::from_fn(|ii| if ii % 2 == 0 { &m_full } else { &m_one });
        let cm = generate_chunk(mixed);
        let cf = generate_chunk([&m_full; SIMD_WIDTH]);
        let co = generate_chunk([&m_one; SIMD_WIDTH]);

        assert_eq!(cm.num_contacts as usize, MAX_MANIFOLD_POINTS);

        for ii in 0..SIMD_WIDTH {
            let (uni, count) = if ii % 2 == 0 {
                (&cf, MAX_MANIFOLD_POINTS)
            } else {
                (&co, 1)
            };
            for k in 0..MAX_MANIFOLD_POINTS {
                let np = &cm.normal_part[k];
                if k < count {
                    let unp = &uni.normal_part[k];
                    assert_eq!(np.r.extract(ii), unp.r.extract(ii));
                    assert_eq!(np.impulse.extract(ii), unp.impulse.extract(ii));
                    assert_eq!(
                        cm.manifold_contact_id[k][ii],
                        uni.manifold_contact_id[k][ii]
                    );
                } else {
                    assert_eq!(cm.manifold_contact_id[k][ii], u8::MAX);
                    assert_eq!(np.r.extract(ii), 0.0);
                    assert_eq!(np.impulse.extract(ii), 0.0);
                    assert_eq!(cm.twist_dists[k].extract(ii), 0.0);
                }
            }

            // The count-weighted aggregates (friction center → tangent lever
            // arms, averaged warm-starts) must not see the duplicated gathers.
            for j in 0..2 {
                assert_eq!(
                    cm.tangent_part.impulse[j].extract(ii),
                    uni.tangent_part.impulse[j].extract(ii)
                );
            }
            assert_eq!(
                cm.tangent_part.dp1.x.extract(ii),
                uni.tangent_part.dp1.x.extract(ii)
            );
            assert_eq!(
                cm.tangent_part.dp1.y.extract(ii),
                uni.tangent_part.dp1.y.extract(ii)
            );
            assert_eq!(
                cm.tangent_part.dp1.z.extract(ii),
                uni.tangent_part.dp1.z.extract(ii)
            );

            if count < 2 {
                // Single-point lanes: no twist lever arm, no twist warm-start.
                assert_eq!(cm.twist_part.impulse.extract(ii), 0.0);
            } else {
                assert_eq!(
                    cm.twist_part.impulse.extract(ii),
                    uni.twist_part.impulse.extract(ii)
                );
                for k in 0..count {
                    assert_eq!(
                        cm.twist_dists[k].extract(ii),
                        uni.twist_dists[k].extract(ii)
                    );
                }
            }
        }
    }
}
