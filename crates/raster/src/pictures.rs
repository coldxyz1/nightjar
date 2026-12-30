//! Pictures: covers, backgrounds, the label of a record. The general code works each pixel out in
//! floating point. Here a row is a few whole-number steps per pixel, and the mixing is done on many
//! bytes at a time. `mesh` has its colours in the order of a window, blue first.

use crate::egui_texture::EguiTexture;
use crate::scan::Triangle;
use crate::{BufferMutRef, blend};
use egui::{Mesh, Rect, TextureFilter, TextureWrapMode, Vec2};

/// Whether all of `mesh` can be drawn here.
pub fn fits(t: &EguiTexture) -> bool {
    t.width.max(t.height) < 16_384 && t.options.magnification == TextureFilter::Linear && t.options.wrap_mode == TextureWrapMode::ClampToEdge
}

pub fn draw(target: &mut BufferMutRef, clip: Rect, mesh: &Mesh, offset: Vec2, t: &EguiTexture) {
    for corner in mesh.indices.as_chunks::<3>().0 {
        let v = corner.map(|i| &mesh.vertices[i as usize]);
        if v.iter().all(|v| v.color.a() == 0) {
            continue;
        }
        let Some(triangle) = Triangle::new(v.map(|v| v.pos + offset)) else { continue };
        let u = triangle.slope(v.map(|v| f64::from(v.uv.x * t.fsize.x) - 0.5));
        let w = triangle.slope(v.map(|v| f64::from(v.uv.y * t.fsize.y) - 0.5));
        let tint = std::array::from_fn::<_, 4, _>(|k| triangle.slope(v.map(|v| f64::from(v.color.to_array()[k]))));
        let one_color = v[0].color == v[1].color && v[0].color == v[2].color;
        let plain = one_color && t.opaque && v[0].color == egui::Color32::WHITE;
        let steps = [fixed(u.right), fixed(w.right)];
        let fade = if one_color { [0; 4] } else { tint.map(|k| fixed(k.right)) };
        triangle.rows(target, clip, |row| {
            let mut place = [fixed(u.at(row.from_first)), fixed(w.at(row.from_first))];
            let mut color = tint.map(|k| fixed(k.at(row.from_first).clamp(0.0, 255.0)));
            let mut texels = [[0u8; 4]; MANY];
            for part in row.pixels.chunks_mut(MANY) {
                if plain {
                    fetch(part, t, &mut place, steps);
                    continue;
                }
                let texels = &mut texels[..part.len()];
                fetch(texels, t, &mut place, steps);
                blend::tinted(part, texels, color, fade);
                color = std::array::from_fn(|k| color[k] + fade[k] * part.len() as i32);
            }
        });
    }
}

/// Shapes in plain colours and gradients: triangles of the font texture that only use its white corner.
pub fn draw_shapes(target: &mut BufferMutRef, clip: Rect, mesh: &Mesh, triangles: &[u32], offset: Vec2) {
    // The pattern has to stay where it is on the screen, whatever part is drawn.
    let first_row = (-offset.y) as usize;
    for corner in triangles.as_chunks::<3>().0 {
        let v = corner.map(|i| &mesh.vertices[i as usize]);
        if v.iter().all(|v| v.color == egui::Color32::TRANSPARENT) {
            continue;
        }
        let Some(triangle) = Triangle::new(v.map(|v| v.pos + offset)) else { continue };
        if v[0].color == v[1].color && v[0].color == v[2].color {
            let color = v[0].color.to_array().map(|c| i32::from(c) << 16);
            triangle.rows(target, clip, |row| blend::gradient(row.pixels, color, [0; 4], [0; 4]));
            continue;
        }
        let tint = std::array::from_fn::<_, 4, _>(|k| triangle.slope(v.map(|v| f64::from(v.color.to_array()[k]))));
        let fade = tint.map(|k| fixed(k.right));
        triangle.rows(target, clip, |row| {
            let color = tint.map(|k| fixed(k.at(row.from_first).clamp(0.0, 255.0)));
            blend::gradient(row.pixels, color, fade, blend::pattern(row.x, row.y + first_row));
        });
    }
}

const MANY: usize = 64;

fn fixed(v: f64) -> i32 {
    (v * 65_536.0) as i32
}

#[inline(always)]
fn fetch(out: &mut [[u8; 4]], t: &EguiTexture, [u, v]: &mut [i32; 2], [du, dv]: [i32; 2]) {
    let (w, h) = (t.width_extent, t.height_extent);
    if dv == 0 {
        // Upright: the same two rows of the picture for all of them.
        let y = *v >> 16;
        let fy = (*v as u32 >> 8) & 255;
        let rows = |y: i32| &t.data[y.clamp(0, h) as usize * t.width..][..t.width];
        let (above, below) = (rows(y), rows(y + 1));
        let get = |i: usize| mix(u32::from_le_bytes(above[i]), u32::from_le_bytes(below[i]), fy);
        // A stretched picture has many pixels between the same two of its own.
        let mut last = (-1, 0, 0);
        for p in out {
            let x = *u >> 16;
            let x0 = x.clamp(0, w);
            if last.0 != x {
                last = (x, get(x0 as usize), get((x + 1).clamp(0, w) as usize));
            }
            *p = mix(last.1, last.2, (*u as u32 >> 8) & 255).to_le_bytes();
            *u += du;
        }
        return;
    }
    for p in out {
        let (x, y) = (*u >> 16, *v >> 16);
        let (fx, fy) = ((*u as u32 >> 8) & 255, (*v as u32 >> 8) & 255);
        let (x0, x1) = (x.clamp(0, w) as usize, (x + 1).clamp(0, w) as usize);
        let (above, below) = (y.clamp(0, h) as usize * t.width, (y + 1).clamp(0, h) as usize * t.width);
        let get = |i: usize| u32::from_le_bytes(t.data[i]);
        *p = mix(mix(get(above + x0), get(above + x1), fx), mix(get(below + x0), get(below + x1), fx), fy).to_le_bytes();
        *u += du;
        *v += dv;
    }
}

/// `f` of 256 parts of `b`, the rest of `a`, for four channels in two steps.
#[inline(always)]
fn mix(a: u32, b: u32, f: u32) -> u32 {
    const HALF: u32 = 0x00ff_00ff;
    const ROUND: u32 = 0x0080_0080;
    let low = ((a & HALF) * (256 - f) + (b & HALF) * f + ROUND) >> 8 & HALF;
    let high = ((a >> 8 & HALF) * (256 - f) + (b >> 8 & HALF) * f + ROUND) & !HALF;
    low | high
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Raster;
    use egui::epaint::Vertex;
    use egui::{Color32, ColorImage, TextureId, TextureOptions, pos2};

    fn compare(mesh: &Mesh, t: EguiTexture, allowed: usize) -> Vec<[u8; 4]> {
        let clip = Rect::from_min_max(pos2(20.0, 30.0), pos2(170.0, 180.0));
        assert!(fits(&t));
        let ground: Vec<[u8; 4]> = (0..40_000u32).map(|i| [(i % 200) as u8, (i / 200) as u8, 90, 255]).collect();
        let (mut new, mut old) = (ground.clone(), ground.clone());
        draw(&mut BufferMutRef::new(&mut new, 200), clip, mesh, Vec2::ZERO, &t);
        let mut raster = Raster::new();
        raster.textures.insert(TextureId::User(1), t);
        crate::render::draw_egui_mesh::<8>(raster.simd, &raster.textures, &mut BufferMutRef::new(&mut old, 200), &clip, mesh, &mesh.indices, Vec2::ZERO, true, true);
        let far = |a: &[u8; 4], b: &[u8; 4]| (0..3).any(|k| a[k].abs_diff(b[k]) > 6);
        let wrong = new.iter().zip(&old).filter(|(a, b)| far(a, b)).count();
        assert!(wrong <= allowed, "{wrong} pixels are different");
        assert!(new.iter().zip(&ground).filter(|(a, b)| a != b).count() > 9_000);
        assert_eq!(new[25 * 200 + 100], ground[25 * 200 + 100], "outside the clip");
        new
    }

    fn texture(alpha: impl Fn(usize) -> u8) -> EguiTexture {
        let pixels = (0..4096).map(|i| Color32::from_rgba_unmultiplied((i % 64 * 4) as u8, (i / 64 * 4) as u8, if i / 512 % 2 == 0 { 60 } else { 200 }, alpha(i))).collect();
        EguiTexture::new(TextureOptions::LINEAR, [64, 64], &ColorImage::new([64, 64], pixels).pixels)
    }

    fn fan(color: impl Fn(u32) -> Color32) -> Mesh {
        let mut m = Mesh::with_texture(TextureId::User(1));
        let (c, turn) = (pos2(100.3, 99.6), 0.7);
        m.vertices.push(Vertex { pos: c, uv: pos2(0.5, 0.5), color: color(0) });
        for i in 0..64 {
            let a = std::f32::consts::TAU * i as f32 / 64.0;
            m.vertices.push(Vertex { pos: c + Vec2::angled(a) * 90.0, uv: pos2(0.5, 0.5) + Vec2::angled(a - turn) * 0.49, color: color(i + 1) });
            m.add_triangle(0, i + 1, (i + 1) % 64 + 1);
        }
        m
    }

    #[test]
    fn looks_like_the_general_way() {
        let turned = compare(&fan(|_| Color32::WHITE), texture(|_| 255), 60);
        // No gaps between the triangles.
        for y in 40..160 {
            for x in 60..140 {
                assert_ne!(turned[y * 200 + x], [x as u8, y as u8, 90, 255], "{x},{y}");
            }
        }
        compare(&fan(|_| Color32::from_rgba_unmultiplied(240, 180, 255, 140)), texture(|_| 255), 60);
        compare(&fan(|i| if i == 0 { Color32::WHITE } else { Color32::TRANSPARENT }), texture(|i| (i % 64 * 4) as u8), 60);
        let mut upright = Mesh::with_texture(TextureId::User(1));
        upright.add_rect_with_uv(Rect::from_min_max(pos2(10.0, 12.0), pos2(190.0, 190.0)), Rect::from_min_max(pos2(0.0, 0.1), pos2(1.0, 0.9)), Color32::from_white_alpha(170));
        compare(&upright, texture(|_| 255), 0);
    }
}
