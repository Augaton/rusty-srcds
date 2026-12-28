use mdl::studio::{setup_bones, Hdr, HdrSource, SetupInput, Studio};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct NoFiles;
impl HdrSource for NoFiles {
    fn hdr(&mut self, _: &str) -> Option<Arc<Hdr>> {
        None
    }
}

/// One bone, one animation and one sequence that names itself 64 times as its own layer.
fn model_that_layers_itself() -> Vec<u8> {
    let mut d = vec![0u8; 4096];
    let mut put = |o: usize, v: i32| d[o..o + 4].copy_from_slice(&v.to_le_bytes());
    for (o, v) in [(0, 0x5453_4449), (4, 48), (76, 4096), (156, 1), (160, 500), (180, 1), (184, 800), (188, 1), (192, 1000)] {
        put(o, v);
    }
    put(500 + 4, -1); // The bone has no parent.
    put(500 + 160, 0x0007_ff00); // It is used by everything.
    put(800 + 8, 1f32.to_bits() as i32); // Frames per second and frames of the animation.
    put(800 + 16, 2);
    for (o, v) in [(56, 1), (60, 300), (68, 1), (72, 1), (148, 64), (152, 400), (156, 320)] {
        put(1000 + o, v);
    }
    put(1000 + 320, 1f32.to_bits() as i32); // The weight of the bone in the sequence.
    for i in 0..64 {
        put(1400 + i * 24 + 16, 1f32.to_bits() as i32); // Each layer is active for the whole sequence.
        put(1400 + i * 24 + 20, 1f32.to_bits() as i32);
    }
    d
}

/// Every file it asks for is the model itself.
struct Itself(Arc<Hdr>);
impl HdrSource for Itself {
    fn hdr(&mut self, _: &str) -> Option<Arc<Hdr>> {
        Some(self.0.clone())
    }
}

#[test]
fn models_that_include_each_other_do_not_freeze_the_server() {
    let mut h = Hdr::parse(model_that_layers_itself()).expect("model");
    h.includes = vec!["a.mdl".into(), "b.mdl".into()];
    let h = Arc::new(h);
    assert!(Studio::build(h.clone(), &mut Itself(h)).groups.len() <= 512);
}

#[test]
fn a_model_without_animations_or_sequences_can_be_posed() {
    let mut d = model_that_layers_itself();
    d[180..184].fill(0);
    pose_all(d.clone());
    d[188..192].fill(0);
    pose_all(d);
}

fn pose_all(d: Vec<u8>) {
    let st = Studio::build(Arc::new(Hdr::parse(d).expect("model")), &mut NoFiles);
    let input = SetupInput { sequence: 0, cycle: 0.5, pose: &[0.0; 24], controllers: &[0.0; 4], layers: &[], time: 1.0, origin: [0.0; 3], angles: [0.0; 3], scale: 1.0, mask: -1 };
    assert_eq!(setup_bones(&st, &input).len(), 1);
    for s in [0, 5, -1] {
        let _ = (st.duration(s, &[0.0; 24]), st.max_frame(s, &[0.0; 24]), st.ground_speed(s, &[0.0; 24]), st.seq_movement(s, 0.1, 0.9, &[0.0; 24]));
    }
}

#[test]
fn a_sequence_that_layers_itself_does_not_freeze_the_server() {
    let d = model_that_layers_itself();
    let t = Instant::now();
    let st = Studio::build(Arc::new(Hdr::parse(d.clone()).expect("model")), &mut NoFiles);
    assert_eq!(st.num_seq(), 1);
    let input = SetupInput { sequence: 0, cycle: 0.5, pose: &[0.0; 24], controllers: &[0.0; 4], layers: &[], time: 1.0, origin: [0.0; 3], angles: [0.0; 3], scale: 1.0, mask: -1 };
    assert_eq!(setup_bones(&st, &input).len(), 1);
    let p = mdl::pose::PoseModel::build(Arc::new(d), &|_| None).expect("model");
    let _ = p.compute(0, 0.5, &[0.0; 24], &[]);
    assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
}
