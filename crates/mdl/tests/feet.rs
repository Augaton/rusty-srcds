//! The feet of an NPC on uneven ground, on a leg of three bones whose animation says that the foot stands.
use mdl::studio::{setup_npc_bones, Ground, Hdr, HdrSource, IkMemory, SetupInput, Studio};
use std::sync::Arc;

struct NoFiles;
impl HdrSource for NoFiles {
    fn hdr(&mut self, _: &str) -> Option<Arc<Hdr>> {
        None
    }
}

const PELVIS: usize = 0;
const FOOT: usize = 3;

/// The pelvis is 40 units high, the knee is bent forward, and the foot is on the ground.
fn one_leg() -> Studio {
    let mut d = vec![0u8; 4096];
    let mut int = |at: usize, v: i32| d[at..at + 4].copy_from_slice(&v.to_le_bytes());
    let real = |v: f32| v.to_bits() as i32;
    let (bones, anim, seq, chain, links, rule, errors) = (500, 1400, 1600, 1900, 1950, 2100, 2300);
    for (at, v) in [(0, 0x5453_4449), (4, 48), (76, 4096), (156, 4), (160, bones), (180, 1), (184, anim), (188, 1), (192, seq), (284, 1), (288, chain)] {
        int(at, v);
    }
    for (i, pos) in [[0.0, 0.0, 40.0], [0.0; 3], [2.0, 0.0, -20.0], [-2.0, 0.0, -20.0]].into_iter().enumerate() {
        let bone = bones as usize + i * 216;
        int(bone + 4, i as i32 - 1);
        (0..3).for_each(|k| int(bone + 32 + k * 4, real(pos[k])));
        int(bone + 56, real(1.0)); // The rotation, none.
        int(bone + 160, 0x0007_ff00); // It is used by everything.
    }
    int(anim as usize + 8, real(1.0)); // Frames per second and frames.
    int(anim as usize + 16, 2);
    int(anim as usize + 60, 1); // One rule.
    int(anim as usize + 64, rule - anim);
    for (at, v) in [(12, 1), (56, 1), (60, 300), (68, 1), (72, 1), (144, 1)] {
        int(seq as usize + at, v); // It loops, and has one animation and one rule.
    }
    int(chain as usize + 8, 3);
    int(chain as usize + 12, links - chain);
    (0..3).for_each(|k| int(links as usize + k * 28, k as i32 + 1));
    int(links as usize + 4, real(1.0)); // The knee goes forward.
    for (at, v) in [(4, 3), (20, real(18.0)), (24, real(2.0)), (72, errors - rule), (84, real(1.0)), (88, real(1.0))] {
        int(rule as usize + at, v); // The foot is on the ground for the whole animation.
    }
    (0..2).for_each(|frame| int(errors as usize + frame * 28 + 24, real(1.0)));
    Studio::build(Arc::new(Hdr::parse(d).expect("model")), &mut NoFiles)
}

/// The heights of the pelvis and of the foot, and how far forward the foot is, on a ground at this height.
fn stand(st: &Studio, memory: &mut IkMemory, time: f32, x: f32, floor: f32, standing: bool) -> [f32; 3] {
    let inp = SetupInput { sequence: 0, cycle: 0.5, pose: &[0.0; 24], controllers: &[0.0; 4], layers: &[], time, origin: [x, 0.0, 0.0], angles: [0.0; 3], scale: 1.0, mask: -1, autoplay: true };
    let ground = |start: [f32; 3], end: [f32; 3], _: f32| {
        let z = floor.clamp(end[2], start[2]);
        Ground { startsolid: floor > start[2], endpos: [start[0], start[1], z], normal: [0.0, 0.0, 1.0], world: floor >= end[2] }
    };
    let bones = setup_npc_bones(st, &inp, &[], memory, &|| standing, &ground);
    [bones[PELVIS][2][3], bones[FOOT][2][3], bones[FOOT][0][3]].map(|v| (v * 10.0).round() / 10.0)
}

#[test]
fn a_foot_goes_to_the_ground_and_the_body_follows_it_down() {
    let st = one_leg();
    let once = |floor, standing| stand(&st, &mut IkMemory::default(), 1.0, 0.0, floor, standing);
    assert_eq!(once(0.0, true), [40.0, 0.0, 0.0], "flat ground");
    assert_eq!(once(6.0, true), [40.0, 6.0, 0.0], "a step up only bends the knee");
    assert_eq!(once(-8.0, true), [32.0, -8.0, 0.0], "a step down lowers the body");
    assert_eq!(once(-8.0, false)[0], 40.0, "unless it is in the air");
}

#[test]
fn a_foot_stays_where_it_stands_and_the_body_goes_down_little_by_little() {
    let st = one_leg();
    let mut memory = IkMemory::default();
    assert_eq!(stand(&st, &mut memory, 1.0, 0.0, 0.0, true), [40.0, 0.0, 0.0]);
    assert_eq!(stand(&st, &mut memory, 1.1, 3.0, 0.0, true), [40.0, 0.0, 0.0], "the body went forward, not the foot");
    // One think of the stock server later, the body has done four fifths of the way.
    stand(&st, &mut memory, 1.2, 3.0, -5.0, true);
    assert_eq!(stand(&st, &mut memory, 1.3, 3.0, -5.0, true)[0], 36.0);
    assert_eq!(stand(&st, &mut memory, 1.4, 3.0, -5.0, true)[0], 35.2);
}
