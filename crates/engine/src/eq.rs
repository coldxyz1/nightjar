//! The 10-band equalizer and the limiter that follows it.

use crate::EQ_BANDS;
use crate::shared::{Params, load};
use std::f64::consts::{PI, SQRT_2};

const STEP: usize = 32;

#[derive(Clone, Copy, Default)]
struct Band {
    b: [f64; 3],
    a: [f64; 2],
}

impl Band {
    fn new(hz: f32, gain_db: f32, rate: f64) -> Self {
        let w = 2.0 * PI * f64::from(hz).min(rate * 0.45) / rate;
        let amp = 10f64.powf(f64::from(gain_db) / 40.0);
        let alpha = w.sin() / (2.0 * SQRT_2);
        let a0 = 1.0 + alpha / amp;
        Self {
            b: [
                (1.0 + alpha * amp) / a0,
                -2.0 * w.cos() / a0,
                (1.0 - alpha * amp) / a0,
            ],
            a: [-2.0 * w.cos() / a0, (1.0 - alpha / amp) / a0],
        }
    }

    fn gain_db(&self, w: f64) -> f64 {
        let power = |c0: f64, c1: f64, c2: f64| {
            c0 * c0
                + c1 * c1
                + c2 * c2
                + 2.0 * (c0 * c1 + c1 * c2) * w.cos()
                + 2.0 * c0 * c2 * (2.0 * w).cos()
        };
        10.0 * (power(self.b[0], self.b[1], self.b[2]) / power(1.0, self.a[0], self.a[1])).log10()
    }
}

/// The gain in dB that keeps the loudest point of the curve at 0 dB.
pub fn preamp(gains: &[f32; 10]) -> f32 {
    const RATE: f64 = 48_000.0;
    let bands: Vec<Band> = EQ_BANDS
        .iter()
        .zip(gains)
        .map(|(hz, gain)| Band::new(*hz, *gain, RATE))
        .collect();
    let peak = (0..128)
        .map(|i| 20.0 * 1000f64.powf(f64::from(i) / 127.0))
        .map(|hz| {
            bands
                .iter()
                .map(|band| band.gain_db(2.0 * PI * hz / RATE))
                .sum::<f64>()
        })
        .fold(0.0, f64::max);
    -peak as f32
}

pub struct Equalizer {
    rate: f64,
    gains: [f32; 10],
    preamp: f32,
    scale: f64,
    bands: [Band; 10],
    state: [[[f64; 2]; 2]; 10],
    limit: f32,
    release: f32,
}

impl Equalizer {
    pub fn new(rate: u32) -> Self {
        Self {
            rate: f64::from(rate),
            gains: [0.0; 10],
            preamp: 0.0,
            scale: 1.0,
            bands: [Band::default(); 10],
            state: Default::default(),
            limit: 1.0,
            release: 1.0 - (-1.0 / (0.12 * rate as f32)).exp(),
        }
    }

    pub fn process(&mut self, audio: &mut [f32], params: &Params) {
        self.equalize(audio, params);
        self.hold_down(audio);
    }

    fn equalize(&mut self, audio: &mut [f32], params: &Params) {
        for part in audio.chunks_mut(STEP * 2) {
            self.approach(params);
            if self.preamp == 0.0 && self.gains.iter().all(|gain| *gain == 0.0) {
                continue;
            }
            for frame in part.as_chunks_mut::<2>().0 {
                let mut x = [
                    f64::from(frame[0]) * self.scale,
                    f64::from(frame[1]) * self.scale,
                ];
                for i in 0..self.bands.len() {
                    if self.gains[i] == 0.0 {
                        continue;
                    }
                    let Band { b, a } = &self.bands[i];
                    let [s1, s2] = &mut self.state[i];
                    for c in 0..2 {
                        let y = b[0] * x[c] + s1[c];
                        s1[c] = b[1] * x[c] - a[0] * y + s2[c];
                        s2[c] = b[2] * x[c] - a[1] * y;
                        x[c] = y;
                    }
                }
                frame[0] = x[0] as f32;
                frame[1] = x[1] as f32;
            }
            for value in self.state.iter_mut().flatten().flatten() {
                if value.abs() < 1e-20 {
                    *value = 0.0;
                }
            }
        }
    }

    /// Moves the gains a step towards what was asked, about 30 ms for most of the way.
    fn approach(&mut self, params: &Params) {
        let pace = (STEP as f64 / (0.012 * self.rate)).min(1.0) as f32;
        let step = |now: f32, target: f32| {
            let next = now + (target - now) * pace;
            if (target - next).abs() < 0.01 {
                target
            } else {
                next
            }
        };
        let preamp = step(self.preamp, load(&params.preamp));
        if preamp != self.preamp {
            self.preamp = preamp;
            self.scale = 10f64.powf(f64::from(preamp) / 20.0);
        }
        for (i, target) in params.eq.iter().enumerate() {
            let gain = step(self.gains[i], load(target));
            if gain != self.gains[i] {
                self.gains[i] = gain;
                self.bands[i] = Band::new(EQ_BANDS[i], gain, self.rate);
                if gain == 0.0 {
                    self.state[i] = Default::default();
                }
            }
        }
    }

    /// Leaves everything up to full scale untouched and turns down what's louder.
    fn hold_down(&mut self, audio: &mut [f32]) {
        for frame in audio.as_chunks_mut::<2>().0 {
            let peak = frame[0].abs().max(frame[1].abs());
            if peak * self.limit > 1.0 {
                self.limit = 1.0 / peak;
            }
            if self.limit < 1.0 {
                frame[0] *= self.limit;
                frame[1] *= self.limit;
                self.limit += (1.0 - self.limit) * self.release;
                if self.limit > 0.9999 {
                    self.limit = 1.0;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::store;

    fn sine(hz: f32, level: f32, frames: usize) -> Vec<f32> {
        (0..frames)
            .flat_map(|i| {
                [(2.0 * PI * f64::from(hz) * i as f64 / 48_000.0).sin() as f32 * level; 2]
            })
            .collect()
    }

    fn level_db(audio: &[f32]) -> f32 {
        let power: f32 = audio.iter().map(|x| x * x).sum::<f32>() / audio.len() as f32;
        10.0 * (power * 2.0).log10()
    }

    #[test]
    fn each_band_changes_its_center_by_its_gain() {
        for (i, hz) in EQ_BANDS.iter().enumerate() {
            for gain in [-12.0f32, 6.0, 12.0] {
                let params = Params::default();
                store(&params.eq[i], gain);
                let mut eq = Equalizer::new(48_000);
                let mut audio = sine(*hz, 0.1, 96_000);
                eq.process(&mut audio, &params);
                let got = level_db(&audio[96_000..]) + 20.0;
                assert!((got - gain).abs() < 0.15, "{hz} Hz {gain} dB gave {got}");
            }
        }
    }

    #[test]
    fn flat_is_bit_exact() {
        let mut eq = Equalizer::new(48_000);
        let clean = sine(1000.0, 1.0, 4800);
        let mut audio = clean.clone();
        eq.process(&mut audio, &Params::default());
        assert_eq!(audio, clean);
    }

    #[test]
    fn boosts_dont_clip_or_distort() {
        let gains = [12.0; 10];
        let params = Params::default();
        params
            .eq
            .iter()
            .zip(gains)
            .for_each(|(slot, gain)| store(slot, gain));
        store(&params.preamp, preamp(&gains));
        for hz in [62.0, 1000.0, 5000.0] {
            let mut eq = Equalizer::new(48_000);
            let mut audio = sine(hz, 1.0, 96_000);
            eq.process(&mut audio, &params);
            assert!(audio.iter().all(|x| x.abs() <= 1.0001));
            assert!(level_db(&audio[96_000..]) > -8.0);
        }
    }

    #[test]
    fn the_limiter_turns_down_what_is_too_loud() {
        let mut eq = Equalizer::new(48_000);
        let mut audio = sine(440.0, 1.7, 48_000);
        eq.process(&mut audio, &Params::default());
        assert!(audio.iter().all(|x| x.abs() <= 1.0001));
    }

    #[test]
    fn changes_are_smooth() {
        let params = Params::default();
        let mut eq = Equalizer::new(48_000);
        let mut audio = sine(100.0, 0.2, 48_000);
        let (before, after) = audio.split_at_mut(48_000);
        eq.process(before, &params);
        store(&params.eq[2], 12.0);
        store(&params.eq[1], -12.0);
        eq.process(after, &params);
        let jump = audio
            .as_chunks::<2>()
            .0
            .iter()
            .map(|f| f[0])
            .collect::<Vec<_>>();
        let worst = jump
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        assert!(
            worst < 0.2 * 4.0 * 2.0 * PI as f32 * 100.0 / 48_000.0 * 1.1,
            "{worst}"
        );
    }
}
