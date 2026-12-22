use std::f32::consts::TAU;

use crate::SoundEffect;

pub(crate) const SAMPLE_RATE: u32 = 44_100;

/// Renders mono PCM. Each effect starts with a fixed seed, so previews and
/// mechanism events have exactly the same sound on every playback.
pub(crate) fn render(effect: SoundEffect) -> Vec<f32> {
    let (duration, seed) = match effect {
        SoundEffect::Shot => (0.22, 0x51_07),
        SoundEffect::CarrierOut => (0.11, 0xca_11),
        SoundEffect::CarrierReturn => (0.16, 0xca_22),
        SoundEffect::MagazineOut => (0.18, 0x6a_00),
        SoundEffect::MagazineIn => (0.20, 0x6a_11),
    };
    let sample_count = (duration * SAMPLE_RATE as f32) as usize;
    let mut noise = DeterministicNoise::new(seed);

    (0..sample_count)
        .map(|index| {
            let time = index as f32 / SAMPLE_RATE as f32;
            let random = noise.next();
            let sample = match effect {
                SoundEffect::Shot => shot(time, random),
                SoundEffect::CarrierOut => {
                    0.72 * metal_hit(time, random, 710.0, 42.0)
                        + 0.20 * random * (-75.0 * time).exp()
                }
                SoundEffect::CarrierReturn => {
                    0.58 * metal_hit(time, random, 1_080.0, 48.0)
                        + 0.68 * metal_hit(time - 0.038, random, 540.0, 34.0)
                }
                SoundEffect::MagazineOut => {
                    let progress = time / duration;
                    let slide = (std::f32::consts::PI * progress).sin().powi(2);
                    0.48 * metal_hit(time, random, 480.0, 45.0)
                        + 0.14 * random * slide
                        + 0.32 * metal_hit(time - 0.115, random, 790.0, 48.0)
                }
                SoundEffect::MagazineIn => {
                    0.16 * random * (-65.0 * time).exp()
                        + 0.82 * metal_hit(time - 0.035, random, 430.0, 32.0)
                        + 0.34 * metal_hit(time - 0.092, random, 960.0, 50.0)
                }
            };

            // A short final fade avoids an artificial click at the buffer end.
            let fade_out = ((duration - time) / 0.006).clamp(0.0, 1.0);
            (sample * fade_out).clamp(-0.98, 0.98)
        })
        .collect()
}

fn shot(time: f32, noise: f32) -> f32 {
    let noise_burst = 0.90 * noise * (-30.0 * time).exp();
    let initial_crack = 0.28 * noise * (-120.0 * time).exp();
    let low_thump = (TAU * 63.0 * time).sin() * 0.76 * (-18.0 * time).exp();
    let sub_thump = (TAU * 41.0 * time).sin() * 0.24 * (-15.0 * time).exp();
    noise_burst + initial_crack + low_thump + sub_thump
}

/// A noisy impact plus inharmonic modes gives a compact metallic clack.
fn metal_hit(time: f32, noise: f32, frequency: f32, decay: f32) -> f32 {
    if time < 0.0 {
        return 0.0;
    }

    let attack = (time * 30_000.0).min(1.0);
    let ring = (TAU * frequency * time).sin()
        + 0.46 * (TAU * frequency * 1.47 * time).sin()
        + 0.23 * (TAU * frequency * 2.13 * time).sin();
    let impact = 0.45 * noise * (-90.0 * time).exp();
    attack * (0.55 * ring + impact) * (-decay * time).exp()
}

struct DeterministicNoise {
    state: u32,
}

impl DeterministicNoise {
    fn new(seed: u32) -> Self {
        Self { state: seed }
    }

    fn next(&mut self) -> f32 {
        // Numerical Recipes' LCG: inexpensive, reproducible white noise.
        self.state = self
            .state
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        let unit = (self.state >> 8) as f32 / 8_388_608.0;
        unit * 2.0 - 1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EFFECTS: [SoundEffect; 5] = [
        SoundEffect::Shot,
        SoundEffect::CarrierOut,
        SoundEffect::CarrierReturn,
        SoundEffect::MagazineOut,
        SoundEffect::MagazineIn,
    ];

    #[test]
    fn every_effect_is_short_nonempty_and_audible() {
        for effect in EFFECTS {
            let samples = render(effect);
            assert!(!samples.is_empty(), "{effect:?}");
            assert!(
                samples.len() <= SAMPLE_RATE as usize / 2,
                "{effect:?} was too long"
            );
            assert!(
                samples.iter().any(|sample| sample.abs() > 0.01),
                "{effect:?} was silent"
            );
        }
    }

    #[test]
    fn every_sample_is_finite_and_bounded() {
        for effect in EFFECTS {
            assert!(
                render(effect)
                    .iter()
                    .all(|sample| sample.is_finite() && sample.abs() <= 1.0),
                "{effect:?} contained an invalid sample"
            );
        }
    }

    #[test]
    fn rendering_is_deterministic() {
        for effect in EFFECTS {
            assert_eq!(render(effect), render(effect), "{effect:?}");
        }
    }
}
