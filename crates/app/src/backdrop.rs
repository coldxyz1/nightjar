//! The evening sky behind everything: dark above, lit from below by the colours of the cover.
//!
//! It's worked out on a coarse grid and stretched over the window while drawing, so it takes a few
//! kilobytes instead of a picture as large as the screen.

use crate::color::Rgb;
use egui::Rect;

const W: usize = 48;
const H: usize = 30;

pub struct Backdrop {
    /// 8.8 fixed point per channel.
    grid: Vec<[u16; 3]>,
    version: u64,
    key: Option<Look>,
}

#[derive(Clone, Copy, PartialEq)]
pub struct Look {
    pub left: Rgb,
    pub right: Rgb,
    /// How strongly the horizon glows, about 0 to 1.
    pub glow: f32,
    /// Moves the lights slowly. Leave it at 0 for a still sky.
    pub drift: f32,
}

impl Backdrop {
    pub fn new() -> Self {
        let mut b = Self { grid: vec![[0; 3]; W * H], version: 0, key: None };
        b.set(Look { left: Rgb(0.5, 0.3, 0.3), right: Rgb(0.2, 0.25, 0.5), glow: 0.6, drift: 0.0 });
        b
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn set(&mut self, look: Look) {
        if self.key == Some(look) {
            return;
        }
        self.key = Some(look);
        self.version += 1;
        let night = Rgb(0.047, 0.055, 0.098);
        let dusk = Rgb(0.075, 0.082, 0.141);
        let (s, c) = (look.drift * 0.23).sin_cos();
        let s2 = (look.drift * 0.17 + 1.3).sin();
        for y in 0..H {
            for x in 0..W {
                let u = x as f32 / (W - 1) as f32;
                let v = y as f32 / (H - 1) as f32;
                let light = |cx: f32, cy: f32, rx: f32, ry: f32| {
                    let d = ((u - cx) / rx).powi(2) + ((v - cy) / ry).powi(2);
                    (-d * 1.6).exp()
                };
                let a = light(0.16 + 0.07 * s, 1.08, 0.55, 0.62 + 0.06 * c) * look.glow;
                let b = light(0.88 + 0.06 * c, 1.02, 0.5, 0.75 + 0.06 * s2) * look.glow;
                let top = light(0.72 + 0.05 * s2, -0.25, 0.5, 0.5) * look.glow * 0.35;
                let mut p = night.mix(dusk, v);
                p = p.mix(look.left, a.min(0.92));
                p = p.mix(look.right, b.min(0.92));
                p = p.mix(look.right, top);
                self.grid[y * W + x] = [p.0, p.1, p.2].map(|k| (k.clamp(0.0, 1.0) * 255.0 * 256.0) as u16);
            }
        }
    }

    /// Fills part of the window. Bands in a dark gradient show, so the rounding is dithered.
    pub fn fill(&self, pixels: &mut [u32], size: [usize; 2], area: &Rect) {
        const BAYER: [[i32; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
        let (x0, x1) = (area.min.x.max(0.0) as usize, (area.max.x as usize).min(size[0]));
        let (y0, y1) = (area.min.y.max(0.0) as usize, (area.max.y as usize).min(size[1]));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let sx = ((W - 1) << 16) / size[0].max(1);
        let sy = ((H - 1) << 16) / size[1].max(1);
        let mut row = [[0i32; 3]; W];
        for y in y0..y1 {
            let fy = y * sy;
            let (gy, ty) = (fy >> 16, (fy & 0xffff) as i64);
            let (up, down) = (&self.grid[gy * W..][..W], &self.grid[(gy + 1).min(H - 1) * W..][..W]);
            for (r, (a, b)) in row.iter_mut().zip(up.iter().zip(down)) {
                for k in 0..3 {
                    r[k] = (a[k] as i64 + (((b[k] as i64 - a[k] as i64) * ty) >> 16)) as i32;
                }
            }
            let dither = &BAYER[y & 3];
            let line = &mut pixels[y * size[0]..][x0..x1];
            let mut done = 0;
            // One grid cell at a time: inside it each channel is a straight line.
            while done < line.len() {
                let fx = (x0 + done) * sx;
                let cell = fx >> 16;
                let end = ((((cell + 1) << 16) - fx).div_ceil(sx.max(1))).min(line.len() - done).max(1);
                let (a, b) = (row[cell], row[(cell + 1).min(W - 1)]);
                let step: [i64; 3] = std::array::from_fn(|k| (b[k] - a[k]) as i64 * sx as i64);
                let start: [i64; 3] = std::array::from_fn(|k| ((a[k] as i64) << 16) + (b[k] - a[k]) as i64 * (fx & 0xffff) as i64);
                for (i, p) in line[done..done + end].iter_mut().enumerate() {
                    let d = dither[(x0 + done + i) & 3] << 4;
                    let c: [u32; 3] = std::array::from_fn(|k| ((((start[k] + step[k] * i as i64) >> 16) as i32 + d) >> 8).clamp(0, 255) as u32);
                    *p = c[0] << 16 | c[1] << 8 | c[2] | 0xff00_0000;
                }
                done += end;
            }
        }
    }
}
