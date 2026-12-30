//! What opens over the page: equalizer, sleep timer, and Ctrl+K.

use super::pages::{matches, plain};
use super::{light, widgets::*};
use crate::app::{App, Page, Popup};
use crate::icons;
use crate::lang::t;
use crate::theme::*;
use egui::{Align2, Color32, CursorIcon, Key, Modifiers, Rect, Sense, Ui, WidgetInfo, WidgetType, pos2, vec2};
use nj_core::{Collection, Source, Track};
use std::time::{Duration, Instant};

pub fn draw(app: &mut App, ui: &mut Ui, bar: Rect, all: Rect) {
    let k = super::motion::change(ui, "popup", egui::Id::new(app.popup.map(|p| p as u8)), 0.19, super::motion::still(ui));
    let Some(p) = app.popup else { return };
    let at = ui.data(|d| d.get_temp::<egui::Pos2>(egui::Id::new(("popup at", p as u8)))).unwrap_or(bar.center());
    let origin = if p == Popup::Find { all.center_top() + vec2(0.0, 36.0) } else { at };
    if p == Popup::Find {
        let art = app.player.track().and_then(|t| t.art.clone());
        light::mist(app, ui, all, 0, art.as_ref(), 0.37 * k);
        ui.painter().rect_filled(all, 0, night(0.72 * k));
    }
    let scale = 0.79 + k * 0.21;
    let transform = egui::emath::TSTransform::new(origin.to_vec2() * (1.0 - scale), scale);
    ui.with_visual_transform(transform, |ui| {
        ui.multiply_opacity(0.2 + k * 0.8);
        match p {
        Popup::Find => find(app, ui, all),
        Popup::Equalizer => over(app, ui, bar, vec2(576.0, 366.0), equalizer),
        Popup::Sleep => over(app, ui, bar, vec2(304.0, 296.0), sleep),
        }
    });
}

/// A panel above the button that opened it. A press anywhere else closes it.
fn over(app: &mut App, ui: &mut Ui, bar: Rect, size: egui::Vec2, add: impl FnOnce(&mut App, &mut Ui, Rect)) {
    let at = app.popup.and_then(|p| ui.data(|d| d.get_temp::<egui::Pos2>(egui::Id::new(("popup at", p as u8))))).unwrap_or(bar.center());
    let x = (at.x - size.x / 2.0).clamp(bar.left(), bar.right() - size.x);
    let r = Rect::from_min_size(pos2(x, bar.top() - size.y - 12.0), size);
    ui.interact(r, ui.id().with("popup"), Sense::CLICK | Sense::DRAG);
    panel(ui, r);
    let pressed = ui.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten());
    if pressed.is_some_and(|p| !r.contains(p) && !bar.contains(p)) {
        app.popup = None;
        return;
    }
    child(ui, r, "popover", |ui| add(app, ui, r));
}

fn panel(ui: &Ui, r: Rect) {
    shadow(ui, r, 22, 44, Color32::from_black_alpha(150));
    ui.painter().rect_filled(r, 22, Color32::from_rgba_unmultiplied(21, 22, 46, 236));
    light::wash(ui, r, 22.0, IRIS.gamma_multiply(0.10), ICE.gamma_multiply(0.035));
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

pub(super) fn equalizer(app: &mut App, ui: &mut Ui, r: Rect) {
    let accent = app.mood.accent.c32();
    text(ui, r.min + vec2(24.0, 32.0), Align2::LEFT_CENTER, t("Equalizer", "Hangszínszabályzó"), bold(19.0), TEXT, r.width() - 112.0);
    let mut changed = false;
    if switch(ui, pos2(r.right() - 46.0, r.top() + 32.0), t("Equalizer", "Hangszínszabályzó"), app.settings.eq_on, accent) {
        app.settings.eq_on = !app.settings.eq_on;
        changed = true;
    }
    let mut x = r.left() + 24.0;
    let mut y = r.top() + 58.0;
    for (index, (en, hu, gains)) in PRESETS.into_iter().enumerate() {
        let name = t(en, hu);
        let w = text_width(ui, name, bold(13.0)) + 27.0;
        if (index == 4 && r.width() < 686.0) || x + w > r.right() - 20.0 {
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
    let plot = Rect::from_min_max(pos2(r.left() + 43.0, y + 66.0), pos2(r.right() - 43.0, r.bottom() - 72.0));
    let graph = plot.expand2(vec2(24.0, 12.0));
    ui.painter().rect_filled(graph, 14, night(0.24));
    for f in [0.0, 0.25, 0.75, 1.0] {
        let y = plot.top() + f * plot.height();
        ui.painter().line_segment([pos2(graph.left() + 8.0, y), pos2(graph.right() - 8.0, y)], egui::Stroke::new(1.0f32, white(0.06)));
    }
    if !app.settings.theme.still && app.player.now().playing && app.player.has_spectrum()
        && app.player.track().is_some_and(|t| t.source != Source::Spotify) && ui.is_rect_visible(graph) {
        let bars = app.player.spectrum();
        let stride = plot.width() / bars.len() as f32;
        for (i, level) in bars.iter().enumerate() {
            let h = level.clamp(0.0, 1.0) * plot.height();
            let x = plot.left() + i as f32 * stride;
            let bar = Rect::from_min_size(pos2(x, plot.bottom() - h), vec2(stride * 0.64, h));
            ui.painter().rect_filled(bar, 3, accent.gamma_multiply(0.14));
        }
        ui.ctx().request_repaint();
    }
    let live = app.settings.eq_on;
    let color = if live { accent } else { FAINT };
    ui.painter().line_segment([plot.left_center() - vec2(14.0, 0.0), plot.right_center() + vec2(14.0, 0.0)], egui::Stroke::new(1.0f32, white(0.12)));
    let place = |i: usize, g: f32| pos2(egui::lerp(plot.left()..=plot.right(), i as f32 / 9.0), plot.center().y - g / 12.0 * plot.height() / 2.0);
    let points: Vec<(egui::Pos2, Color32)> = (0..=90)
        .map(|k| {
            let u = k as f32 / 10.0;
            let i = (u as usize).min(8);
            let f = u - i as f32;
            let a = app.settings.eq[i];
            let b = app.settings.eq[i + 1];
            let da = (b - app.settings.eq[i.saturating_sub(1)]) * 0.5;
            let db = (app.settings.eq[(i + 2).min(9)] - a) * 0.5;
            let blend = f * f * (3.0 - 2.0 * f);
            let g = (a + (b - a) * blend + f * (1.0 - f) * ((1.0 - f) * da - f * db)).clamp(-12.0, 12.0);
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
        let name = t(format!("{hz} Hz"), format!("{hz} Hz"));
        res.widget_info(|| WidgetInfo::slider(true, app.settings.eq[i] as f64, &name));
        if (res.dragged() || res.clicked())
            && let Some(p) = res.interact_pointer_pos()
        {
            let g = ((plot.center().y - p.y) / (plot.height() / 2.0) * 12.0).clamp(-12.0, 12.0);
            app.settings.eq[i] = if g.abs() < 0.6 { 0.0 } else { (g * 2.0).round() / 2.0 };
            app.settings.eq_on = true;
            changed = true;
        }
        if res.double_clicked() {
            app.settings.eq[i] = 0.0;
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
        halo(ui, Rect::from_center_size(c, vec2(12.0, 12.0)), 6.0, 12, color.gamma_multiply(0.42));
        ui.painter().circle_filled(c, if hot { 7.0 } else { 5.0 }, if hot { Color32::WHITE } else { color });
        ui.painter().circle_stroke(c, 5.0, egui::Stroke::new(1.0f32, TEXT));
        focus_ring(ui, &res, 8);
        let gain = app.settings.eq[i];
        let value = if gain == 0.0 { "0".to_owned() } else { format!("{gain:+.1}") };
        text(ui, pos2(c.x, plot.top() - 21.0), Align2::CENTER_CENTER, &value, bold(12.0), if hot { TEXT } else { SOFT }, 42.0);
        text(ui, pos2(c.x, plot.bottom() + 26.0), Align2::CENTER_CENTER, &label, body(12.0), SOFT, 40.0);
        res.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(t(format!("{hz} Hz  ·  {gain:+.1} dB"), format!("{hz} Hz  ·  {gain:+.1} dB")));
    }
    let note = t("Works on your files, Audius and radio. Spotify plays through its own player.", "A saját fájlokra, az Audiusra és a rádióra hat. A Spotify a saját lejátszóján szól.");
    text(ui, pos2(r.center().x, r.bottom() - 18.0), Align2::CENTER_CENTER, note, body(12.0), FAINT, r.width() - 30.0);
    if changed {
        app.player.set_eq(app.settings.eq_on, app.settings.eq);
        app.save();
    }
}

fn sleep(app: &mut App, ui: &mut Ui, r: Rect) {
    let accent = app.mood.accent.c32();
    let c = r.min + vec2(36.0, 39.0);
    halo(ui, Rect::from_center_size(c, vec2(28.0, 28.0)), 14.0, 24, IRIS.gamma_multiply(0.46));
    ui.painter().text(c, Align2::CENTER_CENTER, icons::MOON, icon(28.0), IRIS);
    text(ui, r.min + vec2(66.0, 28.0), Align2::LEFT_CENTER, t("Sleep timer", "Elalvási időzítő"), bold(18.0), TEXT, 214.0);
    let left = app.sleep_at.map(|a| a.saturating_duration_since(Instant::now()).as_secs().div_ceil(60));
    let status = match (left, &app.sleep_after) {
        (Some(m), _) => t(format!("Pauses in {m} min"), format!("{m} perc múlva megáll")),
        (None, Some(_)) => t("Pauses after this song", "Megáll a szám végén").into(),
        _ => t("Pauses the music for you", "Megállítja helyetted a zenét").into(),
    };
    text(ui, r.min + vec2(66.0, 51.0), Align2::LEFT_CENTER, &status, body(13.0), SOFT, 220.0);
    let mut y = r.top() + 80.0;
    let mut row = |app: &mut App, ui: &mut Ui, name: &str, on: bool| -> bool {
        let line = Rect::from_min_size(pos2(r.left() + 10.0, y), vec2(r.width() - 20.0, 38.0));
        y += 40.0;
        let res = ui.interact(line, ui.id().with(("sleep", name)), Sense::click());
        named(&res, WidgetType::Button, name);
        if res.hovered() || on {
            glass(ui, line, 10, accent.gamma_multiply(if res.hovered() { 0.16 } else { 0.075 }));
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
    app.fonts.cover(ui.ctx(), "↑↓");
    let veil = ui.interact(all, ui.id().with("veil"), Sense::CLICK);
    if veil.clicked() {
        app.focus_search = false;
        app.popup = None;
        return;
    }
    let q = plain(&app.find);
    let mut hits: Vec<Hit> = Vec::new();
    let pages = [
        (Page::Home, icons::HOUSE, t("Home", "Kezdőlap")),
        (Page::Liked, icons::HEART, t("Liked songs", "Kedvelt számok")),
        (Page::Files, icons::FOLDER, t("On this computer", "Ezen a gépen")),
        (Page::Audius, icons::GLOBE_SIMPLE, t("Audius", "Audius")),
        (Page::Radio, icons::RADIO, t("Radio", "Rádió")),
        (Page::Queue, icons::QUEUE, t("Up next", "Következik")),
        (Page::Lyrics, icons::MICROPHONE_STAGE, t("Lyrics", "Dalszöveg")),
        (Page::Settings, icons::GEAR, t("Settings", "Beállítások")),
        (Page::Year(super::year::latest(app)), icons::MOON, t("Nightbook", "Évkönyv")),
    ];
    let others = app.others_on();
    let pages = pages.into_iter().filter(|(p, ..)| others || !matches!(p, Page::Audius | Page::Radio));
    if q.is_empty() {
        hits.extend(app.settings.recent.iter().take(5).cloned().map(Hit::Song));
        hits.extend(pages.into_iter().take(3).map(|(p, i, n)| Hit::Go(p, i, n)));
    } else {
        let lists = app.spotify.playlists.ready().into_iter().flatten().chain(app.spotify.albums.ready().into_iter().flatten());
        hits.extend(lists.filter(|c| plain(&c.title).contains(&q)).take(3).cloned().map(Hit::List));
        let local = super::lists::album_index(app, ui);
        for &i in local.iter() {
            if hits.len() == 3 { break; }
            if plain(&app.files[i].album).contains(&q) {
                hits.push(Hit::List(super::lists::album_at(app, i)));
            }
        }
        let mut seen = std::collections::HashSet::new();
        let songs = app.files.iter().chain(&app.settings.liked).chain(&app.spotify.liked)
            .chain(&app.settings.recent).chain(app.audius.ready().into_iter().flatten())
            .chain(app.radio.ready().into_iter().flatten());
        for t in songs.filter(|t| matches(t, &q)) {
            if hits.len() == 7 { break; }
            if hits.len() < 7 && seen.insert((plain(&t.title), plain(&t.artist))) {
                hits.push(Hit::Song(t.clone()));
            }
        }
        hits.extend(pages.into_iter().filter(|p| plain(p.2).contains(&q)).take(2).map(|(p, i, n)| Hit::Go(p, i, n)));
        hits.push(Hit::Everywhere);
    }
    let w = (all.width() - 64.0).min(596.0);
    let row_h = if all.height() < 680.0 { 46.0 } else { 54.0 };
    let max = ((all.height() - 148.0) / row_h).floor().max(2.0) as usize;
    if hits.len() > max {
        let last = hits.pop().unwrap();
        hits.truncate(max - 1);
        hits.push(last);
    }
    let h = 114.0 + hits.len() as f32 * row_h;
    let top = ((all.height() - h) * 0.36).clamp(12.0, all.height() * 0.17);
    let r = Rect::from_min_size(pos2(all.center().x - w / 2.0, all.top() + top), vec2(w, h));
    ui.interact(r, ui.id().with("find panel"), Sense::CLICK | Sense::DRAG);
    halo(ui, r, 22.0, 70, IRIS.gamma_multiply(0.15));
    panel(ui, r);
    let field = Rect::from_min_max(r.min + vec2(12.0, 12.0), pos2(r.right() - 12.0, r.top() + 58.0));
    glass(ui, field, 14, night(0.42));
    ui.painter().text(pos2(r.left() + 36.0, r.top() + 35.0), Align2::CENTER_CENTER, icons::MAGNIFYING_GLASS, icon(20.0), SOFT);
    if IconButton::new(icons::X, t("Close", "Bezárás")).size(16.0).at(ui, field.right_center() - vec2(22.0, 0.0)).clicked() {
        app.popup = None;
        app.focus_search = false;
        return;
    }
    let (up, down, enter) = ui.input_mut(|i| (i.consume_key(Modifiers::NONE, Key::ArrowUp), i.consume_key(Modifiers::NONE, Key::ArrowDown), i.key_pressed(Key::Enter)));
    let inner = Rect::from_min_max(pos2(r.left() + 56.0, r.top() + 22.0), pos2(r.right() - 60.0, r.top() + 50.0));
    let before = app.find.clone();
    let res = child(ui, inner, "find", |ui| {
        ui.add(egui::TextEdit::singleline(&mut app.find).frame(egui::Frame::NONE).margin(0.0).desired_width(inner.width()).font(body(18.0)).hint_text(egui::RichText::new(t("Play or go to…", "Lejátszás vagy ugrás…")).color(FAINT)))
    });
    field_ring(ui, field, 14, &res, t("Quick play", "Gyorsindítás"));
    if app.focus_search {
        app.focus_search = false;
        res.request_focus();
    }
    if app.find != before {
        app.find_at = 0;
    }
    let foot = r.bottom() - 23.0;
    keycap(ui, pos2(r.left() + 42.0, foot), t("↑ ↓", "↑ ↓"));
    text(ui, pos2(r.left() + 70.0, foot), Align2::LEFT_CENTER, t("Select", "Kiválasztás"), body(12.0), SOFT, 108.0);
    keycap(ui, pos2(r.left() + 198.0, foot), t("Enter", "Enter"));
    text(ui, pos2(r.left() + 234.0, foot), Align2::LEFT_CENTER, t("Play or open", "Lejátszás vagy megnyitás"), body(12.0), SOFT, 200.0);
    keycap(ui, pos2(r.right() - 90.0, foot), t("Esc", "Esc"));
    text(ui, pos2(r.right() - 60.0, foot), Align2::LEFT_CENTER, t("Close", "Bezárás"), body(12.0), SOFT, 55.0);
    let n = hits.len();
    if n > 0 {
        app.find_at = (app.find_at.min(n - 1) + n + down as usize - up as usize) % n;
    }
    let accent = app.mood.accent.c32();
    let mut chosen = (enter && n > 0).then_some(app.find_at);
    for (i, hit) in hits.iter().enumerate() {
        let line = Rect::from_min_size(pos2(r.left() + 10.0, r.top() + 66.0 + i as f32 * row_h), vec2(w - 20.0, row_h - 2.0));
        let res = ui.interact(line, ui.id().with(("hit", i)), Sense::click());
        if res.hovered() && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
            app.find_at = i;
        }
        let on = app.find_at == i;
        if on || res.hovered() {
            light::wash(ui, line, 13.0, accent.gamma_multiply(0.18), white(0.06));
            ui.painter().text(line.right_center() - vec2(22.0, 0.0), Align2::CENTER_CENTER, icons::CARET_RIGHT, icon(17.0), TEXT);
        }
        focus_ring(ui, &res, 13);
        let pic = Rect::from_center_size(pos2(line.left() + 30.0, line.center().y), vec2(38.0, 38.0));
        let (name, under, art, glyph): (String, String, Option<nj_core::Art>, &str) = match hit {
            Hit::Song(s) => {
                let place = match s.source {
                    Source::Local => t("on this computer", "ezen a gépen"),
                    Source::Spotify => t("Spotify", "Spotify"),
                    Source::Audius => t("Audius", "Audius"),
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
        Hit::Go(Page::Lyrics, ..) => super::room::open(app, false),
        Hit::Go(p, ..) => app.go(p),
        Hit::Everywhere => {
            app.search.text = app.find.trim().into();
            app.search.typed = Some(Instant::now());
            app.go(Page::Search);
        }
    }
}
