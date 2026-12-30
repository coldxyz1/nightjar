//! The mark: a nightjar lying along a branch, the way they do, with the moon behind it.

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

fn at(x: f32, y: f32) -> Option<Rgb> {
    let (dx, dy) = (x - 50.0, y - 50.0);
    if dx * dx + dy * dy > 48.0 * 48.0 {
        return None;
    }
    let night = Rgb(0.106, 0.11, 0.216);
    // The body: an arc above and a flatter one below, from beak to tail.
    let t = (x - 13.0) / 74.0;
    let bird = (0.0..=1.0).contains(&t) && {
        let back = 66.0 - 25.0 * (t.powf(0.62) * (1.0 - t).powf(1.05)) * 2.05;
        let belly = 66.0 + 8.0 * (std::f32::consts::PI * t.powf(0.8)).sin();
        y > back && y < belly
    };
    let eye = (x - 28.0).powi(2) + (y - 58.5).powi(2) < 2.7 * 2.7;
    if bird && !eye {
        return Some(night);
    }
    // The branch.
    if (y - 74.5 + (x - 50.0) * 0.045).abs() < 1.9 {
        return Some(night);
    }
    let low = Rgb(0.93, 0.42, 0.47);
    let high = Rgb(1.0, 0.82, 0.55);
    Some(high.mix(low, ((y - 6.0) / 84.0).clamp(0.0, 1.0)))
}

pub fn window_icon() -> Option<winit::window::Icon> {
    winit::window::Icon::from_rgba(draw(64), 64, 64).ok()
}
