//! Props of the game packed in one another: what a step costs until they are apart. GMOD_DIR holds the game files.
//! jam <model without models/ and .mdl> <count> <seconds of game> [freeze one prop in this many]
use physics::{BodyParams, CollisionShape, MotionType, PhyFile, PhysWorld};

fn main() {
    let mut args = std::env::args().skip(1);
    let model = args.next().unwrap_or_else(|| "hunter/tubes/tube4x4x4".into());
    let count: usize = args.next().and_then(|s| s.parse().ok()).unwrap_or(60);
    let steps = args.next().and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.5) * 66.0;
    let frozen: usize = args.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let fs = vfs::Vfs::new();
    vfs::GameLayout { base: std::env::var("GMOD_DIR").expect("GMOD_DIR").into() }.mount_standard(&fs);
    let phy = PhyFile::parse(&fs.read(&format!("models/{model}.phy"), vfs::PathId::Game).expect("no such model")).expect("bad phy");
    let p = phy.solid_params(0).unwrap();
    let solid = &phy.solids[0];
    let shape = CollisionShape::from_phy_solid(solid);
    let mut w = PhysWorld::new();
    w.add_static(&CollisionShape::cuboid([-8000.0, -8000.0, -64.0], [8000.0, 8000.0, 0.0]), [0.0; 3], [0.0; 3], 0);
    let mut seed = 7u64;
    let mut rand = |r: f32| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((seed >> 33) as f32 / (1u64 << 31) as f32 * 2.0 - 1.0) * r
    };
    let bodies: Vec<_> = (0..count)
        .filter_map(|i| {
            let params = BodyParams { mass: p.mass, damping: p.damping, rot_damping: p.rotdamping, mass_center: Some(solid.mass_center), ..Default::default() };
            let (pos, ang) = ([rand(20.0), rand(20.0), 200.0 + rand(20.0)], [rand(90.0), rand(180.0), rand(180.0)]);
            w.add_body_with(&shape, MotionType::Dynamic, &params, pos, ang, i as u32 + 1)
        })
        .collect();
    for b in bodies.iter().enumerate().filter(|(i, _)| frozen > 0 && i % frozen == 0).map(|(_, b)| *b) {
        w.enable_motion(b, false);
    }
    let (mut total, mut worst, mut hash) = (0.0f64, 0.0f64, 0u64);
    for s in 0..steps as usize {
        let t = std::time::Instant::now();
        w.step(1.0 / 66.0);
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        total += ms;
        worst = worst.max(ms);
        if s < 12 || s % 11 == 0 {
            print!("{ms:.0} ");
        }
    }
    let far = bodies.iter().filter_map(|b| w.get_pos(*b)).map(|p| {
        hash = p.iter().fold(hash, |h, v| h.rotate_left(7) ^ v.to_bits() as u64);
        (p[0] * p[0] + p[1] * p[1] + (p[2] - 200.0).powi(2)).sqrt()
    });
    let far = far.fold(0.0, f32::max);
    println!("| {model} x{count}, {} convexes: mean {:.1} ms, worst {worst:.0} ms, farthest {far:.0}, state {hash:016x}", solid.convexes.len(), total / steps.floor() as f64);
}
