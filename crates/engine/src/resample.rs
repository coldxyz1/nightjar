//! Windowed-sinc sample rate conversion for stereo.

use std::f64::consts::PI;
use std::sync::Arc;

const BASE_TAPS: usize = 64;
const BETA: f64 = 9.0;
const MAX_EXACT_PHASES: u32 = 1024;
const COARSE_PHASES: usize = 512;
const LANES: usize = 8;

/// The filter for one pair of rates.
pub struct Table {
    step: u32,
    den: u32,
    phases: usize,
    taps: usize,
    coefs: Vec<f32>,
}

impl Table {
    pub fn new(from: u32, to: u32) -> Self {
        let common = gcd(from, to);
        let (step, den) = (from / common, to / common);
        let phases = if den <= MAX_EXACT_PHASES {
            den as usize
        } else {
            COARSE_PHASES
        };
        let ratio = (f64::from(from) / f64::from(to)).max(1.0);
        let taps = ((BASE_TAPS as f64 * ratio) as usize).next_multiple_of(LANES);
        let cutoff = 0.955 / ratio;
        let center = (taps / 2 - 1) as f64;
        let mut coefs = Vec::with_capacity((phases + 1) * taps);
        for phase in 0..=phases {
            let shift = center + phase as f64 / phases as f64;
            let row = coefs.len();
            for tap in 0..taps {
                let x = tap as f64 - shift;
                let edge = x / (taps as f64 / 2.0);
                let window = bessel(BETA * (1.0 - edge * edge).max(0.0).sqrt());
                coefs.push((sinc(x * cutoff) * window) as f32);
            }
            let sum: f32 = coefs[row..].iter().sum();
            coefs[row..].iter_mut().for_each(|c| *c /= sum);
        }
        Self {
            step,
            den,
            phases,
            taps,
            coefs,
        }
    }

    pub fn row(&self, phase: usize) -> &[f32] {
        &self.coefs[phase * self.taps..(phase + 1) * self.taps]
    }

    pub fn ratio(&self) -> f64 {
        f64::from(self.den) / f64::from(self.step)
    }
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a.max(1) } else { gcd(b, a % b) }
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-9 {
        1.0
    } else {
        (PI * x).sin() / (PI * x)
    }
}

fn bessel(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    let mut k = 1.0;
    while term > sum * 1e-12 {
        term *= (x / (2.0 * k)).powi(2);
        sum += term;
        k += 1.0;
    }
    sum
}

pub struct Resampler {
    pub table: Arc<Table>,
    left: Box<[f32]>,
    right: Box<[f32]>,
    filled: usize,
    at: usize,
    frac: u32,
}

impl Resampler {
    pub fn new(table: Arc<Table>) -> Self {
        let size = table.taps * 2 + 512;
        let filled = table.taps / 2 - 1;
        let blank = || vec![0.0; size].into_boxed_slice();
        Self {
            left: blank(),
            right: blank(),
            filled,
            at: 0,
            frac: 0,
            table,
        }
    }

    /// How many input frames can be pushed now.
    pub fn space(&mut self) -> usize {
        let done = self.at.min(self.filled);
        if done > 0 && self.left.len() - self.filled < 256 {
            self.left.copy_within(done..self.filled, 0);
            self.right.copy_within(done..self.filled, 0);
            self.filled -= done;
            self.at -= done;
        }
        self.left.len() - self.filled
    }

    /// Takes interleaved stereo. The caller checks `space` first.
    pub fn push(&mut self, input: &[f32]) {
        for frame in input.as_chunks::<2>().0 {
            self.left[self.filled] = frame[0];
            self.right[self.filled] = frame[1];
            self.filled += 1;
        }
    }

    /// Pushes the silence that lets the last input frames out.
    pub fn flush(&mut self) {
        let frames = (self.table.taps / 2).min(self.space());
        self.left[self.filled..][..frames].fill(0.0);
        self.right[self.filled..][..frames].fill(0.0);
        self.filled += frames;
    }

    /// Input frames that went in but aren't heard yet.
    pub fn pending(&self) -> u64 {
        self.filled
            .saturating_sub(self.at + self.table.taps / 2 - 1) as u64
    }

    /// Fills `out` with interleaved stereo as far as the input goes and returns the frames.
    pub fn pull(&mut self, out: &mut [f32]) -> usize {
        let table = &*self.table;
        let mut frames = 0;
        for frame in out.as_chunks_mut::<2>().0 {
            if self.at + table.taps > self.filled {
                break;
            }
            let left = &self.left[self.at..self.at + table.taps];
            let right = &self.right[self.at..self.at + table.taps];
            let place = u64::from(self.frac) * table.phases as u64;
            let phase = (place / u64::from(table.den)) as usize;
            let rest = (place % u64::from(table.den)) as f32 / table.den as f32;
            let (mut l, mut r) = dot(table.row(phase), left, right);
            if rest > 0.0 {
                let (l2, r2) = dot(table.row(phase + 1), left, right);
                l += (l2 - l) * rest;
                r += (r2 - r) * rest;
            }
            frame[0] = l;
            frame[1] = r;
            frames += 1;
            let next = self.frac + table.step;
            self.at += (next / table.den) as usize;
            self.frac = next % table.den;
        }
        frames
    }
}

fn dot(coefs: &[f32], left: &[f32], right: &[f32]) -> (f32, f32) {
    let mut l = [0f32; LANES];
    let mut r = [0f32; LANES];
    let (coefs, left, right) = (
        coefs.as_chunks::<LANES>().0,
        left.as_chunks::<LANES>().0,
        right.as_chunks::<LANES>().0,
    );
    for ((c, a), b) in coefs.iter().zip(left).zip(right) {
        for i in 0..LANES {
            l[i] += c[i] * a[i];
            r[i] += c[i] * b[i];
        }
    }
    (l.iter().sum(), r.iter().sum())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn convert(from: u32, to: u32, input: &[f32]) -> Vec<f32> {
        let mut rs = Resampler::new(Arc::new(Table::new(from, to)));
        let mut out = Vec::new();
        let mut buf = [0f32; 200];
        let mut rest = input;
        let mut flushed = false;
        loop {
            let n = rs.pull(&mut buf);
            out.extend_from_slice(&buf[..n * 2]);
            if n * 2 == buf.len() {
                continue;
            }
            if rest.is_empty() {
                if flushed {
                    return out;
                }
                rs.flush();
                flushed = true;
            } else {
                let take = (rs.space() * 2).min(rest.len());
                rs.push(&rest[..take]);
                rest = &rest[take..];
            }
        }
    }

    #[test]
    fn a_sine_stays_a_clean_sine() {
        for (from, to) in [
            (44_100, 48_000),
            (48_000, 44_100),
            (96_000, 48_000),
            (22_050, 48_000),
            (44_100, 96_000),
            (44_056, 48_000),
            (192_000, 44_100),
        ] {
            for hz in [100.0, 997.0, 8_000.0] {
                let frames = from as usize / 2;
                let input: Vec<f32> = (0..frames)
                    .flat_map(|i| {
                        let x = (2.0 * PI * hz * i as f64 / f64::from(from)).sin() as f32 * 0.5;
                        [x, -x]
                    })
                    .collect();
                let out = convert(from, to, &input);
                let expected = (frames as u64 * u64::from(to)).div_ceil(u64::from(from));
                assert_eq!(out.len() as u64 / 2, expected, "{from}->{to}");
                let edge = 400;
                let (mut worst, mut n) = (0f64, 0);
                for (i, frame) in out
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .enumerate()
                    .skip(edge)
                    .take(expected as usize - 2 * edge)
                {
                    let ideal = (2.0 * PI * hz * i as f64 / f64::from(to)).sin() * 0.5;
                    worst = worst.max((f64::from(frame[0]) - ideal).abs());
                    worst = worst.max((f64::from(frame[1]) + ideal).abs());
                    n += 1;
                }
                assert!(n > 1000);
                assert!(worst < 0.5e-4, "{from}->{to} at {hz} Hz: error {worst}");
            }
        }
    }

    #[test]
    fn what_doesnt_fit_the_new_rate_is_removed() {
        let input: Vec<f32> = (0..96_000)
            .flat_map(|i| [(2.0 * PI * 30_000.0 * f64::from(i) / 96_000.0).sin() as f32; 2])
            .collect();
        let out = convert(96_000, 48_000, &input);
        let peak = out[2000..out.len() - 2000]
            .iter()
            .fold(0f32, |m, x| m.max(x.abs()));
        assert!(peak < 1e-4, "{peak}");
    }
}
