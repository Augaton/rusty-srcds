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
    for _ in 0..9 * 66 {
        w.step(DT);
    }
    for (i, b) in all.iter().enumerate() {
        for x in b {
            let p = w.get_pos(*x).unwrap();
            assert!((p[0] - i as f32 * 300.0).abs() < 150.0 && p[1].abs() < 150.0 && p[2] > -2.0, "{} ended at {p:?}", models[i % 8]);
        }
    }
    let awake: Vec<&str> = (0..16).filter(|i| all[*i].iter().any(|b| !w.is_asleep(*b))).map(|i| models[i % 8]).collect();
    assert!(awake.is_empty(), "still awake after 9 s: {awake:?}");
}
