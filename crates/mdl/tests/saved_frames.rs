use mdl::anim::sequence_pose;

/// Two bones whose animation is in another file. The model keeps the first `frames` poses of each bone, all those of a bone in a row.
fn model(frames: usize) -> Vec<u8> {
    let mut d = vec![0u8; 2048];
    let mut put = |o: usize, v: &[u8]| d[o..o + v.len()].copy_from_slice(v);
    for (o, v) in [(156, 2i32), (160, 300), (180, 1), (184, 800), (188, 1), (192, 1000)] {
        put(o, &v.to_le_bytes());
    }
    put(300 + 4, &(-1i32).to_le_bytes()); // The first bone has no parent, the second one hangs from it.
    for bone in 0..2 {
        put(300 + bone * 216 + 160, &0x0060_0000i32.to_le_bytes()); // A saved position and a saved rotation of 64 bits.
    }
    put(800 + 16, &30i32.to_le_bytes());
    put(800 + 52, &1i32.to_le_bytes()); // The block of the other file.
    put(800 + 90, &(frames as i16).to_le_bytes());
    put(800 + 92, &700i32.to_le_bytes());
    put(1000 + 60, &200i32.to_le_bytes()); // The sequence plays animation 0, whose number is stored as a zero.
    let mut p = 1500;
    for bone in 0..2u16 {
        for frame in 0..frames as u16 {
            // Half floats: 1, 2, 4... for the first pose of each bone.
            for axis in 0..3u16 {
                put(p, &(0x3c00 + (bone * 3 + axis) * 0x400 + frame).to_le_bytes());
                p += 2;
            }
        }
        for frame in 0..frames as u64 {
            // A half turn around the axis of the bone, then around the last axis.
            let axis = if frame == 0 { bone as u64 } else { 2 };
            let q = (0..3).fold(0u64, |q, a| q | (0x10_0000 + if a == axis { 0xf_ffff } else { 0 }) << (21 * a));
            put(p, &q.to_le_bytes());
            p += 8;
        }
    }
    d
}

#[test]
fn a_bone_starts_at_its_first_saved_frame() {
    for frames in 1..4 {
        let pose = sequence_pose(&model(frames), 0, 0).unwrap();
        for (bone, (pos, q)) in pose.iter().enumerate() {
            let first = (1 << (bone * 3)) as f32;
            assert_eq!(*pos, [first, first * 2.0, first * 4.0], "{frames} saved frames, bone {bone}");
            assert!(q[bone] > 0.999, "{frames} saved frames, bone {bone}: {q:?}");
        }
    }
}
