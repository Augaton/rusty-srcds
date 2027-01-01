//! Carts and wheels at rest on a map, woken and pushed as a server does: how many wheels have lost their spin after one
//! and four steps. GMOD_DIR holds the game files, GROUND names the material of the map, ABOVE is the height of the drop.
use std::path::PathBuf;
use physics::{BodyParams, CollisionShape, MotionType, PhyFile, PhysWorld, SurfaceProps};

fn main() {
    let fs = vfs::Vfs::new();
    vfs::GameLayout { base: PathBuf::from(std::env::var("GMOD_DIR").unwrap()) }.mount_standard(&fs);
    let mut w = PhysWorld::new();
    let mut surfaces = SurfaceProps::new();
    for f in ["surfaceproperties", "surfaceproperties_hl2"] {
        if let Some(t) = fs.read(&format!("scripts/{f}.txt"), vfs::PathId::Game) { surfaces.parse(&String::from_utf8_lossy(&t)); }
    }
    w.set_surfaces(surfaces);
    let map = bsp::Bsp::open(PathBuf::from(std::env::var("GMOD_DIR").unwrap()).join("maps/gm_flatgrass.bsp")).unwrap();
    let col = physics::BspCollision::build(&map).unwrap();
    let grass = vec![w.surfaces().index_of(&std::env::var("GROUND").unwrap_or("grass".into())); col.texinfo_names.len()];
    w.load_bsp_collision_surfaces(col, grass, Vec::new());
    // The traces of a script end a little above the ground.
    let floor = -12800.0f32 + std::env::var("ABOVE").map_or(0.03125, |v| v.parse().unwrap());
    let load = |w: &PhysWorld, m: &str, mass: f32| {
        let phy = PhyFile::parse(&fs.read(&format!("models/{m}.phy"), vfs::PathId::Game).unwrap()).unwrap();
        let solid = &phy.solids[0];
        let p = phy.solid_params(0).unwrap();
        let mut bp = BodyParams { mass, damping: p.damping, rot_damping: p.rotdamping, inertia_scale: if p.inertia > 0.0 { p.inertia } else { 1.0 }, rot_inertia_limit: p.rot_inertia_limit, drag: p.drag, ..Default::default() };
        bp.surface = w.surfaces().index_of(&p.surfaceprop);
        bp.mass_center = p.mass_center_override.or(Some(solid.mass_center));
        if solid.rotation_inertia.iter().all(|v| *v > 0.0) { bp.unit_inertia = Some(solid.rotation_inertia); }
        if solid.drag_axis_areas.iter().all(|v| *v > 0.0 && *v <= 1.5) { bp.ortho_areas = solid.drag_axis_areas; }
        (CollisionShape::from_phy_solid(solid), bp)
    };
    let (plate, pb) = load(&w, "hunter/plates/plate2x4", 128.0);
    let (wheel, wb) = load(&w, "props_phx/wheels/metal_wheel1", 40.0);
    let r = 19.5713;
    let (mut tot, mut dead) = ([0; 2], [0; 2]);
    let mut by: std::collections::BTreeMap<i32, [i32; 2]> = Default::default();
    for rest in [60, 133, 250] {
        let mut all = Vec::new();
        for (i, v) in [60.0f32, 100.0, 150.0, 200.0, 250.0, 300.0, 400.0].into_iter().enumerate() {
            for j in 0..6 {
                let turned = [0.0, 0.0, 1.0, 2.8, 4.0, 5.625][j];
                let a = [-312.0 - 350.0 * i as f32 + 0.37 * j as f32, -5924.0 + 420.0 * j as f32, floor];
                let b = w.add_body_with(&plate, MotionType::Dynamic, &pb, [a[0], a[1], floor + r + 0.1], [0.0, 90.0, 0.0], 1).unwrap();
                all.push((v, 1, b));
                for (s, t) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
                    let e = w.add_body_with(&wheel, MotionType::Dynamic, &wb, [a[0] + s * 62.0, a[1] + t * 60.0, floor + r + 0.1], [90.0 + turned, 0.0, 0.0], 1).unwrap();
                    let c = w.get_mass_center(e).unwrap();
                    w.add_hinge(e, b, c, [1.0, 0.0, 0.0], physics::ConstraintParams { nocollide: true, ..Default::default() }).unwrap();
                    all.push((v, 2, e));
                }
                all.push((v, 6, w.add_body_with(&wheel, MotionType::Dynamic, &wb, [a[0] + 175.0, a[1], floor + r + 0.1], [90.0 + turned, 0.0, 0.0], 1).unwrap()));
            }
        }
        for _ in 0..rest { w.step(0.015); }
        for (v, q, b) in &all {
            w.wake(*b);
            w.set_velocity(*b, [0.0, *v, 0.0]);
            if *q > 1 { w.set_angular_velocity(*b, [-(v / r).to_degrees(), 0.0, 0.0]); }
        }
        for n in 0..2 {
            for _ in 0..[1, 3][n] { w.step(0.015); }
            for (v, q, b) in &all {
                if *q == 1 { continue; }
                let left = w.get_angular_velocity(*b).unwrap()[0] / -(v / r).to_degrees();
                tot[n] += 1;
                if left < 0.85 { dead[n] += 1; if n == 1 { by.entry(*v as i32).or_default()[(*q == 6) as usize] += 1; } }
            }
        }
        for (_, _, b) in all { w.remove_body(b); }
    }
    println!("lost after one step {} of {}, after four {} of {}; by speed (on carts, alone) {by:?}", dead[0], tot[0], dead[1], tot[1]);
}
