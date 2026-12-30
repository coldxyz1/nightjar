//! Finds the pixels of a triangle, row by row. Triangles that share an edge never both draw a pixel
//! on it, and never leave one out.

use crate::BufferMutRef;
use egui::{Pos2, Rect, Vec2};

/// Something that changes evenly over a triangle.
#[derive(Clone, Copy)]
pub struct Slope {
    start: f64,
    /// With each pixel to the right.
    pub right: f64,
    down: f64,
}

impl Slope {
    pub fn at(&self, from_first: Vec2) -> f64 {
        self.start + f64::from(from_first.x) * self.right + f64::from(from_first.y) * self.down
    }
}

pub struct Triangle {
    corners: [Pos2; 3],
    area: f64,
}

/// One row of pixels.
pub struct Row<'a> {
    pub pixels: &'a mut [[u8; 4]],
    pub x: usize,
    pub y: usize,
    /// From the first corner to the middle of the first pixel.
    pub from_first: Vec2,
}

impl Triangle {
    pub fn new(corners: [Pos2; 3]) -> Option<Self> {
        let (ab, ac) = (corners[1] - corners[0], corners[2] - corners[0]);
        let area = f64::from(ab.x) * f64::from(ac.y) - f64::from(ab.y) * f64::from(ac.x);
        (area.abs() > 1e-6).then_some(Self { corners, area })
    }

    pub fn slope(&self, at: [f64; 3]) -> Slope {
        let [a, b, c] = self.corners;
        let (ab, ac) = (b - a, c - a);
        let (one, two) = (at[1] - at[0], at[2] - at[0]);
        Slope {
            start: at[0],
            right: (one * f64::from(ac.y) - two * f64::from(ab.y)) / self.area,
            down: (two * f64::from(ab.x) - one * f64::from(ac.x)) / self.area,
        }
    }

    pub fn rows(&self, target: &mut BufferMutRef, clip: Rect, mut each: impl FnMut(Row)) {
        let side = |v: f32, most: usize| (v.round().max(0.0) as usize).min(most);
        let (left, right) = (side(clip.min.x, target.width), side(clip.max.x, target.width));
        let (top, bottom) = (side(clip.min.y, target.height), side(clip.max.y, target.height));
        let [a, b, c] = self.corners;
        // The lower end first, so that neighbours that share an edge agree on it to the last bit.
        let edges = [(a, b), (b, c), (c, a)].map(|(p, q)| if (p.y, p.x) <= (q.y, q.x) { (p, q) } else { (q, p) });
        let low = a.y.min(b.y).min(c.y);
        let high = a.y.max(b.y).max(c.y);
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
            if x0 < x1 {
                each(Row { pixels: target.get_mut_span(x0, x1, y), x: x0, y, from_first: Pos2::new(x0 as f32 + 0.5, middle) - a });
            }
        }
    }
}
