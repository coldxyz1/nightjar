//! Light on glass. Static, vertex-coloured geometry keeps the software renderer's
//! dirty region small when only the bird or a lyric moves.
use super::widgets::halo;
use crate::app::App;
use crate::theme::*;
use egui::{Align2, Color32, Pos2, Rect, Shape, Stroke, Ui, Vec2, pos2, vec2};
use egui::epaint::{Mesh, Vertex};
use nj_core::Art;
use std::f32::consts::{PI, TAU};

/// A rounded horizontal wash. A strip of triangles follows both arcs.
pub fn wash(ui: &Ui, r: Rect, radius: f32, left: Color32, right: Color32) {
    if !ui.is_rect_visible(r) || !r.is_positive() { return; }
    let rad = radius.min(r.width() * 0.5).min(r.height() * 0.5);
    let mut m = Mesh::default();
    for i in 0_u32..=17 {
        let a = (i.min(17 - i) as f32) * PI / 16.0;
        let dx = rad * (1.0 - a.cos());
        let dy = rad * (1.0 - a.sin());
        let x = if i <= 8 { r.left() + dx } else { r.right() - dx };
        let c = left.lerp_to_gamma(right, (x - r.left()) / r.width());
        m.colored_vertex(pos2(x, r.top() + dy), c);
        m.colored_vertex(pos2(x, r.bottom() - dy), c);
        if i > 0 {
            let k = i * 2;
            m.add_triangle(k - 2, k - 1, k);
            m.add_triangle(k, k - 1, k + 1);
        }
    }
    ui.painter().add(Shape::mesh(m));
}

pub fn mist(app: &mut App, ui: &Ui, r: Rect, rad: u8, art: Option<&Art>, alpha: f32) {
    if let Some(id) = art.and_then(|a| app.covers.blurred(ui.ctx(), a)) {
        let uv = Rect::from_min_max(pos2(0.06, 0.12), pos2(0.94, 0.88));
        ui.painter().add(egui::epaint::RectShape::filled(r, rad, white(alpha)).with_texture(id, uv));
    }
}

pub fn bird(ui: &Ui, center: Pos2, size: f32, color: Color32) {
    let mut m = Mesh::default();
    for (i, face) in crate::logo::WINGS.iter().enumerate() {
        let start = m.vertices.len() as u32;
        for &(x, y) in face {
            let c = if i == 1 || i == 3 { IRIS } else { color };
            m.colored_vertex(center + vec2(x - 0.5, y - 0.5) * size, c);
        }
        m.add_triangle(start, start + 1, start + 2);
    }
    ui.painter().add(Shape::mesh(m));
}

pub fn glint(ui: &Ui, p: Pos2, size: f32, color: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(p, color);
    for i in 0..8 {
        let length = match i % 4 { 0 => 0.72, 2 => 1.0, _ => 0.18 };
        mesh.colored_vertex(p + Vec2::angled(i as f32 * PI / 4.0) * size * length, color);
        mesh.add_triangle(0, i + 1, (i + 1) % 8 + 1);
    }
    ui.painter().add(Shape::mesh(mesh));
}

/// Two twisted ribbons. Each ridge has a luminous core, a diffuse skirt
/// and a few fine parallel threads. The span can extend behind the jacket.
pub fn flight(ui: &Ui, r: Rect, tint: Color32, bird_position: Option<f32>) {
    if !ui.is_rect_visible(r) { return; }
    let point = |u: f32, z: f32, sheet: f32| {
        let phase = TAU * (1.23 * u + 0.06);
        let y = 0.55 + 0.19 * phase.sin() + 0.055 * (phase * 2.0 + 1.4).sin()
            + sheet * (0.15 * (phase * 1.65 + 1.0).cos() - 0.04)
            + z * (0.032 + 0.16 * (phase + 0.7 * sheet).cos());
        pos2(r.left() + r.width() * u, r.top() + y * r.height())
    };
    let mut mesh = Mesh::default();
    let hue = |u: f32| {
        let a = ICE.lerp_to_gamma(tint, 0.42);
        let b = Color32::from_rgb(240, 136, 255);
        a.lerp_to_gamma(b, 0.5 + 0.5 * (u * TAU + 0.7).cos())
    };
    for sheet in [1.0, 0.0] {
        let mut strip = |z: f32, width: f32, glow: f32| {
            let start = mesh.vertices.len() as u32;
            for k in 0..=96 {
                let u = k as f32 / 96.0;
                let falloff = (u.min(1.0 - u) * 5.0).clamp(0.0, 1.0);
                let bright = (0.70 + 0.3 * (u * 16.0 - sheet).cos()) * falloff;
                let p = point(u, z, sheet);
                let c = hue(u).lerp_to_gamma(TEXT, if width < 3.0 { 0.34 } else { 0.0 });
                for (offset, opacity) in [(-width, 0.0), (0.0, glow), (width, 0.0)] {
                    mesh.colored_vertex(p + vec2(0.0, offset), c.gamma_multiply(opacity * bright));
                }
                if k > 0 {
                    for j in 0..2 {
                        let i = start + 3 * k + j;
                        mesh.add_triangle(i - 3, i - 2, i);
                        mesh.add_triangle(i, i - 2, i + 1);
                    }
                }
            }
        };
        let power = if sheet == 0.0 { 1.0 } else { 0.48 };
        strip(0.0, r.height() * 0.24, 0.31 * power);
        strip(0.0, r.height() * 0.055, 0.36 * power);
        for j in 0..8 {
            let f = j as f32 / 8.0;
            strip(f, if j == 0 { 1.6 } else { 1.0 }, (0.91 - 0.74 * f.sqrt()) * power);
        }
    }
    ui.painter().with_clip_rect(r.expand2(vec2(0.0, 14.0))).add(Shape::mesh(mesh));
    for (u, z, size) in [(0.24, 0.38, 4.0), (0.59, 0.0, 6.0), (0.86, 0.55, 3.0)] {
        glint(ui, point(u, z, 0.0), size, white(0.82));
    }
    if let Some(u) = bird_position {
        // Steps of half a pixel: the whole wave behind it is redrawn with each.
        let steps = r.width() * 2.0;
        let u = (u * steps).round() / steps;
        let p = point(u, 0.0, 0.0) - vec2(0.0, 6.0);
        halo(ui, Rect::from_center_size(p, Vec2::splat(18.0)), 9.0, 22, tint.gamma_multiply(0.62));
        bird(ui, p, (r.height() * 0.14).clamp(18.0, 40.0), TEXT);
    }
}

/// A real circular UV cutout, including when the radius exceeds CornerRadius's u8.
fn label(ui: &Ui, id: egui::TextureId, c: Pos2, radius: f32, angle: f32) {
    let mut m = Mesh::with_texture(id);
    m.vertices.push(Vertex { pos: c, uv: pos2(0.5, 0.5), color: Color32::WHITE });
    for i in 0..64 {
        let a = TAU * i as f32 / 64.0;
        m.vertices.push(Vertex {
            pos: c + Vec2::angled(a) * radius,
            uv: pos2(0.5, 0.5) + Vec2::angled(a - angle) * 0.496,
            color: Color32::WHITE,
        });
        m.add_triangle(0, i + 1, (i + 1) % 64 + 1);
    }
    ui.painter().add(Shape::mesh(m));
}

/// A round shape with a soft edge of any size. egui's own shadows only round corners up to 255.
pub fn orb(ui: &Ui, c: Pos2, radius: f32, blur: f32, color: Color32) {
    const STEPS: u32 = 12;
    let around = ((radius * 0.5) as u32).clamp(48, 160);
    let mut m = Mesh::default();
    m.colored_vertex(c, color);
    for ring in 0..=STEPS {
        let k = ring as f32 / STEPS as f32;
        let faded = color.gamma_multiply(1.0 - k * k * (3.0 - 2.0 * k));
        let away = (radius + (k - 0.5) * blur).max(0.0);
        for i in 0..around {
            m.colored_vertex(c + Vec2::angled(TAU * i as f32 / around as f32) * away, faded);
            let (a, b) = (1 + ring * around + i, 1 + ring * around + (i + 1) % around);
            if ring == 0 {
                m.add_triangle(0, a, b);
            } else {
                m.add_triangle(a - around, b - around, a);
                m.add_triangle(a, b - around, b);
            }
        }
    }
    ui.painter().add(Shape::mesh(m));
}

/// Specular reflections stay in the room while the paper label turns.
pub fn vinyl(app: &mut App, ui: &Ui, r: Rect, art: Option<&Art>, spin: bool) {
    let c = r.center();
    let rad = r.width() * 0.5;
    let tint = app.mood.accent.c32();
    orb(ui, c + vec2(0.0, 9.0), rad - 2.0, 36.0, Color32::from_black_alpha(170));
    let mut m = Mesh::default();
    let dark = Color32::from_rgb(8, 7, 16);
    let shine = tint.lerp_to_gamma(TEXT, 0.4);
    let rings = [(0.32, 0.06), (0.38, 0.30), (0.58, 0.18), (0.82, 0.35), (0.96, 0.17), (0.98, 0.07), (1.0, 0.20)];
    let count = rings.len() as u32;
    for i in 0..=112 {
        let a = i as f32 * TAU / 112.0;
        let f = (a - 0.8).cos().powi(8) + 0.44 * (a + 0.4).cos().powi(22);
        for (j, (fraction, strength)) in rings.iter().copied().enumerate() {
            m.colored_vertex(c + Vec2::angled(a) * (rad * fraction), dark.lerp_to_gamma(shine, 0.019 + strength * f));
            if i > 0 && j > 0 {
                let k = i * count + j as u32;
                m.add_triangle(k - count - 1, k - count, k);
                m.add_triangle(k - count - 1, k - 1, k);
            }
        }
    }
    ui.painter().add(Shape::mesh(m));
    ui.painter().circle_stroke(c, rad, Stroke::new(1.0f32, white(0.24)));
    for i in 0..if spin { 29 } else { 12 } {
        let f = if spin { 0.40 + i as f32 * 0.019 } else { 0.42 + i as f32 * 0.046 };
        let col = if i % 6 == 0 { Color32::from_black_alpha(180) } else { white(0.055) };
        ui.painter().circle_stroke(c, rad * f, Stroke::new(1.0f32, col));
    }
    ui.painter().circle_filled(c, rad * 0.38, dark);
    let now = app.player.now();
    let angle = if spin { (now.position_ms % 12_000) as f32 * TAU / 12_000.0 } else { 0.0 };
    if let Some(id) = art.and_then(|a| app.covers.get(ui.ctx(), a, rad * 0.7)) {
        label(ui, id, c, rad * 0.35, angle);
        if spin && now.playing {
            ui.ctx().request_repaint();
        }
    } else {
        ui.painter().circle_filled(c, rad * 0.35, IRIS);
        ui.painter().text(c - vec2(0.0, rad * 0.17), Align2::CENTER_CENTER, crate::icons::MUSIC_NOTES, icon(18.0), INK);
    }
    ui.painter().circle_filled(c, (rad * 0.027).max(2.0), dark);
    ui.painter().circle_stroke(c, (rad * 0.027).max(2.0), Stroke::new(1.0f32, white(0.5)));
}

/// Tonearm pivots in towards the label. Lift it away from the grooves on pause.
pub fn arm(ui: &Ui, r: Rect, at: f32, playing: bool) {
    let d = r.width();
    let pivot = r.min + vec2(0.97, 0.08) * d;
    // In steps too small to see, so that it isn't redrawn with every frame.
    let steps = (d * 1.2).max(1.0);
    let at = (at.clamp(0.0, 1.0) * steps).round() / steps;
    let shaft = Vec2::angled(PI * (if playing { 0.565 + 0.14 * at } else { 0.48 }));
    let tip = pivot + shaft * (d * 0.56);
    let p = ui.painter();
    p.circle_filled(pivot, d * 0.055, INK);
    p.circle_stroke(pivot, d * 0.054, Stroke::new(1.5f32, white(0.25)));
    for (offset, w, color) in [(vec2(3.0, 5.0), 0.017, night(0.6)), (Vec2::ZERO, 0.013, FAINT), (vec2(-1.0, 0.0), 0.005, TEXT)] {
        p.line_segment([pivot + offset - shaft * (d * 0.08), tip + offset], Stroke::new(d * w, color));
    }
    p.circle_filled(pivot, d * 0.031, SOFT);
    p.circle_filled(pivot, d * 0.019, TEXT);
    p.line_segment([tip - shaft * (0.04 * d), tip + shaft * (0.042 * d)], Stroke::new(d * 0.034, IRIS));
    p.line_segment([tip, tip + shaft * (0.04 * d)], Stroke::new(d * 0.016, TEXT));
}
