//! Draws egui's shapes into a window's own buffer, on several processor cores.
//!
//! The pixel work (`color`, `math`, `raster`, `render` and `egui_texture`) comes from
//! egui_software_backend 0.0.3 by Griffin (DGriffin91), used under the MIT license in
//! `LICENSE-MIT`. This file replaces its front end: one thread there, no strips.

// Taken over as they are, so that later fixes there are easy to bring in.
#[allow(dead_code, clippy::all)]
mod color;
#[allow(dead_code, clippy::all)]
mod egui_texture;
#[allow(dead_code, clippy::all)]
mod math;
mod pool;
#[allow(dead_code, clippy::all)]
mod raster;
#[allow(dead_code, clippy::all)]
mod render;
mod turned;

use color::{AvailableImpl, swizzle_rgba_bgra};
use egui::ahash::HashMap;
use egui::epaint::Primitive;
use egui::{ClippedPrimitive, Color32, ImageData, Mesh, Pos2, Rect, TextureId, TexturesDelta, Vec2};
use egui_texture::EguiTexture;
use pool::Pool;
use std::ops::Range;
use std::sync::Mutex;

/// Rows of the window, as the pixel code sees them.
pub(crate) struct BufferMutRef<'a> {
    pub data: &'a mut [[u8; 4]],
    pub width: usize,
    pub height: usize,
}

impl<'a> BufferMutRef<'a> {
    fn new(data: &'a mut [[u8; 4]], width: usize) -> Self {
        let height = data.len() / width;
        Self { data, width, height }
    }

    #[inline(always)]
    pub fn get_range(&self, start: usize, end: usize, y: usize) -> Range<usize> {
        let row = y * self.width;
        row + start..row + end
    }

    #[inline(always)]
    pub fn get_mut_span(&mut self, start: usize, end: usize, y: usize) -> &mut [[u8; 4]] {
        let range = self.get_range(start, end, y);
        &mut self.data[range]
    }

    #[inline(always)]
    pub fn get_mut(&mut self, x: usize, y: usize) -> &mut [u8; 4] {
        &mut self.data[x + y * self.width]
    }
}

/// A place in the shapes of a frame: before the first triangle that uses this corner or a later one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Cut {
    pub job: usize,
    pub vertex: usize,
}

impl Cut {
    pub const START: Cut = Cut { job: 0, vertex: 0 };
    pub const END: Cut = Cut { job: usize::MAX, vertex: 0 };

    /// The same place in the list of corners of shape `job`.
    fn within(self, job: usize, mesh: &Mesh) -> usize {
        match self.job.cmp(&job) {
            std::cmp::Ordering::Less => 0,
            std::cmp::Ordering::Greater => mesh.indices.len(),
            std::cmp::Ordering::Equal if self.vertex == 0 => 0,
            std::cmp::Ordering::Equal => mesh.indices.iter().position(|i| *i as usize >= self.vertex).map_or(mesh.indices.len(), |i| i / 3 * 3),
        }
    }
}

/// Smaller areas than this are drawn faster than other threads can be woken up.
const WORTH_SHARING: f32 = 24_000.0;

pub struct Raster {
    textures: HashMap<TextureId, EguiTexture>,
    simd: AvailableImpl,
    pool: Pool,
}

impl Default for Raster {
    fn default() -> Self {
        Self::new()
    }
}

impl Raster {
    pub fn new() -> Self {
        // One core stays free for the sound and for everything else.
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        Self { textures: HashMap::default(), simd: AvailableImpl::default(), pool: Pool::new(cores.saturating_sub(2).min(5)) }
    }

    /// Takes in new and changed textures.
    pub fn set_textures(&mut self, delta: &TexturesDelta) {
        for (id, d) in &delta.set {
            let ImageData::Color(image) = &d.image;
            let size = image.size;
            let Some([left, top]) = d.pos else {
                self.textures.insert(*id, EguiTexture::new(d.options, size, &image.pixels));
                continue;
            };
            let Some(t) = self.textures.get_mut(id) else { continue };
            t.opaque = false;
            for (y, row) in image.pixels.chunks_exact(size[0].max(1)).enumerate() {
                let at = left + (top + y) * t.width;
                for (to, from) in t.data[at..at + size[0]].iter_mut().zip(row) {
                    *to = swizzle_rgba_bgra(from.to_array());
                }
            }
        }
    }

    /// Forgets the ones that aren't needed any more. Call it after drawing.
    pub fn free_textures(&mut self, delta: &TexturesDelta) {
        for id in &delta.free {
            self.textures.remove(id);
        }
    }

    /// Draws the part of a frame inside `area` (in pixels) over what's there. Only the shapes in
    /// `span` are drawn.
    ///
    /// `pixels` has `width` in a row, as 0xAARRGGBB in the byte order of a window. `ground` prepares
    /// each strip before anything is drawn on it: it gets the strip's pixels and its first row.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, pixels: &mut [[u8; 4]], width: usize, area: Rect, jobs: &[ClippedPrimitive], span: Range<Cut>, ppp: f32, ground: &(dyn Fn(&mut [[u8; 4]], usize) + Sync)) {
        let height = pixels.len() / width.max(1);
        let (first, last) = ((area.min.y.max(0.0) as usize).min(height), (area.max.y.ceil().max(0.0) as usize).min(height));
        if width == 0 || first >= last {
            return;
        }
        let parts = within(jobs, area, span, ppp);
        let threads = self.pool.len() + 1;
        let share = threads > 1 && area.area() > WORTH_SHARING;
        let rows = if share { (last - first).div_ceil(threads * 3).max(8) } else { last - first };
        let strips: Vec<Strip> = pixels[first * width..last * width].chunks_mut(rows * width).enumerate().map(|(i, p)| Mutex::new(Some((p, first + i * rows)))).collect();
        let next = std::sync::atomic::AtomicUsize::new(0);
        let work = || {
            while let Some(strip) = strips.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                let taken = strip.lock().ok().and_then(|mut s| s.take());
                if let Some((p, y)) = taken {
                    ground(p, y);
                    self.strip(BufferMutRef::new(p, width), y, &parts);
                }
            }
        };
        if share { self.pool.run(&work) } else { work() }
    }

    fn strip(&self, mut target: BufferMutRef, y: usize, parts: &[(Rect, Mesh, bool)]) {
        let up = Vec2::new(0.0, -(y as f32));
        let bottom = target.height as f32;
        for (clip, mesh, huge) in parts {
            let clip = clip.translate(up);
            if clip.max.y <= 0.0 || clip.min.y >= bottom {
                continue;
            }
            if let Some(t) = self.textures.get(&mesh.texture_id).filter(|t| turned::fits(mesh, t)) {
                turned::draw(&mut target, clip, mesh, up, t);
                continue;
            }
            // Fewer steps between pixels for very large shapes, so that the numbers stay in range.
            if *huge {
                render::draw_egui_mesh::<2>(self.simd, &self.textures, &mut target, &clip, mesh, up, true, true);
            } else {
                render::draw_egui_mesh::<8>(self.simd, &self.textures, &mut target, &clip, mesh, up, true, true);
            }
        }
    }
}

type Strip<'a> = Mutex<Option<(&'a mut [[u8; 4]], usize)>>;

/// The triangles that can touch an area, in pixels, facing the way the pixel code wants them, with
/// their clip and whether they're very large.
fn within(jobs: &[ClippedPrimitive], area: Rect, span: Range<Cut>, ppp: f32) -> Vec<(Rect, Mesh, bool)> {
    let mut out = Vec::new();
    for (at, job) in jobs.iter().enumerate() {
        let clip = (job.clip_rect * ppp).intersect(area);
        let Primitive::Mesh(m) = &job.primitive else { continue };
        if !clip.is_positive() {
            continue;
        }
        let indices = span.start.within(at, m)..span.end.within(at, m);
        if indices.is_empty() {
            continue;
        }
        let side = |p: Pos2| (p.x < clip.min.x) as u8 | ((p.x > clip.max.x) as u8) << 1 | ((p.y < clip.min.y) as u8) << 2 | ((p.y > clip.max.y) as u8) << 3;
        let sides: Vec<u8> = m.vertices.iter().map(|v| side(v.pos * ppp)).collect();
        let mut part = Mesh::with_texture(m.texture_id);
        // Where each kept corner went, plus one.
        let mut place = vec![0u32; m.vertices.len()];
        let mut bounds = Rect::NOTHING;
        for t in m.indices[indices].as_chunks::<3>().0 {
            let [a, b, c] = t.map(|i| i as usize);
            // All three corners beyond the same edge: no part of it can be inside.
            if sides[a] & sides[b] & sides[c] != 0 {
                continue;
            }
            let [pa, pb, pc] = [a, b, c].map(|i| m.vertices[i].pos);
            let turned = (pb.x - pa.x) * (pc.y - pa.y) - (pb.y - pa.y) * (pc.x - pa.x);
            for i in if turned < 0.0 { [a, c, b] } else { [a, b, c] } {
                let p = &mut place[i];
                if *p == 0 {
                    let mut v = m.vertices[i];
                    v.pos *= ppp;
                    let [r, g, b, a] = v.color.to_array();
                    v.color = Color32::from_rgba_premultiplied(b, g, r, a);
                    bounds.extend_with(v.pos);
                    part.vertices.push(v);
                    *p = part.vertices.len() as u32;
                }
                part.indices.push(*p - 1);
            }
        }
        let size = bounds.size();
        if !part.indices.is_empty() && size.x <= 16_384.0 && size.y <= 16_384.0 {
            out.push((clip, part, size.x > 4096.0 || size.y > 4096.0));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Color32, Pos2, Shape, pos2, vec2};

    fn picture(raster: &Raster, area: Rect, jobs: &[ClippedPrimitive]) -> Vec<[u8; 4]> {
        let mut p = vec![[9, 9, 9, 255]; 640 * 480];
        raster.draw(&mut p, 640, area, jobs, Cut::START..Cut::END, 1.5, &|strip, _| strip.fill([20, 30, 40, 255]));
        p
    }

    /// Strips drawn by several threads must add up to what one thread draws.
    #[test]
    fn many_threads_draw_the_same_as_one() {
        let ctx = egui::Context::default();
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(427.0, 320.0))), ..Default::default() };
        let out = ctx.run_ui(input, |ui| {
            let p = ui.painter();
            for i in 0..40 {
                let f = i as f32;
                p.add(egui::Shadow { offset: [0, 4], blur: 30, spread: 0, color: Color32::from_rgba_unmultiplied(90, 60, 200, 60) }.as_shape(Rect::from_min_size(pos2(f * 9.0, f * 5.0), vec2(80.0, 60.0)), 12));
                p.circle_filled(pos2(400.0 - f * 8.0, 20.0 + f * 7.0), 14.0, Color32::from_rgba_unmultiplied(240, 180, 90, 140));
                p.add(Shape::line(vec![pos2(0.0, f * 8.0), pos2(427.0, 320.0 - f * 6.0)], egui::Stroke::new(1.3f32, Color32::from_white_alpha(80))));
            }
        });
        let jobs = ctx.tessellate(out.shapes, 1.0);
        let mut one = Raster::new();
        one.pool = Pool::new(0);
        let mut many = Raster::new();
        many.pool = Pool::new(3);
        for r in [&mut one, &mut many] {
            r.set_textures(&out.textures_delta);
        }
        for area in [Rect::from_min_size(Pos2::ZERO, vec2(640.0, 480.0)), Rect::from_min_max(pos2(33.0, 57.0), pos2(571.0, 402.0))] {
            let (a, b) = (picture(&one, area, &jobs), picture(&many, area, &jobs));
            let most = a.iter().zip(&b).flat_map(|(a, b)| (0..4).map(|k| a[k].abs_diff(b[k]))).max().unwrap();
            assert!(most <= 3, "differs by {most}");
            let drawn = b.iter().filter(|p| ![[9, 9, 9, 255], [20, 30, 40, 255]].contains(p)).count();
            assert!(drawn > 100_000, "only {drawn} pixels were drawn");
            assert_eq!(b[10 * 640 + 600] == [9, 9, 9, 255], area.min.y > 0.0, "rows outside the area are left alone");
        }
    }
}
