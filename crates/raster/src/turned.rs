//! Opaque pictures that are turned or bent, like the label of a record. The general code works each
//! pixel out in floating point; here a row of them is a few whole-number steps per pixel.

use crate::BufferMutRef;
use crate::egui_texture::EguiTexture;
use egui::{Mesh, Pos2, Rect, TextureFilter, TextureWrapMode, Vec2};

/// Whether all of `mesh` can be drawn here.
pub fn fits(mesh: &Mesh, t: &EguiTexture) -> bool {
    // Upright pictures have an even faster way.
    mesh.indices.len() > 6
        && t.opaque
        && t.width.max(t.height) < 16_384
        && t.options.magnification == TextureFilter::Linear
        && t.options.wrap_mode == TextureWrapMode::ClampToEdge
        && mesh.vertices.iter().all(|v| v.color == egui::Color32::WHITE)
}

pub fn draw(target: &mut BufferMutRef, clip: Rect, mesh: &Mesh, offset: Vec2, t: &EguiTexture) {
    let side = |v: f32, most: usize| (v.round().max(0.0) as usize).min(most);
    let (left, right) = (side(clip.min.x, target.width), side(clip.max.x, target.width));
    let (top, bottom) = (side(clip.min.y, target.height), side(clip.max.y, target.height));
    for corner in mesh.indices.as_chunks::<3>().0 {
        let [a, b, c] = corner.map(|i| {
            let v = &mesh.vertices[i as usize];
            (v.pos + offset, [f64::from(v.uv.x * t.fsize.x) - 0.5, f64::from(v.uv.y * t.fsize.y) - 0.5])
        });
        let (ab, ac) = (b.0 - a.0, c.0 - a.0);
        let area = f64::from(ab.x) * f64::from(ac.y) - f64::from(ab.y) * f64::from(ac.x);
        if area.abs() < 1e-6 {
            continue;
        }
        // How far the place in the picture moves with each pixel to the right, and with each down.
        let step = |k: usize| {
            let (one, two) = (b.1[k] - a.1[k], c.1[k] - a.1[k]);
            [(one * f64::from(ac.y) - two * f64::from(ab.y)) / area, (two * f64::from(ab.x) - one * f64::from(ac.x)) / area]
        };
        let (du, dv) = (step(0), step(1));
        // The lower end first, so that neighbours that share an edge agree on it to the last bit.
        let edges = [(a.0, b.0), (b.0, c.0), (c.0, a.0)].map(|(p, q)| if (p.y, p.x) <= (q.y, q.x) { (p, q) } else { (q, p) });
        let low = a.0.y.min(b.0.y).min(c.0.y);
        let high = a.0.y.max(b.0.y).max(c.0.y);
        let from = ((low - 0.5).ceil().max(0.0) as usize).max(top);
        let to = ((high - 0.5).ceil().max(0.0) as usize).min(bottom);
        for y in from..to {
            let middle = y as f32 + 0.5;
            let (mut start, mut end) = (f32::INFINITY, f32::NEG_INFINITY);
            for (p, q) in edges {
                if p.y <= middle && middle < q.y {
                    let x = p.x + (middle - p.y) * (q.x - p.x) / (q.y - p.y);
                    start = start.min(x);
                    end = end.max(x);
                }
            }
            if start >= end {
                continue;
            }
            let x0 = ((start - 0.5).ceil().max(0.0) as usize).max(left);
            let x1 = ((end - 0.5).ceil().max(0.0) as usize).min(right);
            if x0 >= x1 {
                continue;
            }
            let away = Pos2::new(x0 as f32 + 0.5, middle) - a.0;
            let at = |k: usize, d: [f64; 2]| ((a.1[k] + f64::from(away.x) * d[0] + f64::from(away.y) * d[1]) * 65_536.0) as i32;
            row(target.get_mut_span(x0, x1, y), t, [at(0, du), at(1, dv)], [(du[0] * 65_536.0) as i32, (dv[0] * 65_536.0) as i32]);
        }
    }
}

fn row(pixels: &mut [[u8; 4]], t: &EguiTexture, [mut u, mut v]: [i32; 2], [du, dv]: [i32; 2]) {
    let (w, h) = (t.width_extent, t.height_extent);
    for p in pixels {
        let (x, y) = (u >> 16, v >> 16);
        let (fx, fy) = ((u as u32 >> 8) & 255, (v as u32 >> 8) & 255);
        let (x0, x1) = (x.clamp(0, w) as usize, (x + 1).clamp(0, w) as usize);
        let (above, below) = (y.clamp(0, h) as usize * t.width, (y + 1).clamp(0, h) as usize * t.width);
        let get = |i: usize| u32::from_le_bytes(t.data[i]);
        let mixed = mix(mix(get(above + x0), get(above + x1), fx), mix(get(below + x0), get(below + x1), fx), fy);
        *p = (mixed | 0xff00_0000).to_le_bytes();
        u += du;
        v += dv;
    }
}

/// `f` of 256 parts of `b`, the rest of `a`, for four channels in two steps.
#[inline(always)]
fn mix(a: u32, b: u32, f: u32) -> u32 {
    const HALF: u32 = 0x00ff_00ff;
    let low = ((a & HALF) * (256 - f) + (b & HALF) * f) >> 8 & HALF;
    let high = ((a >> 8 & HALF) * (256 - f) + (b >> 8 & HALF) * f) & !HALF;
    low | high
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Raster;
    use egui::epaint::Vertex;
    use egui::{Color32, ColorImage, TextureId, TextureOptions, pos2};

    #[test]
    fn looks_like_the_general_way() {
        let image = ColorImage::new([64, 64], (0..4096).map(|i| Color32::from_rgb((i % 64 * 4) as u8, (i / 64 * 4) as u8, if i / 512 % 2 == 0 { 60 } else { 200 })).collect());
        let t = EguiTexture::new(TextureOptions::LINEAR, [64, 64], &image.pixels);
        let mut m = Mesh::with_texture(TextureId::User(1));
        let (c, turn) = (pos2(100.3, 99.6), 0.7);
        m.vertices.push(Vertex { pos: c, uv: pos2(0.5, 0.5), color: Color32::WHITE });
        for i in 0..64 {
            let a = std::f32::consts::TAU * i as f32 / 64.0;
            m.vertices.push(Vertex { pos: c + Vec2::angled(a) * 90.0, uv: pos2(0.5, 0.5) + Vec2::angled(a - turn) * 0.49, color: Color32::WHITE });
            m.add_triangle(0, i + 1, (i + 1) % 64 + 1);
        }
        assert!(fits(&m, &t));
        let clip = Rect::from_min_max(pos2(20.0, 30.0), pos2(170.0, 180.0));
        let mut new = vec![[0; 4]; 200 * 200];
        draw(&mut BufferMutRef::new(&mut new, 200), clip, &m, Vec2::ZERO, &t);

        let mut raster = Raster::new();
        raster.textures.insert(TextureId::User(1), t);
        let mut old = vec![[0; 4]; 200 * 200];
        crate::render::draw_egui_mesh::<8>(raster.simd, &raster.textures, &mut BufferMutRef::new(&mut old, 200), &clip, &m, Vec2::ZERO, true, true);
        let far = |a: &[u8; 4], b: &[u8; 4]| (0..4).any(|k| a[k].abs_diff(b[k]) > 6);
        let wrong = new.iter().zip(&old).filter(|(a, b)| far(a, b)).count();
        assert!(wrong < 60, "{wrong} pixels are different");
        // No gaps between the triangles.
        for y in 40..160 {
            for x in 60..140 {
                assert_eq!(new[y * 200 + x][3], 255, "{x},{y}");
            }
        }
        assert_eq!(new[25 * 200 + 100], [0; 4], "outside the clip");
    }
}
