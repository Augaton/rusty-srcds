//! Plays with a world at random, with absurd numbers among the others: it must neither panic nor lose a body.
//! CHAOS=<first seed>:<number of seeds> plays more of them than the test suite does.
use physics::{BodyId, BodyParams, CollisionShape, ConstraintId, ConstraintParams, Material, MotionType, PhysWorld, RagdollJoint, ShadowParams, SpringParams};

const DT: f32 = 1.0 / 66.0;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn within(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
    /// A number between two others, or an absurd one from time to time.
    fn num(&mut self, lo: f32, hi: f32) -> f32 {
        const ODD: [f32; 12] = [0.0, -1.0, 1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1e30, -1e30, 1e-30, f32::MAX, 65536.0, -0.0];
        if self.below(40) == 0 { ODD[self.below(ODD.len())] } else { self.within(lo, hi) }
    }
    fn vec(&mut self, r: f32) -> [f32; 3] {
        [self.num(-r, r), self.num(-r, r), self.num(-r, r)]
    }
    fn yes(&mut self) -> bool {
        self.below(2) == 0
    }
}

fn play(seed: u64, steps: usize) {
    let mut r = Rng(seed);
    // One world in two packs its bodies in one another.
    let spread = if seed % 2 == 0 { 300.0 } else { 15.0 };
    let mut w = PhysWorld::new();
    w.add_static(&CollisionShape::cuboid([-2000.0, -2000.0, -40.0], [2000.0, 2000.0, 0.0]), [0.0; 3], [0.0; 3], 0);
    let mut bodies: Vec<BodyId> = vec![w.world_body()];
    let mut joints: Vec<ConstraintId> = Vec::new();
    for _ in 0..steps {
        for _ in 0..r.below(12) {
            let b = bodies[r.below(bodies.len())];
            let o = bodies[r.below(bodies.len())];
            let limits = ConstraintParams { force_limit: if r.below(3) == 0 { r.num(0.0, 5000.0) } else { 0.0 }, torque_limit: if r.below(4) == 0 { r.num(0.0, 5000.0) } else { 0.0 }, nocollide: r.yes(), grouped: r.yes(), user_data: 1 };
            match r.below(40) {
                0..=7 if bodies.len() < 60 => {
                    let half = [r.within(1.0, 40.0), r.within(1.0, 40.0), r.within(1.0, 40.0)];
                    let shape = if r.below(4) == 0 { CollisionShape::sphere(half[0]) } else { CollisionShape::cuboid(half.map(|v| -v), half) };
                    let motion = [MotionType::Dynamic, MotionType::Dynamic, MotionType::Dynamic, MotionType::Kinematic, MotionType::Static][r.below(5)];
                    let params = BodyParams { mass: r.num(0.1, 500.0), inertia_scale: r.num(0.1, 3.0), damping: r.num(0.0, 1.0), rot_damping: r.num(0.0, 1.0), ..Default::default() };
                    bodies.extend(w.add_body_with(&shape, motion, &params, [r.num(-spread, spread), r.num(-spread, spread), r.num(0.0, spread.min(200.0))], r.vec(180.0), r.below(4) as u32 + 1));
                }
                8 if bodies.len() > 1 => {
                    let i = 1 + r.below(bodies.len() - 1);
                    w.remove_body(bodies.swap_remove(i));
                }
                9 | 10 => w.enable_motion(b, r.yes()),
                11 => w.set_motion_type(b, [MotionType::Dynamic, MotionType::Kinematic, MotionType::Static][r.below(3)]),
                12 => w.enable_collisions(b, r.yes()),
                13 => w.set_velocity(b, r.vec(2000.0)),
                14 => w.set_angular_velocity(b, r.vec(3000.0)),
                15 => w.set_pos_ang(b, r.vec(300.0), r.vec(180.0)),
                16 => w.set_mass(b, r.num(0.1, 5000.0)),
                17 => w.set_inertia(b, r.vec(100.0)),
                18 => w.sleep(b),
                19 => w.wake(b),
                20 => w.apply_force_offset(b, r.vec(90000.0), r.vec(300.0)),
                21 => w.set_damping(b, r.num(0.0, 10.0), r.num(0.0, 10.0)),
                22 => w.set_material(b, Material { friction: r.num(0.0, 1.0), elasticity: r.num(0.0, 1.0) }),
                23 => w.enable_gravity(b, r.yes()),
                24 => w.set_buoyancy_ratio(b, r.num(0.0, 1.0)),
                25 => joints.extend(w.add_weld(b, o, limits)),
                26 => joints.extend(w.add_pulley(b, o, r.vec(20.0), r.vec(20.0), [r.vec(300.0), r.vec(300.0)], r.num(0.0, 4.0), r.num(0.0, 600.0), limits)),
                27 => joints.extend(w.add_ballsocket(b, o, r.vec(20.0), r.vec(20.0), limits)),
                28 => joints.extend(w.add_rope(b, o, r.vec(20.0), r.vec(20.0), r.num(0.0, 300.0), r.yes(), limits)),
                29 => {
                    let spring = SpringParams { rest_length: r.num(0.0, 200.0), stiffness: r.num(0.0, 5000.0), damping: r.num(0.0, 50.0), relative_damping: r.num(0.0, 5.0), stretch_only: r.yes() };
                    joints.extend(w.add_spring(b, o, r.vec(20.0), r.vec(20.0), spring, limits));
                }
                30 => joints.extend(w.add_hinge(b, o, r.vec(200.0), r.vec(1.0), limits)),
                31 => joints.extend(w.add_slider(b, o, r.vec(200.0), r.vec(200.0), limits)),
                32 => {
                    let (min_deg, max_deg) = (r.vec(90.0), r.vec(90.0));
                    joints.extend(w.add_ragdoll_joint(RagdollJoint { child: b, parent: o, parent_frame_pos: r.vec(20.0), parent_frame_quat: [r.num(-1.0, 1.0), 0.0, 0.0, 1.0], min_deg, max_deg, friction: r.vec(5.0), user_data: 1 }));
                }
                33 if !joints.is_empty() => {
                    let i = r.below(joints.len());
                    w.remove_constraint(joints.swap_remove(i));
                }
                34 => {
                    let p = ShadowParams { pos: r.vec(300.0), ang: r.vec(180.0), time_to_arrive: r.num(0.0, 1.0), max_speed: r.num(0.0, 4000.0), max_damp_speed: r.num(0.0, 4000.0), max_angular: r.num(0.0, 4000.0), max_damp_angular: r.num(0.0, 4000.0), damp_factor: r.num(0.0, 1.0), teleport_distance: r.num(0.0, 500.0) };
                    w.set_shadow(b, p);
                }
                35 => w.clear_shadow(b),
                36 => w.add_nocollide(b, o),
                37 => w.shadow_control(b, r.vec(300.0), r.vec(180.0), r.num(0.0, 0.1), r.num(0.0, 1000.0), r.num(0.0, 1000.0)),
                38 => w.set_collision_group(b, r.below(22) as i32),
                _ => w.set_gravity(r.vec(600.0)),
            }
        }
        let dt = if r.below(50) == 0 { r.within(0.0, 0.1) } else { DT }; // the server gives no longer step
        let begun = std::time::Instant::now();
        w.step(dt);
        let took = begun.elapsed().as_secs_f32();
        assert!(cfg!(debug_assertions) || took < 2.0, "a step of {dt} s with {} bodies took {took} s", bodies.len());
        for b in &bodies {
            let p = w.get_pos(*b).expect("a body is lost");
            assert!(p.iter().all(|v| v.is_finite()), "a body is at {p:?}");
        }
        w.raycast([0.0, 0.0, 500.0], r.vec(500.0), &[]);
    }
}

#[test]
fn a_world_survives_random_play() {
    // Without optimisation, one seed takes up to 15 s.
    let seeds = if cfg!(debug_assertions) { 2 } else { 12 };
    let (first, count) = std::env::var("CHAOS").ok().and_then(|v| v.split_once(':').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)))).unwrap_or((1u64, seeds));
    let mut failed = Vec::new();
    for seed in first..first + count {
        if std::panic::catch_unwind(|| play(seed, 300)).is_err() {
            failed.push(seed);
        }
    }
    assert!(failed.is_empty(), "{} of {count} seeds failed: {:?}", failed.len(), &failed[..failed.len().min(20)]);
}
