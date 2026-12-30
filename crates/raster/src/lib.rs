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
mod blend;
mod pictures;
mod pool;
mod scan;
#[allow(dead_code, clippy::all)]
mod raster;
#[allow(dead_code, clippy::all)]
mod render;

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

/// Lets what's drawn between two marks fade into what's behind it, at the top and bottom of an area.
/// Both marks are paint callbacks with the same area and the same values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fade {
    pub start: bool,
    /// How much of it fades at each end, from 0 to 1.
    pub top: f32,
    pub bottom: f32,
    /// How far it reaches, in points.
    pub height: f32,
}

impl Fade {
    pub fn of(p: &Primitive) -> Option<(Rect, Self)> {
        let Primitive::Callback(c) = p else { return None };
        c.callback.downcast_ref::<Self>().map(|f| (c.rect, *f))
    }
}

/// Something to draw, in pixels.
enum Part {
    /// A clip, triangles, and whether they're very large.
    Shapes(Rect, Mesh, bool),
    /// The area, where the ends really are, and how it fades.
    Fade(Rect, Rect, Fade),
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

/// The pixels of a strip: 160 kB.
const STRIP: usize = 40_000;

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
        // Every layer goes over a strip again, so a strip has to stay in the core's own cache.
        let rows = (STRIP / width).max(8);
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

    fn strip(&self, mut target: BufferMutRef, y: usize, parts: &[Part]) {
        let up = Vec2::new(0.0, -(y as f32));
        let bottom = target.height as f32;
        let mut behind = Vec::new();
        let mut near: Vec<[u32; 3]> = Vec::new();
        for part in parts {
            let (clip, mesh, huge) = match part {
                Part::Shapes(clip, mesh, huge) => (clip, mesh, huge),
                Part::Fade(clip, all, fade) => {
                    if fade.start {
                        behind.push(keep(&mut target, clip.translate(up), all.translate(up), fade));
                    } else if let Some(kept) = behind.pop() {
                        fade_into(&mut target, kept);
                    }
                    continue;
                }
            };
            let clip = clip.translate(up);
            if clip.max.y <= 0.0 || clip.min.y >= bottom {
                continue;
            }
            if mesh.texture_id != TextureId::default()
                && let Some(t) = self.textures.get(&mesh.texture_id).filter(|t| pictures::fits(t))
            {
                pictures::draw(&mut target, clip, mesh, up, t);
                continue;
            }
            // Only what reaches into this strip.
            let y = |i: u32| mesh.vertices[i as usize].pos.y + up.y;
            let (low, high) = (clip.min.y.max(0.0), clip.max.y.min(bottom));
            near.clear();
            near.extend(mesh.indices.as_chunks::<3>().0.iter().filter(|t| {
                let [a, b, c] = t.map(y);
                !(a < low && b < low && c < low || a > high && b > high && c > high)
            }));
            // Text and shapes come mixed. The text needs the general way.
            let shape = |t: &[u32; 3]| t.iter().all(|i| mesh.vertices[*i as usize].uv == Pos2::ZERO);
            for run in near.chunk_by(|a, b| shape(a) == shape(b)) {
                let list = run.as_flattened();
                if shape(&run[0]) {
                    pictures::draw_shapes(&mut target, clip, mesh, list, up);
                } else if *huge {
                    // Fewer steps between pixels for very large ones, so that the numbers stay in range.
                    render::draw_egui_mesh::<2>(self.simd, &self.textures, &mut target, &clip, mesh, list, up, true, true);
                } else {
                    render::draw_egui_mesh::<8>(self.simd, &self.textures, &mut target, &clip, mesh, list, up, true, true);
                }
            }
        }
    }
}

/// Rows of pixels: the first column, the row, how much of what's drawn over them stays (of 256),
/// and what they were.
type Kept = Vec<(usize, usize, u16, Vec<[u8; 4]>)>;

fn keep(target: &mut BufferMutRef, clip: Rect, all: Rect, fade: &Fade) -> Kept {
    let side = |v: f32, most: usize| (v.round().max(0.0) as usize).min(most);
    let (x0, x1) = (side(clip.min.x, target.width), side(clip.max.x, target.width));
    let (y0, y1) = (side(clip.min.y, target.height), side(clip.max.y, target.height));
    let mut kept = Kept::new();
    if x0 >= x1 {
        return kept;
    }
    for y in y0..y1 {
        let middle = y as f32 + 0.5;
        let hidden = |away: f32, how: f32| {
            let k = (away / fade.height).clamp(0.0, 1.0);
            how * (1.0 - k * k * (3.0 - 2.0 * k))
        };
        let gone = hidden(middle - all.min.y, fade.top).max(hidden(all.max.y - middle, fade.bottom));
        if gone > 0.002 {
            kept.push((x0, y, (256.0 * (1.0 - gone)) as u16, target.get_mut_span(x0, x1, y).to_vec()));
        }
    }
    kept
}

fn fade_into(target: &mut BufferMutRef, kept: Kept) {
    for (x, y, stays, row) in kept {
        let drawn = target.get_mut_span(x, x + row.len(), y);
        for (to, was) in drawn.as_flattened_mut().iter_mut().zip(row.as_flattened()) {
            *to = ((*to as u16 * stays + *was as u16 * (256 - stays) + 128) >> 8) as u8;
        }
    }
}

type Strip<'a> = Mutex<Option<(&'a mut [[u8; 4]], usize)>>;

/// The triangles that can touch an area, in pixels, facing the way the pixel code wants them, with
/// their clip and whether they're very large, and the marks of fading areas.
fn within(jobs: &[ClippedPrimitive], area: Rect, span: Range<Cut>, ppp: f32) -> Vec<Part> {
    let mut out = Vec::new();
    for (at, job) in jobs.iter().enumerate() {
        let clip = (job.clip_rect * ppp).intersect(area);
        if let Some((all, mut fade)) = Fade::of(&job.primitive) {
            // A cut is never between the two marks, so they come together.
            if (span.start..span.end).contains(&Cut { job: at, vertex: 0 }) {
                fade.height *= ppp;
                out.push(Part::Fade(clip.intersect(all * ppp), all * ppp, fade));
            }
            continue;
        }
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
            let bounds = Rect::from_min_max(bounds.min.floor(), bounds.max.ceil()).expand(1.0);
            out.push(Part::Shapes(clip.intersect(bounds), part, size.x > 4096.0 || size.y > 4096.0));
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
