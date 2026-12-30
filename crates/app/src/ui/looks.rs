//! Seven physical or optical studies of a playing record.
use super::{light, motion, room, widgets::*};
use crate::app::App;
use crate::icons;
use crate::lang::t;
use crate::theme::*;
use egui::{Align2, Color32, Rect, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use nj_core::{Source, Track};
use std::f32::consts::TAU;

pub fn names() -> [&'static str; 8] {
    [t("Lyrics", "Dalszöveg"), t("Vinyl", "Bakelit"), t("Cassette", "Kazetta"), t("CD", "CD"),
     t("Halo", "Glória"), t("Cover", "Borító"), t("Stack", "Pakli"), t("Print", "Fotó")]
}

fn square(r: Rect, fraction: f32) -> Rect {
    Rect::from_center_size(r.center(), Vec2::splat(r.width() * fraction))
}

fn jacket(app: &mut App, ui: &Ui, r: Rect, track: &Track, rounding: f32) {
    motion::anchor(ui, false, r);
    let id = track.art.as_ref().and_then(|a| app.covers.get(ui.ctx(), a, r.width()));
    picture(ui, r, rounding, id, icons::MUSIC_NOTES);
}

pub fn draw(app: &mut App, ui: &mut Ui, r: Rect, track: &Track, look: usize) {
    let now = app.player.now();
    let side = (r.width() * 0.43).min(r.height() * 0.85);
    let disk = Rect::from_center_size(pos2(r.left() + r.width() * 0.28, r.center().y), Vec2::splat(side));
    let art = track.art.as_ref();
    let pos = room::progress(&now);
    let accent = app.mood.accent.c32();
    let moving = now.playing && !app.settings.theme.still;
    let angle = if app.settings.theme.still { 0.0 } else { (now.position_ms % 9600) as f32 * TAU / 9600.0 };
    match look {
        1 => {
            motion::anchor(ui, false, square(disk, 0.35));
            halo(ui, disk, side * 0.5, 98, app.mood.left.alpha(0.50));
            light::vinyl(app, ui, disk, art, true);
            light::arm(ui, disk, pos, now.playing);
        }
        2 => {
            let tape = if app.settings.theme.still { 0.5 } else { pos };
            cassette(app, ui, disk, track, angle, tape);
            if moving { ui.ctx().request_repaint(); }
        }
        3 => {
            let label = square(disk, 0.42);
            motion::anchor(ui, false, label);
            silver(ui, disk, accent);
            if let Some(id) = art.and_then(|a| app.covers.get(ui.ctx(), a, label.width())) {
                light::label(ui, id, disk.center(), label.width() * 0.5, angle);
                if moving { ui.ctx().request_repaint(); }
            }
            ui.painter().circle_stroke(disk.center(), side * 0.087, Stroke::new(side * 0.04, white(0.56)));
            ui.painter().circle_filled(disk.center(), side * 0.064, INK);
            ui.painter().circle_stroke(disk.center(), side * 0.064, Stroke::new(1.0f32, TEXT));
        }
        4 => {
            let live = moving && track.source != Source::Spotify && app.player.has_spectrum();
            let levels = live.then(|| app.player.spectrum());
            let pic = square(disk, 0.68);
            motion::anchor(ui, false, pic);
            light::orb(ui, disk.center(), side * 0.35, side * 0.30, accent.gamma_multiply(0.47));
            light::round_art(app, ui, pic, art);
            let p = ui.painter();
            for i in 0..120 {
                let v = Vec2::angled((i as f32 / 120.0 - 0.25) * TAU);
                let amp = levels.as_ref().map_or(0.0, |bars| bars[i * bars.len() / 120].clamp(0.0, 1.0));
                let tint = accent.lerp_to_gamma(ICE, (v.x + 1.0) * 0.5);
                let start = disk.center() + v * (side * 0.373);
                let end = disk.center() + v * (side * (0.405 + 0.086 * amp));
                p.line_segment([start, end], Stroke::new(side * 0.007, tint));
            }
            if live { ui.ctx().request_repaint(); }
        }
        5 => {
            let pic = square(disk, 0.92);
            halo(ui, pic, 24.0, 84, accent.gamma_multiply(0.34));
            shadow(ui, pic, 22, 38, night(0.72));
            jacket(app, ui, pic, track, 22.0);
        }
        6 => {
            let upcoming = app.player.upcoming();
            for i in (0..3).rev() {
                let shift = i as f32 - 1.0;
                let sleeve = square(disk, 0.73).translate(vec2(0.11, -0.09) * (shift * side));
                shadow(ui, sleeve, 20, 32, night(0.6));
                glass(ui, sleeve, 20, night(0.48));
                let pic = sleeve.shrink(9.0);
                if i == 0 { jacket(app, ui, pic, track, 14.0); }
                else if let Some(next) = upcoming.get(i - 1).and_then(|j| app.player.queue.get(*j)) {
                    let id = next.art.as_ref().and_then(|a| app.covers.get(ui.ctx(), a, pic.width()));
                    picture(ui, pic, 14.0, id, icons::MUSIC_NOTES);
                    ui.painter().rect_filled(pic, 14, night(0.32));
                } else {
                    light::wash(ui, pic, 14.0, accent.gamma_multiply(0.36), white(0.1));
                }
            }
        }
        _ => {
            let paper = Rect::from_center_size(disk.center(), vec2(0.79, 0.95) * side);
            shadow(ui, paper, 5, 43, night(0.8));
            ui.painter().rect_filled(paper, 5, TEXT);
            light::plate(app, ui, paper, 5, "paper", 1.0);
            let pic = Rect::from_min_size(paper.min + Vec2::splat(side * 0.044), Vec2::splat(side * 0.702));
            jacket(app, ui, pic, track, 2.0);
            let c = pic.left_bottom() + vec2(0.0, 0.094 * side);
            text(ui, c, Align2::LEFT_CENTER, &track.artist, serif((side * 0.049).clamp(14.0, 32.0)), INK, side * 0.55);
            light::bird(ui, c + vec2(side * 0.64, 0.0), side * 0.10, INK);
        }
    }
    details(app, ui, r, track, look);
}

fn details(app: &mut App, ui: &mut Ui, r: Rect, track: &Track, look: usize) {
    let now = app.player.now();
    let x = r.left() + r.width() * 0.563;
    let w = r.width() * 0.393;
    let title = app.player.station_title.as_deref().unwrap_or(&track.title);
    let artist = if app.player.station_title.is_some() { &track.title } else { &track.artist };
    let compact = r.height() < 470.0;
    let size = (w * 0.092).clamp(25.0, if compact { 32.0 } else { 51.0 });
    let mut job = egui::text::LayoutJob::simple(title.to_owned(), bold(size), TEXT, w);
    job.wrap.max_rows = if compact { 2 } else { 3 };
    job.wrap.overflow_character = Some('…');
    let g = ui.painter().layout_job(job);
    let y = r.center().y - g.size().y * 0.5 - if compact { 12.0 } else { 20.0 };
    let top = pos2(x, y - if compact { 42.0 } else { 66.0 });
    let side = if compact { 32.0 } else { 48.0 };
    let pic = Rect::from_min_size(top, Vec2::splat(side));
    let id = track.art.as_ref().and_then(|a| app.covers.get(ui.ctx(), a, side));
    picture(ui, pic, 8.0, id, icons::MUSIC_NOTES);
    let tag = if track.source == Source::Radio { t("Live radio", "Élő rádió") } else { names()[look] };
    text(ui, pic.right_center() + vec2(13.0, 0.0), Align2::LEFT_CENTER, tag, bold(14.0), app.mood.accent.c32(), w - 80.0);
    let bottom = y + g.size().y;
    ui.painter().galley(pos2(x, y), g, TEXT);
    text(ui, pos2(x, bottom + 18.0), Align2::LEFT_CENTER, artist, body(18.0), SOFT, w);
    text(ui, pos2(x, bottom + 44.0), Align2::LEFT_CENTER, &track.album, body(14.0), FAINT, w);
    if let Some(words) = app.lyrics.ready().and_then(|w| w.as_ref()).filter(|w| w.synced)
        && let Some(i) = words.line_at(now.position_ms)
    {
        let l = &words.lines[i];
        let block = Rect::from_min_max(pos2(x, bottom + 74.0), pos2(x + w, r.bottom() - 3.0));
        if block.height() < 28.0 { return; }
        child(ui, block, "now playing line", |ui| {
            let k = motion::change(ui, "caption", egui::Id::new((&track.id, i)), 0.22, motion::still(ui));
            room::lyric_line(ui, block.min + motion::slide(k), l, Some(now.position_ms),
                &room::Sung { font: serif(if compact { 19.0 } else { 26.0 }), width: w, center: false, lit: TEXT, dim: FAINT });
        });
        room::follow(ui, now.playing && l.words.iter().any(|a| a.start_ms <= now.position_ms && now.position_ms < a.end_ms));
    }
}

fn cassette(app: &mut App, ui: &Ui, disk: Rect, track: &Track, angle: f32, pos: f32) {
    let d = disk.width();
    let p = ui.painter();
    let r = Rect::from_center_size(disk.center(), vec2(1.05, 0.67) * d);
    let at = |x, y| r.min + vec2(x, y) * r.size();
    let accent = app.mood.accent.c32();
    shadow(ui, r, 20, 35, night(0.86));
    p.rect_filled(r, 20, Color32::from_rgb(16, 16, 31));
    p.rect_stroke(r, 20, Stroke::new(2.0f32, white(0.46)), StrokeKind::Inside);
    let label = Rect::from_min_max(at(0.055, 0.075), at(0.945, 0.777));
    light::wash(ui, label, 11.0, TEXT, accent);
    let art = Rect::from_min_size(label.min + Vec2::splat(0.022 * d), Vec2::splat(0.108 * d));
    jacket(app, ui, art, track, 5.0);
    text(ui, art.right_center() + vec2(0.025 * d, 0.0), Align2::LEFT_CENTER, &track.title, serif(d * 0.052), INK, d * 0.57);
    text(ui, label.right_top() + vec2(-0.049, 0.075) * d, Align2::RIGHT_CENTER, t("A", "A"), bold(d * 0.065), INK, d * 0.11);
    for (i, col) in [INK, ROSE, IRIS].into_iter().enumerate() {
        let y = 0.675 + i as f32 * 0.032;
        p.rect_filled(Rect::from_min_max(at(0.055, y), at(0.945, y + 0.032)), 0, col);
    }
    let cut = Rect::from_min_max(at(0.17, 0.30), at(0.83, 0.65));
    p.rect_filled(cut, (0.11 * d) as u8, INK);
    for (x, level, sign) in [(0.30, 1.0 - pos, 1.0), (0.70, pos, -1.0)] {
        let c = at(x, 0.475);
        p.circle_filled(c, d * (0.078 + level * 0.030), Color32::from_rgb(48, 34, 40));
        p.circle_filled(c, d * 0.072, SOFT);
        p.circle_filled(c, d * 0.051, INK);
        for i in 0..6 {
            let dir = Vec2::angled(angle * sign + TAU * i as f32 / 6.0);
            p.line_segment([c + dir * (d * 0.035), c + dir * (d * 0.057)], Stroke::new(d * 0.014, SOFT));
        }
    }
    for x in [0.26, 0.40, 0.60, 0.74] { p.circle_filled(at(x, 0.90), d * 0.022, night(1.0)); }
    for x in [0.028, 0.972] {
        for y in [0.045, 0.95] {
            p.circle_filled(at(x, y), d * 0.010, FAINT);
            p.line_segment([at(x, y) - Vec2::splat(0.005 * d), at(x, y) + Vec2::splat(0.005 * d)], Stroke::new(1.0f32, INK));
        }
    }
}

fn silver(ui: &Ui, r: Rect, tint: Color32) {
    let c = r.center();
    let rad = r.width() * 0.5;
    light::orb(ui, c + vec2(0.0, 12.0), rad, 39.0, night(0.73));
    let spectrum = [ICE, TEXT, IRIS, ROSE, tint, TEXT, ICE];
    let mut mesh = egui::epaint::Mesh::default();
    for i in 0..=144 {
        let a = TAU * i as f32 / 144.0;
        let v = Vec2::angled(a);
        let band = (i / 6 % 6) as usize;
        let shine = spectrum[band].lerp_to_gamma(spectrum[band + 1], (i % 6) as f32 / 6.0);
        let col = Color32::from_rgb(92, 96, 123).lerp_to_gamma(shine, 0.36 + 0.62 * (a + 0.48).cos().powi(8));
        for (j, (fraction, strength)) in [(0.1, 0.4), (0.23, 1.0), (0.25, 0.81), (0.96, 1.0), (0.99, 0.62), (1.0, 1.0)].into_iter().enumerate() {
            mesh.colored_vertex(c + v * (rad * fraction), col.lerp_to_gamma(TEXT, 1.0 - strength));
            if i > 0 && j > 0 {
                let k = i * 6 + j as u32;
                mesh.add_triangle(k - 7, k - 6, k);
                mesh.add_triangle(k - 7, k - 1, k);
            }
        }
    }
    ui.painter().add(Shape::mesh(mesh));
    for f in [0.24, 0.27, 0.94, 0.98, 1.0] { ui.painter().circle_stroke(c, rad * f, Stroke::new(1.0f32, white(0.64))); }
}
