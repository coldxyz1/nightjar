//! What opens over the page: equalizer, sleep timer, and Ctrl+K.

use super::pages::{matches, plain};
use super::widgets::*;
use crate::app::{App, Page, Popup};
use crate::icons;
use crate::lang::t;
use crate::theme::*;
use egui::{Align2, Color32, CursorIcon, Key, Modifiers, Rect, Sense, Ui, WidgetInfo, WidgetType, pos2, vec2};
use nj_core::{Collection, Source, Track};
use std::time::{Duration, Instant};

pub fn draw(app: &mut App, ui: &mut Ui, bar: Rect, all: Rect) {
    let Some(p) = app.popup else { return };
    match p {
        Popup::Find => find(app, ui, all),
        Popup::Equalizer => over(app, ui, bar, vec2(472.0, 318.0), equalizer),
        Popup::Sleep => over(app, ui, bar, vec2(264.0, 292.0), sleep),
    }
}

/// A panel above the button that opened it. A press anywhere else closes it.
fn over(app: &mut App, ui: &mut Ui, bar: Rect, size: egui::Vec2, add: impl FnOnce(&mut App, &mut Ui, Rect)) {
    let at = app.popup.and_then(|p| ui.data(|d| d.get_temp::<egui::Pos2>(egui::Id::new(("popup at", p as u8))))).unwrap_or(bar.center());
    let x = (at.x - size.x / 2.0).clamp(bar.left(), bar.right() - size.x);
    let r = Rect::from_min_size(pos2(x, bar.top() - size.y - 12.0), size);
    ui.interact(r, ui.id().with("popup"), Sense::click_and_drag());
    panel(ui, r);
    let pressed = ui.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten());
    if pressed.is_some_and(|p| !r.contains(p) && !bar.contains(p)) {
        app.popup = None;
        return;
    }
    add(app, ui, r);
}

fn panel(ui: &Ui, r: Rect) {
    shadow(ui, r, 22, 44, Color32::from_black_alpha(150));
    ui.painter().rect_filled(r, 22, Color32::from_rgb(31, 33, 54));
    glass(ui, r, 22, Color32::TRANSPARENT);
}

const PRESETS: [(&str, &str, [f32; 10]); 7] = [
    ("Flat", "Semleges", [0.0; 10]),
    ("Bass", "Basszus", [6.0, 5.5, 4.0, 2.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("Voice", "Ének", [-3.0, -2.0, -1.0, 0.5, 2.5, 4.0, 4.0, 2.5, 0.5, 0.0]),
    ("Bright", "Fényes", [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 2.5, 4.0, 5.0, 5.5]),
    ("Night", "Éjszaka", [-4.0, -3.0, -1.0, 0.5, 1.5, 2.0, 1.5, 0.0, -1.5, -3.0]),
    ("Rock", "Rock", [4.5, 3.5, 2.0, 0.0, -1.0, -0.5, 1.5, 3.0, 4.0, 4.0]),
    ("Small speakers", "Kis hangszóró", [-6.0, 1.0, 4.5, 3.5, 1.5, 0.0, 1.0, 2.0, 2.0, 1.0]),
];

fn equalizer(app: &mut App, ui: &mut Ui, r: Rect) {
    let accent = app.mood.accent.c32();
    text(ui, r.min + vec2(24.0, 32.0), Align2::LEFT_CENTER, t("Equalizer", "Hangszínszabályzó"), bold(17.0), TEXT, 200.0);
    let mut changed = false;
    if switch(ui, pos2(r.right() - 46.0, r.top() + 32.0), t("Equalizer", "Hangszínszabályzó"), app.settings.eq_on, accent) {
        app.settings.eq_on = !app.settings.eq_on;
        changed = true;
    }
    let mut x = r.left() + 24.0;
    let mut y = r.top() + 58.0;
    for (en, hu, gains) in PRESETS {
        let name = t(en, hu);
        let w = text_width(ui, name, bold(13.0)) + 27.0;
        if x + w > r.right() - 20.0 {
            x = r.left() + 24.0;
            y += 36.0;
        }
        let on = app.settings.eq_on && app.settings.eq == gains;
        if pill(ui, pos2(x, y), name, on.then_some(accent), 30.0).clicked() {
            app.settings.eq = gains;
            app.settings.eq_on = true;
            changed = true;
        }
        x += w + 6.0;
    }
    // The curve, with a handle for each band.
    let plot = Rect::from_min_max(pos2(r.left() + 40.0, r.top() + 142.0), pos2(r.right() - 40.0, r.bottom() - 58.0));
    let live = app.settings.eq_on;
    let color = if live { accent } else { FAINT };
    ui.painter().line_segment([plot.left_center() - vec2(14.0, 0.0), plot.right_center() + vec2(14.0, 0.0)], egui::Stroke::new(1.0f32, white(0.12)));
    let place = |i: usize, g: f32| pos2(egui::lerp(plot.left()..=plot.right(), i as f32 / 9.0), plot.center().y - g / 12.0 * plot.height() / 2.0);
    let points: Vec<(egui::Pos2, Color32)> = (0..=90)
        .map(|k| {
            let u = k as f32 / 10.0;
            let i = (u as usize).min(8);
            let f = u - i as f32;
            let f = f * f * (3.0 - 2.0 * f);
            let g = app.settings.eq[i] * (1.0 - f) + app.settings.eq[i + 1] * f;
            (pos2(egui::lerp(plot.left()..=plot.right(), u / 9.0), place(0, g).y), color.gamma_multiply(0.28))
        })
        .collect();
    super::hero::hills(ui, &points, plot.bottom() + 6.0, Color32::TRANSPARENT);
    ui.painter().add(egui::Shape::line(points.iter().map(|p| p.0).collect(), egui::Stroke::new(2.0f32, color)));
    for i in 0..10 {
        let hz = nj_engine::EQ_BANDS[i];
        let label = if hz >= 1000.0 { format!("{}k", hz / 1000.0) } else { format!("{hz}") };
        let c = place(i, app.settings.eq[i]);
        let col = Rect::from_center_size(pos2(c.x, plot.center().y), vec2(34.0, plot.height() + 24.0));
        let res = ui.interact(col, ui.id().with(("band", i)), Sense::click_and_drag());
        let name = format!("{label} Hz");
        res.widget_info(|| WidgetInfo::slider(true, app.settings.eq[i] as f64, &name));
        if (res.dragged() || res.clicked())
            && let Some(p) = res.interact_pointer_pos()
        {
            let g = ((plot.center().y - p.y) / (plot.height() / 2.0) * 12.0).clamp(-12.0, 12.0);
            app.settings.eq[i] = if g.abs() < 0.6 { 0.0 } else { (g * 2.0).round() / 2.0 };
            app.settings.eq_on = true;
            changed = true;
        }
        if res.has_focus() {
            ui.memory_mut(|m| m.set_focus_lock_filter(res.id, egui::EventFilter { vertical_arrows: true, ..Default::default() }));
            let d = ui.input(|k| k.num_presses(Key::ArrowUp) as f32 - k.num_presses(Key::ArrowDown) as f32);
            if d != 0.0 {
                app.settings.eq[i] = (app.settings.eq[i] + d).clamp(-12.0, 12.0);
                app.settings.eq_on = true;
                changed = true;
            }
        }
        let hot = res.hovered() || res.dragged() || res.has_focus();
        ui.painter().circle_filled(c, if hot { 7.5 } else { 5.5 }, if hot { Color32::WHITE } else { color });
        if hot {
            text(ui, c - vec2(0.0, 18.0), Align2::CENTER_CENTER, &format!("{:+.1} dB", app.settings.eq[i]), bold(11.5), TEXT, 60.0);
        }
        text(ui, pos2(c.x, plot.bottom() + 20.0), Align2::CENTER_CENTER, &label, body(11.0), FAINT, 40.0);
        res.on_hover_cursor(CursorIcon::PointingHand);
    }
    let note = t("Works on your files, Audius and radio. Spotify plays through its own player.", "A saját fájlokra, az Audiusra és a rádióra hat. A Spotify a saját lejátszóján szól.");
    text(ui, pos2(r.center().x, r.bottom() - 18.0), Align2::CENTER_CENTER, note, body(11.5), FAINT, r.width() - 30.0);
    if changed {
        app.player.set_eq(app.settings.eq_on, app.settings.eq);
        app.save();
    }
}

fn sleep(app: &mut App, ui: &mut Ui, r: Rect) {
    let accent = app.mood.accent.c32();
    text(ui, r.min + vec2(22.0, 30.0), Align2::LEFT_CENTER, t("Sleep timer", "Elalvási időzítő"), bold(17.0), TEXT, 200.0);
    let left = app.sleep_at.map(|a| a.saturating_duration_since(Instant::now()).as_secs().div_ceil(60));
    let status = match (left, &app.sleep_after) {
        (Some(m), _) => t(format!("Pauses in {m} min"), format!("{m} perc múlva megáll")),
        (None, Some(_)) => t("Pauses after this song", "Megáll a szám végén").into(),
        _ => t("Pauses the music for you", "Megállítja helyetted a zenét").into(),
    };
    text(ui, r.min + vec2(22.0, 53.0), Align2::LEFT_CENTER, &status, body(13.0), SOFT, 220.0);
    let mut y = r.top() + 74.0;
    let mut row = |app: &mut App, ui: &mut Ui, name: &str, on: bool| -> bool {
        let line = Rect::from_min_size(pos2(r.left() + 10.0, y), vec2(r.width() - 20.0, 34.0));
        y += 34.0;
        let res = ui.interact(line, ui.id().with(("sleep", name)), Sense::click());
        named(&res, WidgetType::Button, name);
        if res.hovered() {
            ui.painter().rect_filled(line, 10, white(0.07));
        }
        text(ui, line.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, name, body(14.0), if on { accent } else { TEXT }, 200.0);
        if on {
            ui.painter().text(line.right_center() - vec2(16.0, 0.0), Align2::CENTER_CENTER, icons::CHECK, icon(15.0), accent);
        }
        focus_ring(ui, &res, 10);
        let hit = res.on_hover_cursor(CursorIcon::PointingHand).clicked();
        if hit {
            app.popup = None;
        }
        hit
    };
    for m in [15u64, 30, 60] {
        if row(app, ui, &t(format!("In {m} minutes"), format!("{m} perc múlva")), left == Some(m)) {
            app.sleep_at = Some(Instant::now() + Duration::from_secs(m * 60));
            app.sleep_after = None;
        }
    }
    let on = app.sleep_after.is_some();
    if row(app, ui, t("After this song", "A szám végén"), on) {
        app.sleep_at = None;
        app.sleep_after = app.player.track().map(|t| t.id.clone());
    }
    if row(app, ui, t("Off", "Ki"), left.is_none() && !on) {
        app.sleep_at = None;
        app.sleep_after = None;
    }
}

enum Hit {
    Song(Track),
    List(Collection),
    Go(Page, &'static str, &'static str),
    Everywhere,
}

/// Type a few letters, press Enter, and it plays.
fn find(app: &mut App, ui: &mut Ui, all: Rect) {
    let veil = ui.interact(all, ui.id().with("veil"), Sense::click());
    ui.painter().rect_filled(all, 0, night(0.55));
    if veil.clicked() {
        app.popup = None;
        return;
    }
    let q = plain(&app.find);
    let mut hits: Vec<Hit> = Vec::new();
    let pages = [
        (Page::Home, icons::HOUSE, t("Home", "Kezdőlap")),
        (Page::Liked, icons::HEART, t("Liked songs", "Kedvelt számok")),
        (Page::Files, icons::FOLDER, t("On this computer", "Ezen a gépen")),
        (Page::Audius, icons::GLOBE_SIMPLE, "Audius"),
        (Page::Radio, icons::RADIO, t("Radio", "Rádió")),
        (Page::Queue, icons::QUEUE, t("Up next", "Következik")),
        (Page::Lyrics, icons::MICROPHONE_STAGE, t("Lyrics", "Dalszöveg")),
        (Page::Settings, icons::GEAR, t("Settings", "Beállítások")),
    ];
    if q.is_empty() {
        hits.extend(app.settings.recent.iter().take(5).cloned().map(Hit::Song));
        hits.extend(pages.into_iter().take(3).map(|(p, i, n)| Hit::Go(p, i, n)));
    } else {
        let mut lists: Vec<Collection> = app.spotify.playlists.ready().into_iter().flatten().cloned().collect();
        lists.extend(app.spotify.albums.ready().into_iter().flatten().cloned());
        lists.extend(app.local_albums());
        hits.extend(lists.into_iter().filter(|c| plain(&c.title).contains(&q)).take(3).map(Hit::List));
        let mut seen = std::collections::HashSet::new();
        let songs = app.files.iter().chain(&app.spotify.liked).chain(&app.settings.recent).chain(app.audius.ready().into_iter().flatten());
        for t in songs.filter(|t| matches(t, &q)) {
            if hits.len() < 7 && seen.insert((plain(&t.title), plain(&t.artist))) {
                hits.push(Hit::Song(t.clone()));
            }
        }
        hits.extend(pages.into_iter().filter(|p| plain(p.2).contains(&q)).take(2).map(|(p, i, n)| Hit::Go(p, i, n)));
        hits.push(Hit::Everywhere);
    }
    let w = (all.width() - 80.0).min(600.0);
    let h = 70.0 + hits.len() as f32 * 54.0 + 12.0;
    let r = Rect::from_min_size(pos2(all.center().x - w / 2.0, all.top() + (all.height() * 0.13).max(40.0)), vec2(w, h));
    ui.interact(r, ui.id().with("find panel"), Sense::click());
    panel(ui, r);
    ui.painter().text(pos2(r.left() + 32.0, r.top() + 34.0), Align2::CENTER_CENTER, icons::MAGNIFYING_GLASS, icon(20.0), SOFT);
    let (up, down, enter) = ui.input_mut(|i| (i.consume_key(Modifiers::NONE, Key::ArrowUp), i.consume_key(Modifiers::NONE, Key::ArrowDown), i.key_pressed(Key::Enter)));
    let inner = Rect::from_min_max(pos2(r.left() + 56.0, r.top() + 22.0), pos2(r.right() - 24.0, r.top() + 50.0));
    let before = app.find.clone();
    let res = child(ui, inner, "find", |ui| {
        ui.add(egui::TextEdit::singleline(&mut app.find).frame(egui::Frame::NONE).margin(0.0).desired_width(inner.width()).font(body(18.0)).hint_text(egui::RichText::new(t("Play or go to…", "Lejátszás vagy ugrás…")).color(FAINT)))
    });
    if app.focus_search {
        app.focus_search = false;
        res.request_focus();
    }
    if app.find != before {
        app.find_at = 0;
    }
    ui.painter().line_segment([pos2(r.left() + 18.0, r.top() + 64.0), pos2(r.right() - 18.0, r.top() + 64.0)], egui::Stroke::new(1.0f32, white(0.09)));
    let n = hits.len();
    if n > 0 {
        app.find_at = (app.find_at.min(n - 1) + n + down as usize - up as usize) % n;
    }
    let accent = app.mood.accent.c32();
    let mut chosen = (enter && n > 0).then_some(app.find_at);
    for (i, hit) in hits.iter().enumerate() {
        let line = Rect::from_min_size(pos2(r.left() + 10.0, r.top() + 70.0 + i as f32 * 54.0), vec2(w - 20.0, 52.0));
        let res = ui.interact(line, ui.id().with(("hit", i)), Sense::click());
        if res.hovered() && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
            app.find_at = i;
        }
        let on = app.find_at == i;
        if on {
            ui.painter().rect_filled(line, 14, white(0.09));
        }
        let pic = Rect::from_center_size(pos2(line.left() + 30.0, line.center().y), vec2(38.0, 38.0));
        let (name, under, art, glyph): (String, String, Option<nj_core::Art>, &str) = match hit {
            Hit::Song(s) => {
                let place = match s.source {
                    Source::Local => t("on this computer", "ezen a gépen"),
                    Source::Spotify => "Spotify",
                    Source::Audius => "Audius",
                    Source::Radio => t("radio", "rádió"),
                };
                (s.title.clone(), if s.artist.is_empty() { place.into() } else { format!("{}, {place}", s.artist) }, s.art.clone(), icons::MUSIC_NOTES)
            }
            Hit::List(c) => (c.title.clone(), super::lists::about(c), c.art.clone(), icons::PLAYLIST),
            Hit::Go(_, g, n) => (n.to_string(), String::new(), None, g),
            Hit::Everywhere => (t(format!("Search everywhere for “{}”", app.find.trim()), format!("„{}” keresése mindenhol", app.find.trim())), String::new(), None, icons::MAGNIFYING_GLASS),
        };
        app.fonts.cover(&ui.ctx().clone(), &name);
        named(&res, WidgetType::Button, &name);
        if art.is_some() {
            let id = art.as_ref().and_then(|a| app.covers.get(ui.ctx(), a, 38.0));
            picture(ui, pic, 8.0, id, glyph);
        } else {
            ui.painter().text(pic.center(), Align2::CENTER_CENTER, glyph, icon(19.0), if on { accent } else { SOFT });
        }
        let x = line.left() + 62.0;
        let dy = if under.is_empty() { 0.0 } else { 9.0 };
        text(ui, pos2(x, line.center().y - dy), Align2::LEFT_CENTER, &name, bold(14.5), TEXT, w - 120.0);
        if !under.is_empty() {
            text(ui, pos2(x, line.center().y + 10.0), Align2::LEFT_CENTER, &under, body(12.5), FAINT, w - 120.0);
        }
        if res.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            chosen = Some(i);
        }
    }
    let Some(hit) = chosen.map(|i| hits.swap_remove(i)) else { return };
    app.popup = None;
    match hit {
        Hit::Song(s) => app.play(vec![s], 0, None),
        Hit::List(c) => app.go(Page::Open(c)),
        Hit::Go(p, ..) => app.go(p),
        Hit::Everywhere => {
            app.search.text = app.find.trim().into();
            app.search.typed = Some(Instant::now());
            app.go(Page::Search);
        }
    }
}
