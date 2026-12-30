//! The parts that stay: sidebar, search line, player bar, and the small always-on-top player.

use super::{light, room, settings, widgets::*};
use crate::app::{App, Page, Popup};
use crate::icons;
use crate::lang::t;
use crate::shell::Ask;
use crate::theme::*;
use egui::{Align2, Color32, CursorIcon, Rect, Sense, Ui, WidgetType, pos2, vec2};
use nj_core::Source;

pub fn sidebar(app: &mut App, ui: &mut Ui, r: Rect) {
    glass(ui, r, 22, night(0.49));
    let wide = r.width() > 100.0;
    let short = r.height() < 560.0;
    let accent = app.mood.accent.c32();
    let mut y = r.top() + 16.0;
    // The name, and a way to fold the bar.
    let logo = Rect::from_min_size(pos2(r.left() + if wide { 16.0 } else { 18.0 }, y), vec2(30.0, 30.0));
    let id = logo_texture(ui);
    ui.painter().image(id, logo, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), egui::Color32::WHITE);
    if wide {
        text(ui, pos2(logo.right() + 10.0, logo.center().y), Align2::LEFT_CENTER, t("Nightjar", "Nightjar"), bold(19.0), TEXT, 120.0);
        if IconButton::new(icons::SIDEBAR_SIMPLE, t("Narrow sidebar", "Keskeny oldalsáv")).size(18.0).at(ui, pos2(r.right() - 26.0, logo.center().y)).clicked() {
            app.settings.sidebar = false;
            app.save();
        }
    } else {
        let res = ui.interact(logo.expand(6.0), ui.id().with("unfold"), Sense::click()).on_hover_text(t("Wide sidebar", "Széles oldalsáv")).on_hover_cursor(CursorIcon::PointingHand);
        named(&res, WidgetType::Button, t("Wide sidebar", "Széles oldalsáv"));
        if res.hovered() {
            ui.painter().circle_stroke(logo.center(), 18.0, egui::Stroke::new(1.5f32, TEXT));
        }
        focus_ring(ui, &res, 20);
        if res.clicked() {
            app.settings.sidebar = true;
            ui.data_mut(|d| d.insert_temp(egui::Id::new("force wide"), true));
            app.save();
        }
    }
    y = logo.bottom() + if short { 10.0 } else { 19.0 };
    let year = match &app.page { Page::Year(y) => *y, _ => super::year::latest(app) };
    let items = [
        (Page::Home, icons::HOUSE, t("Home", "Kezdőlap")),
        (Page::Liked, icons::HEART, t("Liked songs", "Kedvelt számok")),
        (Page::Files, icons::FOLDER, t("On this computer", "Ezen a gépen")),
        (Page::Audius, icons::GLOBE_SIMPLE, t("Audius", "Audius")),
        (Page::Radio, icons::RADIO, t("Radio", "Rádió")),
        (Page::Year(year), icons::MOON, t("Nightbook", "Évkönyv")),
    ];
    let step = if short { 32.0 } else { 39.0 };
    let others = app.others_on();
    for (page, glyph, name) in items {
        if !others && matches!(page, Page::Audius | Page::Radio) { continue; }
        if nav(ui, Rect::from_min_size(pos2(r.left() + 8.0, y), vec2(r.width() - 16.0, step - 2.0)), glyph, name, app.page == page, wide, accent) {
            app.go(page);
        }
        y += step;
    }
    y += 8.0;
    ui.painter().line_segment([pos2(r.left() + 18.0, y), pos2(r.right() - 18.0, y)], egui::Stroke::new(1.0f32, white(0.09)));
    y += 10.0;
    let foot = Rect::from_min_size(pos2(r.left() + 8.0, r.bottom() - 48.0), vec2(r.width() - 16.0, 38.0));
    let ready = matches!(app.updates.state, crate::update::State::Ready(_));
    let foot = if ready { foot.translate(vec2(0.0, -40.0)) } else { foot };
    let tabs = ui.id().with("album tab");
    let mut albums = ui.data(|d| d.get_temp::<bool>(tabs)).unwrap_or(false);
    if wide {
        let start = r.left() + 14.0;
        ui.painter().text(pos2(start + 11.0, y + 13.0), Align2::CENTER_CENTER, icons::PLAYLIST, icon(18.0), SOFT);
        text(ui, pos2(start + 31.0, y + 13.0), Align2::LEFT_CENTER, t("Library", "Könyvtár"), bold(14.0), TEXT, r.width() - 58.0);
        y += 34.0;
        if app.spotify.playlists.ready().is_some_and(|l| !l.is_empty()) {
            let group = Rect::from_min_size(pos2(start, y), vec2(172.0, 32.0));
            let names = [t("Playlists", "Listák"), t("Albums", "Albumok")];
            if let Some(i) = segment(ui, group, &names, usize::from(albums), "library tabs") {
                albums = i == 1;
                ui.data_mut(|d| d.insert_temp(tabs, albums));
            }
            y += 38.0;
        }
    }
    let list = Rect::from_min_max(pos2(r.left(), y), pos2(r.right(), foot.top() - 8.0));
    if list.height() > 0.0 { library(app, ui, list, wide, albums); }
    ui.painter().line_segment([foot.left_top() + vec2(10.0, -4.0), foot.right_top() - vec2(10.0, 4.0)], egui::Stroke::new(1.0f32, white(0.10)));
    if nav(ui, foot, icons::GEAR, t("Settings", "Beállítások"), app.page == Page::Settings, wide, accent) {
        app.go(Page::Settings);
    }
    if ready {
        let update = foot.translate(vec2(0.0, 40.0));
        let label = t("Restart to update", "Újraindítás és frissítés");
        let res = ui.interact(update, ui.id().with("apply update"), Sense::click());
        named(&res, WidgetType::Button, label);
        let (button, hot) = super::motion::rise(ui, &res, update.shrink2(vec2(1.0, 2.0)));
        light::wash(ui, button, 12.0, accent.lerp_to_gamma(TEXT, 0.2 + hot * 0.35), accent);
        let c = if wide { button.left_center() + vec2(21.0, 0.0) } else { button.center() };
        ui.painter().text(c, Align2::CENTER_CENTER, icons::REPEAT, icon(18.0), INK);
        if wide { text(ui, c + vec2(17.0, 0.0), Align2::LEFT_CENTER, label, bold(13.0), INK, button.width() - 48.0); }
        focus_ring(ui, &res, 12);
        if res.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(label).clicked() && !app.demo {
            app.restart();
        }
    }
}

fn nav(ui: &mut Ui, r: Rect, glyph: &str, name: &str, on: bool, wide: bool, accent: Color32) -> bool {
    let res = ui.interact(r, ui.id().with(("nav", name)), Sense::click());
    named(&res, WidgetType::Button, name);
    let (hot, press) = super::motion::feedback(ui, &res);
    if on {
        let y = super::motion::ease(ui, ui.id().with("nav marker"), r.center().y, 0.22);
        let active = r.translate(vec2(0.0, y - r.center().y));
        light::wash(ui, active, 12.0, accent.gamma_multiply(0.21 + hot * 0.08), accent.gamma_multiply(0.06));
        ui.painter().rect_filled(Rect::from_center_size(active.left_center() + vec2(2.0, 0.0), vec2(3.0, 16.0)), 2, accent);
    } else if hot > 0.0 {
        ui.painter().rect_filled(r.shrink(press), 12, white(0.08 * hot));
    }
    let color = if glyph == icons::HEART { ROSE } else if on { accent } else { SOFT };
    let x = if wide { r.left() + 21.0 } else { r.center().x };
    ui.painter().text(pos2(x, r.center().y), Align2::CENTER_CENTER, glyph, icon(20.0), color);
    if wide {
        text(ui, pos2(r.left() + 42.0, r.center().y), Align2::LEFT_CENTER, name, if on { bold(14.0) } else { body(14.0) }, if on { TEXT } else { SOFT }, r.width() - 50.0);
    }
    focus_ring(ui, &res, 12);
    let res = res.on_hover_cursor(CursorIcon::PointingHand);
    if wide { res.clicked() } else { res.on_hover_text(name).clicked() }
}

fn library(app: &mut App, ui: &mut Ui, area: Rect, wide: bool, albums: bool) {
    let playlists = app.spotify.playlists.ready().map_or(&[][..], |v| v.as_slice());
    let saved = app.spotify.albums.ready().map_or(&[][..], |v| v.as_slice());
    // Copy only the entries being painted. Leave the potentially large remote library in App.
    let local = (saved.is_empty() && (albums || playlists.is_empty() || !wide)).then(|| super::lists::album_index(app, ui));
    let show_lists = !wide || !albums;
    let show_albums = !wide || albums || playlists.is_empty();
    let a = if show_lists { playlists.len() } else { 0 };
    let b = if show_albums { saved.len() } else { 0 };
    let count = a + b + if show_albums { local.as_ref().map_or(0, |v| v.len()) } else { 0 };
    let accent = app.mood.accent.c32();
    let playing_from = app.player.from.clone();
    let playing = app.player.now().playing;
    if count == 0 {
        if wide {
            let hint = if matches!(app.spotify.playlists, crate::app::Load::Loading) {
                t("Loading your library…", "Könyvtár betöltése…")
            } else if albums { t("No albums yet", "Még nincs album") }
            else { t("Your playlists and albums will appear here.", "Itt jelennek meg a listáid és az albumaid.") };
            let rect = paragraph(ui, area.min + vec2(18.0, 8.0), hint, body(13.0), FAINT, area.width() - 36.0);
            if app.spotify.client.is_none() && !app.demo && rect.bottom() + 46.0 < area.bottom()
                && (app.page != Page::Home || app.player.track().is_some())
                && pill(ui, pos2(rect.left(), rect.bottom() + 10.0), t("Connect Spotify", "Spotify csatlakoztatása"), None, 32.0).clicked() {
                settings::open_category(app, ui, settings::SPOTIFY);
            }
        }
        return;
    }
    let mut open = None;
    child(ui, area, ("library", albums, wide), |ui| {
        let row = if wide { 48.0 } else { 50.0 };
        ui.spacing_mut().item_spacing.y = 0.0;
        let fade = super::motion::fade_from(ui);
        let view = egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, row, count, |ui, range| {
            for i in range {
                let item = if i < a { app.spotify.playlists.ready().and_then(|v| v.get(i)).cloned() }
                    else if i < a + b { app.spotify.albums.ready().and_then(|v| v.get(i - a)).cloned() }
                    else { local.as_ref().and_then(|v| v.get(i - a - b)).map(|&i| super::lists::album_at(app, i)) };
                let Some(c) = item else { continue };
                app.fonts.cover(ui.ctx(), &c.title);
                let (r, res) = ui.allocate_exact_size(vec2(area.width(), row), Sense::click());
                named(&res, WidgetType::Button, &c.title);
                let r = r.shrink2(vec2(8.0, 1.0));
                let on = matches!(&app.page, Page::Open(o) if o.id == c.id);
                if on || res.hovered() {
                    ui.painter().rect_filled(r, 12, white(if on { 0.10 } else { 0.055 }));
                }
                let pic = Rect::from_center_size(pos2(if wide { r.left() + 27.0 } else { r.center().x }, r.center().y), vec2(36.0, 36.0));
                let id = c.art.as_ref().and_then(|a| app.covers.get(ui.ctx(), a, 36.0));
                picture(ui, pic, 8.0, id, icons::MUSIC_NOTES);
                if wide {
                    let here = playing_from.as_deref() == Some(&c.id);
                    let w = r.right() - pic.right() - if here { 40.0 } else { 20.0 };
                    text(ui, pos2(pic.right() + 11.0, r.center().y - 8.5), Align2::LEFT_CENTER, &c.title, bold(13.0), if here { accent } else { TEXT }, w);
                    text(ui, pos2(pic.right() + 11.0, r.center().y + 9.0), Align2::LEFT_CENTER, &super::lists::about(&c), body(12.0), FAINT, w);
                    if here {
                        playing_mark(ui, pos2(r.right() - 16.0, r.center().y), accent, playing);
                    }
                }
                focus_ring(ui, &res, 12);
                let res = res.on_hover_cursor(CursorIcon::PointingHand);
                let res = if wide { res } else { res.on_hover_text(&c.title) };
                if res.clicked() {
                    open = Some(c.clone());
                }
                res.context_menu(|ui| {
                    if ui.button(t("Play", "Lejátszás")).clicked() {
                        app.play_collection(&c);
                        ui.close();
                    }
                });
            }
        });
        let y = view.state.offset.y;
        super::motion::fade_edges(ui, fade, area.shrink2(vec2(4.0, 0.0)), y, view.content_size.y - area.height() - y);
    });
    if let Some(c) = open {
        app.go(Page::Open(c));
    }
}

pub fn logo_texture(ui: &Ui) -> egui::TextureId {
    let id = egui::Id::new("logo");
    if let Some(t) = ui.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return t.id();
    }
    let image = egui::ColorImage::from_rgba_unmultiplied([160, 160], &crate::logo::draw(160));
    let t = ui.ctx().load_texture("logo", image, egui::TextureOptions::LINEAR);
    let tid = t.id();
    ui.data_mut(|d| d.insert_temp(id, t));
    tid
}

pub fn top_bar(app: &mut App, ui: &mut Ui, r: Rect) {
    let y = r.top() + 20.0;
    glass(ui, Rect::from_center_size(pos2(r.left() + 36.0, y), vec2(72.0, 36.0)), 18, night(0.32));
    let back = IconButton::new(icons::CARET_LEFT, t("Back", "Vissza")).color(if app.back.is_empty() { white(0.40) } else { SOFT }).at(ui, pos2(r.left() + 19.0, y));
    if back.clicked() {
        app.go_back();
    }
    let fwd = IconButton::new(icons::CARET_RIGHT, t("Forward", "Előre")).color(if app.forward.is_empty() { white(0.40) } else { SOFT }).at(ui, pos2(r.left() + 52.0, y));
    if fwd.clicked() {
        app.go_forward();
    }
    let w = (r.width() - 200.0).min(560.0);
    let field = Rect::from_min_size(pos2(r.center().x - w / 2.0, y - 20.0), vec2(w, 40.0));
    let id = ui.id().with("search");
    let focused = ui.memory(|m| m.has_focus(id));
    glass(ui, field, 20, if focused { night(0.56) } else { night(0.32) });
    ui.painter().text(pos2(field.left() + 20.0, y), Align2::CENTER_CENTER, icons::MAGNIFYING_GLASS, icon(17.0), SOFT);
    let hint = t("Search songs, artists, stations", "Számok, előadók, rádiók keresése");
    let before = app.search.text.clone();
    let inner = Rect::from_min_max(pos2(field.left() + 38.0, y - 10.0), pos2(field.right() - 64.0, y + 11.0));
    let res = child(ui, inner, "search line", |ui| {
        ui.add(egui::TextEdit::singleline(&mut app.search.text).id(id).frame(egui::Frame::NONE).margin(0.0).desired_width(inner.width()).font(body(14.5)).hint_text(egui::RichText::new(hint).color(FAINT)))
    });
    field_ring(ui, field, 20, &res, hint);
    if app.focus_search && app.popup.is_none() {
        app.focus_search = false;
        res.request_focus();
    }
    if res.gained_focus() && !app.search.text.is_empty() {
        app.go(Page::Search);
    }
    if app.search.text != before {
        app.search.typed = Some(std::time::Instant::now());
        if app.page != Page::Search {
            app.go(Page::Search);
        }
    }
    if app.search.text.is_empty() {
        if !focused {
            let c = pos2(field.right() - 38.0, y);
            let hotkey = ui.interact(Rect::from_center_size(c, vec2(55.0, 27.0)), ui.id().with("quick"), Sense::click());
            named(&hotkey, WidgetType::Button, t("Quick play", "Gyorsindítás"));
            if hotkey.hovered() { ui.painter().rect_filled(hotkey.rect, 8, white(0.13)); }
            keycap(ui, c, t("Ctrl K", "Ctrl K"));
            focus_ring(ui, &hotkey, 8);
            if hotkey.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                app.find.clear();
                app.find_at = 0;
                app.focus_search = true;
                app.popup = Some(Popup::Find);
            }
        }
    } else if IconButton::new(icons::X, t("Clear", "Törlés")).size(14.0).at(ui, pos2(field.right() - 20.0, y)).clicked() {
        app.search.text.clear();
        app.search.typed = Some(std::time::Instant::now());
        app.focus_search = true;
    }
    if !app.spotify.name.is_empty() {
        let name = app.spotify.name.clone();
        let first = name.chars().next().unwrap_or(' ').to_uppercase().to_string();
        let c = pos2(r.right() - 20.0, y);
        let res = ui.interact(Rect::from_center_size(c, vec2(36.0, 36.0)), ui.id().with("me"), Sense::click());
        named(&res, WidgetType::Button, &name);
        light::wash(ui, res.rect, 18.0, ROSE, app.mood.accent.c32());
        ui.painter().circle_stroke(c, 18.0, egui::Stroke::new(1.5f32, white(if res.hovered() { 0.9 } else { 0.36 })));
        ui.painter().text(c, Align2::CENTER_CENTER, first, bold(15.0), INK);
        focus_ring(ui, &res, 18);
        if res.on_hover_text(name).on_hover_cursor(CursorIcon::PointingHand).clicked() {
            settings::open_category(app, ui, settings::SPOTIFY);
        }
    }
}

/// Play or pause: the one round, filled button.
pub fn play_button(app: &mut App, ui: &mut Ui, c: egui::Pos2, radius: f32) {
    let now = app.player.now();
    let name = if now.playing { t("Pause", "Szünet") } else { t("Play", "Lejátszás") };
    let res = ui.interact(Rect::from_center_size(c, vec2(radius * 2.0, radius * 2.0)), ui.id().with("play"), Sense::click());
    named(&res, WidgetType::Button, name);
    let (hot, down) = super::motion::feedback(ui, &res);
    let grow = 1.6 * hot - 3.0 * down;
    halo(ui, res.rect, radius, 16, app.mood.accent.alpha(0.30));
    ui.painter().circle_filled(c, radius + grow, app.mood.accent.c32().lerp_to_gamma(TEXT, 0.57));
    if now.loading {
        spinner(ui, c, radius * 0.45, INK);
    } else {
        let k = super::motion::ease(ui, res.id.with("play shape"), if now.playing { 1.0 } else { 0.0 }, 0.19);
        for half in 0..2 {
            let mut points = Vec::new();
            for (p, q) in [(0.0, -1.0), (1.0, -1.0), (1.0, 1.0), (0.0, 1.0)] {
                let u = (half as f32 + p) * 0.5;
                let play = vec2(-0.26 + 0.68 * u, q * (1.0 - u * 0.97) * 0.42);
                let pause = vec2(-0.31 + half as f32 * 0.38 + p * 0.24, q * 0.39);
                points.push(c + (play * (1.0 - k) + pause * k) * (radius + grow));
            }
            ui.painter().add(egui::Shape::convex_polygon(points, INK, egui::Stroke::NONE));
        }
    }
    focus_ring(ui, &res, radius as u8);
    if res.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(name).clicked() {
        app.player.toggle();
        app.changed();
    }
}

pub fn transport(app: &mut App, ui: &mut Ui, c: egui::Pos2, radius: f32, spread: f32, extras: bool) {
    let accent = app.mood.accent.c32();
    if IconButton::new(icons::fill::SKIP_BACK, t("Previous", "Előző")).fill().size(radius * 0.95).color(TEXT).at(ui, c - vec2(spread, 0.0)).clicked() {
        app.player.previous();
        app.changed();
    }
    play_button(app, ui, c, radius);
    if IconButton::new(icons::fill::SKIP_FORWARD, t("Next", "Következő")).fill().size(radius * 0.95).color(TEXT).at(ui, c + vec2(spread, 0.0)).clicked() {
        app.player.next();
        app.changed();
    }
    if extras {
        let on = app.player.shuffle;
        if IconButton::new(icons::SHUFFLE, if on { t("Shuffle: on", "Keverés: be") } else { t("Shuffle: off", "Keverés: ki") }).size(radius * 0.9).color(if on { accent } else { SOFT }).at(ui, c - vec2(spread * 1.9, 0.0)).clicked() {
            app.toggle_shuffle();
        }
        let r = app.player.repeat;
        let glyph = if r == crate::store::Repeat::One { icons::REPEAT_ONCE } else { icons::REPEAT };
        if IconButton::new(glyph, app.repeat_name()).size(radius * 0.9).color(if r == crate::store::Repeat::Off { SOFT } else { accent }).at(ui, c + vec2(spread * 1.9, 0.0)).clicked() {
            app.cycle_repeat();
        }
    }
}

/// The line that shows where the song is. Returns after seeking, if it was dragged.
pub fn seek_line(app: &mut App, ui: &mut Ui, r: Rect, color: Color32) {
    let now = app.player.now();
    if now.duration_ms == 0 {
        let live = app.player.track().is_some_and(|t| t.source == Source::Radio);
        if live {
            text(ui, r.center(), Align2::CENTER_CENTER, t("Live", "Élő adás"), bold(12.0), SOFT, r.width());
        }
        return;
    }
    let id = ui.id().with(("seeking", app.player.track().map(|t| &t.id)));
    let held: Option<f32> = ui.data(|d| d.get_temp(id));
    let at = held.unwrap_or(now.position_ms as f32 / now.duration_ms as f32);
    let (new, res) = slider(ui, r, t("Position", "Pozíció"), at, color, 5000.0 / now.duration_ms as f32);
    if let Some(v) = new {
        if res.dragged() {
            ui.data_mut(|d| d.insert_temp(id, v));
        } else {
            app.player.seek((v * now.duration_ms as f32) as u64);
        }
    }
    if res.drag_stopped()
        && let Some(v) = held
    {
        app.player.seek((v * now.duration_ms as f32) as u64);
        ui.data_mut(|d| d.remove::<f32>(id));
    }
    let shown = held.map_or(now.position_ms, |v| (v * now.duration_ms as f32) as u64);
    text(ui, pos2(r.left() - 10.0, r.center().y), Align2::RIGHT_CENTER, &clock(shown), body(12.0), SOFT, 60.0);
    text(ui, pos2(r.right() + 10.0, r.center().y), Align2::LEFT_CENTER, &clock(now.duration_ms), body(12.0), SOFT, 60.0);
    if now.playing {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(160));
    }
}

pub fn player_bar(app: &mut App, ui: &mut Ui, r: Rect) {
    let Some(track) = app.player.track().cloned() else { return };
    app.fonts.cover(&ui.ctx().clone(), &format!("{}{}", track.title, track.artist));
    let art = track.art.as_ref();
    shadow(ui, r, 26, 34, Color32::from_black_alpha(140));
    ui.painter().rect_filled(r, 26, night(0.90));
    light::mist(app, ui, r, 26, art, 0.32);
    light::wash(ui, r, 26.0, app.mood.left.alpha(0.25), night(0.62));
    glass(ui, r, 26, Color32::TRANSPARENT);
    let y = r.center().y;
    let accent = app.mood.accent.c32();
    let compact = r.width() < 1030.0;
    let change = 1.0 - super::motion::song(ui);
    let disc = Rect::from_center_size(pos2(r.left() + 40.0, y + change * 6.0), vec2(56.0, 56.0)).shrink(3.0 * change);
    let id = art.and_then(|a| app.covers.get(ui.ctx(), a, 56.0));
    let mid = r.center().x - if compact { 15.0 } else { 0.0 };
    let long = app.player.now().duration_ms >= 3_600_000;
    let half = ((r.width() - if compact { 682.0 } else { 832.0 }) * 0.5).clamp(72.0, 260.0)
        - if long { 21.0 } else { 0.0 };
    let title = app.player.station_title.as_deref().unwrap_or(&track.title);
    let from_spotify = track.source == Source::Spotify && !app.demo;
    let credit = if track.artist.is_empty() { "Spotify".to_owned() } else { format!("{} · Spotify", track.artist) };
    let under = if app.player.station_title.is_some() { &track.title } else if from_spotify { &credit } else { &track.artist };
    let x = disc.right() + 14.0 + 8.0 * change;
    let side = (mid - half - x - if long { 125.0 } else { 104.0 }).clamp(76.0, 270.0);
    let w = side.min(text_width(ui, title, bold(15.0)).max(text_width(ui, under, body(13.0))) + 4.0);
    let hit = Rect::from_min_max(disc.min, pos2(x + w, disc.bottom()));
    let whole = ui.interact(hit, ui.id().with("listening room"), Sense::click());
    let open = t("Now playing", "Most szól");
    named(&whole, WidgetType::Button, &format!("{open} · {title}"));
    picture(ui, disc, 13.0, id, icons::MUSIC_NOTES);
    if whole.hovered() {
        ui.painter().rect_filled(disc, 13, night(0.45));
        ui.painter().text(disc.center(), Align2::CENTER_CENTER, icons::ARROWS_OUT, icon(20.0), TEXT);
    }
    text(ui, pos2(x, y - 10.0), Align2::LEFT_CENTER, title, bold(15.0), TEXT, side);
    text(ui, pos2(x, y + 10.0), Align2::LEFT_CENTER, under, body(13.0), SOFT, side);
    focus_ring(ui, &whole, 12);
    if from_spotify { whole.context_menu(|ui| super::lists::spotify_link(&track, ui)); }
    if whole.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(open).clicked() {
        if app.page == Page::Lyrics { app.go_back(); } else if app.settings.player == 0 && !app.has_words(&track) { room::open(app, true); }
        else { app.go(Page::Lyrics); }
    }
    like(app, ui, &track, pos2(x + w + 23.0, y));
    let live = app.player.now().duration_ms == 0;
    transport(app, ui, pos2(mid, y - if live && track.source != Source::Radio { 0.0 } else { 11.0 }), 18.0, 42.0, true);
    let seek = Rect::from_center_size(pos2(mid, y + 22.0), vec2(half * 2.0, 4.0));
    if track.source == Source::Local && let Some(waveform) = app.waveform.as_ref().filter(|w| !w.is_empty()) {
        let n = (seek.width() / 3.0) as usize;
        for i in 0..n {
            let at = (i as f32 + 0.5) / n as f32;
            let h = waveform[i * waveform.len() / n] as f32 / 255.0 * 20.0;
            ui.painter().rect_filled(Rect::from_center_size(seek.left_center() + vec2(at * seek.width(), 0.0), vec2(1.5, h)), 1, white(0.26));
        }
    }
    seek_line(app, ui, seek, accent);
    // The rest, from the right.
    let mut x = r.right() - 28.0;
    let dx = if compact { 32.0 } else { 36.0 };
    if IconButton::new(icons::ARROWS_OUT, t("Full screen (F)", "Teljes képernyő (F)")).size(18.0).at(ui, pos2(x, y)).clicked() {
        super::set_stage(app, true);
    }
    x -= dx;
    let vol = Rect::from_min_max(pos2(x - if compact { 55.0 } else { 86.0 }, y - 2.0), pos2(x - 2.0, y + 2.0));
    let level = if app.player.muted { 0.0 } else { app.player.volume };
    let (new, _) = slider(ui, vol, t("Volume", "Hangerő"), level, TEXT, 0.05);
    if let Some(v) = new {
        app.player.set_volume(v);
        app.save();
    }
    x = vol.left() - 20.0;
    let glyph = if level == 0.0 { icons::SPEAKER_X } else if level < 0.4 { icons::SPEAKER_LOW } else { icons::SPEAKER_HIGH };
    let speaker = IconButton::new(glyph, if app.player.muted { t("Unmute (M)", "Hang be (M)") } else { t("Mute (M)", "Némítás (M)") }).size(18.0).at(ui, pos2(x, y));
    if speaker.clicked() {
        app.player.toggle_mute();
    }
    let turn = ui.input(|i| i.smooth_scroll_delta.y);
    if turn != 0.0 && ui.rect_contains_pointer(Rect::from_min_max(pos2(speaker.rect.left(), r.top()), pos2(vol.right() + 8.0, r.bottom()))) {
        let v = app.player.volume + turn / 900.0;
        app.player.set_volume(v);
        app.save();
    }
    x -= dx;
    let sleeping = app.sleep_at.is_some() || app.sleep_after.is_some();
    let on = |b: bool| if b { accent } else { SOFT };
    if IconButton::new(icons::QUEUE, t("Up next", "Következik")).size(18.0).color(on(app.page == Page::Queue)).at(ui, pos2(x, y)).clicked() {
        if app.page == Page::Queue { app.go_back() } else { app.go(Page::Queue) }
    }
    x -= dx;
    if IconButton::new(icons::MICROPHONE_STAGE, t("Lyrics (L)", "Dalszöveg (L)")).size(18.0).color(on(app.page == Page::Lyrics)).at(ui, pos2(x, y)).clicked() {
        room::toggle(app)
    }
    {
        for (glyph, name, pop, lit) in [
            (icons::SLIDERS_HORIZONTAL, t("Equalizer", "Hangszínszabályzó"), Popup::Equalizer, app.settings.eq_on),
            (icons::MOON, t("Sleep timer", "Elalvási időzítő"), Popup::Sleep, sleeping),
        ] {
            x -= dx;
            let b = IconButton::new(glyph, name).size(18.0).color(on(lit || app.popup == Some(pop))).at(ui, pos2(x, y));
            ui.data_mut(|d| d.insert_temp(egui::Id::new(("popup at", pop as u8)), b.rect.center()));
            if b.clicked() {
                app.popup = if app.popup == Some(pop) { None } else { Some(pop) };
            }
        }
        x -= dx;
        if IconButton::new(icons::PICTURE_IN_PICTURE, t("Mini player", "Mini lejátszó")).size(18.0).at(ui, pos2(x, y)).clicked() {
            app.mini = true;
            app.popup = None;
            app.ask(Ask::Mini(true));
        }
    }
}

pub fn mini(app: &mut App, ui: &mut Ui, all: Rect) {
    let Some(track) = app.player.track().cloned() else {
        app.mini = false;
        return app.ask(Ask::Mini(false));
    };
    light::mist(app, ui, all, 0, track.art.as_ref(), 0.34);
    light::wash(ui, all, 0.0, night(0.35), night(0.74));
    let side = (all.height() - 28.0).min(108.0);
    let pic = Rect::from_center_size(pos2(all.left() + 14.0 + side * 0.5, all.center().y), vec2(side, side));
    halo(ui, pic, 14.0, 28, app.mood.accent.alpha(0.30));
    let id = track.art.as_ref().and_then(|a| app.covers.get(ui.ctx(), a, pic.width()));
    picture(ui, pic, 14.0, id, icons::MUSIC_NOTES);
    let x = pic.right() + 16.0;
    let w = all.right() - x - 48.0;
    let title = app.player.station_title.clone().unwrap_or_else(|| track.title.clone());
    app.fonts.cover(ui.ctx(), &title);
    text(ui, pos2(x, all.top() + 26.0), Align2::LEFT_CENTER, &title, bold(15.0), TEXT, w);
    text(ui, pos2(x, all.top() + 46.0), Align2::LEFT_CENTER, &track.artist, body(13.0), SOFT, w);
    if IconButton::new(icons::ARROWS_OUT, t("Back to the full window (Esc)", "Vissza a teljes ablakhoz (Esc)")).size(17.0).at(ui, pos2(all.right() - 24.0, all.top() + 26.0)).clicked() {
        app.mini = false;
        app.ask(Ask::Mini(false));
    }
    let mid = (x + all.right() - 14.0) / 2.0;
    transport(app, ui, pos2(mid, all.center().y + 14.0), 16.0, 42.0, true);
    seek_line(app, ui, Rect::from_center_size(pos2(mid, all.bottom() - 16.0), vec2(all.right() - x - 100.0, 4.0)), app.mood.accent.c32());
}
