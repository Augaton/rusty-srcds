//! Corpses: real ragdolls of the game that fall on the ground. They need the game files (GMOD_DIR).
use std::path::PathBuf;

use physics::{BodyId, BodyParams, CollisionShape, MotionType, PhyFile, PhysWorld, RagdollJoint, SurfaceProps};

const DT: f32 = 1.0 / 66.0;
type Mat34 = [[f32; 4]; 3];

fn fs() -> Option<vfs::Vfs> {
    let base = PathBuf::from(std::env::var("GMOD_DIR").unwrap_or_else(|_| "garrysmod".into()));
    if !base.is_dir() {
        return None;
    }
    let fs = vfs::Vfs::new();
    vfs::GameLayout { base }.mount_standard(&fs);
    Some(fs)
}

fn invert(m: &Mat34) -> Mat34 {
    let mut o = [[0.0f32; 4]; 3];
    for i in 0..3 {
        for j in 0..3 {
            o[i][j] = m[j][i];
        }
    }
    for i in 0..3 {
        o[i][3] = -(o[i][0] * m[0][3] + o[i][1] * m[1][3] + o[i][2] * m[2][3]);
    }
    o
}

fn quat(m: &Mat34) -> [f32; 4] {
    let (m00, m11, m22) = (m[0][0], m[1][1], m[2][2]);
    let q = if m00 + m11 + m22 > 0.0 {
        let s = (m00 + m11 + m22 + 1.0).sqrt() * 2.0;
        [(m[2][1] - m[1][2]) / s, (m[0][2] - m[2][0]) / s, (m[1][0] - m[0][1]) / s, 0.25 * s]
    } else if m00 > m11 && m00 > m22 {
        let s = (1.0 + m00 - m11 - m22).sqrt() * 2.0;
        [0.25 * s, (m[0][1] + m[1][0]) / s, (m[0][2] + m[2][0]) / s, (m[2][1] - m[1][2]) / s]
    } else if m11 > m22 {
        let s = (1.0 + m11 - m00 - m22).sqrt() * 2.0;
        [(m[0][1] + m[1][0]) / s, 0.25 * s, (m[1][2] + m[2][1]) / s, (m[0][2] - m[2][0]) / s]
    } else {
        let s = (1.0 + m22 - m00 - m11).sqrt() * 2.0;
        [(m[0][2] + m[2][0]) / s, (m[1][2] + m[2][1]) / s, 0.25 * s, (m[1][0] - m[0][1]) / s]
    };
    let l = q.iter().map(|v| v * v).sum::<f32>().sqrt();
    q.map(|v| v / l)
}

struct Doll {
    phy: PhyFile,
    mdl: mdl::Model,
    pose: Vec<Mat34>,
}

impl Doll {
    fn load(fs: &vfs::Vfs, model: &str) -> Option<Doll> {
        let phy = PhyFile::parse(&fs.read(&model.replace(".mdl", ".phy"), vfs::PathId::Game)?).ok()?;
        let data = fs.read(model, vfs::PathId::Game)?;
        let mdl = mdl::parse(&data)?;
        let local = if mdl::anim::sequence_count(&data) > 0 { mdl::anim::sequence_pose(&data, 0, 0)? } else { mdl::anim::bone_defaults(&data).iter().map(|b| (b.pos, b.quat)).collect() };
        let pose = mdl::anim::pose_to_model(&data, &local);
        Some(Doll { phy, mdl, pose })
    }

    /// As the server does in `phys_create_ragdoll`.
    fn spawn(&self, w: &mut PhysWorld, at: [f32; 3], yaw: f32, id: u32) -> Vec<BodyId> {
        let (s, c) = yaw.to_radians().sin_cos();
        let ent: Mat34 = [[c, -s, 0.0, at[0]], [s, c, 0.0, at[1]], [0.0, 0.0, 1.0, at[2]]];
        let n = self.phy.solids.len();
        let (mut bodies, mut bones) = (Vec::new(), Vec::new());
        for (i, solid) in self.phy.solids.iter().enumerate() {
            let p = self.phy.solid_params(i).unwrap();
            let bone = self.mdl.bones.iter().position(|b| b.name.eq_ignore_ascii_case(&p.name)).unwrap();
            let m = mdl::anim::concat(&ent, &self.pose[bone]);
            let mut bp = BodyParams { mass: p.mass.max(0.001), damping: p.damping, rot_damping: p.rotdamping, inertia_scale: if p.inertia > 0.0 { p.inertia } else { 1.0 }, rot_inertia_limit: p.rot_inertia_limit, drag: p.drag, ..Default::default() };
            bp.surface = w.surfaces().index_of(&p.surfaceprop);
            bp.mass_center = p.mass_center_override.or(Some(solid.mass_center));
            if solid.rotation_inertia.iter().all(|v| *v > 0.0) {
                bp.unit_inertia = Some(solid.rotation_inertia);
            }
            if solid.drag_axis_areas.iter().all(|v| *v > 0.0 && *v <= 1.5) {
                bp.ortho_areas = solid.drag_axis_areas;
            }
            let pos = [m[0][3], m[1][3], m[2][3]];
            let b = w.add_body_with(&CollisionShape::from_phy_solid(solid), MotionType::Dynamic, &bp, pos, [0.0; 3], id).unwrap();
            w.set_pos_quat(b, pos, quat(&m));
            bodies.push(b);
            bones.push(bone);
        }
        for rc in &self.phy.ragdoll_constraints {
            let (pa, ch) = (rc.parent as usize, rc.child as usize);
            let ptb = |b: usize| {
                let p = &self.mdl.bones[bones[b]].pose_to_bone;
                [[p[0], p[1], p[2], p[3]], [p[4], p[5], p[6], p[7]], [p[8], p[9], p[10], p[11]]]
            };
            let c2a = mdl::anim::concat(&ptb(pa), &invert(&ptb(ch)));
            w.add_ragdoll_joint(RagdollJoint { child: bodies[ch], parent: bodies[pa], parent_frame_pos: [c2a[0][3], c2a[1][3], c2a[2][3]], parent_frame_quat: quat(&c2a), min_deg: rc.min, max_deg: rc.max, friction: rc.friction, user_data: id }).unwrap();
        }
        let mut collide = vec![vec![false; n]; n];
        for (k, v) in &self.phy.collision_rules {
            if k.eq_ignore_ascii_case("collisionpair") {
                let p: Vec<usize> = v.split(',').filter_map(|s| s.trim().parse().ok()).collect();
                collide[p[0]][p[1]] = true;
                collide[p[1]][p[0]] = true;
            }
        }
        for a in 0..n {
            for b in a + 1..n {
                if !collide[a][b] {
                    w.add_nocollide(bodies[a], bodies[b]);
                }
            }
        }
        bodies
    }

    /// How far the two sides of each joint are from one another.
    fn gaps(&self, w: &PhysWorld, bodies: &[BodyId]) -> Vec<f32> {
        let ptb = |solid: usize| {
            let p = self.phy.solid_params(solid).unwrap();
            let p = &self.mdl.bones.iter().find(|b| b.name.eq_ignore_ascii_case(&p.name)).unwrap().pose_to_bone;
            [[p[0], p[1], p[2], p[3]], [p[4], p[5], p[6], p[7]], [p[8], p[9], p[10], p[11]]]
        };
        let gap = |rc: &physics::RagdollConstraint| {
            let (pa, ch) = (rc.parent as usize, rc.child as usize);
            let c2a = mdl::anim::concat(&ptb(pa), &invert(&ptb(ch)));
            let (o, [x, y, z, r]) = (w.get_pos(bodies[pa]).unwrap(), w.get_quat(bodies[pa]).unwrap());
            let v = [c2a[0][3], c2a[1][3], c2a[2][3]];
            let t = [2.0 * (y * v[2] - z * v[1]), 2.0 * (z * v[0] - x * v[2]), 2.0 * (x * v[1] - y * v[0])];
            let q = [v[0] + r * t[0] + y * t[2] - z * t[1], v[1] + r * t[1] + z * t[0] - x * t[2], v[2] + r * t[2] + x * t[1] - y * t[0]];
            let c = w.get_pos(bodies[ch]).unwrap();
            (0..3).map(|k| (o[k] + q[k] - c[k]).powi(2)).sum::<f32>().sqrt()
        };
        self.phy.ragdoll_constraints.iter().map(gap).collect()
    }
}

fn world(fs: &vfs::Vfs) -> PhysWorld {
    let mut surfaces = SurfaceProps::new();
    for f in ["surfaceproperties", "surfaceproperties_hl2"] {
        if let Some(t) = fs.read(&format!("scripts/{f}.txt"), vfs::PathId::Game) {
            surfaces.parse(&String::from_utf8_lossy(&t));
        }
    }
    let mut w = PhysWorld::new();
    w.set_surfaces(surfaces);
    w.add_static(&CollisionShape::cuboid([-8000.0, -8000.0, -100.0], [8000.0, 8000.0, 0.0]), [0.0; 3], [0.0; 3], 0);
    w
}

#[test]
fn corpses_fall_where_they_are_and_come_to_rest() {
    let Some(fs) = fs() else { return };
    let mut w = world(&fs);
    // The first five have several saved frames per bone.
    let models = ["zombie/classic", "zombie/fast", "antlion", "headcrab", "crow", "combine_soldier", "police", "humans/group03/male_07"];
    let all: Vec<Vec<BodyId>> = (0..16)
        .map(|i| Doll::load(&fs, &format!("models/{}.mdl", models[i % 8])).unwrap().spawn(&mut w, [i as f32 * 300.0, 0.0, 40.0], i as f32 * 40.0, i as u32 + 1))
        .collect();
    // One in a hundred still moves after 9 seconds, and none of 1500 after 20.
    for _ in 0..20 * 66 {
        w.step(DT);
    }
    for (i, b) in all.iter().enumerate() {
        for x in b {
            let p = w.get_pos(*x).unwrap();
            assert!((p[0] - i as f32 * 300.0).abs() < 150.0 && p[1].abs() < 150.0 && p[2] > -2.0, "{} ended at {p:?}", models[i % 8]);
        }
    }
    let awake: Vec<&str> = (0..16).filter(|i| all[*i].iter().any(|b| !w.is_asleep(*b))).map(|i| models[i % 8]).collect();
    assert!(awake.is_empty(), "still awake after 20 s: {awake:?}");
}

/// Rapier solves the joints by four when there are enough of them: their friction and their limits must not depend on it.
#[test]
fn joints_rub_as_much_alone_as_by_four() {
    let turned = |pairs: usize, friction: [f32; 3], spin: [f32; 3]| -> Vec<[f32; 4]> {
        let mut w = PhysWorld::new();
        w.set_gravity([0.0; 3]);
        let shape = CollisionShape::cuboid([-4.0, -2.0, -1.0], [4.0, 2.0, 1.0]);
        let all: Vec<[BodyId; 2]> = (0..pairs)
            .map(|i| {
                let y = i as f32 * 100.0;
                let b = [0.0, 10.0].map(|x| w.add_body_ex(&shape, MotionType::Dynamic, 5.0, [x, y, 0.0], [0.0; 3], 1).unwrap());
                w.add_ragdoll_joint(RagdollJoint { child: b[1], parent: b[0], parent_frame_pos: [10.0, 0.0, 0.0], parent_frame_quat: [0.0, 0.0, 0.0, 1.0], min_deg: [-40.0, -50.0, 0.0], max_deg: [40.0, 50.0, 0.0], friction, user_data: 1 }).unwrap();
                w.set_angular_velocity(b[1], spin);
                b
            })
            .collect();
        for _ in 0..40 {
            w.step(DT);
        }
        all.iter().map(|b| w.get_quat(b[1]).unwrap()).collect()
    };
    for friction in [[0.0; 3], [30.0, 30.0, 0.0], [300.0, 0.0, 0.0]] {
        for spin in [[200.0, 0.0, 0.0], [60.0, 150.0, 0.0]] {
            let alone = turned(1, friction, spin)[0];
            for q in turned(9, friction, spin) {
                let same: f32 = (0..4).map(|k| q[k] * alone[k]).sum::<f32>().abs();
                assert!(same > 0.9999, "friction {friction:?}, spin {spin:?}: {q:?} by four, {alone:?} alone");
            }
        }
    }
    let (free, rubs) = (turned(9, [0.0; 3], [60.0, 0.0, 0.0])[0], turned(9, [300.0, 0.0, 0.0], [60.0, 0.0, 0.0])[0]);
    assert!(rubs[0].abs() < free[0].abs() * 0.8, "friction does not slow the joint: {rubs:?} against {free:?} without");
}

/// Not a test: the time of a step with fifty corpses that something keeps moving, and how far their joints open.
/// `cargo test --profile fast -p physics --test corpses -- --ignored --nocapture`
#[test]
#[ignore]
fn cost_of_moving_corpses() {
    let Some(fs) = fs() else { return };
    let mut w = world(&fs);
    let models = ["zombie/classic", "combine_soldier", "humans/group03/male_07", "headcrabclassic", "antlion"];
    let dolls: Vec<Doll> = models.iter().map(|m| Doll::load(&fs, &format!("models/{m}.mdl")).unwrap()).collect();
    let n: usize = std::env::var("DOLLS").ok().and_then(|v| v.parse().ok()).unwrap_or(50);
    let mut seed = 7u32;
    let mut rnd = |r: f32| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        ((seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0) * r
    };
    let all: Vec<Vec<BodyId>> = (0..n).map(|i| dolls[i % 5].spawn(&mut w, [rnd(500.0), rnd(500.0), 10.0 + i as f32 * 2.0], rnd(180.0), i as u32 + 1)).collect();
    let (mut spent, mut worst, mut sum, mut count) = (std::time::Duration::ZERO, 0.0f32, 0.0f64, 0u32);
    for step in 0..1000 {
        if step % 100 == 0 {
            for b in all.iter().flatten() {
                w.wake(*b);
                w.set_velocity(*b, [rnd(120.0), rnd(120.0), 60.0]);
            }
        }
        let t = std::time::Instant::now();
        w.step(DT);
        if step >= 200 {
            spent += t.elapsed();
            if step % 10 == 0 {
                for (i, d) in all.iter().enumerate() {
                    for gap in dolls[i % 5].gaps(&w, d) {
                        worst = worst.max(gap);
                        sum += gap as f64;
                        count += 1;
                    }
                }
            }
        }
    }
    println!("{n} corpses, {} bodies: {:.2} ms per step, joints open by {:.3} in on average and {worst:.2} at most", all.iter().flatten().count(), spent.as_secs_f64() * 1000.0 / 800.0, sum / count as f64);
}

/// A corpse held by one bone that goes round, as with a physics gun: its joints open less than on the stock server, where the same
/// scene gave these averages, in inches.
#[test]
fn joints_of_held_corpses_open_less_than_on_stock() {
    let Some(fs) = fs() else { return };
    for (m, stock) in [("combine_soldier", [0.187, 1.380, 4.211]), ("humans/group03/male_07", [0.087, 0.309, 0.901])] {
        for (speed, stock) in [0.0, 300.0, 1000.0].into_iter().zip(stock) {
            let mut w = world(&fs);
            let doll = Doll::load(&fs, &format!("models/{m}.mdl")).unwrap();
            let b = doll.spawn(&mut w, [0.0, 0.0, 400.0], 0.0, 1);
            let held = *b.last().unwrap();
            let from = w.get_pos(held).unwrap();
            let (mut sum, mut n) = (0.0f32, 0);
            for step in 0..260 {
                let a = step as f32 * DT * speed / 60.0;
                let to = [from[0] + 60.0 * a.cos() - 60.0, from[1] + 60.0 * a.sin(), from[2]];
                let at = w.get_pos(held).unwrap();
                w.wake(held);
                w.set_velocity(held, [(to[0] - at[0]) / DT, (to[1] - at[1]) / DT, (to[2] - at[2]) / DT]);
                w.step(DT);
                if step >= 66 {
                    let gaps = doll.gaps(&w, &b);
                    n += gaps.len();
                    sum += gaps.iter().sum::<f32>();
                }
            }
            let open = sum / n as f32;
            assert!(open < stock, "{m} held at {speed} in/s: joints open by {open:.3} in on average, {stock} on stock");
        }
    }
}
