//! Long, swept wings over a violet moon. The same facets fly across the player.

use crate::color::Rgb;

/// Draws the mark as RGBA, without anything but arithmetic, so the icon needs no picture files.
pub fn draw(size: usize) -> Vec<u8> {
    const SS: usize = 4;
    let mut out = vec![0u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let mut sum = [0.0f32; 4];
            for s in 0..SS * SS {
                let u = (x as f32 + (s % SS) as f32 / SS as f32 + 0.5 / SS as f32) / size as f32;
                let v = (y as f32 + (s / SS) as f32 / SS as f32 + 0.5 / SS as f32) / size as f32;
                if let Some(c) = at(u * 100.0, v * 100.0) {
                    sum[0] += c.0;
                    sum[1] += c.1;
                    sum[2] += c.2;
                    sum[3] += 1.0;
                }
            }
            let i = (y * size + x) * 4;
            if sum[3] > 0.0 {
                for k in 0..3 {
                    out[i + k] = (sum[k] / sum[3] * 255.0) as u8;
                }
                out[i + 3] = (sum[3] / (SS * SS) as f32 * 255.0) as u8;
            }
        }
    }
    out
}

// The faces meet at the spine. Coordinates are fractions of the enclosing square.
pub const WINGS: [[(f32, f32); 3]; 6] = [
    [(0.08, 0.27), (0.42, 0.38), (0.57, 0.57)],
    [(0.08, 0.27), (0.57, 0.57), (0.37, 0.54)],
    [(0.16, 0.78), (0.49, 0.49), (0.71, 0.55)],
    [(0.34, 0.66), (0.71, 0.55), (0.48, 0.63)],
    [(0.44, 0.55), (0.77, 0.14), (0.63, 0.54)],
    [(0.51, 0.60), (0.71, 0.44), (0.92, 0.51)],
];

fn at(x: f32, y: f32) -> Option<Rgb> {
    if (x - 50.0).powi(2) + (y - 50.0).powi(2) > 48.0 * 48.0 {
        return None;
    }
    let (u, v) = (x / 100.0, y / 100.0);
    for (i, &[a, b, c]) in WINGS.iter().enumerate().rev() {
        let side = |p: (f32, f32), q: (f32, f32)| (u - p.0) * (q.1 - p.1) - (v - p.1) * (q.0 - p.0);
        let d = [side(a, b), side(b, c), side(c, a)];
        if d.iter().all(|n| *n <= 0.0) || d.iter().all(|n| *n >= 0.0) {
            return Some(if i == 0 || i == 3 { Rgb(0.24, 0.17, 0.48) } else { Rgb(0.066, 0.055, 0.18) });
        }
    }
    Some(Rgb(0.52, 0.90, 1.0).mix(Rgb(0.77, 0.65, 1.0), u).mix(Rgb(1.0, 0.61, 0.81), v * v))
}

pub fn window_icon() -> Option<winit::window::Icon> {
    winit::window::Icon::from_rgba(draw(64), 64, 64).ok()
}
