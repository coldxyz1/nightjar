//! Each composition has a different focal point. The wide colour field stays
//! still while individual specks of light move independently above it.
use super::{Scene, cover, credit, verse_block};
use crate::app::App;
use crate::theme::*;
use crate::ui::{light, motion, room, widgets::*};
use egui::{Align2, Color32, Pos2, Rect, Stroke, Ui, Vec2, pos2, vec2};
use std::f32::consts::TAU;

fn at(r: Rect, u: f32, v: f32) -> Pos2 {
    r.min + r.size() * vec2(u, v)
}

fn block(r: Rect, a: f32, b: f32, c: f32, d: f32) -> Rect {
    Rect::from_min_max(at(r, a, b), at(r, c, d))
}

pub(super) fn sky(app: &mut App, ui: &Ui, s: &Scene, scene: usize) {
    let r = s.all;
    if app.settings.theme.plain {
        ui.painter().rect_filled(r, 0, Color32::from_rgb(15, 17, 38));
        return;
    }
    let warm = matches!(scene, 2 | 4 | 6 | 7 | 11 | 13);
    let primary = if warm { app.mood.right } else { app.mood.left };
    let tint = primary.c32().lerp_to_gamma(if warm { ROSE } else { ICE }, 0.23);
    let art = s.track.art.as_ref();
    light::mist(app, ui, r, 0, art, if scene == 8 { 0.72 } else { 0.36 });
    if scene != 8 { light::plate(app, ui, r, 0, if warm { "embers" } else { "curtain" }, 0.67); }
    let focus = if scene == 8 { 0.62 } else { 0.25 };
    light::wash(ui, r, 0.0, night(focus), night(0.47));
    let c = at(r, if warm { 0.69 } else { 0.25 }, 0.42);
    light::orb(ui, c, r.height() * 0.31, r.height() * 0.62, tint.gamma_multiply(0.23));
    let moving = s.playing && !app.settings.theme.still;
    let time = if moving {
        let dt = ui.input(|i| i.stable_dt.min(0.05));
        let id = egui::Id::new("cinema lights");
        let v = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or_default() + dt;
        ui.data_mut(|d| d.insert_temp(id, v));
        ui.ctx().request_repaint();
        v
    } else { ui.data(|d| d.get_temp::<f32>(egui::Id::new("cinema lights"))).unwrap_or_default() };
    for i in 0..10 {
        let f = i as f32;
        let phase = time * (0.13 + f * 0.009) + f * 13.7;
        let u = (f * 0.381_966 + 0.12).fract() + 0.042 * phase.sin();
        let v = (0.17 + f * 0.619).fract() + 0.054 * phase.cos();
        let p = at(r, u, v);
        let rad = (2.5 + 2.0 * (f * 3.3).sin()) * s.k;
        light::orb(ui, p, rad * 2.1, rad * 4.0, s.tint.gamma_multiply(0.14));
        ui.painter().circle_filled(p, rad * 0.65, white(0.26));
    }
}

fn jacket(app: &mut App, ui: &Ui, s: &Scene, r: Rect, radius: f32) {
    motion::anchor(ui, true, r);
    cover(app, ui, s.track, r, radius);
}

pub(super) fn draw(app: &mut App, ui: &mut Ui, s: &Scene, scene: usize) {
    let r = s.all;
    let square = |x, y, w: f32, h: f32| Rect::from_center_size(at(r, x, y), Vec2::splat((w * r.width()).min(h * r.height())));
    match scene {
        6 => {
            let frame = block(r, 0.05, 0.08, 0.95, 0.92);
            glass(ui, frame, 26, night(0.42));
            let pic = square(0.28, 0.5, 0.39, 0.72);
            jacket(app, ui, s, pic, 6.0);
            let col = block(r, 0.525, 0.19, 0.906, 0.79);
            let top = col.left_top();
            ui.painter().line_segment([top, top + vec2(col.width(), 0.0)], Stroke::new(1.0f32, white(0.46)));
            text(ui, top + vec2(0.0, 20.0), Align2::LEFT_CENTER, &s.track.album, bold(14.0), s.tint, col.width());
            verse_block(ui, s, col.shrink2(vec2(0.0, 35.0)), false, true, true);
            text(ui, col.left_bottom(), Align2::LEFT_CENTER, &s.track.title, bold(22.0), TEXT, col.width());
            text(ui, col.left_bottom() + vec2(0.0, 27.0), Align2::LEFT_CENTER, &s.track.artist, body(16.0), SOFT, col.width());
        }
        7 => broadside(ui, s),
        8 => {
            let focus = at(r, 0.50, 0.46);
            light::orb(ui, focus, r.height() * 0.26, r.height() * 0.5, s.tint.gamma_multiply(0.19));
            verse_block(ui, s, block(r, 0.09, 0.11, 0.91, 0.8), true, false, true);
            let pic = square(0.43, 0.864, 0.08, 0.084);
            jacket(app, ui, s, pic, 9.0);
            text(ui, pic.right_center() + vec2(14.0, -11.0), Align2::LEFT_CENTER, &s.track.title, bold(16.0), TEXT, r.width() * 0.36);
            text(ui, pic.right_center() + vec2(14.0, 11.0), Align2::LEFT_CENTER, &s.track.artist, body(14.0), SOFT, r.width() * 0.36);
        }
        9 => {
            let c = at(r, 0.5, 0.45);
            for j in 0..15 {
                let f = j as f32 / 14.0;
                let radius = r.height() * (0.18 + 0.65 * f * f);
                let path = (0..=96).map(|i| {
                    let a = TAU * i as f32 / 96.0;
                    let ripple = 1.0 + 0.08 * (a * 4.0 + f * 9.0).sin();
                    c + Vec2::angled(a) * vec2(1.43, 1.0) * (radius * ripple)
                }).collect();
                ui.painter().add(egui::Shape::line(path, Stroke::new(1.3f32, s.tint.gamma_multiply((1.0 - f) * 0.42))));
            }
            let pic = square(0.5, 0.45, 0.25, 0.30);
            jacket(app, ui, s, pic, 16.0);
            credit(ui, s, at(r, 0.5, 0.75), r.width() * 0.65);
        }
        10 => {
            let c = at(r, 0.36, 0.50);
            let radius = (r.height() * 0.36).min(r.width() * 0.275);
            for i in 0..4 {
                let rad = radius * (0.72 + 0.098 * i as f32);
                ui.painter().circle_stroke(c, rad, Stroke::new(1.0f32, white(0.14)));
                let a = i as f32 * 2.34 + if motion::still(ui) { 0.0 } else { s.at * TAU };
                let p = c + Vec2::angled(a) * rad;
                ui.painter().circle_filled(p, 5.0 + 2.0 * i as f32, s.tint.lerp_to_gamma(ICE, i as f32 / 4.0));
            }
            let disk = Rect::from_center_size(c, Vec2::splat(radius * 1.23));
            motion::anchor(ui, true, disk);
            light::round_art(app, ui, disk, s.track.art.as_ref());
            let col = block(r, 0.645, 0.19, 0.95, 0.75);
            verse_block(ui, s, col, false, false, false);
            if s.words.is_some() { credit(ui, s, col.center_bottom(), col.width()); }
        }
        11 => messages(app, ui, s),
        12 => {
            let now = app.player.now();
            let left = if now.duration_ms > 0 { format!("−{}", clock(now.duration_ms.saturating_sub(s.ms))) }
                else { clock(s.ms) };
            let c = at(r, 0.5, 0.34);
            let size = if s.k < 0.8 { 76.0 } else { 110.0 };
            text(ui, c, Align2::CENTER_CENTER, &left, body(size), TEXT, r.width() * 0.88);
            let path = block(r, 0.04, 0.40, 0.96, 0.72);
            light::flight(ui, path, s.tint, (now.duration_ms > 0).then_some(0.12 + s.at * 0.76));
            credit(ui, s, at(r, 0.5, 0.76), r.width() * 0.62);
        }
        13 => {
            let card = square(0.64, 0.46, 0.43, 0.68);
            ui.painter().rect_filled(card.expand(12.0), 6, TEXT);
            light::plate(app, ui, card.expand(12.0), 6, "paper", 1.0);
            jacket(app, ui, s, card, 2.0);
            let note = block(r, 0.086, 0.235, 0.452, 0.72);
            shadow(ui, note, 18, 30, Color32::from_black_alpha(116));
            glass(ui, note, 18, night(0.91));
            verse_block(ui, s, note.shrink(17.0), true, true, false);
            credit(ui, s, card.center_bottom() + vec2(0.0, 40.0), card.width());
        }
        14 => {
            stars(ui, r, 214, 1.0);
            let pic = square(0.50, 0.31, 0.22, 0.31);
            jacket(app, ui, s, pic, 18.0);
            let next = app.player.upcoming();
            for side in [0, 1] {
                let mut last = pic.center();
                for j in (0..3).rev() {
                    let x = 0.085 + j as f32 * 0.115;
                    let p = at(r, if side == 0 { x } else { 1.0 - x }, 0.32 + (j as f32 * 4.9 + side as f32).sin() * 0.116);
                    let d = (p - last).normalized();
                    ui.painter().line_segment([last + d * if j == 2 { pic.width() * 0.66 } else { 24.0 }, p], Stroke::new(1.2f32, white(0.32)));
                    if let Some(&index) = next.get(2 * j + side) {
                        let tr = app.player.queue[index].clone();
                        let moon = Rect::from_center_size(p, Vec2::splat(56.0 * s.k));
                        light::round_art(app, ui, moon, tr.art.as_ref());
                    } else { light::glint(ui, p, 10.0, s.tint); }
                    last = p;
                }
            }
            verse_block(ui, s, block(r, 0.15, 0.48, 0.85, 0.94), true, false, false);
        }
        _ => {
            let half = block(r, 0.0, 0.0, 0.50, 1.0);
            let side = half.height().max(half.width());
            child(ui, half, "bleed", |ui| {
                jacket(app, ui, s, Rect::from_center_size(half.center(), Vec2::splat(side)), 0.0);
            });
            let right = block(r, 0.50, 0.0, 1.0, 1.0);
            ui.painter().rect_filled(right, 0, night(0.57));
            let col = block(r, 0.55, 0.14, 0.95, 0.75);
            verse_block(ui, s, col, false, false, true);
            if s.words.is_some() {
                ui.painter().line_segment([col.left_bottom(), col.right_bottom()], Stroke::new(1.0f32, white(0.32)));
                credit(ui, s, col.center_bottom() + vec2(0.0, 35.0), col.width());
            }
        }
    }
}

fn broadside(ui: &mut Ui, s: &Scene) {
    let r = block(s.all, 0.09, 0.1, 0.91, 0.84);
    let Some(line) = s.words.as_ref().and_then(|w| s.line.and_then(|i| w.lines.get(i))) else {
        return verse_block(ui, s, r, false, true, true);
    };
    let size = if s.k < 0.86 { 48.0 } else { 88.0 };
    let font = bold(if line.text.chars().count() > 65 { size * 0.55 } else { size });
    let format = room::Sung { font, width: r.width(), center: false, lit: TEXT, dim: s.tint.lerp_to_gamma(FAINT, 0.5) };
    child(ui, r, "broadside", |ui| {
        if line.text.is_empty() { room::rest(ui, r.center(), line, s.ms, size); }
        else { room::sing(ui, r.min + vec2(0.0, r.height() * 0.16), line, Some(s.ms), &format, true); }
    });
    text(ui, r.left_bottom(), Align2::LEFT_CENTER, &s.track.title, bold(22.0), s.tint, r.width());
    text(ui, r.left_bottom() + vec2(0.0, 29.0), Align2::LEFT_CENTER, &s.track.artist, body(16.0), SOFT, r.width());
}

fn messages(app: &mut App, ui: &mut Ui, s: &Scene) {
    let r = s.all;
    let side = r.height() * 0.125;
    let pic = Rect::from_center_size(at(r, 0.5, 0.158), Vec2::splat(side));
    jacket(app, ui, s, pic, 15.0);
    let Some(words) = &s.words else { return credit(ui, s, r.center(), r.width() * 0.8); };
    let index = s.line.unwrap_or(0);
    let start = index.saturating_sub(2);
    let k = motion::change(ui, "bubble", egui::Id::new(index), 0.24, motion::still(ui));
    let width = r.width() * 0.54;
    for (i, line) in words.lines.iter().enumerate().take(index + 1).skip(start) {
        let now = i == index;
        let x = if i & 1 == 0 { 0.44 } else { 0.56 };
        let y = 0.735 - (index - i) as f32 * 0.176 + (1.0 - k) * 0.052;
        let size = if s.k < 0.9 { 18.0 } else { 26.0 };
        let font = if now { bold(size) } else { body(size) };
        let galley = ui.painter().layout(line.text.clone(), font.clone(), TEXT, width - 46.0);
        let b = Rect::from_center_size(at(r, x, y), vec2((galley.size().x + 48.0).max(100.0), (galley.size().y + 34.0).min(r.height() * 0.16)));
        glass(ui, b, 24, if now { night(0.58) } else { night(0.36) });
        if now { light::wash(ui, b, 24.0, s.tint.gamma_multiply(0.19), white(0.03)); }
        child(ui, b, ("message", i), |ui| {
            if line.text.is_empty() { room::rest(ui, b.center(), line, s.ms, size); }
            else {
                let p = pos2(b.center().x, b.center().y - galley.size().y * 0.54);
                room::lyric_line(ui, p, line, now.then_some(s.ms), &room::Sung { font, width: b.width() - 42.0, center: true, lit: TEXT, dim: FAINT });
            }
        });
    }
}
