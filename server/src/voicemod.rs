//! Changes the voice of a player: another pitch, a radio, a megaphone...

use crate::voicefx::{Biquad, DEC_RATE};
pub use gmod::native::api::VoiceStyle;

/// Length of the piece of voice that is read again faster or slower, in samples: 40 ms.
const WINDOW: usize = 640;

pub fn changes(s: &VoiceStyle) -> bool {
    s.effect != 0 || s.pitch != 0.0
}

/// Reads the last moments of a voice at another speed, from two places half a window apart. Each place is silent when it
/// has to jump back.
struct Pitch {
    past: [f32; WINDOW * 2],
    at: usize,
    phase: f32,
}

impl Pitch {
    fn run(&mut self, pcm: &mut [f32], semitones: f32) {
        let step = (1.0 - 2f32.powf(semitones / 12.0)) / WINDOW as f32;
        for s in pcm {
            self.at = (self.at + 1) % self.past.len();
            self.past[self.at] = *s;
            self.phase = (self.phase + step).rem_euclid(1.0);
            let heard = |phase: f32| {
                let ago = phase * WINDOW as f32;
                let (whole, part) = (ago as usize, ago.fract());
                let past = |n: usize| self.past[(self.at + self.past.len() - n) % self.past.len()];
                (past(whole) * (1.0 - part) + past(whole + 1) * part) * (1.0 - (2.0 * phase - 1.0).abs())
            };
            // The two places cancel each other a little.
            *s = ((heard(self.phase) + heard((self.phase + 0.5) % 1.0)) * 1.3).clamp(-1.0, 1.0);
        }
    }
}

pub struct Changer {
    pitch: Pitch,
    effect: u8,
    low: Biquad,
    high: Biquad,
    time: f32,
}

impl Default for Changer {
    fn default() -> Self {
        Changer { pitch: Pitch { past: [0.0; WINDOW * 2], at: 0, phase: 0.0 }, effect: 0, low: Biquad::default(), high: Biquad::default(), time: 0.0 }
    }
}

impl Changer {
    pub fn run(&mut self, style: &VoiceStyle, pcm: &mut [f32]) {
        if style.pitch != 0.0 {
            self.pitch.run(pcm, style.pitch);
        }
        if style.effect != self.effect {
            self.effect = style.effect;
            let (high, low) = match style.effect {
                1 => (450.0, 2800.0),
                2 => (600.0, 3800.0),
                4 => (90.0, 1000.0),
                _ => (90.0, 6000.0),
            };
            (self.high, self.low) = (Biquad::highpass(high), Biquad::lowpass(low));
        }
        if style.effect == 0 {
            return;
        }
        for s in pcm {
            let x = self.low.run(self.high.run(*s));
            *s = match style.effect {
                1 => (x * 5.0).tanh() * 0.7,
                2 => (x * 9.0).tanh() * 0.6,
                3 => {
                    self.time = (self.time + 60.0 / DEC_RATE as f32) % 1.0;
                    x * (self.time * std::f32::consts::TAU).sin() * 1.4
                }
                _ => x * 1.3,
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, n: usize) -> Vec<f32> {
        (0..n).map(|i| (i as f32 * hz / DEC_RATE as f32 * std::f32::consts::TAU).sin() * 0.3).collect()
    }

    /// How strong one frequency is in a sound.
    fn strength(pcm: &[f32], hz: f32) -> f32 {
        let (mut a, mut b) = (0f32, 0f32);
        for (i, s) in pcm.iter().enumerate() {
            let w = i as f32 * hz / DEC_RATE as f32 * std::f32::consts::TAU;
            a += s * w.cos();
            b += s * w.sin();
        }
        (a * a + b * b).sqrt() * 2.0 / pcm.len() as f32
    }

    fn changed(style: VoiceStyle, mut pcm: Vec<f32>) -> Vec<f32> {
        let mut c = Changer::default();
        pcm.chunks_mut(320).for_each(|f| c.run(&style, f));
        pcm.split_off(3200)
    }

    #[test]
    fn the_pitch_moves_as_asked() {
        for (semitones, ratio) in [(12.0, 2.0), (-12.0, 0.5), (5.0, 1.3348)] {
            let out = changed(VoiceStyle { pitch: semitones, ..Default::default() }, tone(300.0, 16000));
            // Around the new pitch: the windows spread the tone a little.
            let near = |hz: f32| (-6..=6).map(|k| strength(&out, hz + k as f32 * 6.25)).fold(0.0, f32::max);
            assert!(near(300.0 * ratio) > 4.0 * near(300.0), "{semitones}: {} {}", near(300.0 * ratio), near(300.0));
        }
    }

    #[test]
    fn each_effect_keeps_its_part_of_the_voice() {
        let style = |effect| VoiceStyle { effect, ..Default::default() };
        let kept = |effect, hz| strength(&changed(style(effect), tone(hz, 16000)), hz) / 0.3;
        assert!(kept(1, 1000.0) > 5.0 * kept(1, 100.0), "a radio has no bass");
        assert!(kept(4, 300.0) > 5.0 * kept(4, 4000.0), "a mask has no treble");
        assert!(kept(3, 500.0) < 0.1, "a robot has another tone");
        for effect in 1..=4 {
            let out = changed(style(effect), tone(700.0, 16000));
            let loud = (out.iter().map(|s| s * s).sum::<f32>() / out.len() as f32).sqrt();
            assert!((0.05..0.7).contains(&loud) && out.iter().all(|s| s.abs() <= 1.0), "effect {effect}: {loud}");
        }
    }

    #[test]
    fn a_plain_voice_is_left_alone() {
        let pcm = tone(300.0, 6400);
        assert!(!changes(&VoiceStyle::default()));
        assert_eq!(changed(VoiceStyle::default(), pcm.clone()), pcm[3200..]);
    }
}
