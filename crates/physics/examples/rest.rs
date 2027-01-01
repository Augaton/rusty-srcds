//! Props of the game dropped on the ground of a map: which ones never sleep. GMOD_DIR holds the game files.
//! rest <file with one model per line, as models/x/y.mdl> [seed of the angles, 0 for upright] [seconds of game]
//! TRACE=<part of a name> tells every step of those. CELLS is a file with a flat place per line, as x y z.
use physics::{BodyParams, CollisionShape, MotionType, PhyFile, PhysWorld};

fn rotate(a: [f32; 3], v: [f32; 3]) -> f32 {
    let (sp, cp) = a[0].to_radians().sin_cos();
    let (sr, cr) = a[2].to_radians().sin_cos();
    -sp * v[0] + sr * cp * v[1] + cr * cp * v[2]
}

fn main() {
    let mut args = std::env::args().skip(1);
    let list = std::fs::read_to_string(args.next().expect("list")).unwrap();
    let seed: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let steps = (args.next().and_then(|s| s.parse::<f32>().ok()).unwrap_or(5.8) * 1000.0 / 15.0) as usize;
    let trace = std::env::var("TRACE").ok();
    let fs = vfs::Vfs::new();
    let base: std::path::PathBuf = std::env::var("GMOD_DIR").expect("GMOD_DIR").into();
    vfs::GameLayout { base: base.clone() }.mount_standard(&fs);
    let cells = std::fs::read_to_string(std::env::var("CELLS").expect("CELLS")).unwrap();
    let cells: Vec<[f32; 3]> = cells.lines().map(|l| core::array::from_fn(|i| l.split(' ').nth(i).unwrap().parse().unwrap())).collect();
    let map = bsp::Bsp::open(base.join("maps/gm_construct.bsp")).expect("map");
    let mut w = PhysWorld::new();
    for f in ["surfaceproperties", "surfaceproperties_hl2", "surfaceproperties_cs", "surfaceproperties_player", "surfaceproperties_manifest"] {
        if let Some(t) = fs.read(&format!("scripts/{f}.txt"), vfs::PathId::Game) {
            w.add_surface_data(&String::from_utf8_lossy(&t));
        }
    }
    w.load_bsp(&map).expect("map");
    let mut rng = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut rand = || {
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((rng >> 33) as f32 / (1u64 << 31) as f32 * 2.0 - 1.0) * 180.0
    };
    let mut bodies = Vec::new();
    for name in list.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let ang = if seed == 0 { [0.0; 3] } else { [rand(), rand(), rand()] };
        let Some(data) = fs.read(&name.replace(".mdl", ".phy"), vfs::PathId::Game) else { continue };
        let Ok(phy) = PhyFile::parse(&data) else { continue };
        let (Some(p), Some(s)) = (phy.solid_params(0), phy.solids.first()) else { continue };
        let surface = w.surfaces().index_of(&p.surfaceprop);
        let params = BodyParams { mass: p.mass, inertia_scale: p.inertia, rot_inertia_limit: p.rot_inertia_limit, damping: p.damping, rot_damping: p.rotdamping, drag: p.drag, surface, mass_center: Some(s.mass_center), unit_inertia: Some(s.rotation_inertia), ortho_areas: s.drag_axis_areas };
        let low = s.convexes.iter().flat_map(|c| c.iter()).map(|v| rotate(ang, *v)).fold(f32::MAX, f32::min);
        let k = bodies.len();
        let pos = [cells[k][0], cells[k][1], cells[k][2] + 8.0 - low];
        let Some(b) = w.add_body_with(&CollisionShape::from_phy_solid(s), MotionType::Dynamic, &params, pos, ang, k as u32 + 1) else { continue };
        bodies.push((name, b, None::<usize>, s.convexes.len()));
    }
    let (mut time, mut awake_steps) = (0.0, 0usize);
    for step in 0..steps {
        let t = std::time::Instant::now();
        w.step(0.015);
        time += t.elapsed().as_secs_f64() * 1000.0;
        for (name, b, slept, _) in &mut bodies {
            let asleep = w.is_asleep(*b);
            awake_steps += !asleep as usize;
            *slept = if asleep { slept.or(Some(step)) } else { None };
            if trace.as_ref().is_some_and(|t| name.contains(t.as_str())) {
                let (p, a) = w.get_pos_ang(*b).unwrap();
                let (v, av) = (w.get_velocity(*b).unwrap(), w.get_angular_velocity(*b).unwrap());
                println!("{step:>4} {} z {:.4} x {:.3} y {:.3} ang {:.3} {:.3} {:.3} v {:.2} {:.2} {:.2} av {:.1} {:.1} {:.1}{}", name.rsplit('/').next().unwrap(), p[2], p[0], p[1], a[0], a[1], a[2], v[0], v[1], v[2], av[0], av[1], av[2], if asleep { " asleep" } else { "" });
            }
        }
    }
    let len = |v: [f32; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let mut awake = 0;
    for (name, b, slept, convexes) in &bodies {
        if slept.is_none() {
            awake += 1;
            if trace.is_none() {
                println!("AWAKE {name} convexes {convexes} v {:.2} av {:.1}", len(w.get_velocity(*b).unwrap()), len(w.get_angular_velocity(*b).unwrap()));
            }
        }
    }
    let mut times: Vec<usize> = bodies.iter().filter_map(|b| b.2).collect();
    times.sort_unstable();
    println!("objects {} awake {awake}, half sleep after {:.1} s, {:.1} steps awake each, {time:.0} ms of physics", bodies.len(), times.get(bodies.len() / 2).map_or(0.0, |s| *s as f32 * 0.015), awake_steps as f32 / bodies.len() as f32);
}
