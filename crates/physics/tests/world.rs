use std::path::PathBuf;
use std::sync::OnceLock;

use physics::{BodyId, BspCollision, CollisionShape, ConstraintParams, PhyFile, PhysWorld};

const DT: f32 = 1.0 / 66.0;

fn game_dir() -> PathBuf {
    PathBuf::from(std::env::var("GMOD_DIR").unwrap_or_else(|_| "garrysmod".into()))
}

fn fs() -> Option<&'static vfs::Vfs> {
    static FS: OnceLock<Option<vfs::Vfs>> = OnceLock::new();
    FS.get_or_init(|| {
        let base = game_dir();
        if !base.is_dir() {
            return None;
        }
        let fs = vfs::Vfs::new();
        vfs::GameLayout { base }.mount_standard(&fs);
        Some(fs)
    })
    .as_ref()
}

fn flatgrass() -> Option<&'static BspCollision> {
    static COL: OnceLock<Option<BspCollision>> = OnceLock::new();
    COL.get_or_init(|| {
        let b = bsp::Bsp::open(game_dir().join("maps/gm_flatgrass.bsp")).ok()?;
        BspCollision::build(&b).ok()
    })
    .as_ref()
}

fn phy(model: &str) -> Option<(PhyFile, Vec<u8>)> {
    let fs = fs()?;
    let data = fs.read(&model.replace(".mdl", ".phy"), vfs::PathId::Game)?;
    let mdl = fs.read(model, vfs::PathId::Game)?;
    Some((PhyFile::parse(&data).expect("phy parse"), mdl))
}

fn hull(mdl: &[u8]) -> ([f32; 3], [f32; 3]) {
    let f = |o: usize| f32::from_le_bytes(mdl[o..o + 4].try_into().unwrap());
    ([f(104), f(108), f(112)], [f(116), f(120), f(124)])
}

fn assert_within_hull(p: &PhyFile, mdl: &[u8], tol: f32) {
    let (hmin, hmax) = hull(mdl);
    let mut mn = [f32::MAX; 3];
    let mut mx = [f32::MIN; 3];
    for s in &p.solids {
        let (a, b) = s.bounds().expect("solid has points");
        for k in 0..3 {
            mn[k] = mn[k].min(a[k]);
            mx[k] = mx[k].max(b[k]);
        }
    }
    for k in 0..3 {
        assert!((mn[k] - hmin[k]).abs() < tol, "axis {k} min {} vs hull {}", mn[k], hmin[k]);
        assert!((mx[k] - hmax[k]).abs() < tol, "axis {k} max {} vs hull {}", mx[k], hmax[k]);
    }
}

#[test]
fn parse_oildrum() {
    let Some((p, mdl)) = phy("models/props_c17/oildrum001.mdl") else { return };
    assert_eq!(p.solids.len(), 1);
    assert_eq!(p.solids[0].convexes.len(), 1);
    assert!(p.solids[0].convexes[0].len() >= 16);
    assert_eq!(p.params.len(), 1);
    assert!((p.params[0].mass - 30.0).abs() < 0.01);
    assert_eq!(p.params[0].surfaceprop, "metal_barrel");
    assert_within_hull(&p, &mdl, 1.5);
    let (mn, mx) = p.solids[0].bounds().unwrap();
    assert!(mn[2].abs() < 0.5 && (mx[2] - 45.0).abs() < 0.5);
}

#[test]
fn parse_crate() {
    let Some((p, mdl)) = phy("models/props_junk/wood_crate001a.mdl") else { return };
    assert_eq!(p.solids.len(), 1);
    assert_eq!(p.solids[0].convexes[0].len(), 8);
    assert!(p.params[0].mass > 0.0);
    assert!(p.params[0].surfaceprop.to_ascii_lowercase().contains("wood"));
    assert_within_hull(&p, &mdl, 1.0);
}

#[test]
fn parse_asymmetric_axes() {
    let Some((p, mdl)) = phy("models/props_c17/lamppost03a_off.mdl") else { return };
    assert!(p.solids[0].convexes.len() > 1);
    assert_within_hull(&p, &mdl, 1.5);
}

#[test]
fn parse_ragdoll() {
    let Some((p, _)) = phy("models/player/kleiner.mdl") else { return };
    assert_eq!(p.solids.len(), 15);
    assert_eq!(p.params.len(), 15);
    assert!(p.solids.iter().all(|s| !s.convexes.is_empty()));
    assert_eq!(p.params[0].name, "ValveBiped.Bip01_Pelvis");
    assert!(p.params.iter().all(|s| s.mass > 0.0 && s.surfaceprop == "flesh"));
    assert!((p.params[0].damping - 0.01).abs() < 1e-4);
    assert!((p.params[0].rotdamping - 1.5).abs() < 1e-4);
    assert!((p.params[0].inertia - 10.0).abs() < 1e-4);
    assert_eq!(p.ragdoll_constraints.len(), 14);
    let c = &p.ragdoll_constraints[0];
    assert_eq!((c.parent, c.child), (0, 1));
    assert!(c.min[0] < 0.0 && c.max[0] > 0.0);
    assert!(!p.edit_params.is_empty());
}

#[test]
fn flatgrass_brushes() {
    let Some(col) = flatgrass() else { return };
    assert!(!col.models.is_empty());
    assert!(col.models[0].hulls.len() > 10);
    let mut w = PhysWorld::new();
    w.load_bsp_collision(col.clone());
    let hit = w.raycast([0.0, 0.0, -12000.0], [0.0, 0.0, -13000.0], &[]).expect("floor hit");
    assert!(hit.is_world);
    assert!((hit.pos[2] - -12288.0).abs() < 1.0, "floor at {}", hit.pos[2]);
    assert!(hit.normal[2] > 0.99);
}

fn settle(w: &mut PhysWorld, steps: usize) {
    for _ in 0..steps {
        w.step(DT);
    }
}

#[test]
fn drop_props_on_flatgrass() {
    let Some(col) = flatgrass() else { return };
    let mut w = PhysWorld::new();
    w.load_bsp_collision(col.clone());
    let floor = -12288.0;
    let mut bodies = Vec::new();
    if let Some((p, _)) = phy("models/props_c17/oildrum001.mdl") {
        let s = CollisionShape::from_phy_solid(&p.solids[0]);
        bodies.push((w.add_body(&s, p.params[0].mass, [0.0, 0.0, floor + 100.0], [0.0, 30.0, 0.0], 1).unwrap(), 0.0f32));
    }
    if let Some((p, _)) = phy("models/props_junk/wood_crate001a.mdl") {
        let s = CollisionShape::from_phy_solid(&p.solids[0]);
        let mn = p.solids[0].bounds().unwrap().0;
        bodies.push((w.add_body(&s, p.params[0].mass, [200.0, 0.0, floor + 80.0], [0.0, 0.0, 0.0], 2).unwrap(), mn[2]));
    }
    let boxshape = CollisionShape::cuboid([-10.0, -10.0, -10.0], [10.0, 10.0, 10.0]);
    bodies.push((w.add_body(&boxshape, 20.0, [-200.0, 0.0, floor + 300.0], [0.0, 0.0, 0.0], 3).unwrap(), -10.0));
    let mut contacts = 0;
    for _ in 0..66 * 6 {
        w.step(DT);
        contacts += w.contacts_started().iter().filter(|c| c.a == w.world_body() || c.b == w.world_body()).count();
    }
    assert!(contacts >= bodies.len(), "expected impacts with world, got {contacts}");
    for (id, min_z) in &bodies {
        let (lo, hi) = w.get_aabb(*id).unwrap();
        let v = w.get_velocity(*id).unwrap();
        let speed = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        assert!((lo[2] - floor).abs() < 2.0, "body {} aabb bottom {} not on floor", w.user_data(*id).unwrap(), lo[2]);
        assert!(hi[2] > floor + 10.0);
        // The drum falls over and rolls on, as on stock, where half of them still roll after 9 seconds.
        let most = if w.user_data(*id) == Some(1) { 40.0 } else { 1.0 };
        assert!(speed < most, "body {} still moving at {v:?} pos {:?} ang {:?}", w.user_data(*id).unwrap(), w.get_pos(*id), w.get_ang(*id));
        if *min_z != 0.0 {
            let pos = w.get_pos(*id).unwrap();
            assert!((pos[2] + min_z - floor).abs() < 2.0, "origin z {} min {}", pos[2], min_z);
        }
    }
    if let Some((id, _)) = bodies.iter().find(|(id, _)| w.user_data(*id) == Some(1)) {
        let (_, ang) = w.get_pos_ang(*id).unwrap();
        let (_, _, axis) = physics::vehicle::angle_basis(ang);
        let tilt = axis[2].abs().min(1.0).acos().to_degrees();
        assert!(tilt < 5.0 || (tilt - 90.0).abs() < 5.0, "drum axis tilt {tilt} at angles {ang:?}");
    }
}

#[test]
fn every_change_of_a_body_is_reported_as_touched() {
    let mut w = PhysWorld::new();
    let shape = CollisionShape::cuboid([-5.0; 3], [5.0; 3]);
    w.add_static(&CollisionShape::cuboid([-500.0, -500.0, -20.0], [500.0, 500.0, 0.0]), [0.0; 3], [0.0; 3], 0);
    let ids: Vec<_> = (0..60u32).map(|i| w.add_body(&shape, 20.0, [(i % 10) as f32 * 30.0, (i / 10) as f32 * 30.0, 5.0 + (i % 7) as f32 * 40.0], [0.0; 3], i + 1).unwrap()).collect();
    for id in &ids[..20] {
        w.enable_motion(*id, false);
    }
    let state = |w: &PhysWorld| -> Vec<_> { ids.iter().map(|b| (w.pose_key(*b), w.is_asleep(*b), w.is_motion_enabled(*b), w.motion_type(*b))).collect() };
    let drain = |w: &PhysWorld| {
        let mut t = std::collections::HashSet::new();
        w.drain_touched(|i| {
            t.insert(i);
        });
        t
    };
    drain(&w);
    let mut before = state(&w);
    let mut quiet = 0;
    for step in 0..900usize {
        // One change from outside every few steps, on frozen, sleeping and moving bodies alike.
        let id = ids[step * 7 % ids.len()];
        match step % 40 {
            3 => w.set_pos(id, [step as f32 % 200.0, 40.0, 60.0]),
            9 => w.enable_motion(id, step % 80 == 9),
            15 => w.wake(id),
            21 => w.enable_collisions(id, step % 80 == 21),
            27 => w.set_velocity(id, [30.0, 0.0, 90.0]),
            33 if step > 500 => drop(w.remove_body(id)),
            _ => {}
        }
        w.step(DT);
        let touched = drain(&w);
        let now = state(&w);
        for i in 0..ids.len() {
            assert!(before[i] == now[i] || touched.contains(&(i + 1)), "step {step}: body {i} changed silently, {:?} to {:?}", before[i], now[i]);
        }
        quiet += ids.len() - touched.len().min(ids.len());
        before = now;
    }
    assert!(quiet > 10_000, "bodies at rest are reported as touched: {quiet}");
}

#[test]
fn source_weld_uses_mass_normalized_impulses() {
    let shape = CollisionShape::cuboid([-5.0; 3], [5.0; 3]);
    for dt in [0.015, 1.0 / 33.0] {
        let mut world = PhysWorld::new();
        let anchor = world.add_static(&shape, [0.0, 0.0, 100.0], [0.0; 3], 0).unwrap();
        let mut cases = Vec::new();
        for (index, (limit, gravity, supported)) in [(88.0, true, false), (89.0, true, true), (98.0, false, false), (99.0, false, true)].into_iter().enumerate() {
            let body = world.add_body(&shape, 20.0, [index as f32 * 25.0, 0.0, 60.0], [0.0; 3], 0).unwrap();
            world.enable_gravity(body, gravity);
            let weld = world.add_weld(anchor, body, ConstraintParams { force_limit: limit, nocollide: true, ..Default::default() }).unwrap();
            if !gravity {
                world.apply_force_center(body, [0.0, 0.0, -200.0]);
            }
            cases.push((weld, supported));
        }
        world.step(dt);
        for (weld, supported) in cases {
            assert_eq!(world.constraint_info(weld).is_some(), supported, "weld {weld:?}, dt {dt}");
        }
    }
}

#[test]
fn unlimited_source_weld_preserves_fall_acceleration_after_mass_change() {
    let mut world = PhysWorld::new();
    world.set_gravity([0.0, 0.0, -600.0]);
    let shape = CollisionShape::cuboid([-5.0; 3], [5.0; 3]);
    let parent = world.add_body(&shape, 10_000.0, [0.0; 3], [0.0; 3], 1).unwrap();
    let child = world.add_body(&shape, 1.0, [0.0; 3], [0.0; 3], 2).unwrap();
    world.set_drag_enabled(parent, false);
    world.set_drag_enabled(child, false);
    world.enable_gravity(child, false);
    world.add_weld(parent, child, ConstraintParams { nocollide: true, ..Default::default() }).unwrap();
    world.set_mass(parent, 2_000.0);

    let steps = 40;
    settle(&mut world, steps);
    let expected = -600.0 * DT * steps as f32 * 2_000.0 / 2_001.0;
    for body in [parent, child] {
        let velocity = world.get_velocity(body).unwrap()[2];
        assert!((velocity - expected).abs() < 1.0, "fall velocity {velocity} expected {expected}");
    }
}

#[test]
fn embedded_convex_recovers_gradually_along_the_world_surface() {
    let Some(collision) = flatgrass() else { return };
    let mut world = PhysWorld::new();
    world.load_bsp_collision(collision.clone());
    let floor = world.raycast([0.0, 0.0, -12000.0], [0.0, 0.0, -13000.0], &[]).unwrap().pos[2];
    let shape = CollisionShape::cuboid([-12.0; 3], [12.0; 3]);
    let start = [0.0, 0.0, floor + 10.0];
    let prop = world.add_body(&shape, 50.0, start, [0.0; 3], 1).unwrap();
    world.enable_gravity(prop, false);
    world.set_drag_enabled(prop, false);

    world.step(0.015);
    assert!(world.is_terrain_penetrating(prop));
    assert!((world.get_pos(prop).unwrap()[2] - start[2]).abs() < 0.01);
    assert!(world.get_velocity(prop).unwrap()[2].abs() < 0.01);

    world.step(0.015);
    assert!((world.get_velocity(prop).unwrap()[2] - 36.0).abs() < 0.01);
    world.step(0.015);
    // The way out is limited to 50 units per second.
    assert!((world.get_velocity(prop).unwrap()[2] - 50.0).abs() < 0.01);
    assert!(world.is_terrain_penetrating(prop));

    for _ in 0..80 {
        world.step(0.015);
    }
    assert!(!world.is_terrain_penetrating(prop));
}

#[test]
fn soft_ccd_keeps_contacts_inside_the_prediction_margin() {
    let mut world = PhysWorld::new();
    world.set_gravity([0.0; 3]);
    let floor_z = -12800.0;
    let floor_shape = CollisionShape::cuboid([-100.0, -100.0, -10.0], [100.0, 100.0, 0.0]);
    let floor = world.add_static(&floor_shape, [0.0, 0.0, floor_z], [0.0; 3], 1).unwrap();
    let wheel_shape = CollisionShape::sphere(18.0);
    let nearby = world.add_body(&wheel_shape, 50.0, [-40.0, 0.0, floor_z + 18.35], [0.0; 3], 2).unwrap();
    let distant = world.add_body(&wheel_shape, 50.0, [40.0, 0.0, floor_z + 19.5], [0.0; 3], 3).unwrap();
    for wheel in [nearby, distant] {
        world.set_contact_skin(wheel, 0.0);
        world.set_soft_ccd(wheel, 20.0);
        world.set_velocity(wheel, [0.0, 0.0, 1.0]);
    }

    world.step(DT);

    assert!(world.body_contacts(nearby).iter().any(|contact| contact.other == floor));
    assert!(world.body_contacts(distant).is_empty());
}

#[test]
fn grounded_overlap_recoil_keeps_components_independent() {
    let mut world = PhysWorld::new();
    world.set_gravity([0.0; 3]);
    let player = world.add_player_shadow(1, [0.0; 3], [-16.0, -16.0, 0.0], [16.0, 16.0, 72.0], 85.0).unwrap();
    let shape = CollisionShape::cuboid([-14.0; 3], [14.0; 3]);
    let prop = world.add_body(&shape, 30.0, [27.0, 0.0, 18.0], [0.0; 3], 2).unwrap();
    world.set_drag_enabled(prop, false);

    world.set_velocity(player, [0.0, 0.0, -40.0]);
    world.player_update(player, [0.0, 0.0, -1.0], [0.0; 3], DT, None, true, true);
    world.step(DT);

    let player_vel = world.get_velocity(player).unwrap();
    let prop_vel = world.get_velocity(prop).unwrap();
    assert!((-13.0..-8.0).contains(&player_vel[0]), "player recoil {player_vel:?}");
    assert!(player_vel[2] > 4.0, "player recoil {player_vel:?}");
    assert!(prop_vel[0] > 25.0, "prop velocity {prop_vel:?}");
}

#[test]
fn grounded_overlap_leaves_sphere_to_the_contact_solver() {
    let mut world = PhysWorld::new();
    world.set_gravity([0.0; 3]);
    let player = world.add_player_shadow(1, [0.0; 3], [-16.0, -16.0, 0.0], [16.0, 16.0, 72.0], 85.0).unwrap();
    let shape = CollisionShape::sphere(14.0);
    let prop = world.add_body(&shape, 30.0, [27.0, 0.0, 18.0], [0.0; 3], 2).unwrap();
    world.player_update(player, [0.0; 3], [0.0; 3], DT, None, true, true);
    world.step(DT);

    let prop_vel = world.get_velocity(prop).unwrap();
    assert!(prop_vel[0].abs() < 5.0, "sphere velocity {prop_vel:?}");
}

#[test]
fn grounded_overlap_applies_once_to_a_multicollider_brush() {
    let mut world = PhysWorld::new();
    world.set_gravity([0.0; 3]);
    let hulls = vec![
        physics::BrushHull::Box { mins: [-14.0, -14.0, -14.0], maxs: [14.0, -1.0, 14.0] },
        physics::BrushHull::Box { mins: [-14.0, 1.0, -14.0], maxs: [14.0, 14.0, 14.0] },
    ];
    let model = physics::BrushModel { hulls, ..Default::default() };
    world.load_bsp_collision(BspCollision { models: vec![physics::BrushModel::default(), model], ..Default::default() });
    let player = world.add_player_shadow(1, [0.0; 3], [-16.0, -16.0, 0.0], [16.0, 16.0, 72.0], 85.0).unwrap();
    let prop = world.add_brush_model(1, [27.0, 0.0, 18.0], [0.0; 3], physics::MotionType::Dynamic, 2).unwrap();
    world.set_mass(prop, 30.0);
    world.set_drag_enabled(prop, false);

    world.player_update(player, [0.0; 3], [0.0; 3], DT, None, true, true);
    world.step(DT);

    let prop_vel = world.get_velocity(prop).unwrap();
    let player_vel = world.get_velocity(player).unwrap();
    let prop_pos = world.get_pos(prop).unwrap();
    assert!((25.0..37.0).contains(&prop_vel[0]), "prop velocity {prop_vel:?}");
    assert!((-13.0..-8.0).contains(&player_vel[0]), "player recoil {player_vel:?}");
    assert!(prop_pos[2] < 17.9, "prop position {prop_pos:?}");
}

#[test]
fn weld_holds_and_breaks() {
    let mut w = PhysWorld::new();
    w.set_gravity([0.0, 0.0, -600.0]);
    let s = CollisionShape::cuboid([-5.0, -5.0, -5.0], [5.0, 5.0, 5.0]);
    let anchor = w.add_static(&s, [0.0, 0.0, 125.0], [0.0, 0.0, 0.0], 1).unwrap();
    let a = w.add_body(&s, 10.0, [0.0, 0.0, 90.0], [0.0, 0.0, 0.0], 2).unwrap();
    let b = w.add_body(&s, 10.0, [15.0, 0.0, 90.0], [0.0, 45.0, 0.0], 3).unwrap();
    let wa = w.add_weld(anchor, a, ConstraintParams { nocollide: true, ..Default::default() }).unwrap();
    let wb = w.add_weld(a, b, ConstraintParams { nocollide: true, force_limit: 200.0, ..Default::default() }).unwrap();
    w.set_additional_iterations(b, 10);
    let rel0 = w.get_ang(b).unwrap();
    settle(&mut w, 132);
    let pa = w.get_pos(a).unwrap();
    let pb = w.get_pos(b).unwrap();
    assert!((pa[2] - 90.0).abs() < 1.0, "a sagged to {}", pa[2]);
    assert!((pb[0] - 15.0).abs() < 1.0 && (pb[2] - 90.0).abs() < 1.5, "b moved to {pb:?}");
    let ang = w.get_ang(b).unwrap();
    assert!((ang[1] - rel0[1]).abs() < 2.0);
    let info = w.constraint_info(wa).unwrap();
    let expected = 20.0 * 600.0;
    assert!((info.last_force - expected).abs() < expected * 0.05, "weld force {} expected ~{}", info.last_force, expected);
    assert!(w.constraint_info(wb).is_some());
    w.apply_force_center(b, [0.0, 0.0, -600.0]);
    let mut broke = false;
    for _ in 0..10 {
        w.step(DT);
        if w.broken_constraints().iter().any(|c| c.id == wb) {
            broke = true;
            break;
        }
    }
    assert!(broke, "weld b did not break");
    assert!(w.constraint_info(wb).is_none());
    settle(&mut w, 66);
    assert!(w.get_pos(b).unwrap()[2] < 0.0, "released body {:?} velocity {:?} asleep {}", w.get_pos(b), w.get_velocity(b), w.is_asleep(b));
    assert!((w.get_pos(a).unwrap()[2] - 90.0).abs() < 1.0);
    assert!(w.remove_constraint(wa));
    settle(&mut w, 30);
    assert!(w.get_pos(a).unwrap()[2] < 80.0);
}

#[test]
fn joints_behave() {
    let mut w = PhysWorld::new();
    let s = CollisionShape::cuboid([-2.0, -2.0, -2.0], [2.0, 2.0, 2.0]);
    let world = w.world_body();
    let rope_body = w.add_body(&s, 5.0, [0.0, 0.0, 0.0], [0.0, 0.0, 0.0], 1).unwrap();
    w.add_rope(world, rope_body, [0.0, 0.0, 100.0], [0.0, 0.0, 0.0], 50.0, false, ConstraintParams::default()).unwrap();
    let ball = w.add_body(&s, 5.0, [300.0, 0.0, 100.0], [0.0, 0.0, 0.0], 2).unwrap();
    w.add_ballsocket_world(world, ball, [300.0, 0.0, 130.0], ConstraintParams::default()).unwrap();
    w.set_velocity(ball, [100.0, 0.0, 0.0]);
    let hinge = w.add_body(&s, 5.0, [600.0, 0.0, 100.0], [0.0, 0.0, 0.0], 3).unwrap();
    w.add_hinge(world, hinge, [600.0, 0.0, 100.0], [0.0, 0.0, 1.0], ConstraintParams::default()).unwrap();
    w.set_angular_velocity(hinge, [100.0, 100.0, 90.0]);
    let slider = w.add_body(&s, 5.0, [900.0, 0.0, 100.0], [0.0, 0.0, 0.0], 4).unwrap();
    w.add_slider(world, slider, [900.0, 0.0, 200.0], [900.0, 0.0, 100.0], ConstraintParams::default()).unwrap();
    w.set_velocity(slider, [50.0, 50.0, 0.0]);
    w.enable_gravity(hinge, false);
    settle(&mut w, 66 * 2);
    let p = w.get_pos(rope_body).unwrap();
    let d = ((p[0]).powi(2) + (p[1]).powi(2) + (p[2] - 100.0).powi(2)).sqrt();
    assert!(d < 52.0, "rope length exceeded: {d}");
    let pb = w.get_pos(ball).unwrap();
    let db = ((pb[0] - 300.0).powi(2) + pb[1].powi(2) + (pb[2] - 130.0).powi(2)).sqrt();
    assert!((db - 30.0).abs() < 1.5, "ballsocket radius {db}");
    let ph = w.get_pos(hinge).unwrap();
    assert!((ph[0] - 600.0).abs() < 0.5 && ph[1].abs() < 0.5 && (ph[2] - 100.0).abs() < 0.5);
    let wv = w.get_angular_velocity(hinge).unwrap();
    assert!(wv[0].abs() < 1.0 && wv[1].abs() < 1.0 && wv[2].abs() > 10.0, "hinge angvel {wv:?}");
    let ps = w.get_pos(slider).unwrap();
    assert!((ps[0] - 900.0).abs() < 0.5 && ps[1].abs() < 0.5 && ps[2] < 0.0, "slider {ps:?}");
}

#[test]
fn rigid_rope_keeps_length() {
    let mut w = PhysWorld::new();
    let s = CollisionShape::sphere(3.0);
    let world = w.world_body();
    let b = w.add_body(&s, 5.0, [0.0, 0.0, 80.0], [0.0, 0.0, 0.0], 1).unwrap();
    w.add_rope(world, b, [0.0, 0.0, 100.0], [0.0, 0.0, 0.0], 50.0, true, ConstraintParams::default()).unwrap();
    w.enable_gravity(b, false);
    settle(&mut w, 66);
    let p = w.get_pos(b).unwrap();
    let d = (p[0].powi(2) + p[1].powi(2) + (p[2] - 100.0).powi(2)).sqrt();
    assert!((d - 50.0).abs() < 1.0, "rigid rope length {d}");
}

#[test]
fn nocollide_and_freeze() {
    let mut w = PhysWorld::new();
    let s = CollisionShape::cuboid([-10.0, -10.0, -10.0], [10.0, 10.0, 10.0]);
    let ground = w.add_static(&CollisionShape::cuboid([-500.0, -500.0, -10.0], [500.0, 500.0, 0.0]), [0.0; 3], [0.0; 3], 0).unwrap();
    let a = w.add_body(&s, 10.0, [0.0, 0.0, 10.0], [0.0; 3], 1).unwrap();
    let b = w.add_body(&s, 10.0, [0.0, 0.0, 60.0], [0.0; 3], 2).unwrap();
    let c = w.add_body(&s, 10.0, [100.0, 0.0, 10.0], [0.0; 3], 3).unwrap();
    let d = w.add_body(&s, 10.0, [100.0, 0.0, 60.0], [0.0; 3], 4).unwrap();
    w.add_nocollide(a, b);
    assert!(w.has_nocollide(b, a));
    settle(&mut w, 132);
    assert!((w.get_pos(b).unwrap()[2] - 10.0).abs() < 1.0, "nocollided box should fall through to ground: {:?}", w.get_pos(b));
    assert!((w.get_pos(d).unwrap()[2] - 30.0).abs() < 1.0, "stacked box at {:?}", w.get_pos(d));
    w.enable_motion(c, false);
    w.set_pos(c, [100.0, 0.0, 200.0]);
    settle(&mut w, 66);
    assert!((w.get_pos(c).unwrap()[2] - 200.0).abs() < 0.01, "frozen body moved");
    w.enable_motion(c, true);
    w.wake(c);
    settle(&mut w, 30);
    assert!(w.get_pos(c).unwrap()[2] < 190.0);
    let hit = w.raycast([0.0, 0.0, 100.0], [0.0, 0.0, -100.0], &[]).unwrap();
    assert!(hit.body == b || hit.body == a);
    let hit2 = w.raycast([0.0, 0.0, 100.0], [0.0, 0.0, -100.0], &[a, b]).unwrap();
    assert_eq!(hit2.body, ground);
    assert!((hit2.fraction - 0.5).abs() < 0.01);
    w.enable_collisions(a, false);
    settle(&mut w, 66);
    assert!(w.get_pos(a).unwrap()[2] < -10.0);
}

/// A barrel of 16 sides: on its side it rolls on as on stock, over 100 units in 4 seconds where it made 25, and standing, dropped from 10 or 20 units, it stays up.
/// A flat world with a brush face on top, which bodies land and roll on as on a map.
fn field() -> PhysWorld {
    let mut w = PhysWorld::new();
    let r = 8192.0;
    let ground = physics::BrushModel {
        hulls: vec![physics::BrushHull::Box { mins: [-r, -r, -16.0], maxs: [r, r, 0.0] }],
        faces: vec![vec![[-r, -r, 0.0], [r, -r, 0.0], [r, r, 0.0], [-r, r, 0.0]]],
        face_tex: vec![0],
        face_normal: vec![[0.0, 0.0, 1.0]],
        face_hull: vec![0],
        ..Default::default()
    };
    w.load_bsp_collision(BspCollision { models: vec![ground], ..Default::default() });
    w
}

/// A cylinder with as many sides, which lies along y at angles of [90, 0, 0] turned from z.
fn prism(sides: i32, radius: f32, half: f32) -> CollisionShape {
    let side = |k: i32| (k as f32 * std::f32::consts::TAU / sides as f32).sin_cos();
    CollisionShape::convex_hulls(vec![(0..2 * sides).map(|k| [radius * side(k).1, radius * side(k).0, if k < sides { -half } else { half }]).collect()])
}

#[test]
fn a_barrel_rolls_on_and_stands_up() {
    let mut w = field();
    let barrel = prism(16, 14.0, 22.5);
    let lying = w.add_body(&barrel, 30.0, [0.0, 0.0, 14.05], [90.0, 0.0, 0.0], 1).unwrap();
    w.set_velocity(lying, [0.0, 40.0, 0.0]);
    w.set_angular_velocity(lying, [-(40.0f32 / 14.0).to_degrees(), 0.0, 0.0]);
    let standing: Vec<_> = (0..40).map(|i| w.add_body(&barrel, 30.0, [200.0 + 60.0 * i as f32, 0.0, 22.5 + if i < 20 { 10.0 } else { 20.0 }], [0.0, i as f32 * 7.0, 0.0], 2).unwrap()).collect();
    settle(&mut w, 264);
    let way = w.get_pos(lying).unwrap()[1];
    assert!((80.0..160.0).contains(&way), "the barrel rolled {way} units");
    for id in standing {
        let (p, a) = w.get_pos_ang(id).unwrap();
        assert!(physics::vehicle::angle_basis(a).2[2] > 0.95, "the barrel at {p:?} fell over: {a:?}");
    }
}

/// A weapon on the ground rested on corners in turn and rocked for good: of the four points of its contact, one was in the air.
#[test]
fn weapons_on_the_ground_fall_asleep() {
    let mut w = field();
    let mut bodies = Vec::new();
    for name in ["pistol", "357", "smg1", "rocket_launcher", "physics"] {
        let Some((p, _)) = phy(&format!("models/weapons/w_{name}.mdl")) else { continue };
        for turn in 0..4 {
            let at = [200.0 * bodies.len() as f32, 0.0, 16.0];
            bodies.push((name, turn, w.add_body(&CollisionShape::from_phy_solid(&p.solids[0]), p.params[0].mass, at, [0.0, 0.0, 90.0 * turn as f32], 1).unwrap()));
        }
    }
    settle(&mut w, 396);
    let awake: Vec<_> = bodies.iter().filter(|b| !w.is_asleep(b.2)).map(|b| (b.0, b.1)).collect();
    assert!(awake.is_empty(), "{} of {} never sleep: {awake:?}", awake.len(), bodies.len());
}

/// The edge that a wheel rests on was taken for a corner that lands seconds later, and the wheel stopped turning at once.
#[test]
fn a_wheel_pushed_from_rest_keeps_turning() {
    for rest in [40, 100, 200] {
        for speed in [150.0f32, 200.0, 300.0] {
            let mut w = field();
            let wheel = w.add_body(&prism(32, 19.57, 3.4), 40.0, [0.0, 0.0, 19.7], [90.0, 0.0, 0.0], 1).unwrap();
            settle(&mut w, rest);
            let spin = -(speed / 19.57).to_degrees();
            w.set_velocity(wheel, [0.0, speed, 0.0]);
            w.set_angular_velocity(wheel, [spin, 0.0, 0.0]);
            settle(&mut w, 5);
            let left = w.get_angular_velocity(wheel).unwrap()[0] / spin;
            assert!(left > 0.85, "pushed at {speed} after {rest} steps, {left} of its spin is left");
        }
    }
}

/// A gas tank is a long thin prism, whose manifold on an edge has more than four points: both ends of the edge have to be kept.
#[test]
fn a_gas_tank_rolls_on() {
    let mut w = field();
    let tank = w.add_body(&prism(16, 4.33, 15.0), 7.0, [0.0, 0.0, 4.4], [90.0, 0.0, 0.0], 1).unwrap();
    w.set_velocity(tank, [0.0, 40.0, 0.0]);
    w.set_angular_velocity(tank, [-(40.0f32 / 4.33).to_degrees(), 0.0, 0.0]);
    settle(&mut w, 400);
    let way = w.get_pos(tank).unwrap()[1];
    assert!(way > 100.0, "the tank rolled {way} units");
}

/// The axles of a cart give between free bodies only, and the cart rolls as far as its wheels do.
#[test]
fn a_cart_rolls_on_soft_axles() {
    let mut w = field();
    let wheel = prism(32, 19.57, 3.4);
    let plate = w.add_body(&CollisionShape::cuboid([-47.0, -95.0, -1.5], [47.0, 95.0, 1.5]), 128.0, [0.0, 0.0, 19.7], [0.0; 3], 1).unwrap();
    let hinge = ConstraintParams { nocollide: true, ..Default::default() };
    let mut parts = vec![plate];
    for (x, y) in [(-62.0, -60.0), (-62.0, 60.0), (62.0, -60.0), (62.0, 60.0)] {
        let e = w.add_body(&wheel, 40.0, [x, y, 19.7], [90.0, 0.0, 0.0], 1).unwrap();
        w.add_hinge(e, plate, [x, y, 19.7], [1.0, 0.0, 0.0], hinge).unwrap();
        parts.push(e);
    }
    let held = w.add_body(&wheel, 40.0, [500.0, 0.0, 100.0], [90.0, 0.0, 0.0], 1).unwrap();
    let post = w.add_body(&wheel, 40.0, [500.0, -60.0, 100.0], [90.0, 0.0, 0.0], 1).unwrap();
    w.add_hinge(held, post, [500.0, 0.0, 100.0], [1.0, 0.0, 0.0], hinge).unwrap();
    w.enable_motion(post, false);
    settle(&mut w, 133);
    let sag = w.get_pos(parts[1]).unwrap()[2] - w.get_pos(plate).unwrap()[2];
    assert!((0.3..0.7).contains(&sag), "the plate hangs {sag} units under its wheels");
    let sag = 100.0 - w.get_pos(held).unwrap()[2];
    assert!(sag.abs() < 0.05, "the wheel hangs {sag} units under a frozen pivot");
    let start = w.get_pos(plate).unwrap()[1];
    for &b in &parts {
        w.set_velocity(b, [0.0, 50.0, 0.0]);
        if b != plate {
            w.set_angular_velocity(b, [-(50.0f32 / 19.57).to_degrees(), 0.0, 0.0]);
        }
    }
    settle(&mut w, 400);
    let way = w.get_pos(plate).unwrap()[1] - start;
    assert!(way > 200.0, "the cart rolled {way} units");
}

/// The friction of an axis is one torque at any speed: it stops a wheel, turns what the wheel is on, and holds a plate by its edge.
#[test]
fn the_friction_of_an_axis_brakes_and_holds() {
    let mut w = PhysWorld::new();
    let params = ConstraintParams { nocollide: true, ..Default::default() };
    let spin = |w: &PhysWorld, b| w.get_angular_velocity(b).unwrap()[2];
    let mut pair = |w: &mut PhysWorld, x: f32, friction: f32| {
        let plate = w.add_body(&CollisionShape::cuboid([-47.0, -47.0, -1.5], [47.0, 47.0, 1.5]), 40.0, [x, 0.0, 100.0], [0.0; 3], 1).unwrap();
        let wheel = w.add_body(&prism(32, 19.57, 3.4), 40.0, [x, 0.0, 106.0], [0.0; 3], 1).unwrap();
        let hinge = w.add_hinge(wheel, plate, [x, 0.0, 106.0], [0.0, 0.0, 1.0], params).unwrap();
        w.set_hinge_friction(hinge, friction);
        for b in [plate, wheel] {
            w.enable_gravity(b, false);
            w.set_drag_enabled(b, false);
            w.set_damping(b, 0.0, 0.0);
        }
        w.set_angular_velocity(wheel, [0.0, 0.0, 1000.0]);
        (wheel, plate)
    };
    let (free, slow, fast) = (pair(&mut w, 0.0, 0.0), pair(&mut w, 500.0, 1.0), pair(&mut w, 1000.0, 5.0));
    settle(&mut w, 33);
    for ((wheel, _), friction) in [(free, 0.0), (slow, 1.0), (fast, 5.0)] {
        let inertia = w.get_inertia(wheel).unwrap().into_iter().fold(0.0, f32::max);
        let (lost, stock) = (1000.0 - spin(&w, wheel), 500.0 * friction / inertia);
        assert!((lost - stock).abs() < 1.0 + stock * 0.03, "a friction of {friction} took {lost} degrees per second in half a second, for {stock} on stock");
    }
    settle(&mut w, 133);
    let (wheel, plate) = (spin(&w, fast.0), spin(&w, fast.1));
    assert!((wheel - plate).abs() < 0.1 && plate > 20.0, "the wheel turns at {wheel}, its plate at {plate}");

    let ground = w.world_body();
    for (k, (friction, holds)) in [(20.0, true), (5.0, false)].into_iter().enumerate() {
        let y = 500.0 + 200.0 * k as f32;
        let plate = w.add_body(&CollisionShape::cuboid([-23.7, -23.7, -1.5], [23.7, 23.7, 1.5]), 20.0, [0.0, y, 100.0], [0.0; 3], 1).unwrap();
        let hinge = w.add_hinge(plate, ground, [-23.7, y, 100.0], [0.0, 1.0, 0.0], params).unwrap();
        w.set_hinge_friction(hinge, friction);
        settle(&mut w, 133);
        let pitch = w.get_pos_ang(plate).unwrap().1[0];
        assert!(if holds { pitch.abs() < 0.5 } else { pitch > 45.0 }, "with a friction of {friction}, the plate hangs at {pitch} degrees");
    }
}

/// What the inputs and the flags of a map ask of its constraints: to drive a hinge, to let go and take back, to stop a slider.
#[test]
fn a_map_drives_switches_and_stops_its_constraints() {
    let mut w = PhysWorld::new();
    let ground = w.world_body();
    let plate = CollisionShape::cuboid([-23.7, -23.7, -1.5], [23.7, 23.7, 1.5]);
    let spin = |w: &PhysWorld, b| w.get_angular_velocity(b).unwrap()[2];
    let add = |w: &mut PhysWorld, x: f32| w.add_body(&plate, 16.0, [x, 0.0, 100.0], [0.0; 3], 1).unwrap();
    let plain = ConstraintParams::default();

    // The world counts as the first body, whichever side it is on.
    for (x, world_first) in [(0.0, true), (200.0, false)] {
        let b = add(&mut w, x);
        let (first, second) = if world_first { (ground, b) } else { (b, ground) };
        let hinge = w.add_hinge(first, second, [x, 0.0, 100.0], [0.0, 0.0, 1.0], plain).unwrap();
        w.drive_hinge(hinge, 360.0, 1.0, 0.015);
        settle(&mut w, 20);
        assert!((spin(&w, b) + 360.0).abs() < 1.0, "driven at 360 degrees per second, a plate turns at {}", spin(&w, b));
    }
    let (a, b) = (add(&mut w, 600.0), add(&mut w, 800.0));
    let hinge = w.add_hinge(a, b, [700.0, 0.0, 100.0], [0.0, 0.0, 1.0], plain).unwrap();
    w.drive_hinge(hinge, 90.0, 1.0, 0.015);
    settle(&mut w, 20);
    assert!((spin(&w, a) - spin(&w, b) - 90.0).abs() < 1.0, "two plates turn at {} and {}", spin(&w, a), spin(&w, b));

    let hung = add(&mut w, 1000.0);
    let hinge = w.add_hinge(hung, ground, [976.3, 0.0, 100.0], [0.0, 1.0, 0.0], plain).unwrap();
    let from_axis = |w: &PhysWorld| {
        let p = w.get_pos_ang(hung).unwrap().0;
        (p[0] - 976.3).hypot(p[2] - 100.0)
    };
    w.set_constraint_enabled(hinge, false);
    settle(&mut w, 33);
    assert!(from_axis(&w) > 60.0, "let go, the plate is still {} units from its axis", from_axis(&w));
    w.set_constraint_enabled(hinge, true);
    settle(&mut w, 66);
    assert!((from_axis(&w) - 23.7).abs() < 1.0, "taken back, the plate is {} units from its axis", from_axis(&w));

    for (x, world_first) in [(1200.0, true), (1400.0, false)] {
        let b = add(&mut w, x);
        let (first, second) = if world_first { (ground, b) } else { (b, ground) };
        let slider = w.add_slider(first, second, [x, 0.0, 100.0], [x, 0.0, 0.0], plain).unwrap();
        w.set_slider_limits(slider, [0.0, 50.0]);
        settle(&mut w, 133);
        let z = w.get_pos_ang(b).unwrap().0[2];
        assert!((z - 50.0).abs() < 1.0, "a slider that stops after 50 units went {}", 100.0 - z);
    }
}

/// Measured on stock: what one load of a pulley gives, the other one takes, `ratio` times, but both feel the same pull. Two
/// loads of the same weight hang still even with a ratio of 2.
#[test]
fn a_pulley_hangs_two_loads_from_one_rope() {
    let ball = CollisionShape::sphere(10.0);
    for (masses, ratio, longer, fall) in [([50.0, 50.0], 1.0, 0.0, [0.0, 0.0]), ([100.0, 50.0], 1.0, 0.0, [61.0, -61.0]), ([50.0, 50.0], 2.0, 0.0, [0.0, 0.0]), ([50.0, 100.0], 2.0, 0.0, [-91.0, 46.0]), ([50.0, 50.0], 1.0, 50.0, [25.0, 25.0])] {
        let mut w = PhysWorld::new();
        let loads = [0, 1].map(|i| w.add_body(&ball, masses[i], [150.0 * i as f32, 0.0, 1000.0], [0.0; 3], 1).unwrap());
        let wheels = [[0.0, 0.0, 1200.0], [150.0, 0.0, 1200.0]];
        w.add_pulley(loads[0], loads[1], [0.0; 3], [0.0; 3], wheels, ratio, 200.0 + 200.0 * ratio + longer, ConstraintParams::default()).unwrap();
        settle(&mut w, 51);
        let gave = loads.map(|b| 1000.0 - w.get_pos(b).unwrap()[2]);
        assert!((0..2).all(|i| (gave[i] - fall[i]).abs() < 4.0), "loads of {masses:?} kg with a ratio of {ratio} went down by {gave:?}, and by {fall:?} on stock");
        assert!((gave[0] + gave[1] * ratio - longer).abs() < 1.0, "the rope changed by {}", gave[0] + gave[1] * ratio - longer);
    }
}

/// The limits, in pounds, that hold and do not hold a load of 200 kg on stock.
#[test]
fn constraints_break_under_the_loads_of_stock() {
    let ball = CollisionShape::sphere(10.0);
    let (at, above) = ([0.0, 0.0, 1000.0], [0.0, 0.0, 1200.0]);
    for (name, breaks, holds) in [("weld", 275.0, 286.0), ("ball socket", 275.0, 286.0), ("hinge", 275.0, 286.0), ("rope", 137.0, 144.0), ("pulley", 275.0, 286.0)] {
        for (limit, held) in [(breaks, false), (holds, true)] {
            let mut w = PhysWorld::new();
            let (ground, load) = (w.world_body(), w.add_body(&ball, 200.0, at, [0.0; 3], 1).unwrap());
            let params = ConstraintParams { force_limit: limit, ..Default::default() };
            let id = match name {
                "weld" => w.add_weld(load, ground, params),
                "ball socket" => w.add_ballsocket_world(load, ground, at, params),
                "hinge" => w.add_hinge(load, ground, at, [1.0, 0.0, 0.0], params),
                "rope" => w.add_rope(load, ground, [0.0; 3], above, 200.0, false, params),
                _ => {
                    let other = w.add_body(&ball, 200.0, [150.0, 0.0, 1000.0], [0.0; 3], 1).unwrap();
                    w.add_pulley(load, other, [0.0; 3], [0.0; 3], [above, [150.0, 0.0, 1200.0]], 1.0, 400.0, params)
                }
            };
            settle(&mut w, 30);
            assert_eq!(w.constraint_info(id.unwrap()).is_some(), held, "a {name} limited to {limit} pounds");
        }
    }
}

/// Read on stock: the limit that holds a plate of 200 kg given 300 degrees per second, alone or welded to another one, and at rest.
#[test]
fn torque_limits_hold_as_on_stock() {
    let plate = CollisionShape::cuboid([-23.73, -23.73, -1.5], [23.73, 23.73, 1.5]);
    let at = [0.0, 0.0, 1000.0];
    for (case, limit) in [("weld", 15970.0), ("far hinge", 15970.0), ("two", 8925.0), ("two, the other kicked", 8925.0), ("heavy", 14585.0)] {
        for (limit, held) in [(limit * 0.97, false), (limit * 1.03, true)] {
            let mut w = PhysWorld::new();
            let a = w.add_body(&plate, 200.0, at, [0.0; 3], 1).unwrap();
            let params = ConstraintParams { torque_limit: limit, nocollide: true, ..Default::default() };
            let other = match case {
                "weld" | "far hinge" => w.world_body(),
                _ => w.add_body(&plate, if case == "heavy" { 2000.0 } else { 200.0 }, [0.0, 0.0, 1010.0], [0.0; 3], 2).unwrap(),
            };
            let id = if case == "far hinge" { w.add_hinge(a, other, [0.0, 40.0, 1000.0], [0.0, 1.0, 0.0], params) } else { w.add_weld(a, other, params) }.unwrap();
            settle(&mut w, 10);
            assert!(w.constraint_info(id).is_some(), "{case}: broken at rest");
            w.set_angular_velocity(if case == "two, the other kicked" { other } else { a }, [300.0, 0.0, 0.0]);
            settle(&mut w, 10);
            assert_eq!(w.constraint_info(id).is_some(), held, "{case}: limited to {limit}");
        }
    }
    // At rest far from the axis, no limit is too small.
    let mut w = PhysWorld::new();
    let (ground, load) = (w.world_body(), w.add_body(&plate, 200.0, at, [0.0; 3], 1).unwrap());
    let id = w.add_hinge(load, ground, [0.0, 40.0, 1000.0], [0.0, 1.0, 0.0], ConstraintParams { torque_limit: 1.0, ..Default::default() }).unwrap();
    settle(&mut w, 66);
    assert!(w.constraint_info(id).is_some());
}

/// Measured on stock with plates of 200 kg that hang in a chain. In a constraint system, two joints that share a plate hold
/// twice what one alone does, and the lighter body of a joint counts alone: 176 pounds hold the lower of two plates there.
#[test]
fn the_joints_of_a_system_share_a_load() {
    let plate = CollisionShape::cuboid([-23.73, -23.73, -1.5], [23.73, 23.73, 1.5]);
    for (plates, limited, grouped, limit) in [(1, 0, true, 281.0), (2, 0, true, 282.0), (2, 1, true, 141.0), (2, 0, false, 562.0), (2, 1, false, 281.0)] {
        for (limit, held) in [(limit * 0.95, false), (limit * 1.05, true)] {
            let mut w = PhysWorld::new();
            let (mut above, mut joint) = (w.world_body(), None);
            for i in 0..plates {
                let at = if i == 0 { [0.0, 0.0, 1040.0] } else { [0.0, 0.0, -40.0] };
                let body = w.add_body(&plate, 200.0, [0.0, 0.0, 1000.0 - 80.0 * i as f32], [0.0; 3], i + 1).unwrap();
                let params = ConstraintParams { force_limit: if i == limited { limit } else { 0.0 }, grouped, ..Default::default() };
                let id = w.add_ballsocket(above, body, at, [0.0, 0.0, 40.0], params).unwrap();
                if i == limited {
                    joint = Some(id);
                }
                above = body;
            }
            settle(&mut w, 33);
            assert_eq!(w.constraint_info(joint.unwrap()).is_some(), held, "joint {limited} of {plates}, grouped {grouped}, limited to {limit}");
        }
    }
}

/// A step that a fast jointed object cuts in parts counted the last effort of a sleeping joint once for each part, and broke it.
#[test]
fn a_joint_at_rest_does_not_add_up_its_last_effort() {
    let mut w = PhysWorld::new();
    let world = w.world_body();
    let load = w.add_body(&CollisionShape::cuboid([-20.0; 3], [20.0; 3]), 200.0, [0.0, 0.0, 1000.0], [0.0; 3], 1).unwrap();
    let id = w.add_ballsocket(world, load, [0.0, 0.0, 1040.0], [0.0, 0.0, 40.0], ConstraintParams { force_limit: 300.0, ..Default::default() }).unwrap();
    settle(&mut w, 5);
    w.sleep(load);
    let fast = [0.0, 30.0].map(|x| w.add_body(&CollisionShape::cuboid([-8.0; 3], [8.0; 3]), 20.0, [500.0 + x, 0.0, 1000.0], [0.0; 3], 2).unwrap());
    w.add_weld(fast[0], fast[1], ConstraintParams::default()).unwrap();
    for b in fast {
        w.set_velocity(b, [0.0, 2000.0, 0.0]);
    }
    settle(&mut w, 10);
    assert!(w.is_asleep(load));
    assert!(w.constraint_info(id).is_some());
}

/// A plate of 3000 kg on four wheels with as many sides.
fn heavy_car(w: &mut PhysWorld, sides: i32, mass: f32) -> (BodyId, [BodyId; 4]) {
    let wheel = prism(sides, 19.57, 3.4);
    let plate = w.add_body(&CollisionShape::cuboid([-47.0, -95.0, -1.5], [47.0, 95.0, 1.5]), 3000.0, [0.0, 0.0, 19.7], [0.0; 3], 1).unwrap();
    let wheels = [(-62.0, -60.0), (-62.0, 60.0), (62.0, -60.0), (62.0, 60.0)].map(|(x, y)| {
        let e = w.add_body(&wheel, mass, [x, y, 19.7], [90.0, 0.0, 0.0], 1).unwrap();
        w.add_hinge(e, plate, [x, y, 19.7], [1.0, 0.0, 0.0], ConstraintParams { nocollide: true, ..Default::default() }).unwrap();
        e
    });
    (plate, wheels)
}

/// The speed of a heavy car cuts the steps finer, and its axles then sagged to three times their load and more, so it stayed in place.
/// A weak motor starts it too, forward and backward, although it cannot lift the plate over the first edge of the wheels.
#[test]
fn a_heavy_car_drives_on_motor_wheels() {
    for (torque, least) in [(2000.0, 200.0), (500.0, 40.0), (-500.0, 40.0)] {
        let mut w = field();
        let (plate, wheels) = heavy_car(&mut w, 32, 100.0);
        let mut sag = 0.0f32;
        for _ in 0..266 {
            for e in wheels {
                let a = w.get_angular_velocity(e).unwrap();
                w.set_angular_velocity(e, [a[0] - torque * DT, a[1], a[2]]);
            }
            w.step(DT);
            sag = sag.max(w.get_pos(wheels[0]).unwrap()[2] - w.get_pos(plate).unwrap()[2]);
        }
        let way = w.get_pos(plate).unwrap()[1] * torque.signum();
        assert!(way > least, "with a torque of {torque}, the car drove {way} units");
        assert!((1.5..4.0).contains(&sag), "the plate hung {sag} units under its wheels");
    }
}

/// On a slope of 3 degrees, a heavy car goes down on wheels that are nearly round, and stays on wheels of ten sides, as on stock.
#[test]
fn a_heavy_car_rolls_down_a_slope() {
    for (sides, rolls) in [(32, true), (16, true), (10, false)] {
        let mut w = field();
        let (plate, _) = heavy_car(&mut w, sides, 40.0);
        settle(&mut w, 66);
        let (sin, cos) = 3.0f32.to_radians().sin_cos();
        let start = w.get_pos(plate).unwrap()[1];
        w.set_gravity([0.0, 600.0 * sin, -600.0 * cos]);
        w.wake(plate);
        settle(&mut w, 266);
        let way = w.get_pos(plate).unwrap()[1] - start;
        assert_eq!(way > 100.0, rolls, "on wheels of {sides} sides, the car went {way} units");
    }
}

#[test]
fn angles_roundtrip() {
    let mut w = PhysWorld::new();
    let s = CollisionShape::cuboid([-1.0; 3], [1.0; 3]);
    let a = w.add_static(&s, [0.0; 3], [30.0, 45.0, 60.0], 0).unwrap();
    let ang = w.get_ang(a).unwrap();
    assert!((ang[0] - 30.0).abs() < 1e-3 && (ang[1] - 45.0).abs() < 1e-3 && (ang[2] - 60.0).abs() < 1e-3, "{ang:?}");
    let k = w.add_static(&CollisionShape::cuboid([0.0, -1.0, -1.0], [10.0, 1.0, 1.0]), [0.0; 3], [45.0, 90.0, 0.0], 0).unwrap();
    let (lo, hi) = w.get_aabb(k).unwrap();
    assert!(hi[1] > 6.0 && lo[2] < -6.0, "pitch down/yaw left mismatch {lo:?} {hi:?}");
}

#[test]
fn kinematic_pushes() {
    let mut w = PhysWorld::new();
    w.set_gravity([0.0, 0.0, 0.0]);
    let s = CollisionShape::cuboid([-10.0; 3], [10.0; 3]);
    let k = w.add_kinematic(&s, [0.0; 3], [0.0; 3], 1).unwrap();
    let d = w.add_body(&s, 10.0, [30.0, 0.0, 0.0], [0.0; 3], 2).unwrap();
    for i in 1..=66 {
        w.set_kinematic_target(k, [i as f32 * 2.0, 0.0, 0.0], [0.0; 3]);
        w.step(DT);
    }
    assert!((w.get_pos(k).unwrap()[0] - 132.0).abs() < 0.1);
    assert!(w.get_pos(d).unwrap()[0] > 140.0, "dynamic not pushed: {:?}", w.get_pos(d));
}

fn construct() -> Option<&'static (bsp::Bsp, BspCollision)> {
    static COL: OnceLock<Option<(bsp::Bsp, BspCollision)>> = OnceLock::new();
    COL.get_or_init(|| {
        let b = bsp::Bsp::open(game_dir().join("maps/gm_construct.bsp")).ok()?;
        let c = BspCollision::build(&b).ok()?;
        Some((b, c))
    })
    .as_ref()
}

#[test]
fn construct_displacements_are_sewn() {
    let Some((_, col)) = construct() else { return };
    assert!(col.displacements.len() > 50);
    let key = |v: &[f32; 3]| [(v[0] * 4.0).round() as i64, (v[1] * 4.0).round() as i64, (v[2] * 4.0).round() as i64];
    let mut owners: std::collections::HashMap<[i64; 3], Vec<usize>> = std::collections::HashMap::new();
    for (i, d) in col.displacements.iter().enumerate() {
        for v in &d.vertices {
            let e = owners.entry(key(v)).or_default();
            if !e.contains(&i) {
                e.push(i);
            }
        }
    }
    let shared = owners.values().filter(|o| o.len() > 1).count();
    let mut flat_xy: std::collections::HashMap<[i64; 2], Vec<i64>> = std::collections::HashMap::new();
    for d in &col.displacements {
        for v in &d.vertices {
            flat_xy.entry([(v[0] * 4.0).round() as i64, (v[1] * 4.0).round() as i64]).or_default().push((v[2] * 4.0).round() as i64);
        }
    }
    let torn = flat_xy.values().filter(|zs| zs.iter().any(|z| (z - zs[0]).abs() > 8)).count();
    assert!(shared > 200, "only {shared} shared displacement vertices");
    assert!(torn * 20 < shared, "{torn} torn seams vs {shared} shared");
}

#[test]
fn construct_brush_entities() {
    let Some((b, col)) = construct() else { return };
    let mut w = PhysWorld::new();
    w.load_bsp_collision(col.clone());
    let ents = b.entities();
    let models = b.models().unwrap();
    let mut placed = 0;
    let mut hits = 0;
    for e in &ents {
        let Some(m) = e.get("model").and_then(|m| m.strip_prefix('*')).and_then(|m| m.parse::<usize>().ok()) else { continue };
        if col.models.get(m).is_none_or(|bm| bm.hulls.is_empty()) {
            continue;
        }
        let origin = e.vector("origin").unwrap_or([0.0; 3]);
        let id = w.add_brush_model(m, origin, e.vector("angles").unwrap_or([0.0; 3]), physics::MotionType::Kinematic, m as u32).unwrap();
        let (lo, hi) = w.get_aabb(id).unwrap();
        let bm = &models[m];
        for k in 0..3 {
            assert!((lo[k] - (bm.mins[k] + origin[k])).abs() < 2.0, "model {m} axis {k}: aabb {lo:?}..{hi:?} vs dmodel {:?}..{:?} origin {origin:?}", bm.mins, bm.maxs);
        }
        let c = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5, hi[2] + 50.0];
        placed += 1;
        let Some(hit) = w.raycast_filtered(c, [c[0], c[1], lo[2] - 1.0], &|b, _| b == id) else { continue };
        assert_eq!(hit.body, id);
        assert_eq!(hit.user_data, m as u32);
        assert!(hit.pos[2] <= hi[2] + 0.5 && hit.pos[2] >= lo[2] - 0.5, "model {m} {} hit z {} aabb {lo:?}..{hi:?}", e.classname(), hit.pos[2]);
        hits += 1;
    }
    assert!(placed > 0 && hits * 2 >= placed, "{hits} hits of {placed} brush models");
}

#[test]
fn a_model_that_claims_billions_of_solids_is_refused() {
    let data: Vec<u8> = [16, 0, i32::MAX, 0].iter().flat_map(|v: &i32| v.to_le_bytes()).collect();
    assert!(PhyFile::parse(&data).is_err());
    // One solid of 8 bytes, whose header of 28 bytes is cut.
    let data: Vec<u8> = [16, 0, 1, 0, 8, i32::from_le_bytes(*b"VPHY"), 0].iter().flat_map(|v: &i32| v.to_le_bytes()).collect();
    assert!(PhyFile::parse(&data).is_err());
}

#[test]
fn brushes_that_claim_the_same_sides_do_not_freeze_the_load_of_a_map() {
    let put = |d: &mut Vec<u8>, v: &[i32]| v.iter().for_each(|v| d.extend(v.to_le_bytes()));
    let mut lumps: Vec<(usize, Vec<u8>)> = [1, 10, 14, 17, 18, 19].map(|l| (l, Vec::new())).into();
    // 200 planes around the origin, each with one side.
    for i in 0..200u16 {
        let (z, a) = (i as f32 / 100.0 - 0.995, i as f32 * 2.4);
        let r = (1.0 - z * z).sqrt();
        put(&mut lumps[0].1, &[r * a.cos(), r * a.sin(), z, 64.0].map(|v| v.to_bits() as i32));
        put(&mut lumps[0].1, &[5]);
        lumps[5].1.extend([i, 0, 0, 0].iter().flat_map(|v| v.to_le_bytes()));
    }
    // One leaf and one model with 3000 solid brushes, which all claim every side.
    const BRUSHES: u16 = 3000;
    lumps[1].1 = vec![0; 56];
    lumps[1].1[26..28].copy_from_slice(&BRUSHES.to_le_bytes());
    lumps[2].1 = vec![0; 48];
    lumps[2].1[36..40].copy_from_slice(&(-1i32).to_le_bytes());
    for i in 0..BRUSHES {
        lumps[3].1.extend(i.to_le_bytes());
        put(&mut lumps[4].1, &[0, i32::MAX, 1]);
    }
    let mut map = vec![0u8; 1036];
    map[..4].copy_from_slice(b"VBSP");
    map[4] = 20;
    for (l, data) in lumps {
        let head: Vec<u8> = [map.len() as i32, data.len() as i32].iter().flat_map(|v| v.to_le_bytes()).collect();
        map[8 + l * 16..16 + l * 16].copy_from_slice(&head);
        map.extend(data);
    }
    let map = bsp::Bsp::from_bytes(map).expect("map");
    let (done, wait) = std::sync::mpsc::channel();
    std::thread::spawn(move || done.send(physics::BspCollision::build(&map).map(|c| c.models[0].hulls.len()).unwrap_or(0)));
    let hulls = wait.recv_timeout(std::time::Duration::from_secs(20)).expect("still building");
    assert!((1..=2).contains(&hulls), "{hulls} hulls");
}

#[test]
fn physcollide_lump_matches_brushes() {
    let Some((b, col)) = construct() else { return };
    let models = physics::parse_physcollide_lump(b.lump(bsp::LUMP_PHYSCOLLIDE)).unwrap();
    assert!(!models.is_empty());
    let (idx, world) = &models[0];
    assert_eq!(*idx, 0);
    let convexes: usize = world.solids.iter().map(|s| s.convexes.len()).sum();
    assert!(convexes > 100, "physcollide world convexes {convexes}");
    let mut mn = [f32::MAX; 3];
    let mut mx = [f32::MIN; 3];
    for p in world.solids.iter().flat_map(|s| s.convexes.iter().flatten()) {
        for k in 0..3 {
            mn[k] = mn[k].min(p[k]);
            mx[k] = mx[k].max(p[k]);
        }
    }
    let mut bmn = [f32::MAX; 3];
    let mut bmx = [f32::MIN; 3];
    for f in &col.models[0].faces {
        for p in f {
            for k in 0..3 {
                bmn[k] = bmn[k].min(p[k]);
                bmx[k] = bmx[k].max(p[k]);
            }
        }
    }
    println!("physcollide {} solids {convexes} convexes {mn:?}..{mx:?}; brushes {bmn:?}..{bmx:?}", world.solids.len());
    for k in 0..3 {
        assert!((mn[k] - bmn[k]).abs() < 64.0 && (mx[k] - bmx[k]).abs() < 64.0, "axis {k}: physcollide {mn:?}..{mx:?} brushes {bmn:?}..{bmx:?}");
    }
}

#[test]
fn impact_speed_reported() {
    let mut w = PhysWorld::new();
    w.add_static(&CollisionShape::cuboid([-500.0, -500.0, -10.0], [500.0, 500.0, 0.0]), [0.0; 3], [0.0; 3], 7).unwrap();
    let b = w.add_body(&CollisionShape::cuboid([-10.0; 3], [10.0; 3]), 20.0, [0.0, 0.0, 310.0], [0.0; 3], 9).unwrap();
    let mut ev = None;
    for _ in 0..200 {
        w.step(DT);
        if let Some(e) = w.contacts_started().iter().find(|c| c.a == b || c.b == b) {
            ev = Some(*e);
            break;
        }
    }
    let e = ev.expect("impact event");
    let expected = (2.0f32 * 600.0 * 300.0).sqrt();
    assert!((e.speed - expected).abs() < expected * 0.1, "impact speed {} expected {}", e.speed, expected);
    assert!(e.user_a == 7 || e.user_b == 7);
    assert!(e.normal[2].abs() > 0.99);
    assert!(e.pos[2].abs() < 6.0, "contact z {}", e.pos[2]);
}

#[test]
fn model_traces_can_use_a_different_hull_from_the_sphere_body() {
    let mut w = PhysWorld::new();
    let sphere = CollisionShape::sphere(10.0);
    let body = w.add_body(&sphere, 30.0, [0.0; 3], [0.0; 3], 1).unwrap();
    let model = CollisionShape::cuboid([-20.0; 3], [20.0; 3]);
    let hull = w.body_hull_for_shape(body, &model).unwrap();
    let start = [-40.0, 0.0, 0.0];
    let end = [0.0; 3];
    let ray_hit = hull.sweep(start, end, [0.0; 3], [0.0; 3]).unwrap();
    assert!((ray_hit.0 - 0.5).abs() < 0.001);
    let position = [-20.95, 0.0, 0.0];
    let overlap = hull.sweep(position, position, [-1.0; 3], [1.0; 3]).unwrap();
    assert!(overlap.2);
    let sphere_hit = w.sweep_box_body(body, start, end, [0.0; 3], [0.0; 3]).unwrap();
    assert!((sphere_hit.0 - 0.75).abs() < 0.001);
}

#[test]
fn a_sweep_with_a_limit_only_leaves_out_hits_past_it() {
    let mut w = PhysWorld::new();
    let body = w.add_body(&CollisionShape::cuboid([-10.0; 3], [10.0; 3]), 30.0, [0.0; 3], [0.0, 30.0, 0.0], 1).unwrap();
    let (mut hits, mut past) = (0, 0);
    for i in 0..400 {
        let a = i as f32 * 0.37;
        let start = [a.cos() * 60.0, a.sin() * 60.0, (i % 7) as f32 * 4.0 - 12.0];
        // One in five starts inside.
        let start = if i % 5 == 0 { start.map(|v| v * 0.1) } else { start };
        let end = [-start[0] + (i % 11) as f32 * 3.0 - 15.0, -start[1], -start[2]];
        for half in [0.0, 3.0] {
            let sweep = |limit: f32| w.sweep_box_body_within(body, start, end, [-half; 3], [half; 3], limit);
            let all = w.sweep_box_body(body, start, end, [-half; 3], [half; 3]);
            for limit in [0.0, 0.2, 0.4, 0.6, 1.0] {
                match (all, sweep(limit)) {
                    (Some(hit), None) => {
                        assert!(hit.0 > limit, "{i}: {hit:?} left out with the limit {limit}");
                        past += 1;
                    }
                    (all, limited) => {
                        assert_eq!(all, limited, "{i}, limit {limit}");
                        hits += all.is_some() as usize;
                    }
                }
            }
        }
    }
    assert!(hits > 500 && past > 200, "{hits} hits, {past} left out");
}

/// As on stock, whatever the length of the trace.
#[test]
fn a_trace_that_starts_inside_a_body_has_no_normal() {
    let corners = (0..8).map(|i| std::array::from_fn(|k| if i >> k & 1 == 0 { -10.0 } else { 12.0 })).collect();
    for (name, shape) in [("box", CollisionShape::cuboid([-10.0; 3], [12.0; 3])), ("sphere", CollisionShape::sphere(12.0)), ("hull", CollisionShape::convex_hulls(vec![corners]))] {
        let mut w = PhysWorld::new();
        let body = w.add_body(&shape, 30.0, [0.0; 3], [0.0, 30.0, 0.0], 1).unwrap();
        for half in [0.0, 3.0] {
            for end in [[100.0, 20.0, 5.0], [1.0, 1.0, 1.0], [0.0; 3]] {
                assert_eq!(w.sweep_box_body(body, [0.0; 3], end, [-half; 3], [half; 3]), Some((0.0, [0.0; 3], true)), "{name}, half {half}, to {end:?}");
            }
            assert_eq!(w.sweep_box_body(body, [50.0, 0.0, 0.0], [50.0, 0.0, 0.0], [-half; 3], [half; 3]), None, "{name}, half {half}");
            let (f, n, inside) = w.sweep_box_body(body, [50.0, 0.0, 0.0], [0.0; 3], [-half; 3], [half; 3]).unwrap();
            assert!(f > 0.5 && n[0] > 0.8 && !inside, "{name}, half {half}: {f} {n:?}");
        }
        assert_eq!(w.raycast_bodies([0.0; 3], [0.0; 3], &[body]).map(|h| (h.fraction, h.normal)), Some((0.0, [0.0; 3])), "{name}");
    }
}

#[test]
fn a_moved_body_is_hit_at_its_new_place_before_the_next_step() {
    let mut w = PhysWorld::new();
    // Off the center of the body, so the turn moves it too: around (0, 20) once the body has turned.
    let body = w.add_body(&CollisionShape::cuboid([10.0, -5.0, -5.0], [30.0, 5.0, 5.0]), 30.0, [0.0; 3], [0.0; 3], 1).unwrap();
    w.step(DT);
    let to = [500.0, 0.0, 0.0];
    w.set_pos_ang(body, to, [0.0, 90.0, 0.0]);
    for stepped in [false, true] {
        let hits = |x: f32, y: f32, half: f32| w.sweep_box_body(body, [x, y, 100.0], [x, y, -100.0], [-half; 3], [half; 3]).is_some();
        for half in [0.0, 2.0] {
            assert!(hits(500.0, 20.0, half), "stepped {stepped}, box {half}: missed at the new place");
            assert!(!hits(20.0, 0.0, half), "stepped {stepped}, box {half}: hit at the old place");
        }
        assert!(w.raycast_bodies([500.0, 20.0, 100.0], [500.0, 20.0, -100.0], &[body]).is_some(), "stepped {stepped}");
        assert!(w.raycast_bodies([20.0, 0.0, 100.0], [20.0, 0.0, -100.0], &[body]).is_none(), "stepped {stepped}");
        let hull = w.body_hull(body).unwrap();
        assert!(hull.sweep([500.0, 20.0, 100.0], [500.0, 20.0, -100.0], [0.0; 3], [0.0; 3]).is_some(), "stepped {stepped}");
        for (lo, hi) in [w.get_aabb(body).unwrap(), (hull.mins, hull.maxs)] {
            assert!((lo[0] - 495.0).abs() < 1.0 && (hi[0] - 505.0).abs() < 1.0 && (lo[1] - 10.0).abs() < 1.0 && (hi[1] - 30.0).abs() < 1.0, "stepped {stepped}: {lo:?} {hi:?}");
        }
        w.set_gravity([0.0; 3]);
        w.set_velocity(body, [0.0; 3]);
        w.step(DT);
    }
}

#[test]
fn impact_preserves_the_pre_collision_velocity_of_a_sleeping_body() {
    let mut w = PhysWorld::new();
    w.set_gravity([0.0; 3]);
    let shape = CollisionShape::sphere(10.0);
    let target = w.add_body(&shape, 30.0, [0.0; 3], [0.0; 3], 1).unwrap();
    let mover = w.add_body(&shape, 85.0, [-44.0, 0.0, 0.0], [0.0; 3], 2).unwrap();
    for _ in 0..120 {
        w.step(DT);
    }
    assert!(w.is_asleep(target));
    w.set_velocity(mover, [200.0, 0.0, 0.0]);
    let contact = (0..60).find_map(|_| {
        w.step(DT);
        w.contacts_started().iter().find(|c| (c.a == target && c.b == mover) || (c.b == target && c.a == mover)).copied()
    }).expect("impact event for a previously sleeping target");
    let (before, after, incoming) = if contact.a == target {
        (contact.pre_vel_a, contact.post_vel_a, contact.pre_vel_b)
    } else {
        (contact.pre_vel_b, contact.post_vel_b, contact.pre_vel_a)
    };
    assert_eq!(before, [0.0; 3]);
    assert!(after[0] > 10.0, "target did not receive an impulse: {after:?}");
    assert!(incoming[0] > 190.0 && (contact.speed - incoming[0]).abs() < 0.1, "reported speed {}", contact.speed);
}

#[test]
fn mass_and_material() {
    let mut w = PhysWorld::new();
    let b = w.add_body(&CollisionShape::cuboid([-10.0; 3], [10.0; 3]), 20.0, [0.0; 3], [0.0; 3], 1).unwrap();
    let i0 = w.get_inertia(b).unwrap();
    w.set_mass(b, 40.0);
    assert_eq!(w.get_mass(b), Some(40.0));
    let i1 = w.get_inertia(b).unwrap();
    assert!((i1[0] / i0[0] - 2.0).abs() < 0.01, "inertia {i0:?} -> {i1:?}");
    // Read on the stock server: the length of the two second moments, not their sum.
    let expected = 20.0 * (20.0f32 * 20.0 / 12.0).hypot(20.0 * 20.0 / 12.0) * physics::INCHES_TO_METERS * physics::INCHES_TO_METERS;
    assert!((i0[0] - expected).abs() < expected * 0.01, "box inertia {} expected {}", i0[0], expected);
    w.set_material(b, physics::Material { friction: 0.3, elasticity: 0.5 });
    let m = w.get_material(b).unwrap();
    assert!((m.friction - 0.3).abs() < 1e-6 && (m.elasticity - 0.5).abs() < 1e-6);
    w.enable_gravity(b, false);
    w.apply_force_center(b, [400.0, 0.0, 0.0]);
    let v = w.get_velocity(b).unwrap();
    assert!((v[0] - 10.0).abs() < 1e-3, "impulse/mass velocity {v:?}");
    w.set_local_angular_velocity(b, [0.0, 0.0, 90.0]);
    let av = w.get_angular_velocity(b).unwrap();
    assert!((av[2] - 90.0).abs() < 1e-3);
}

#[test]
fn world_is_send_sync() {
    fn check<T: Send + Sync>() {}
    check::<PhysWorld>();
    check::<CollisionShape>();
    check::<BspCollision>();
}

/// Flat ground of the map, of grass: it gives back less than the ground made by `add_static`, which is a prop.
fn grass() -> PhysWorld {
    let mut w = PhysWorld::new();
    w.add_surface_data(r#"grass { "elasticity" "0.01" "friction" "0.8" }"#);
    let grass = w.surfaces().index_of("grass");
    let r = 4000.0;
    let ground = physics::BrushModel {
        hulls: vec![physics::BrushHull::Box { mins: [-r, -r, -16.0], maxs: [r, r, 0.0] }],
        faces: vec![vec![[-r, -r, 0.0], [r, -r, 0.0], [r, r, 0.0], [-r, r, 0.0]]],
        face_tex: vec![0],
        face_normal: vec![[0.0, 0.0, 1.0]],
        face_hull: vec![0],
        ..Default::default()
    };
    w.load_bsp_collision_surfaces(BspCollision { models: vec![ground], ..Default::default() }, vec![grass], Vec::new());
    w
}

fn bouncy_world() -> (PhysWorld, physics::BodyId) {
    let mut w = PhysWorld::new();
    w.add_surface_data("\"metal_bouncy\" { \"elasticity\" \"1000\" \"friction\" \"0\" \"density\" \"10000\" }");
    w.add_static(&CollisionShape::cuboid([-500.0, -500.0, -10.0], [500.0, 500.0, 0.0]), [0.0; 3], [0.0; 3], 0).unwrap();
    let surf = w.surfaces().index_of("metal_bouncy");
    let params = physics::BodyParams { mass: 100.0, surface: surf, ..Default::default() };
    let b = w.add_body_with(&CollisionShape::sphere(15.0), physics::MotionType::Dynamic, &params, [0.0, 0.0, 315.0], [0.0; 3], 5).unwrap();
    (w, b)
}

#[test]
fn bouncy_ball_rebounds() {
    let (mut w, b) = bouncy_world();
    let mut bounced = false;
    let mut peak = 0.0f32;
    let mut events = 0;
    for _ in 0..66 * 4 {
        w.step(DT);
        events += w.contacts_started().iter().filter(|c| c.a == b || c.b == b).count();
        let z = w.get_pos(b).unwrap()[2] - 15.0;
        let vz = w.get_velocity(b).unwrap()[2];
        if !bounced && vz > 0.0 && z < 50.0 {
            bounced = true;
        }
        if bounced {
            peak = peak.max(z);
        }
    }
    assert!(bounced, "ball never bounced");
    assert!(events >= 1, "no collision events");
    assert!(peak > 200.0 && peak < 305.0, "rebound peak {peak}");
}

#[test]
fn default_material_barely_bounces() {
    let mut w = grass();
    let params = physics::BodyParams { mass: 20.0, ..Default::default() };
    let b = w.add_body_with(&CollisionShape::cuboid([-10.0; 3], [10.0; 3]), physics::MotionType::Dynamic, &params, [0.0, 0.0, 210.0], [0.0; 3], 5).unwrap();
    let mut up = 0.0f32;
    for _ in 0..66 * 3 {
        w.step(DT);
        up = up.max(w.get_velocity(b).unwrap()[2]);
    }
    // It lands at 490. On stock a cube keeps 0.16 of its speed.
    assert!(up > 50.0 && up < 110.0, "rebound speed {up}");
}

/// An object dropped upright started to spin at the first touch, for four reasons: the contacts
/// of its base were solved one after the other, a face near the ground kept a single point, and
/// the points of a wide base were lost far from the middle of a map or on a prop made of parts.
///
/// The corners of a base hit one after the other on stock too, so it spins a little and a bottle
/// often falls over there. A drum, a crate or a locker never does.
#[test]
fn a_wide_object_dropped_upright_stays_upright() {
    // A ground like the one of gm_flatgrass: two triangles, 400 meters wide, 325 below the origin.
    let (r, z) = (8192.0, -12800.0);
    let ground = physics::BrushModel {
        hulls: vec![physics::BrushHull::Box { mins: [-r, -r, z - 16.0], maxs: [r, r, z] }],
        faces: vec![vec![[-r, -r, z], [r, -r, z], [r, r, z], [-r, r, z]]],
        face_tex: vec![-1],
        face_normal: vec![[0.0, 0.0, 1.0]],
        face_hull: vec![0],
        ..Default::default()
    };
    let map = BspCollision { models: vec![ground], ..Default::default() };
    let prism = |sides: usize, radius: f32, low: f32, high: f32| -> Vec<[f32; 3]> {
        (0..sides * 2).map(|i| {
            let (sin, cos) = (std::f32::consts::TAU * (i / 2) as f32 / sides as f32).sin_cos();
            [cos * radius, sin * radius, if i % 2 == 0 { low } else { high }]
        }).collect()
    };
    // As large as a wooden crate.
    let mut cone = prism(12, 20.0, -19.9, 20.0);
    cone.push([0.0, 0.0, -20.0]);
    let shapes = [
        ("4 sides", vec![prism(4, 28.0, -20.0, 20.0)]),
        ("6 sides", vec![prism(6, 22.0, -20.0, 20.0)]),
        ("12 sides", vec![prism(12, 22.0, -20.0, 20.0)]),
        ("conical base", vec![cone]),
        ("two parts", vec![prism(8, 20.0, -20.0, 0.0), prism(8, 22.0, 0.0, 20.0)]),
    ];
    let mut failures = Vec::new();
    for (name, hulls) in shapes {
        let shape = CollisionShape::convex_hulls(hulls);
        for elasticity in [0.0, 0.25, 0.5] {
            for height in [3.0, 6.0, 10.0, 20.0, 40.0] {
                // Far from the middle, then across the edge of the two triangles.
                for (at, most) in [([4137.0, -6863.0], 160.0), ([100.0, 100.0], 550.0)] {
                    let mut w = PhysWorld::new();
                    w.load_bsp_collision(map.clone());
                    let b = w.add_body(&shape, 50.0, [at[0], at[1], z + height + 20.0], [0.0; 3], 5).unwrap();
                    w.set_material(b, physics::Material { friction: 0.8, elasticity });
                    let mut spin = 0.0f32;
                    for _ in 0..66 * 3 {
                        w.step(DT);
                        spin = spin.max(w.get_angular_velocity(b).unwrap().iter().map(|v| v * v).sum::<f32>().sqrt());
                    }
                    let up = w.get_pos(b).unwrap()[2] - z - 20.0;
                    // On stock a wooden crate spins at 159 degrees per second. Each triangle has its
                    // own contacts, solved one triangle after the other, so it spins more there.
                    if spin > most || !(-0.1..0.7).contains(&up) {
                        failures.push(format!("{name}, elasticity {elasticity}, from {height} at {at:?}: spin {spin:.0}, {up:.2} above the ground"));
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{} of 150:\n{}", failures.len(), failures.join("\n"));
}

/// The base of a hull with more than four corners was held by four neighbours, all on one side: a can and a barrel
/// fell over there.
#[test]
fn a_base_with_many_corners_is_held_all_around() {
    for (sides, radius, half) in [(6, 1.9, 3.2), (8, 4.0, 6.0), (16, 14.0, 22.0f32)] {
        let hull = (0..sides * 2).map(|i| {
            let (sin, cos) = (std::f32::consts::TAU * (i / 2) as f32 / sides as f32).sin_cos();
            [cos * radius, sin * radius, if i % 2 == 0 { -half } else { half }]
        }).collect();
        let shape = CollisionShape::convex_hulls(vec![hull]);
        for yaw in [0.0, 37.0, 90.0, 200.0] {
            let mut w = grass();
            let b = w.add_body(&shape, 5.0, [0.0, 0.0, half + 3.0], [0.0, yaw, 0.0], 5).unwrap();
            w.set_material(b, physics::Material { friction: 0.8, elasticity: 0.25 });
            for _ in 0..66 * 3 {
                w.step(DT);
            }
            let at = w.get_pos(b).unwrap();
            let name = format!("{sides} sides turned by {yaw}, at {at:?}");
            assert!((0.0..0.7).contains(&(at[2] - half)) && at[0].hypot(at[1]) < 2.0, "{name}");
            // The middle of the base is inside of the points that hold it: some are found on each side.
            let points: Vec<_> = w.body_contacts(b).iter().map(|c| [c.point[0] - at[0], c.point[1] - at[1]]).collect();
            for (x, y) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                assert!(points.iter().any(|p| p[0] * x + p[1] * y > radius * 0.3), "{name}: {points:?}");
            }
        }
    }
}

#[test]
fn a_body_that_slides_reports_the_energy_of_its_friction() {
    let mut w = PhysWorld::new();
    let ground = w.add_static(&CollisionShape::cuboid([-4000.0, -4000.0, -64.0], [4000.0, 4000.0, 0.0]), [0.0; 3], [0.0; 3], 0).unwrap();
    let shape = CollisionShape::cuboid([-20.0; 3], [20.0; 3]);
    let light = w.add_body(&shape, 10.0, [0.0, 0.0, 20.2], [0.0; 3], 5).unwrap();
    let heavy = w.add_body(&shape, 500.0, [0.0, 300.0, 20.2], [0.0; 3], 6).unwrap();
    let still = w.add_body(&shape, 30.0, [0.0, 600.0, 20.2], [0.0; 3], 7).unwrap();
    for b in [ground, light, heavy, still] {
        w.set_material(b, physics::Material { friction: 0.8, elasticity: 0.0 });
    }
    settle(&mut w, 20);
    for b in [light, heavy] {
        w.set_velocity(b, [200.0, 0.0, 0.0]);
    }
    settle(&mut w, 5);
    let before = w.get_velocity(light).unwrap()[0];
    w.step(DT);
    let after = w.get_velocity(light).unwrap()[0];
    let expected = (before - after) / DT * after;
    let found: Vec<(u32, f32)> = w.scrapes().iter().map(|s| (s.user, s.energy / expected)).collect();
    assert!(found.len() == 2 && found.iter().all(|(user, share)| [5, 6].contains(user) && (0.8..1.1).contains(share)), "expected {expected}: {found:?}");
    settle(&mut w, 66 * 2);
    assert!(w.scrapes().is_empty(), "{:?}", w.scrapes());
}

/// What a body that lands keeps of its speed must not depend on when it touches the ground in the
/// step: friction took anything from a tenth to the whole of its share.
#[test]
fn a_body_that_lands_flat_is_slowed_down_the_same_at_any_moment() {
    let shape = CollisionShape::cuboid([-3.0, -4.5, -1.3], [3.0, 4.5, 1.3]);
    for k in 0..24 {
        let mut w = grass();
        let b = w.add_body(&shape, 1.0, [0.0, 0.0, 40.0 + k as f32 * 0.25], [0.0; 3], 5).unwrap();
        w.set_material(b, physics::Material { friction: 0.8, elasticity: 0.1 });
        w.set_velocity(b, [450.0, 0.0, -200.0]);
        let mut last = [0.0f32; 3];
        let (before, after) = loop {
            w.step(DT);
            let v = w.get_velocity(b).unwrap();
            if v[2] > last[2] + 20.0 {
                break (last, v);
            }
            last = v;
        };
        let bounce = -after[2] / before[2];
        let friction = (before[0] - after[0]) / (after[2] - before[2]);
        // On stock, this box thrown in the same way on grass: 0.35 and 0.51.
        assert!((bounce - 0.33).abs() < 0.12 && (friction - 0.52).abs() < 0.05, "from {}: bounce {bounce:.2}, friction {friction:.2}, {before:?} {after:?}", 40.0 + k as f32 * 0.25);
        let spin = w.get_angular_velocity(b).unwrap();
        assert!(spin[1] > 150.0 && spin.iter().all(|v| v.abs() < 1200.0), "it pitches forward, at 415 to 518 on stock: {spin:?}");
    }
}

#[test]
fn a_box_dropped_flat_does_not_slide_away() {
    for half in [[8.0, 8.0, 8.0], [20.0, 20.0, 20.0], [10.0, 5.0, 5.0], [24.0, 12.0, 3.0], [3.0, 4.5, 1.3f32]] {
        // On stock, wood keeps 0.17 to 0.29 of its speed, a can 0.17 to 0.23, and the material of the bouncy balls 0.80 to 0.91.
        for (elasticity, low, high) in [(0.1, 0.12, 0.35), (0.99, 0.12, 0.35), (1000.0, 0.65, 1.0)] {
            for (height, yaw) in [10.0, 20.0, 52.0, 100.0].into_iter().flat_map(|h| [0.0, 37.0, 90.0, 200.0].map(|yaw| (h, yaw))) {
                let mut w = grass();
                let b = w.add_body(&CollisionShape::cuboid(half.map(|v| -v), half), 40.0, [0.0, 0.0, half[2] + height], [0.0, yaw, 0.0], 5).unwrap();
                w.set_material(b, physics::Material { friction: 0.8, elasticity });
                let (mut last, mut bounce) = (0.0, None);
                for _ in 0..66 * 3 {
                    w.step(DT);
                    let v = w.get_velocity(b).unwrap()[2];
                    if bounce.is_none() && v > last + 20.0 {
                        bounce = Some(v / (2.0 * 600.0 * height as f32).sqrt());
                    }
                    last = v;
                }
                let bounce = bounce.unwrap();
                let at = w.get_pos(b).unwrap();
                let slid = at[0].hypot(at[1]);
                let name = format!("{half:?}, elasticity {elasticity}, from {height}, turned by {yaw}: bounce {bounce:.2}, slid {slid:.1}");
                assert!((low..=high).contains(&bounce), "{name}");
                // On stock: 1.5 units from 52 and 3 from 100. What bounces for long also goes far there.
                assert!(elasticity == 1000.0 || slid < 1.5 + height * 0.045, "{name}");
            }
        }
    }
}

#[test]
fn prop_rebound_follows_motion_state_and_both_materials() {
    for (frozen, top_elasticity, lower_elasticity, top_vz, lower_vz) in [
        (false, 0.25, 0.25, -90.0, -150.0),
        (false, 0.01, 0.2, -114.633, -125.367),
        // Measured on stock: a ball of tile keeps 0.297 of its speed on a frozen ball, and 0.173 on a frozen crate.
        (true, 0.2, 0.25, 53.666, 0.0),
        (true, 0.3, 0.1, 41.569, 0.0),
    ] {
        let mut world = PhysWorld::new();
        world.set_gravity([0.0; 3]);
        let lower = world.add_body(&CollisionShape::cuboid([-30.0, -30.0, -8.0], [30.0, 30.0, 8.0]),
            50.0, [0.0; 3], [0.0; 3], 1).unwrap();
        let top = world.add_body(&CollisionShape::sphere(10.0), 50.0, [0.0, 0.0, 66.0], [0.0; 3], 2).unwrap();
        world.set_material(lower, physics::Material { friction: 0.0, elasticity: lower_elasticity });
        world.set_material(top, physics::Material { friction: 0.0, elasticity: top_elasticity });
        world.set_drag_enabled(top, false);
        world.set_drag_enabled(lower, false);
        world.enable_motion(lower, false);
        world.enable_motion(lower, !frozen);
        world.set_velocity(top, [0.0, 0.0, -240.0]);
        settle(&mut world, 40);
        let actual_top = world.get_velocity(top).unwrap()[2];
        let actual_lower = world.get_velocity(lower).unwrap()[2];
        assert!((actual_top - top_vz).abs() < 0.8, "top speed {actual_top} vs {top_vz}");
        assert!((actual_lower - lower_vz).abs() < 0.8, "lower speed {actual_lower} vs {lower_vz}");
    }
}

#[test]
fn world_terrain_rebound_matches_the_material_floor_and_cap() {
    for (terrain_elasticity, body_elasticity, expected) in [(0.01, 0.25, 48.0), (0.2, 0.25, 53.666), (0.01, 1000.0, 240.0)] {
        let mut world = PhysWorld::new();
        world.set_gravity([0.0; 3]);
        world.add_surface_data(&format!(r#"terrain {{ "elasticity" "{terrain_elasticity}" }}"#));
        let terrain = world.surfaces().index_of("terrain");
        let displacement = physics::Displacement {
            vertices: vec![[-100.0, -100.0, 0.0], [100.0, -100.0, 0.0], [100.0, 100.0, 0.0], [-100.0, 100.0, 0.0]],
            indices: vec![[0, 1, 2], [0, 2, 3]],
            texinfo: 0,
            ..Default::default()
        };
        let collision = physics::BspCollision { displacements: vec![displacement], ..Default::default() };
        world.load_bsp_collision_surfaces(collision, vec![terrain], Vec::new());
        let body = world.add_body(&CollisionShape::sphere(12.0), 50.0, [0.0, 0.0, 18.0], [0.0; 3], 1).unwrap();
        world.set_material(body, physics::Material { friction: 0.0, elasticity: body_elasticity });
        world.set_drag_enabled(body, false);
        world.set_velocity(body, [0.0, 0.0, -240.0]);
        settle(&mut world, 20);
        let rebound = world.get_velocity(body).unwrap()[2];
        assert!((rebound - expected).abs() < 0.02, "terrain rebound {rebound} vs {expected}");
    }
}

/// A single corner bounces like a ball only right under the center of the body. Else it leaves with what the materials
/// give back, and the body turns. The numbers are those of stock, for a wooden cube on grass.
#[test]
fn a_corner_of_a_tilted_box_does_not_bounce_like_a_ball() {
    for (pitch, roll, low, high) in [(24.0, 24.0, -0.12, -0.03), (35.264, 45.0, 0.17, 0.25)] {
        for speed in [120.0, 240.0, 400.0] {
            let mut world = grass();
            world.set_gravity([0.0; 3]);
            let cube = CollisionShape::cuboid([-12.0; 3], [12.0; 3]);
            let body = world.add_body(&cube, 50.0, [30.0, -20.0, 26.0], [pitch, 0.0, roll], 1).unwrap();
            world.set_material(body, physics::Material { friction: 0.8, elasticity: 0.1 });
            world.set_drag_enabled(body, false);
            world.set_velocity(body, [0.0, 0.0, -speed]);
            let mut kept = -1.0;
            for _ in 0..20 {
                world.step(DT);
                kept = world.get_velocity(body).unwrap()[2] / speed;
                if kept > -0.99 {
                    break;
                }
            }
            assert!((low..high).contains(&kept), "turned by {pitch} and {roll}, at {speed}: {kept}");
        }
    }
}

#[test]
fn zero_force_spring_does_not_lock_bodies() {
    for stretch_only in [false, true] {
        let mut w = PhysWorld::new();
        w.set_gravity([0.0; 3]);
        let shape = CollisionShape::sphere(10.0);
        let params = physics::BodyParams { mass: 200.0, damping: 0.0, drag: 0.0, ..Default::default() };
        let a = w.add_body_with(&shape, physics::MotionType::Dynamic, &params, [0.0; 3], [0.0; 3], 1).unwrap();
        let b = w.add_body_with(&shape, physics::MotionType::Dynamic, &params, [64.0, 0.0, 0.0], [0.0; 3], 2).unwrap();
        let spring = physics::SpringParams { rest_length: 60.0, stiffness: 0.0, damping: 0.0, relative_damping: 0.0, stretch_only };
        let id = w.add_spring(a, b, [0.0; 3], [0.0; 3], spring, ConstraintParams::default()).unwrap();
        w.set_velocity(b, [100.0, 0.0, 0.0]);
        w.step(DT);
        assert!(w.get_velocity(a).unwrap()[0].abs() < 0.001);
        assert!((w.get_velocity(b).unwrap()[0] - 100.0).abs() < 0.001);
        w.set_spring_params(id, None, Some(10_000.0), None);
        w.step(DT);
        assert!(w.get_velocity(a).unwrap()[0] > 0.5);
        w.set_spring_params(id, None, Some(0.0), None);
        w.set_velocity(a, [0.0; 3]);
        w.set_velocity(b, [100.0, 0.0, 0.0]);
        w.step(DT);
        assert!(w.get_velocity(a).unwrap()[0].abs() < 0.001);
        assert!((w.get_velocity(b).unwrap()[0] - 100.0).abs() < 0.001);
    }
}

#[test]
fn air_drag_limits_fall_speed() {
    let mut w = PhysWorld::new();
    let params = physics::BodyParams { mass: 30.0, damping: 0.0, rot_damping: 0.0, ..Default::default() };
    let b = w.add_body_with(&CollisionShape::cuboid([-20.0; 3], [20.0; 3]), physics::MotionType::Dynamic, &params, [0.0, 0.0, 0.0], [0.0; 3], 5).unwrap();
    w.set_allow_sleep(b, false);
    for _ in 0..66 * 20 {
        w.step(DT);
    }
    let vz = -w.get_velocity(b).unwrap()[2];
    let side = 40.0 * physics::INCHES_TO_METERS;
    let terminal = (600.0 * physics::INCHES_TO_METERS * 30.0 / (0.5 * 2.0 * side * side)).sqrt() * physics::METERS_TO_INCHES;
    assert!((vz - terminal).abs() < terminal * 0.05, "fall speed {vz} expected terminal {terminal}");
    w.set_drag_enabled(b, false);
    for _ in 0..66 {
        w.step(DT);
    }
    assert!(-w.get_velocity(b).unwrap()[2] > vz + 500.0);
}

fn pile(mode: u32) -> f64 {
    let Some((crate_phy, _)) = phy("models/props_junk/wood_crate001a.mdl") else { return 0.0 };
    let Some((drum_phy, _)) = phy("models/props_c17/oildrum001.mdl") else { return 0.0 };
    let mut w = PhysWorld::new();
    w.add_surface_data("\"Wood_Crate\" { \"elasticity\" \"0.1\" } \"metal_barrel\" { \"elasticity\" \"0.1\" }");
    w.add_static(&CollisionShape::cuboid([-5000.0, -5000.0, -10.0], [5000.0, 5000.0, 0.0]), [0.0; 3], [0.0; 3], 0).unwrap();
    let shapes = [(CollisionShape::from_phy_solid(&crate_phy.solids[0]), &crate_phy), (CollisionShape::from_phy_solid(&drum_phy.solids[0]), &drum_phy)];
    let mut n = 0;
    for i in 0..25 {
        for j in 0..25 {
            for h in 0..4 {
                if n >= 500 {
                    continue;
                }
                n += 1;
                let (s, p) = &shapes[h % 2];
                let pos = [i as f32 * 45.0, j as f32 * 45.0, 100.0 + h as f32 * 60.0];
                let b = if mode == 0 {
                    w.add_body(s, 30.0, pos, [0.0; 3], 1).unwrap()
                } else {
                    let mut bp = physics::BodyParams { mass: 30.0, damping: 0.0, rot_damping: 0.0, surface: w.surfaces().index_of(&p.params[0].surfaceprop), ..Default::default() };
                    if mode == 2 {
                        bp.unit_inertia = Some(p.solids[0].rotation_inertia);
                        bp.mass_center = Some(p.solids[0].mass_center);
                    }
                    w.add_body_with(s, physics::MotionType::Dynamic, &bp, pos, [0.0; 3], 1).unwrap()
                };
                if mode == 0 {
                    w.set_material(b, physics::Material { friction: 0.8, elasticity: 0.0 });
                    w.set_drag_enabled(b, false);
                }
            }
        }
    }
    let t = std::time::Instant::now();
    for _ in 0..66 * 6 {
        w.step(DT);
    }
    t.elapsed().as_secs_f64() * 1000.0 / (66.0 * 6.0)
}

#[test]
#[ignore]
fn pile_perf() {
    for m in 0..3 {
        eprintln!("mode {m}: {:.3} ms/step", pile(m));
    }
}

/// A script may give any number to the physics; before the limits, these froze the step or ended the process.
#[test]
fn absurd_values_neither_freeze_nor_break_the_step() {
    let numbers = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX, 1e30, -1e30, 1e-40, 2147483648.0, -20000.0, 0.0];
    let seed = std::cell::Cell::new(1u32);
    let pick = || {
        seed.set(seed.get().wrapping_mul(1103515245).wrapping_add(12345));
        numbers[(seed.get() >> 16) as usize % numbers.len()]
    };
    let v = || [pick(), pick(), pick()];
    for with_map in [false, true] {
        let mut w = PhysWorld::new();
        if let (true, Some(map)) = (with_map, flatgrass()) {
            w.load_bsp_collision(map.clone());
        }
        let small = CollisionShape::cuboid([-12.0; 3], [12.0; 3]);
        let witness = w.add_body(&small, 50.0, [500.0, 500.0, -12000.0], [0.0; 3], 1).unwrap();
        for round in 0..150 {
            let shape = match round % 4 {
                0 => CollisionShape::cuboid(v(), v()),
                1 => CollisionShape::sphere(v()[0]),
                _ => small.clone(),
            };
            let (pos, ang) = (v(), v());
            let Some(b) = w.add_body(&shape, v()[0], if round % 2 == 0 { pos } else { [0.0, 0.0, -12280.0] }, ang, 2) else { continue };
            let other = w.add_body(&small, 10.0, [0.0, 0.0, -12270.0], [0.0; 3], 3).unwrap();
            match round % 10 {
                0 => w.set_pos(b, v()),
                1 => w.set_ang(b, v()),
                2 => w.set_velocity(b, v()),
                3 => w.set_angular_velocity(b, v()),
                4 => w.apply_force_offset(b, v(), v()),
                5 => w.set_mass(b, v()[0]),
                6 => w.set_inertia(b, v()),
                7 => w.set_pos_quat(b, v(), [pick(), pick(), pick(), pick()]),
                8 => drop(w.add_ballsocket(b, other, v(), v(), Default::default())),
                _ => w.set_damping(b, pick(), pick()),
            }
            let t = std::time::Instant::now();
            w.step(DT);
            w.raycast([0.0; 3], v(), &[]);
            w.step(DT);
            assert!(t.elapsed().as_secs() < 5, "round {round} took {:?}", t.elapsed());
            for id in [b, other, witness] {
                let (p, a) = w.get_pos_ang(id).unwrap();
                assert!(p.iter().chain(&a).all(|x| x.is_finite()), "round {round}: {p:?} {a:?}");
            }
            w.remove_body(b);
            w.remove_body(other);
        }
    }
}

/// A thrown prop reports its contact with an NPC. A player who walks into the NPC does not: both are shadows.
#[test]
fn shadows_do_not_report_their_contacts() {
    let mut world = PhysWorld::new();
    world.set_gravity([0.0; 3]);
    let hull = CollisionShape::cuboid([-13.0, -13.0, 0.0], [13.0, 13.0, 72.0]);
    world.add_body_with(&hull, physics::MotionType::Kinematic, &physics::BodyParams { mass: 85.0, ..Default::default() }, [0.0; 3], [0.0; 3], 1).unwrap();
    let player = world.add_player_shadow(2, [-60.0, 0.0, 0.0], [-16.0, -16.0, 0.0], [16.0, 16.0, 72.0], 85.0).unwrap();
    let prop = world.add_body(&CollisionShape::cuboid([-14.0; 3], [14.0; 3]), 30.0, [60.0, 0.0, 36.0], [0.0; 3], 3).unwrap();
    world.set_velocity(prop, [-400.0, 0.0, 0.0]);
    let mut seen = Vec::new();
    for tick in 1..60 {
        world.player_update(player, [-60.0 + 3.0 * tick as f32, 0.0, 0.0], [200.0, 0.0, 0.0], DT, None, true, true);
        world.step(DT);
        seen.extend(world.contacts_started().iter().map(|c| (c.user_a.min(c.user_b), c.user_a.max(c.user_b))));
    }
    assert!(seen.contains(&(1, 3)), "the prop and the NPC: {seen:?}");
    assert!(!seen.contains(&(1, 2)), "the player and the NPC: {seen:?}");
}

/// On stock, `wood_crate001a` thrown flat at 500 at a citizen of 70 kg hits with one corner and keeps 344, turns, then hits with the
/// opposite one and keeps 125. The citizen gets 67, then 161.
#[test]
fn a_flat_box_hits_a_character_twice() {
    let mut world = PhysWorld::new();
    world.set_gravity([0.0; 3]);
    let hull = CollisionShape::cuboid([-13.0, -13.0, 0.0], [13.0, 13.0, 72.0]);
    let npc = world.add_body_with(&hull, physics::MotionType::Kinematic, &physics::BodyParams { mass: 70.0, ..Default::default() }, [0.0; 3], [0.0; 3], 1).unwrap();
    world.set_character(npc);
    let crate_ = world.add_body(&CollisionShape::cuboid([-20.0; 3], [20.0; 3]), 30.0, [60.0, 0.0, 36.0], [0.0; 3], 2).unwrap();
    world.set_inertia(crate_, [3.6; 3]);
    world.set_velocity(crate_, [-500.0, 0.0, 0.0]);
    let mut blows = Vec::new();
    for _ in 0..10 {
        world.step(DT);
        blows.extend(world.contacts_started().iter().map(|c| {
            assert!(c.pos[1].abs() < 13.5 && (15.5..56.5).contains(&c.pos[2]), "a corner of the area where they meet: {:?}", c.pos);
            let (npc, before, after) = if c.user_a == 1 { (c.post_vel_a, c.pre_vel_b, c.post_vel_b) } else { (c.post_vel_b, c.pre_vel_a, c.post_vel_a) };
            (c.delta_time, -npc[0], -before[0], -after[0])
        }));
    }
    assert_eq!(blows.len(), 2, "{blows:?}");
    // It has slowed down a little on its way.
    let thrown = blows[0].2 / 500.0;
    let near = |i: usize, npc: f32, prop: f32| (blows[i].1 / thrown - npc).abs() < 12.0 && (blows[i].3 / thrown - prop).abs() < 30.0;
    assert!(near(0, 66.9, 343.8) && near(1, 160.6, 125.2), "{blows:?}");
    assert_eq!((blows[1].0, blows[1].2), (0.0, blows[0].3), "the second follows the first at once");
}

#[test]
fn a_body_put_to_sleep_keeps_its_joints_while_the_others_move() {
    let mut w = PhysWorld::new();
    w.add_static(&CollisionShape::cuboid([-2000.0, -2000.0, -10.0], [2000.0, 2000.0, 0.0]), [0.0; 3], [0.0; 3], 0);
    let s = CollisionShape::cuboid([-8.0, -4.0, -4.0], [8.0, 4.0, 4.0]);
    let b: Vec<_> = (0..4).map(|i| w.add_body(&s, 10.0, [i as f32 * 20.0, 0.0, 4.5], [0.0; 3], 1).unwrap()).collect();
    for i in 1..4 {
        w.add_ragdoll_joint(physics::RagdollJoint { child: b[i], parent: b[i - 1], parent_frame_pos: [20.0, 0.0, 0.0], parent_frame_quat: [0.0, 0.0, 0.0, 1.0], min_deg: [-40.0; 3], max_deg: [40.0; 3], friction: [0.2; 3], user_data: 1 }).unwrap();
    }
    settle(&mut w, 5);
    w.sleep(b[1]);
    assert!(w.is_asleep(b[1]), "a script that asks right after the call sees it asleep");
    w.set_velocity(b[0], [-400.0, 0.0, 100.0]);
    for step in 0..66 {
        w.step(DT);
        for i in 1..4 {
            let (p, c) = (w.get_pos(b[i - 1]).unwrap(), w.get_pos(b[i]).unwrap());
            let d = (0..3).map(|k| (p[k] - c[k]).powi(2)).sum::<f32>().sqrt();
            assert!((d - 20.0).abs() < 2.0 && c[2] > 0.0, "step {step}: solid {i} at {c:?}, {d} units from the one that holds it");
        }
    }
    // Nothing moves any more: all of them sleep, and at once when a script asks for it.
    for h in &b {
        w.sleep(*h);
    }
    w.step(DT);
    assert!(b.iter().all(|h| w.is_asleep(*h)) && !w.any_active());
}

/// A map lays objects on the ground that sleep before their first step: woken later, they fell 2.5 units into it, and a whole
/// temple of blocks welded together burst as it was pushed back out.
#[test]
fn what_starts_asleep_lies_on_the_ground_once_awake() {
    let mut w = PhysWorld::new();
    w.add_static(&CollisionShape::cuboid([-500.0, -500.0, -10.0], [500.0, 500.0, 0.0]), [0.0; 3], [0.0; 3], 0);
    let cube = CollisionShape::cuboid([-20.0; 3], [20.0; 3]);
    let pile = [20.0, 60.0, 100.0].map(|z| w.add_body(&cube, 5000.0, [0.0, 0.0, z], [0.0; 3], 1).unwrap());
    for b in pile {
        w.sleep(b);
    }
    settle(&mut w, 30);
    assert!(pile.iter().all(|b| w.is_asleep(*b)));
    w.wake(pile[0]);
    for step in 0..30 {
        w.step(DT);
        for (b, z) in pile.iter().zip([20.0, 60.0, 100.0]) {
            let at = w.get_pos(*b).unwrap()[2];
            // A contact keeps half a unit between its two objects, so the pile rises a little. It must not sink.
            assert!((-0.1..1.6).contains(&(at - z)), "step {step}: {at} instead of {z}");
        }
    }
}

/// As on stock: a map ties objects that start asleep, and none of them may move before something wakes them.
#[test]
fn ties_and_pairs_leave_the_sleeping_asleep() {
    type Tie = fn(&mut PhysWorld, physics::BodyId, physics::BodyId, ConstraintParams) -> Option<physics::ConstraintId>;
    let ties: [(&str, Tie); 6] = [
        ("ball socket", |w, a, b, p| w.add_ballsocket(a, b, [15.0, 0.0, 0.0], [-15.0, 0.0, 0.0], p)),
        ("rope", |w, a, b, p| w.add_rope(a, b, [0.0; 3], [0.0; 3], 20.0, false, p)),
        ("pulley", |w, a, b, p| w.add_pulley(a, b, [0.0; 3], [0.0; 3], [[0.0, 0.0, 300.0], [30.0, 0.0, 300.0]], 1.0, 350.0, p)),
        ("hinge", |w, a, b, p| w.add_hinge(a, b, [15.0, 0.0, 200.0], [0.0, 1.0, 0.0], p).inspect(|&id| w.set_hinge_friction(id, 5.0))),
        ("slider", |w, a, b, p| {
            w.add_slider(a, b, [0.0, 0.0, 200.0], [30.0, 0.0, 200.0], p).inspect(|&id| {
                w.set_slider_friction(id, 5.0);
                w.set_slider_limits(id, [0.0, 10.0]);
            })
        }),
        ("no collide", |w, a, b, _| {
            w.add_nocollide(a, b);
            None
        }),
    ];
    let pair = |w: &mut PhysWorld| [0.0, 30.0].map(|x| w.add_body(&CollisionShape::cuboid([-8.0; 3], [8.0; 3]), 20.0, [x, 0.0, 200.0], [0.0; 3], 1).unwrap());
    let heights = |w: &PhysWorld, pair: [physics::BodyId; 2]| pair.map(|h| w.get_pos(h).unwrap()[2]);
    for (name, tie) in ties {
        for late in [false, true] {
            let mut w = PhysWorld::new();
            let [a, b] = pair(&mut w);
            w.sleep(a);
            w.sleep(b);
            if late {
                settle(&mut w, 2);
            }
            let tied = tie(&mut w, a, b, ConstraintParams::default());
            settle(&mut w, 30);
            let at = heights(&w, [a, b]);
            assert!(w.is_asleep(a) && w.is_asleep(b) && at.iter().all(|z| *z > 199.0), "{name}: heights {at:?}");
            if tied.is_some() {
                w.wake(a);
                settle(&mut w, 2);
                assert!(!w.is_asleep(a) && !w.is_asleep(b), "{name}: one sleeps on, tied to the one that woke");
            } else {
                w.remove_nocollide(a, b);
                settle(&mut w, 2);
                assert!(w.is_asleep(a) && w.is_asleep(b), "{name}: its removal woke them");
            }
        }
    }
    // Tied to a body that moves, one that slept moves too.
    let mut w = PhysWorld::new();
    let [a, b] = pair(&mut w);
    w.sleep(b);
    settle(&mut w, 1);
    w.add_weld(a, b, ConstraintParams::default()).unwrap();
    settle(&mut w, 30);
    let at = heights(&w, [a, b]);
    assert!(at.iter().all(|z| *z < 150.0), "heights {at:?}");
}

/// A drum that carried another solid one flew away for ever: its own load pushed it at each step.
#[test]
fn what_an_object_carries_does_not_push_it() {
    let drift = |parents: &[(u32, u32)]| {
        let mut w = PhysWorld::new();
        let cube = CollisionShape::cuboid([-10.0; 3], [10.0; 3]);
        let load = w.add_body(&cube, 30.0, [0.0; 3], [0.0; 3], 5).unwrap();
        w.enable_gravity(load, false);
        let carried = [(6, 5.0), (7, -4.0)].map(|(entity, x)| (w.add_kinematic(&cube, [x, 0.0, 5.0], [0.0; 3], entity).unwrap(), x));
        for _ in 0..66 {
            w.set_roots(parents.iter().copied().collect());
            let at = w.get_pos(load).unwrap();
            for (b, x) in carried {
                w.follow_target(b, [at[0] + x, at[1], at[2] + 5.0], [0.0; 3]);
            }
            w.step(DT);
        }
        let at = w.get_pos(load).unwrap();
        at.iter().map(|v| v * v).sum::<f32>().sqrt()
    };
    assert!(drift(&[]) > 50.0, "two strangers push each other: {}", drift(&[]));
    assert!(drift(&[(6, 5), (7, 5)]) < 0.01, "not those of one family: {}", drift(&[(6, 5), (7, 5)]));
}

/// Read on stock: 5.07 units per second squared for 1 kg and one unit of `slidefriction`, at any speed, then the load stays there.
#[test]
fn a_slider_brakes_with_the_same_force_at_any_speed() {
    for (mass, friction, speed, slope) in [(50.0, 1000.0, 200.0, 0.0), (20.0, 400.0, 400.0, 0.0), (200.0, 2000.0, 100.0, 0.0), (50.0, 1000.0, 200.0, 0.05)] {
        let mut w = PhysWorld::new();
        let b = w.add_body(&CollisionShape::cuboid([-8.0; 3], [8.0; 3]), mass, [0.0, 0.0, 200.0], [0.0; 3], 1).unwrap();
        let id = w.add_slider(b, w.world_body(), [0.0, 0.0, 200.0], [100.0, 0.0, 200.0 + 100.0 * slope], ConstraintParams::default()).unwrap();
        w.set_slider_friction(id, friction);
        w.set_drag_enabled(b, false);
        w.set_velocity(b, [speed, 0.0, speed * slope]);
        settle(&mut w, 33);
        let (now, want) = (w.get_velocity(b).unwrap()[0], speed - (friction * 5.07 / mass + 600.0 * slope) * 33.0 * DT);
        assert!((now - want).abs() < 3.0, "{mass} kg, {friction}: {now} units per second instead of {want}");
        settle(&mut w, 400);
        let stopped = w.get_pos(b).unwrap()[0];
        settle(&mut w, 200);
        assert!((w.get_pos(b).unwrap()[0] - stopped).abs() < 0.1, "{mass} kg, {friction}: it still slides");
    }
}

/// Two corpses go through each other, but the limbs of one do not.
#[test]
fn debris_of_one_entity_touch_one_another() {
    let apart = |ids: [u32; 2]| {
        let mut w = PhysWorld::new();
        let cube = CollisionShape::cuboid([-5.0; 3], [5.0; 3]);
        let [a, b] = [0, 1].map(|k| w.add_body(&cube, 10.0, [6.0 * k as f32, 0.0, 0.0], [0.0; 3], ids[k]).unwrap());
        for body in [a, b] {
            w.set_collision_group(body, 1);
        }
        for _ in 0..20 {
            w.step(DT);
        }
        w.get_pos(b).unwrap()[0] - w.get_pos(a).unwrap()[0]
    };
    assert!(apart([5, 5]) > 9.0, "{}", apart([5, 5]));
    assert!((apart([5, 6]) - 6.0).abs() < 0.01, "{}", apart([5, 6]));
}
