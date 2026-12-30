//! Turns the last moments of sound into bars.

use crate::BARS;
use crate::shared::{Params, TAP, load, now_ns};
use std::f32::consts::PI;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;

const SIZE: usize = 4096;
const HALF: usize = SIZE / 2;
const LOW: f32 = 40.0;
const HIGH: f32 = 16_000.0;

pub struct Analyzer {
    window: Box<[f32]>,
    /// cos and sin of `2 pi k / SIZE`.
    turns: Box<[[f32; 2]]>,
    work: Box<[[f32; 2]]>,
    power: Box<[f32]>,
    bars: [f32; BARS],
    last: Option<Instant>,
}

impl Analyzer {
    pub fn new() -> Self {
        let angle = |k: usize| 2.0 * PI * k as f32 / SIZE as f32;
        Self {
            window: (0..SIZE).map(|k| 0.5 - 0.5 * angle(k).cos()).collect(),
            turns: (0..HALF)
                .map(|k| [angle(k).cos(), angle(k).sin()])
                .collect(),
            work: vec![[0.0; 2]; HALF].into(),
            power: vec![0.0; HALF].into(),
            bars: [0.0; BARS],
            last: None,
        }
    }

    pub fn bars(&mut self, params: &Params) -> [f32; BARS] {
        let elapsed = self.last.map_or(1.0, |last| last.elapsed().as_secs_f32());
        if elapsed < 0.004 {
            return self.bars;
        }
        self.last = Some(Instant::now());
        let silent = params.silent.load(Relaxed);
        if silent && self.bars.iter().all(|bar| *bar == 0.0) {
            return self.bars;
        }
        let mut target = [0.0; BARS];
        if !silent {
            self.listen(params);
            target = levels(&self.power, params.rate.load(Relaxed) as f32);
        }
        let attack = 1.0 - (-elapsed / 0.018).exp();
        let release = 1.0 - (-elapsed / 0.16).exp();
        for (bar, target) in self.bars.iter_mut().zip(target) {
            *bar += (target - *bar) * if target > *bar { attack } else { release };
            if target == 0.0 && *bar < 0.004 {
                *bar = 0.0;
            }
        }
        self.bars
    }

    fn listen(&mut self, params: &Params) {
        let end = params.tap_anchor.at(now_ns()) as usize;
        let sample = |i: usize| {
            let age = SIZE - i;
            if age > end {
                0.0
            } else {
                load(&params.tap[(end - age) % TAP])
            }
        };
        for k in 0..HALF {
            self.work[k] = [
                sample(2 * k) * self.window[2 * k],
                sample(2 * k + 1) * self.window[2 * k + 1],
            ];
        }
        self.transform();
        let scale = 4.0 / SIZE as f32;
        for k in 0..HALF {
            let [a, b] = self.work[k];
            let [c, d] = self.work[(HALF - k) % HALF];
            let even = [(a + c) / 2.0, (b - d) / 2.0];
            let odd = [(b + d) / 2.0, (c - a) / 2.0];
            let [cos, sin] = self.turns[k];
            let re = even[0] + odd[0] * cos + odd[1] * sin;
            let im = even[1] + odd[1] * cos - odd[0] * sin;
            self.power[k] = (re * re + im * im) * scale * scale;
        }
    }

    fn transform(&mut self) {
        let work = &mut self.work;
        let bits = HALF.trailing_zeros();
        for i in 0..HALF {
            let j = i.reverse_bits() >> (usize::BITS - bits);
            if i < j {
                work.swap(i, j);
            }
        }
        let mut len = 2;
        while len <= HALF {
            let stride = SIZE / len;
            for block in work.chunks_exact_mut(len) {
                let (low, high) = block.split_at_mut(len / 2);
                for (k, (a, b)) in low.iter_mut().zip(high).enumerate() {
                    let [cos, sin] = self.turns[k * stride];
                    let t = [b[0] * cos + b[1] * sin, b[1] * cos - b[0] * sin];
                    *b = [a[0] - t[0], a[1] - t[1]];
                    *a = [a[0] + t[0], a[1] + t[1]];
                }
            }
            len *= 2;
        }
    }
}

fn levels(power: &[f32], rate: f32) -> [f32; BARS] {
    let edge = |i: f32| LOW * (HIGH / LOW).powf(i / BARS as f32);
    let bin = |hz: f32| (hz * SIZE as f32 / rate).min(HALF as f32 - 2.0);
    std::array::from_fn(|i| {
        let center = edge(i as f32 + 0.5);
        let (from, to) = (bin(edge(i as f32)), bin(edge(i as f32 + 1.0)));
        let first = from.ceil() as usize;
        let last = to.floor() as usize;
        let place = bin(center);
        let k = place as usize;
        let between = power[k] + (power[k + 1] - power[k]) * place.fract();
        let loudest = power[first.min(last + 1)..=last]
            .iter()
            .copied()
            .fold(between, f32::max);
        // Music gets quieter towards the treble; this evens the bars out.
        let tilt = (3.0 * (center / 1000.0).log2()).clamp(-9.0, 12.0);
        let db = 10.0 * (loudest + 1e-12).log10() + tilt;
        ((db + 66.0) / 60.0).clamp(0.0, 1.0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::store;

    #[test]
    fn a_tone_shows_in_its_bar_and_silence_shows_nothing() {
        for (hz, bar) in [(60.0f32, 3), (1000.0, 25), (10_000.0, 44)] {
            let params = Params::default();
            params.silent.store(false, Relaxed);
            for i in 0..TAP {
                store(
                    &params.tap[i],
                    (2.0 * PI * hz * i as f32 / 48_000.0).sin() * 0.05,
                );
            }
            params.tap_anchor.set(0, 1, 0, TAP as u64 - 1);
            let mut analyzer = Analyzer::new();
            let bars = analyzer.bars(&params);
            let top = (0..BARS)
                .max_by(|a, b| bars[*a].total_cmp(&bars[*b]))
                .unwrap();
            assert!(top.abs_diff(bar) <= 1, "{hz} Hz is in bar {top}: {bars:?}");
            assert!(bars[top] > 0.4);
            assert!(bars[if bar > 24 { 5 } else { 40 }] < 0.1, "{bars:?}");

            params.silent.store(true, Relaxed);
            std::thread::sleep(std::time::Duration::from_millis(20));
            let falling = analyzer.bars(&params);
            assert!(falling[top] > 0.0 && falling[top] < bars[top]);
            analyzer.last = Some(Instant::now() - std::time::Duration::from_secs(3));
            assert_eq!(analyzer.bars(&params), [0.0; BARS]);
        }
    }
}
