//! The song that's on, as a moonrise. Its cover is the moon. It climbs over the horizon as the song
//! goes on, and the horizon is the shape of the song itself. Drag the moon to move in the song.

use super::widgets::*;
use crate::app::{App, Page};
use crate::icons;
use crate::lang::t;
use crate::theme::*;
use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::{Align2, Color32, CursorIcon, Pos2, Rect, Sense, Shape, Ui, WidgetInfo, pos2, vec2};
use nj_core::Source;

/// Fills between a line and a level below it.
pub fn hills(ui: &Ui, points: &[(Pos2, Color32)], bottom: f32, low: Color32) {
    let mut m = Mesh::default();
    for (i, (p, c)) in points.iter().enumerate() {
        m.vertices.push(Vertex { pos: *p, uv: WHITE_UV, color: *c });
        m.vertices.push(Vertex { pos: pos2(p.x, bottom), uv: WHITE_UV, color: low });
        if i > 0 {
            let k = i as u32 * 2;
            m.add_triangle(k - 2, k - 1, k);
            m.add_triangle(k - 1, k, k + 1);
        }
    }
    ui.painter().add(Shape::mesh(m));
}

/// The height of the horizon at `u` (0 to 1), as a part of its full height.
fn ground(app: &App, u: f32) -> f32 {
    match &app.waveform {
        Some(w) if w.len() > 8 => {
            // Softened over a few neighbours, so it reads as land and not as a chart.
            let x = u * (w.len() - 1) as f32;
            let (mut sum, mut weight) = (0.0, 0.0);
            for k in -3..=3 {
                let i = (x + k as f32).round().clamp(0.0, (w.len() - 1) as f32);
                let g = (-(k as f32).powi(2) / 5.0).exp();
                sum += w[i as usize] as f32 / 255.0 * g;
                weight += g;
            }
            0.12 + 0.88 * sum / weight
        }
        // No picture of the sound: rolling hills, different for every song.
        _ => {
            let seed = app.player.track().map_or(0.0, |t| t.id.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32)) as f32 % 97.0);
            0.42 + 0.20 * (u * 6.0 + seed).sin() + 0.11 * (u * 14.0 + seed * 1.7).sin() + 0.05 * (u * 31.0 + seed * 0.3).sin()
        }
    }
}

pub fn draw(app: &mut App, ui: &mut Ui, r: Rect) {
    let Some(track) = app.player.track().cloned() else { return welcome(app, ui, r) };
    let now = app.player.now();
    let accent = app.mood.accent;
    let clip = ui.clip_rect().intersect(r);
    glass(ui, r, 26, night(0.34));
    let live = now.duration_ms == 0;
    let id = ui.id().with("moon");
    let held: Option<f32> = ui.data(|d| d.get_temp(id));
    let at = held.unwrap_or(if live { 0.72 } else { now.position_ms as f32 / now.duration_ms as f32 });

    // The land takes the full width. The moon keeps to where it can be whole.
    let base = r.bottom();
    let high = r.height() * 0.30;
    let radius = (r.height() * 0.23).clamp(44.0, 74.0);
    let span = (r.left() + radius + 26.0, r.right() - radius - 26.0);
    let mx = egui::lerp(span.0..=span.1, at);
    let path = |u: f32| base - high * 0.62 - r.height() * 0.46 * (std::f32::consts::PI * (0.16 + 0.60 * u)).sin().powf(1.3);
    let moon = pos2(mx, path(at).max(r.top() + radius + 14.0));

    stars(ui, r.shrink(18.0), 46, 0.62);
    // The way it goes.
    if !live {
        for i in 0..=46 {
            let u = i as f32 / 46.0;
            let p = pos2(egui::lerp(span.0..=span.1, u), path(u).max(r.top() + radius + 14.0));
            if (p.x - mx).abs() > radius + 8.0 {
                ui.painter().circle_filled(p, 1.3, if u < at { accent.alpha(0.75) } else { white(0.16) });
            }
        }
    }
    // Moonlight, the moon, then the land in front of it.
    halo(ui, Rect::from_center_size(moon, vec2(radius * 2.0, radius * 2.0)), radius, 90, accent.alpha(0.34));
    let disc = Rect::from_center_size(moon, vec2(radius * 2.0, radius * 2.0));
    let pic = track.art.as_ref().and_then(|a| app.covers.get(ui.ctx(), a, radius * 2.0));
    picture(ui, disc, radius, pic, icons::MUSIC_NOTES);

    let n = 240;
    let lit = app.mood.accent.mix(app.mood.left, 0.45);
    let land = |u: f32| base - high * ground(app, u);
    let points: Vec<(Pos2, Color32)> = (0..=n)
        .map(|i| {
            let u = i as f32 / n as f32;
            let x = egui::lerp(r.left() + 1.0..=r.right() - 1.0, u);
            // The corners of the card are round, so the land ends a little above them.
            let edge = (u.min(1.0 - u) * r.width() / 26.0).min(1.0);
            let y = land(u);
            let near = (-((x - mx) / (radius * 2.2)).powi(2)).exp();
            let past = if live { 0.0 } else { ((mx - x) / (radius * 0.9) + 0.5).clamp(0.0, 1.0) };
            let c = app.mood.right.mix(lit, past);
            let a = 0.46 + 0.36 * past + near * 0.18;
            (pos2(x, y + (base - y) * (1.0 - edge) * 0.4), c.mix(app.mood.accent, near * 0.35).alpha(a.min(0.95)))
        })
        .collect();
    let low = Color32::from_rgba_unmultiplied(18, 19, 36, 235);
    // Below the round corners there is no land.
    let floor = Rect::from_min_max(pos2(r.left(), base - high - 2.0), r.max);
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(floor));
    c.set_clip_rect(clip.intersect(floor));
    hills(&c, &rounded(points, r, 26.0), base, low);

    // Take the moon, or press anywhere on the land.
    if !live {
        let land_hit = ui.interact(Rect::from_min_max(pos2(r.left() + 10.0, base - high * 0.72), r.max), ui.id().with("land"), Sense::click());
        if land_hit.clicked()
            && let Some(p) = land_hit.interact_pointer_pos()
        {
            app.player.seek((((p.x - span.0) / (span.1 - span.0)).clamp(0.0, 1.0) * now.duration_ms as f32) as u64);
        }
        land_hit.on_hover_cursor(CursorIcon::PointingHand);
        let hit = ui.interact(disc, id, Sense::drag());
        hit.widget_info(|| WidgetInfo::slider(true, at as f64, t("Position", "Pozíció")));
        if hit.dragged()
            && let Some(p) = hit.interact_pointer_pos()
        {
            ui.data_mut(|d| d.insert_temp(id, ((p.x - span.0) / (span.1 - span.0)).clamp(0.0, 1.0)));
        }
        if hit.hovered() || held.is_some() {
            let label = clock((at * now.duration_ms as f32) as u64);
            let w = text_width(ui, &label, bold(13.0)) + 20.0;
            let tag = Rect::from_center_size(moon, vec2(w, 26.0));
            ui.painter().rect_filled(tag, 13, night(0.78));
            text(ui, tag.center(), Align2::CENTER_CENTER, &label, bold(13.0), TEXT, w);
        }
        if hit.drag_stopped()
            && let Some(v) = held
        {
            app.player.seek((v * now.duration_ms as f32) as u64);
            ui.data_mut(|d| d.remove::<f32>(id));
        }
        hit.on_hover_cursor(if held.is_some() { CursorIcon::Grabbing } else { CursorIcon::Grab });
    }

    // The words keep clear of the moon: they sit on the other side of the card.
    let to_right = mx < r.center().x - 40.0;
    let k = ui.ctx().animate_bool_with_time(ui.id().with("hero side"), to_right, 0.0);
    let left = k > 0.5;
    let width = (if left { r.right() - 34.0 - (mx + radius + 34.0).max(r.center().x - 40.0) } else { mx - radius - 34.0 - r.left() - 34.0 }).min(r.width() * 0.56);
    let (anchor, x) = if left { (Align2::RIGHT_CENTER, r.right() - 34.0) } else { (Align2::LEFT_CENTER, r.left() + 34.0) };
    let title = app.player.station_title.clone().unwrap_or_else(|| track.title.clone());
    let mut size = 38.0;
    while size > 22.0 && text_width(ui, &title, bold(size)) > width {
        size -= 2.0;
    }
    text(ui, pos2(x, r.top() + 48.0), anchor, &title, bold(size), TEXT, width);
    let who = match track.source {
        Source::Radio if app.player.station_title.is_some() => track.title.clone(),
        Source::Radio => track.artist.clone(),
        _ if track.album.is_empty() || track.album == track.title => track.artist.clone(),
        _ => format!("{}, {}", track.artist, track.album),
    };
    text(ui, pos2(x, r.top() + 82.0), anchor, &who, body(15.0), SOFT, width);
    let y = r.top() + 104.0;
    let label = if now.playing { t("Pause", "Szünet") } else { t("Play", "Lejátszás") };
    let words = t("Lyrics", "Dalszöveg");
    let w1 = text_width(ui, label, bold(13.0)) + 34.2;
    let w2 = text_width(ui, words, bold(13.0)) + 34.2;
    let x1 = if left { x - w1 - w2 - 8.0 } else { x };
    if pill(ui, pos2(x1, y), label, Some(accent.c32()), 38.0).clicked() {
        app.player.toggle();
        app.changed();
    }
    if track.source != Source::Radio && pill(ui, pos2(x1 + w1 + 8.0, y), words, None, 38.0).clicked() {
        app.go(Page::Lyrics);
    }
}

/// Cuts the land off along the card's round lower corners.
fn rounded(points: Vec<(Pos2, Color32)>, r: Rect, radius: f32) -> Vec<(Pos2, Color32)> {
    points
        .into_iter()
        .map(|(p, c)| {
            let d = (p.x - r.left()).min(r.right() - p.x);
            if d < radius {
                let drop = radius - (radius * radius - (radius - d).powi(2)).max(0.0).sqrt();
                (pos2(p.x, p.y.min(r.bottom() - drop).max(p.y - drop)), c)
            } else {
                (p, c)
            }
        })
        .collect()
}

fn welcome(app: &mut App, ui: &mut Ui, r: Rect) {
    glass(ui, r, 26, night(0.34));
    let points: Vec<(Pos2, Color32)> = (0..=160)
        .map(|i| {
            let u = i as f32 / 160.0;
            let h = 0.42 + 0.2 * (u * 6.0 + 1.0).sin() + 0.1 * (u * 15.0).sin();
            (pos2(egui::lerp(r.left() + 1.0..=r.right() - 1.0, u), r.bottom() - r.height() * 0.28 * h), app.mood.right.alpha(0.5))
        })
        .collect();
    let radius = r.height() * 0.2;
    let moon = pos2(r.right() - r.width() * 0.2, r.top() + r.height() * 0.42);
    halo(ui, Rect::from_center_size(moon, vec2(radius * 2.0, radius * 2.0)), radius, 90, app.mood.accent.alpha(0.34));
    ui.painter().circle_filled(moon, radius, app.mood.accent.c32());
    hills(ui, &rounded(points, r, 26.0), r.bottom(), Color32::from_rgba_unmultiplied(18, 19, 36, 235));
    text(ui, pos2(r.left() + 34.0, r.top() + 50.0), Align2::LEFT_CENTER, t("Pick something to play", "Válassz valamit"), bold(34.0), TEXT, r.width() * 0.6);
    text(ui, pos2(r.left() + 34.0, r.top() + 86.0), Align2::LEFT_CENTER, t("Your files, Spotify Premium, Audius and radio, in one place.", "A fájljaid, a Spotify Premium, az Audius és a rádió egy helyen."), body(15.0), SOFT, r.width() * 0.62);
    let y = r.top() + 110.0;
    let first = t("Add a music folder", "Zenemappa hozzáadása");
    if pill(ui, pos2(r.left() + 34.0, y), first, Some(app.mood.accent.c32()), 38.0).clicked() {
        app.go(Page::Settings);
    }
    if app.spotify.client.is_none() {
        let w = text_width(ui, first, bold(13.0)) + 34.2;
        if pill(ui, pos2(r.left() + 42.0 + w, y), t("Connect Spotify", "Spotify csatlakoztatása"), None, 38.0).clicked() {
            app.go(Page::Settings);
        }
    }
}
