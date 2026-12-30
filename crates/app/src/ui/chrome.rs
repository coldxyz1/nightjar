//! The parts that stay: sidebar, search line, player bar, and the small always-on-top player.

use super::widgets::*;
use crate::app::{App, Page, Popup};
use crate::icons;
use crate::lang::t;
use crate::shell::Ask;
use crate::theme::*;
use egui::{Align2, Color32, CursorIcon, Rect, Sense, Ui, WidgetType, pos2, vec2};
use nj_core::{Collection, Source};

pub fn sidebar(app: &mut App, ui: &mut Ui, r: Rect) {
    glass(ui, r, 20, night(0.42));
    let wide = app.settings.sidebar;
    let accent = app.mood.accent.c32();
    let mut y = r.top() + 16.0;
    // The name, and a way to fold the bar.
    let logo = Rect::from_min_size(pos2(r.left() + if wide { 16.0 } else { 17.0 }, y), vec2(30.0, 30.0));
    let id = logo_texture(ui);
    picture(ui, logo, 15.0, Some(id), "");
    if wide {
        text(ui, pos2(logo.right() + 10.0, logo.center().y), Align2::LEFT_CENTER, "Nightjar", bold(17.0), TEXT, 120.0);
        if IconButton::new(icons::SIDEBAR_SIMPLE, t("Narrow sidebar", "Keskeny oldalsáv")).size(18.0).at(ui, pos2(r.right() - 26.0, logo.center().y)).clicked() {
            app.settings.sidebar = false;
            app.save();
        }
    } else {
        let res = ui.interact(logo.expand(6.0), ui.id().with("unfold"), Sense::click()).on_hover_text(t("Wide sidebar", "Széles oldalsáv")).on_hover_cursor(CursorIcon::PointingHand);
        named(&res, WidgetType::Button, t("Wide sidebar", "Széles oldalsáv"));
        if res.clicked() {
            app.settings.sidebar = true;
            app.save();
        }
    }
    y = logo.bottom() + 18.0;
    let items = [
        (Page::Home, icons::HOUSE, t("Home", "Kezdőlap")),
        (Page::Liked, icons::HEART, t("Liked songs", "Kedvelt számok")),
        (Page::Files, icons::FOLDER, t("On this computer", "Ezen a gépen")),
        (Page::Audius, icons::GLOBE_SIMPLE, "Audius"),
        (Page::Radio, icons::RADIO, t("Radio", "Rádió")),
    ];
    for (page, glyph, name) in items {
        if nav(ui, Rect::from_min_size(pos2(r.left() + 8.0, y), vec2(r.width() - 16.0, 38.0)), glyph, name, app.page == page, wide, accent) {
            app.go(page);
        }
        y += 40.0;
    }
    y += 8.0;
    ui.painter().line_segment([pos2(r.left() + 18.0, y), pos2(r.right() - 18.0, y)], egui::Stroke::new(1.0f32, white(0.09)));
    y += 10.0;
    let foot = Rect::from_min_size(pos2(r.left() + 8.0, r.bottom() - 48.0), vec2(r.width() - 16.0, 38.0));
    let list = Rect::from_min_max(pos2(r.left(), y), pos2(r.right(), foot.top() - 6.0));
    library(app, ui, list, wide);
    if nav(ui, foot, icons::GEAR, t("Settings", "Beállítások"), app.page == Page::Settings, wide, accent) {
        app.go(Page::Settings);
    }
}

fn nav(ui: &mut Ui, r: Rect, glyph: &str, name: &str, on: bool, wide: bool, accent: Color32) -> bool {
    let res = ui.interact(r, ui.id().with(("nav", name)), Sense::click());
    named(&res, WidgetType::Button, name);
    if on {
        ui.painter().rect_filled(r, 12, white(0.10));
    } else if res.hovered() {
        ui.painter().rect_filled(r, 12, white(0.055));
    }
    let color = if on { accent } else { SOFT };
    let x = if wide { r.left() + 21.0 } else { r.center().x };
    ui.painter().text(pos2(x, r.center().y), Align2::CENTER_CENTER, glyph, icon(20.0), color);
    if wide {
        text(ui, pos2(r.left() + 42.0, r.center().y), Align2::LEFT_CENTER, name, if on { bold(14.0) } else { body(14.0) }, if on { TEXT } else { SOFT }, r.width() - 50.0);
    }
    focus_ring(ui, &res, 12);
    let res = res.on_hover_cursor(CursorIcon::PointingHand);
    if wide { res.clicked() } else { res.on_hover_text(name).clicked() }
}

fn library(app: &mut App, ui: &mut Ui, area: Rect, wide: bool) {
    let mut entries: Vec<Collection> = app.spotify.playlists.ready().cloned().unwrap_or_default();
    entries.extend(app.spotify.albums.ready().into_iter().flatten().cloned());
    if entries.is_empty() {
        entries = app.local_albums();
    }
    let accent = app.mood.accent.c32();
    let playing_from = app.player.from.clone();
    let playing = app.player.now().playing;
    if entries.is_empty() {
        if wide && app.spotify.client.is_none() {
            paragraph(ui, pos2(area.left() + 18.0, area.top() + 6.0), t("Your playlists and albums show up here.", "Itt jelennek meg a lejátszási listáid és az albumaid."), body(13.0), FAINT, area.width() - 36.0);
            if pill(ui, pos2(area.left() + 18.0, area.top() + 54.0), t("Connect Spotify", "Spotify csatlakoztatása"), None, 34.0).clicked() {
                app.go(Page::Settings);
            }
        }
        return;
    }
    let mut open = None;
    child(ui, area, "library", |ui| {
        let row = if wide { 52.0 } else { 56.0 };
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, row, entries.len(), |ui, range| {
            for c in &entries[range] {
                let (r, res) = ui.allocate_exact_size(vec2(area.width(), row), Sense::click());
                named(&res, WidgetType::Button, &c.title);
                let r = r.shrink2(vec2(8.0, 1.0));
                let on = matches!(&app.page, Page::Open(o) if o.id == c.id);
                if on || res.hovered() {
                    ui.painter().rect_filled(r, 12, white(if on { 0.10 } else { 0.055 }));
                }
                let pic = Rect::from_center_size(pos2(if wide { r.left() + 27.0 } else { r.center().x }, r.center().y), vec2(40.0, 40.0));
                let id = c.art.as_ref().and_then(|a| app.covers.get(ui.ctx(), a, 40.0));
                picture(ui, pic, 8.0, id, icons::MUSIC_NOTES);
                if wide {
                    let here = playing_from.as_deref() == Some(&c.id);
                    let w = r.right() - pic.right() - if here { 40.0 } else { 20.0 };
                    text(ui, pos2(pic.right() + 11.0, r.center().y - 8.5), Align2::LEFT_CENTER, &c.title, bold(13.5), if here { accent } else { TEXT }, w);
                    text(ui, pos2(pic.right() + 11.0, r.center().y + 9.0), Align2::LEFT_CENTER, &super::lists::about(c), body(12.0), FAINT, w);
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
                        app.play_collection(c);
                        ui.close();
                    }
                });
            }
        });
    });
    if let Some(c) = open {
        app.go(Page::Open(c));
    }
}

fn logo_texture(ui: &Ui) -> egui::TextureId {
    let id = egui::Id::new("logo");
    if let Some(t) = ui.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return t.id();
    }
    let image = egui::ColorImage::from_rgba_unmultiplied([64, 64], &crate::logo::draw(64));
    let t = ui.ctx().load_texture("logo", image, egui::TextureOptions::LINEAR);
    let tid = t.id();
    ui.data_mut(|d| d.insert_temp(id, t));
    tid
}

pub fn top_bar(app: &mut App, ui: &mut Ui, r: Rect) {
    let y = r.top() + 33.0;
    let back = IconButton::new(icons::CARET_LEFT, t("Back", "Vissza")).color(if app.back.is_empty() { white(0.22) } else { SOFT }).at(ui, pos2(r.left() + 18.0, y));
    if back.clicked() {
        app.go_back();
    }
    let fwd = IconButton::new(icons::CARET_RIGHT, t("Forward", "Előre")).color(if app.forward.is_empty() { white(0.22) } else { SOFT }).at(ui, pos2(r.left() + 52.0, y));
    if fwd.clicked() {
        app.go_forward();
    }
    let w = (r.width() - 130.0).min(480.0);
    let field = Rect::from_min_size(pos2(r.left() + 84.0, y - 20.0), vec2(w, 40.0));
    let id = ui.id().with("search");
    let focused = ui.memory(|m| m.has_focus(id));
    ui.painter().rect_filled(field, 20, white(if focused { 0.13 } else { 0.075 }));
    if focused {
        ui.painter().rect_stroke(field, 20, egui::Stroke::new(1.5f32, white(0.35)), egui::StrokeKind::Inside);
    }
    ui.painter().text(pos2(field.left() + 20.0, y), Align2::CENTER_CENTER, icons::MAGNIFYING_GLASS, icon(17.0), SOFT);
    let hint = t("Search songs, artists, stations", "Számok, előadók, rádiók keresése");
    let before = app.search.text.clone();
    let inner = Rect::from_min_max(pos2(field.left() + 38.0, y - 10.0), pos2(field.right() - 64.0, y + 11.0));
    let res = child(ui, inner, "search line", |ui| {
        ui.add(egui::TextEdit::singleline(&mut app.search.text).id(id).frame(egui::Frame::NONE).margin(0.0).desired_width(inner.width()).font(body(14.5)).hint_text(egui::RichText::new(hint).color(FAINT)))
    });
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
            text(ui, pos2(field.right() - 16.0, y), Align2::RIGHT_CENTER, "Ctrl K", body(12.0), FAINT, 60.0);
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
        ui.painter().circle_filled(c, 17.0, app.mood.accent.c32());
        ui.painter().text(c, Align2::CENTER_CENTER, first, bold(15.0), INK);
        focus_ring(ui, &res, 18);
        if res.on_hover_text(name).on_hover_cursor(CursorIcon::PointingHand).clicked() {
            app.go(Page::Settings);
        }
    }
}

/// Play or pause: the one round, filled button.
pub fn play_button(app: &mut App, ui: &mut Ui, c: egui::Pos2, radius: f32) {
    let now = app.player.now();
    let name = if now.playing { t("Pause", "Szünet") } else { t("Play", "Lejátszás") };
    let res = ui.interact(Rect::from_center_size(c, vec2(radius * 2.0, radius * 2.0)), ui.id().with("play"), Sense::click());
    named(&res, WidgetType::Button, name);
    let grow = if res.is_pointer_button_down_on() { -1.5 } else if res.hovered() { 1.5 } else { 0.0 };
    ui.painter().circle_filled(c, radius + grow, app.mood.accent.c32());
    if now.loading {
        spinner(ui, c, radius * 0.45, INK);
    } else {
        let glyph = if now.playing { icons::fill::PAUSE } else { icons::fill::PLAY };
        ui.painter().text(c, Align2::CENTER_CENTER, glyph, icon_fill(radius * 0.95), INK);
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
    let id = ui.id().with("seeking");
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
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(1000 - (now.position_ms % 1000).min(980)));
    }
}

pub fn player_bar(app: &mut App, ui: &mut Ui, r: Rect) {
    let Some(track) = app.player.track().cloned() else { return };
    app.fonts.cover(&ui.ctx().clone(), &format!("{}{}", track.title, track.artist));
    ui.interact(r, ui.id().with("bar"), Sense::click_and_drag());
    shadow(ui, r, 38, 34, Color32::from_black_alpha(120));
    ui.painter().rect_filled(r, 38, Color32::from_rgb(27, 28, 47));
    glass(ui, r, 38, app.mood.accent.alpha(0.05));
    let y = r.center().y;
    let accent = app.mood.accent.c32();
    // The song.
    let disc = Rect::from_center_size(pos2(r.left() + 38.0, y), vec2(56.0, 56.0));
    let id = track.art.as_ref().and_then(|a| app.covers.get(ui.ctx(), a, 56.0));
    picture(ui, disc, 28.0, id, icons::MUSIC_NOTES);
    let mid = r.center().x.max(r.left() + 400.0).min(r.right() - 380.0);
    let half = ((r.width() - 560.0) / 2.0).clamp(120.0, 230.0);
    let side = (mid - half - 60.0 - disc.right() - 54.0).max(60.0);
    let title = app.player.station_title.clone().unwrap_or_else(|| track.title.clone());
    let under = if app.player.station_title.is_some() { &track.title } else { &track.artist };
    text(ui, pos2(disc.right() + 14.0, y - 9.5), Align2::LEFT_CENTER, &title, bold(14.5), TEXT, side);
    text(ui, pos2(disc.right() + 14.0, y + 10.0), Align2::LEFT_CENTER, under, body(12.5), SOFT, side);
    let whole = ui.interact(Rect::from_min_max(disc.min, pos2(disc.right() + 14.0 + side, disc.bottom())), ui.id().with("to lyrics"), Sense::click());
    named(&whole, WidgetType::Button, t("Show the lyrics", "Dalszöveg mutatása"));
    focus_ring(ui, &whole, 28);
    if whole.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        if app.page == Page::Lyrics { app.go_back() } else { app.go(Page::Lyrics) }
    }
    let liked = app.is_liked(&track);
    let heart = IconButton::new(if liked { icons::fill::HEART } else { icons::HEART }, if liked { t("Unlike", "Kedvelés visszavonása") } else { t("Like", "Kedvelés") });
    let heart = if liked { heart.fill().color(accent) } else { heart };
    if heart.size(18.0).at(ui, pos2(disc.right() + 14.0 + side + 20.0, y)).clicked() {
        app.toggle_like(&track);
    }
    // The controls.
    transport(app, ui, pos2(mid, y - 11.0), 18.0, 42.0, true);
    seek_line(app, ui, Rect::from_center_size(pos2(mid, y + 23.0), vec2(half * 2.0 - 40.0, 4.0)), accent);
    // The rest, from the right.
    let mut x = r.right() - 34.0;
    if IconButton::new(icons::ARROWS_OUT, t("Full screen (F)", "Teljes képernyő (F)")).size(18.0).at(ui, pos2(x, y)).clicked() {
        super::set_stage(app, true);
    }
    x -= 34.0;
    let vol = Rect::from_min_max(pos2(x - 78.0, y - 2.0), pos2(x - 2.0, y + 2.0));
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
    x -= 38.0;
    let sleeping = app.sleep_at.is_some() || app.sleep_after.is_some();
    let lots = r.width() > 880.0;
    let on = |b: bool| if b { accent } else { SOFT };
    if IconButton::new(icons::QUEUE, t("Up next", "Következik")).size(18.0).color(on(app.page == Page::Queue)).at(ui, pos2(x, y)).clicked() {
        if app.page == Page::Queue { app.go_back() } else { app.go(Page::Queue) }
    }
    x -= 34.0;
    if IconButton::new(icons::MICROPHONE_STAGE, t("Lyrics (L)", "Dalszöveg (L)")).size(18.0).color(on(app.page == Page::Lyrics)).at(ui, pos2(x, y)).clicked() {
        if app.page == Page::Lyrics { app.go_back() } else { app.go(Page::Lyrics) }
    }
    if lots {
        for (glyph, name, pop, lit) in [
            (icons::SLIDERS_HORIZONTAL, t("Equalizer", "Hangszínszabályzó"), Popup::Equalizer, app.settings.eq_on),
            (icons::MOON, t("Sleep timer", "Elalvási időzítő"), Popup::Sleep, sleeping),
        ] {
            x -= 34.0;
            let b = IconButton::new(glyph, name).size(18.0).color(on(lit || app.popup == Some(pop))).at(ui, pos2(x, y));
            ui.data_mut(|d| d.insert_temp(egui::Id::new(("popup at", pop as u8)), b.rect.center()));
            if b.clicked() {
                app.popup = if app.popup == Some(pop) { None } else { Some(pop) };
            }
        }
        x -= 34.0;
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
    let pic = Rect::from_min_size(all.min + vec2(14.0, 14.0), vec2(all.height() - 28.0, all.height() - 28.0));
    let id = track.art.as_ref().and_then(|a| app.covers.get(ui.ctx(), a, pic.width()));
    picture(ui, pic, pic.width() / 2.0, id, icons::MUSIC_NOTES);
    let x = pic.right() + 16.0;
    let w = all.right() - x - 48.0;
    let title = app.player.station_title.clone().unwrap_or_else(|| track.title.clone());
    text(ui, pos2(x, all.top() + 26.0), Align2::LEFT_CENTER, &title, bold(15.0), TEXT, w);
    text(ui, pos2(x, all.top() + 46.0), Align2::LEFT_CENTER, &track.artist, body(13.0), SOFT, w);
    if IconButton::new(icons::ARROWS_OUT, t("Back to the full window (Esc)", "Vissza a teljes ablakhoz (Esc)")).size(17.0).at(ui, pos2(all.right() - 24.0, all.top() + 26.0)).clicked() {
        app.mini = false;
        app.ask(Ask::Mini(false));
    }
    let mid = (x + all.right() - 14.0) / 2.0;
    transport(app, ui, pos2(mid, all.top() + 80.0), 16.0, 42.0, true);
    seek_line(app, ui, Rect::from_center_size(pos2(mid, all.bottom() - 16.0), vec2(all.right() - x - 100.0, 4.0)), app.mood.accent.c32());
}
