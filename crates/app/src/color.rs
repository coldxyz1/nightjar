//! Colours, and picking them out of a cover.

use egui::Color32;

// The app interpolates its palette before building the UI on the same thread.
thread_local! {
    pub static STILL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb(pub f32, pub f32, pub f32);

impl Rgb {
    pub fn mix(self, o: Rgb, t: f32) -> Rgb {
        Rgb(self.0 + (o.0 - self.0) * t, self.1 + (o.1 - self.1) * t, self.2 + (o.2 - self.2) * t)
    }

    pub fn c32(self) -> Color32 {
        let k = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        Color32::from_rgb(k(self.0), k(self.1), k(self.2))
    }

    pub fn alpha(self, a: f32) -> Color32 {
        self.c32().gamma_multiply(a)
    }

    #[cfg(test)]
    pub fn luminance(self) -> f32 {
        let l = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * l(self.0) + 0.7152 * l(self.1) + 0.0722 * l(self.2)
    }

    /// Lightness, chroma and hue, as the eye sees them (OKLCH).
    pub fn lch(self) -> [f32; 3] {
        let l = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        let (r, g, b) = (l(self.0), l(self.1), l(self.2));
        let a = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
        let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
        let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
        let lum = 0.210_454_26 * a + 0.793_617_8 * m - 0.004_072_047 * s;
        let x = 1.977_998_5 * a - 2.428_592_2 * m + 0.450_593_7 * s;
        let y = 0.025_904_037 * a + 0.782_771_77 * m - 0.808_675_77 * s;
        [lum, x.hypot(y), y.atan2(x)]
    }

    pub fn from_lch([l, c, h]: [f32; 3]) -> Rgb {
        let (x, y) = (c * h.cos(), c * h.sin());
        let a = (l + 0.396_337_78 * x + 0.215_803_76 * y).powi(3);
        let m = (l - 0.105_561_346 * x - 0.063_854_17 * y).powi(3);
        let s = (l - 0.089_484_18 * x - 1.291_485_5 * y).powi(3);
        let g = |v: f32| if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.max(0.0).powf(1.0 / 2.4) - 0.055 }.clamp(0.0, 1.0);
        Rgb(
            g(4.076_741_7 * a - 3.307_711_6 * m + 0.230_969_94 * s),
            g(-1.268_438 * a + 2.609_757_4 * m - 0.341_319_4 * s),
            g(-0.004_196_086_3 * a - 0.703_418_6 * m + 1.707_614_7 * s),
        )
    }
}

/// The colours a song brings along.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mood {
    pub left: Rgb,
    pub right: Rgb,
    /// Light enough to read on the night sky, and to carry dark text.
    pub accent: Rgb,
}

impl Mood {
    pub fn dusk() -> Self {
        Self::from_hues([0.62, 0.15, 4.78], [0.52, 0.16, 5.57])
    }

    /// The colours around one hue, in degrees.
    pub fn of_hue(degrees: f32) -> Self {
        let h = degrees.to_radians();
        Self::from_hues([0.6, 0.13, h], [0.5, 0.12, h - 0.7])
    }

    fn from_hues(a: [f32; 3], b: [f32; 3]) -> Self {
        // Orange and yellow turn to brown in the dark, so as light on the sky they lean to rose.
        let glow = |c: [f32; 3], l: f32| {
            let h = c[2].rem_euclid(std::f32::consts::TAU);
            let warm = (1.0 - (h - 1.25).abs() / 0.85).clamp(0.0, 1.0);
            Rgb::from_lch([l + 0.035 * warm, (c[1] * 1.42).min(0.185), h - warm * 0.31])
        };
        Self {
            left: glow(a, 0.433),
            right: glow(b, 0.403),
            accent: Rgb::from_lch([0.875, a[1].clamp(0.085, 0.158), a[2]]),
        }
    }

    /// Finds the two colours that mark a picture most: a lot of it, vivid, and different.
    pub fn of(rgba: &[u8]) -> Self {
        const N: usize = 18;
        let mut bins = [[0.0f32; 4]; N];
        let mut grey = 0.0;
        for p in rgba.as_chunks::<4>().0 {
            let [l, c, h] = Rgb(p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0).lch();
            let seen = (1.0 - (l - 0.6).abs() * 1.3).max(0.05);
            if c < 0.025 {
                grey += seen;
                continue;
            }
            let w = seen * c.min(0.2) * 8.0;
            let i = ((h / std::f32::consts::TAU).rem_euclid(1.0) * N as f32) as usize % N;
            let b = &mut bins[i];
            b[0] += w;
            b[1] += w * c;
            b[2] += w * h.cos();
            b[3] += w * h.sin();
        }
        let color = |i: usize| {
            let mut t = [0.0; 4];
            for k in [(i + N - 1) % N, i, (i + 1) % N] {
                for (a, b) in t.iter_mut().zip(bins[k]) {
                    *a += b;
                }
            }
            (t[0], [0.6, t[1] / t[0].max(1e-6), t[3].atan2(t[2])])
        };
        let total: f32 = bins.iter().map(|b| b[0]).sum();
        if total < grey * 0.03 || total == 0.0 {
            return Self::from_hues([0.6, 0.018, 4.6], [0.5, 0.03, 4.75]);
        }
        let first = (0..N).max_by(|a, b| color(*a).0.total_cmp(&color(*b).0)).unwrap();
        let far = |i: usize| {
            let d = i.abs_diff(first);
            d.min(N - d)
        };
        let second = (0..N).filter(|i| far(*i) >= 3).max_by(|a, b| color(*a).0.total_cmp(&color(*b).0));
        let a = color(first).1;
        let b = match second {
            Some(i) if color(i).0 > total * 0.08 => color(i).1,
            _ => [0.5, a[1] * 0.8, a[2] - 0.55],
        };
        Self::from_hues(a, b)
    }

    pub fn mix(self, o: Mood, t: f32) -> Mood {
        if STILL.get() || t >= 0.64 { return o; }
        let t = t / 0.64;
        Mood { left: self.left.mix(o.left, t), right: self.right.mix(o.right, t), accent: self.accent.mix(o.accent, t) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_survive_the_round_trip() {
        for c in [Rgb(0.9, 0.2, 0.1), Rgb(0.1, 0.7, 0.4), Rgb(0.2, 0.3, 0.9), Rgb(0.5, 0.5, 0.5)] {
            let r = Rgb::from_lch(c.lch());
            assert!((r.0 - c.0).abs() < 0.01 && (r.1 - c.1).abs() < 0.01 && (r.2 - c.2).abs() < 0.01, "{c:?} {r:?}");
        }
    }

    /// Whatever the cover, the accent has to be readable on the sky and under dark text.
    #[test]
    fn the_accent_always_reads() {
        for i in 0..64u32 {
            let px = [(i * 37 % 256) as u8, (i * 91 % 256) as u8, (i * 151 % 256) as u8, 255];
            let m = Mood::of(&px.repeat(64));
            for sky in [m.left, m.right] {
                let (a, b) = (m.accent.luminance() + 0.05, sky.luminance() + 0.05);
                assert!(a / b > 3.0, "{px:?}: {:.2}", a / b);
            }
            assert!((m.accent.luminance() + 0.05) / 0.055 > 7.0);
        }
    }
}
