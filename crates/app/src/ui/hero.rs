//! A fixed title, light in flight, and the record peeking out of its sleeve.
use super::{light, room, settings, widgets::*};
use crate::app::{App, Page};
use crate::icons;
use crate::lang::t;
use crate::theme::*;
use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::{Align2, Color32, CursorIcon, Pos2, Rect, Sense, Shape, Ui, Vec2, WidgetType, pos2, vec2};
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

pub fn draw(app: &mut App, ui: &mut Ui, r: Rect) {
    if !ui.is_rect_visible(r) { return; }
    let track = app.player.track().cloned();
    let k = super::motion::song(ui);
    let enter = 1.0 - k;
    let r = r.translate(vec2(0.0, 7.0 * enter));
    let art = track.as_ref().and_then(|s| s.art.as_ref());
    let accent = app.mood.accent.c32();
    let now = app.player.now();
    let tall = r.height() >= 204.0;
    let x = r.left() + if tall { 34.0 } else { 24.0 };
    let p = ui.painter();
    p.rect_filled(r, 24, night(0.48));
    light::mist(app, ui, r, 24, art, 0.65);
    light::plate(app, ui, r, 24, "curtain", 0.65);
    light::wash(ui, r, 24.0, night(0.91), app.mood.right.alpha(0.24));
    let side = r.height() * 0.75;
    let center = pos2(r.right() - (r.width() * 0.21).max(side * 1.05), r.center().y);
    let pic = Rect::from_center_size(center + vec2(20.0 * (1.0 - k), 0.0), Vec2::splat(side * (0.92 + 0.08 * k)));
    halo(ui, pic, 50.0, 100, app.mood.left.alpha(0.56));
    halo(ui, pic.translate(vec2(side * 0.32, 0.0)), 70.0, 84, accent.gamma_multiply(0.30));
    let field = Rect::from_min_max(pos2(r.left() + r.width() * 0.32, r.top() + 16.0), r.max - vec2(3.0, 16.0));
    stars(ui, field.shrink(8.0), 64, 1.0);
    let progress = (now.duration_ms > 0).then_some(room::progress(&now));
    // Keep the entire wing span in the open space before the sleeve.
    let finish = (pic.left() - 26.0 - field.left()) / field.width();
    let start = (finish - 0.13).min(0.29);
    let bird = progress.map(|f| start + (finish - start) * f.clamp(0.0, 1.0));
    light::flight(ui, field, accent, bird);
    if now.playing && !app.settings.theme.still && !app.settings.theme.plain && ui.is_rect_visible(field) {
        light::sparks(ui, field, accent, now.position_ms);
    }
    glass(ui, r, 24, Color32::TRANSPARENT);
    let Some(track) = track.as_ref() else {
        return welcome(app, ui, r, center, side);
    };
    let hit = Rect::from_center_size(center + vec2(side * 0.16, 0.0), vec2(side * 1.32, side));
    let cover = ui.interact(hit, ui.id().with("open turntable"), Sense::click());
    let name = t("Show the record", "Lemez megjelenítése");
    named(&cover, WidgetType::Button, name);
    let (hover, down) = super::motion::feedback(ui, &cover);
    let disc = Rect::from_center_size(center + vec2(side * (0.33 + hover * 0.08 - down * 0.05), 0.0), Vec2::splat(side * 0.96));
    light::vinyl(app, ui, disc, art, false);
    super::motion::anchor(ui, false, pic);
    shadow(ui, pic, 13, 30, Color32::from_black_alpha(170));
    let id = art.and_then(|a| app.covers.get(ui.ctx(), a, side));
    picture(ui, pic, 13.0, id, icons::MUSIC_NOTES);
    focus_ring(ui, &cover, 14);
    if cover.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(name).clicked() {
        room::open(app, true);
    }
    let title = app.player.station_title.as_deref().unwrap_or(&track.title).to_owned();
    let who = if app.player.station_title.is_some() {
        track.title.clone()
    } else if track.album.is_empty() || track.album == track.title {
        track.artist.clone()
    } else {
        format!("{}  ·  {}", track.artist, track.album)
    };
    app.fonts.cover(ui.ctx(), &title);
    app.fonts.cover(ui.ctx(), &who);
    let w = (field.left() + start * field.width() - x - 21.0).max(240.0);
    let cy = r.center().y;
    let x = x - enter * 9.0;
    let label = if now.loading { t("Loading…", "Betöltés…") }
        else if !now.playing { t("Paused", "Szünet") }
        else if track.source == Source::Radio { t("Live radio", "Élő rádió") }
        else if track.source == Source::Spotify && !app.demo { t("Playing from Spotify", "A Spotify-ról szól") }
        else { t("Now playing", "Most szól") };
    let top = cy - if tall { 79.0 } else { 66.0 };
    light::bird(ui, pos2(x + 11.0, top), 25.0, accent);
    text(ui, pos2(x + 31.0, top), Align2::LEFT_CENTER, label, bold(13.0), accent, w - 32.0);
    let size = if tall && text_width(ui, &title, bold(44.0)) < w { 44.0 }
        else if text_width(ui, &title, bold(34.0)) < w { 34.0 } else { 26.0 };
    text(ui, pos2(x, cy - if tall { 32.0 } else { 26.0 }), Align2::LEFT_CENTER, &title, bold(size), TEXT, w);
    text(ui, pos2(x, cy + 10.0), Align2::LEFT_CENTER, &who, body(16.0), SOFT, w);
    let point = pos2(x, cy + if tall { 45.0 } else { 33.0 });
    let play = if now.playing { t("Pause", "Szünet") } else { t("Play", "Lejátszás") };
    let glyph = if now.playing { icons::fill::PAUSE } else { icons::fill::PLAY };
    let a = action(ui, point, glyph, play, Some(accent));
    if a.clicked() {
        app.player.toggle();
        app.changed();
    }
    let record = !app.has_words(track);
    let b = action(ui, pos2(a.rect.right() + 10.0, point.y),
        if record { icons::MUSIC_NOTES } else { icons::MICROPHONE_STAGE },
        if record { t("Player", "Lejátszó") } else { t("Lyrics", "Dalszöveg") }, None);
    if b.clicked() { room::open(app, record); }
    like(app, ui, track, pos2(b.rect.right() + 28.0, b.rect.center().y));
}

fn action(ui: &mut Ui, at: Pos2, glyph: &str, name: &str, tint: Option<Color32>) -> egui::Response {
    let r = Rect::from_min_size(at, vec2(text_width(ui, name, bold(14.0)) + 60.0, 40.0));
    let res = ui.interact(r, ui.id().with(("feature", name)), Sense::click());
    named(&res, WidgetType::Button, name);
    let (hot, down) = super::motion::feedback(ui, &res);
    let r = r.shrink(down * 1.6).translate(vec2(0.0, down * 2.0 - hot));
    if let Some(tint) = tint {
        halo(ui, r, 20.0, 22, tint.gamma_multiply(0.26 + 0.26 * hot));
        light::wash(ui, r, 20.0, tint.lerp_to_gamma(TEXT, 0.54), tint);
    } else {
        glass(ui, r, 20, white(0.065 + 0.12 * hot));
    }
    let c = if tint.is_some() { INK } else { TEXT };
    let font = if tint.is_some() { icon_fill(16.0) } else { icon(18.0) };
    ui.painter().text(r.left_center() + vec2(23.0, 0.0), Align2::CENTER_CENTER, glyph, font, c);
    text(ui, r.left_center() + vec2(38.0, 0.0), Align2::LEFT_CENTER, name, bold(14.0), c, r.width() - 42.0);
    focus_ring(ui, &res, 20);
    res.on_hover_cursor(CursorIcon::PointingHand)
}

fn welcome(app: &mut App, ui: &mut Ui, r: Rect, center: Pos2, side: f32) {
    let c = center + vec2(side * 0.12, 0.0);
    let rad = side * 0.41;
    let moon = Rect::from_center_size(c, Vec2::splat(rad * 2.0));
    halo(ui, moon, rad, 70, IRIS.gamma_multiply(0.55));
    let tex = super::chrome::logo_texture(ui);
    ui.painter().image(tex, moon, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), egui::Color32::WHITE);
    light::glint(ui, c - vec2(rad * 1.0, rad * 0.74), 9.0, TEXT);
    let x = r.left() + 30.0;
    let y = r.center().y;
    let w = moon.left() - x - 30.0;
    let title = if app.files.is_empty() && app.spotify.client.is_none() {
        t("Welcome to Nightjar", "Üdv a Nightjarban")
    } else { t("What’s on today?", "Mi szóljon ma?") };
    text(ui, pos2(x, y - 54.0), Align2::LEFT_CENTER, title, bold(if w > 500.0 { 44.0 } else { 34.0 }), TEXT, w);
    paragraph(ui, pos2(x, y - 19.0), t("Open your music folder or listen online with Audius and radio.",
        "Add hozzá a zenemappád, vagy hallgass rádiót és zenét az Audiuson."), body(15.0), SOFT, w);
    let a = pill(ui, pos2(x, y + 37.0), t("Add a folder", "Mappa hozzáadása"), Some(app.mood.accent.c32()), 38.0);
    if a.clicked() { settings::pick_folder(app); }
    if app.spotify.client.is_none() {
        if pill(ui, pos2(a.rect.right() + 10.0, a.rect.top()), t("Connect Spotify", "Spotify csatlakoztatása"), None, 38.0).clicked() {
            settings::open_category(app, ui, settings::SPOTIFY);
        }
    } else if pill(ui, pos2(a.rect.right() + 10.0, a.rect.top()), t("Liked songs", "Kedvelt számok"), None, 38.0).clicked() {
        app.go(Page::Liked);
    }
}
