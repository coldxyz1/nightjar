//! Rows of songs, and shelves of covers.

use super::{light, widgets::*};
use crate::app::{App, Page};
use crate::icons;
use crate::lang::{songs, t};
use crate::theme::*;
use egui::{Align2, CursorIcon, Rect, Sense, Ui, WidgetType, pos2, vec2};
use nj_core::{Collection, CollectionKind, Source, Track};

pub fn about(c: &Collection) -> String {
    match (c.kind, c.count) {
        (CollectionKind::Playlist, Some(n)) => songs(n as usize),
        (CollectionKind::Playlist, None) if c.subtitle.is_empty() => t("Playlist", "Lejátszási lista").into(),
        (CollectionKind::Artist, _) if c.subtitle.is_empty() => t("Artist", "Előadó").into(),
        _ => c.subtitle.clone(),
    }
}

pub const ROW: f32 = 54.0;

pub struct Rows<'a> {
    pub tracks: &'a [Track],
    pub from: Option<String>,
    pub numbers: bool,
    pub covers: bool,
}

pub fn head(ui: &mut Ui, s: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::hover());
    text(ui, pos2(r.left() + 4.0, r.bottom() - 23.0), Align2::LEFT_CENTER, s, bold(20.0), TEXT, r.width());
}

/// Songs, one below the other. Only the ones in view are made, however long the list is.
pub fn rows(app: &mut App, ui: &mut Ui, list: Rows) {
    let from = list.from.clone();
    if let Some(i) = table(app, ui, list.tracks.len(), list.numbers, list.covers, |_, i| list.tracks[i].clone()) {
        app.play(list.tracks.to_vec(), i, from);
    }
}

/// A large library stays in place. Clone a row only when it's visible, or
/// materialize the whole selection when the user explicitly starts a queue.
pub fn table(
    app: &mut App, ui: &mut Ui, len: usize, numbers: bool, covers: bool,
    get: impl Fn(&App, usize) -> Track,
) -> Option<usize> {
    let width = ui.available_width();
    let (area, _) = ui.allocate_exact_size(vec2(width, ROW * len as f32), Sense::hover());
    let first = ((ui.clip_rect().top() - area.top()) / ROW).floor().max(0.0) as usize;
    let last = (((ui.clip_rect().bottom() - area.top()) / ROW).ceil().max(0.0) as usize).min(len);
    let mut play = None;
    let mut heart = None;
    for i in first..last {
        let r = Rect::from_min_size(area.min + vec2(0.0, ROW * i as f32), vec2(width, ROW));
        let track = get(app, i);
        if row(app, ui, r, &track, i, numbers, covers, &mut heart) { play = Some(i); }
    }
    // A like may change the indices of every subsequent row.
    if let Some(track) = heart { app.toggle_like(&track); }
    play
}

#[allow(clippy::too_many_arguments)]
fn row(app: &mut App, ui: &mut Ui, r: Rect, track: &Track, i: usize, numbers: bool, covers: bool, heart: &mut Option<Track>) -> bool {
    app.fonts.cover(&ui.ctx().clone(), &format!("{}{}{}", track.title, track.artist, track.album));
    let accent = app.mood.accent.c32();
    let current = app.player.track().is_some_and(|t| t.id == track.id && t.source == track.source);
    let res = ui.interact(r, ui.id().with(("row", i, &track.id)), Sense::click());
    named(&res, WidgetType::Button, &format!("{} – {}", track.title, track.artist));
    let hot = ui.rect_contains_pointer(r) || res.has_focus();
    let (hover, down) = super::motion::feedback(ui, &res);
    let tile = r.shrink2(vec2(down, 1.0 + down));
    if current {
        light::wash(ui, tile, 12.0, accent.gamma_multiply(0.15 + hover * 0.07), accent.gamma_multiply(0.08));
        ui.painter().rect_stroke(tile, 12, egui::Stroke::new(1.0f32, accent.gamma_multiply(0.24)), egui::StrokeKind::Inside);
    } else {
        let base = if super::motion::plain(ui) { egui::Color32::from_rgb(28, 31, 57) } else { night(0.18) };
        ui.painter().rect_filled(tile, 12, base.lerp_to_gamma(if super::motion::plain(ui) { egui::Color32::from_rgb(59, 62, 88) } else { accent.gamma_multiply(0.15) }, hover));
    }
    let y = r.center().y;
    let mut x = r.left() + 12.0;
    if numbers {
        let c = pos2(x + 10.0, y);
        if current {
            playing_mark(ui, c, accent, app.player.now().playing);
        } else if hot {
            ui.painter().text(c, Align2::CENTER_CENTER, icons::fill::PLAY, icon_fill(14.0), TEXT);
        } else {
            text(ui, c, Align2::CENTER_CENTER, &(i + 1).to_string(), body(13.0), FAINT, 40.0);
        }
        x += 34.0;
    }
    if covers {
        let pic = Rect::from_min_size(pos2(x, y - 20.0), vec2(40.0, 40.0));
        let id = track.art.as_ref().and_then(|a| app.covers.get(ui.ctx(), a, 42.0));
        picture(ui, pic, 8.0, id, if track.source == Source::Radio { icons::RADIO } else { icons::MUSIC_NOTES });
        if !numbers && (current || hot) {
            ui.painter().rect_filled(pic, 8, night(0.55));
            if current {
                playing_mark(ui, pic.center(), accent, app.player.now().playing);
            } else {
                ui.painter().text(pic.center(), Align2::CENTER_CENTER, icons::fill::PLAY, icon_fill(16.0), TEXT);
            }
        }
        x += 54.0;
    }
    let right = r.right() - 14.0;
    let wide = r.width() > 560.0;
    let col = if wide { x + (right - 150.0 - x) * 0.58 } else { right - 90.0 };
    text(ui, pos2(x, y - 9.0), Align2::LEFT_CENTER, &track.title, bold(14.5), if current { accent } else { TEXT }, col - x - 16.0);
    text(ui, pos2(x, y + 10.0), Align2::LEFT_CENTER, &track.artist, body(13.0), SOFT, col - x - 16.0);
    if wide {
        text(ui, pos2(col, y), Align2::LEFT_CENTER, &track.album, body(13.0), FAINT, right - 100.0 - col);
    }
    if track.duration_ms > 0 {
        text(ui, pos2(right, y), Align2::RIGHT_CENTER, &clock(track.duration_ms), body(13.0), FAINT, 60.0);
    }
    let liked = app.is_liked(track);
    if r.width() > 420.0 {
        let b = if liked { IconButton::new(icons::fill::HEART, t("Unlike", "Kedvelés visszavonása")).fill().color(ROSE) } else { IconButton::new(icons::HEART, t("Like", "Kedvelés")) };
        let clicked = child(ui, r, ("heart", &track.id, i), |ui| b.size(17.0).at(ui, pos2(right - 66.0, y)).clicked());
        if clicked {
            *heart = Some(track.clone());
        }
    }
    focus_ring(ui, &res, 12);
    let res = res.on_hover_cursor(CursorIcon::PointingHand);
    queue_menu(app, track, &res);
    res.clicked()
}

pub fn queue_menu(app: &mut App, track: &Track, res: &egui::Response) {
    res.context_menu(|ui| {
        if ui.button(t("Play next", "Lejátszás következőként")).clicked() {
            app.player.add(track.clone(), true);
            app.say(t("Playing next.", "Ez következik."), false);
            app.changed();
            ui.close();
        }
        if ui.button(t("Add to the queue", "Hozzáadás a sorhoz")).clicked() {
            app.player.add(track.clone(), false);
            app.say(t("Added to the queue.", "Hozzáadva a sorhoz."), false);
            app.changed();
            ui.close();
        }
        spotify_link(track, ui);
    });
}

/// The way back to a song on Spotify, which its rules ask for.
pub fn spotify_link(track: &Track, ui: &mut Ui) {
    if let Some(url) = nj_sources::spotify::link(&track.media).filter(|_| track.source == Source::Spotify)
        && ui.button(t("Open in Spotify", "Megnyitás a Spotify-on")).clicked()
    {
        crate::app::open(&url);
        ui.close();
    }
}

/// Keep one index per album instead of copying every title and path on every frame.
/// Scans replace the whole file vector. The old allocation is still alive when
/// the worker builds its replacement, so a rescan changes this key.
pub fn album_index(app: &App, ui: &Ui) -> std::sync::Arc<Vec<usize>> {
    let key = egui::Id::new("local album index");
    let source = (app.files.as_ptr() as usize, app.files.len());
    type Index = ((usize, usize), std::sync::Arc<Vec<usize>>);
    if let Some((old, rows)) = ui.data(|d| d.get_temp::<Index>(key)) && old == source { return rows; }
    let mut seen = std::collections::HashSet::new();
    let mut rows = Vec::new();
    for (i, t) in app.files.iter().enumerate() {
        let folder = std::path::Path::new(&t.media).parent();
        if !t.album.is_empty() && seen.insert((folder, t.album.as_str())) { rows.push(i); }
    }
    let rows = std::sync::Arc::new(rows);
    ui.data_mut(|d| d.insert_temp(key, (source, rows.clone())));
    rows
}

pub fn album_at(app: &App, i: usize) -> Collection {
    let t = &app.files[i];
    Collection {
        id: crate::app::local_album_id(t), source: Source::Local, kind: CollectionKind::Album,
        title: t.album.clone(), subtitle: t.artist.clone(), art: t.art.clone(), count: None, listable: true,
    }
}

pub fn shelf(app: &mut App, ui: &mut Ui, salt: &str, items: &[Collection]) {
    shelf_by(app, ui, salt, items.len(), |_, i| items[i].clone());
}

pub fn shelf_columns(w: f32) -> usize {
    ((w + 12.0) / 176.0).round().clamp(3.0, 12.0) as usize
}

/// Covers side by side. Scrolls sideways with Shift and the wheel, or by dragging.
pub fn shelf_by(app: &mut App, ui: &mut Ui, salt: &str, count: usize, get: impl Fn(&App, usize) -> Collection) {
    let w = ui.available_width();
    let gap = 12.0;
    let n = shelf_columns(w);
    let size = (w + gap) / n as f32 - gap;
    let h = size + 51.0;
    let (area, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    if !ui.clip_rect().intersects(area.expand(50.0)) { return; }
    let mut open = None;
    let mut play = None;
    let id = ui.id().with(("shelf offset", salt));
    let end = count.saturating_sub(n) as f32 * (size + gap);
    let mut offset = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0).clamp(0.0, end);
    if end > 0.0 {
        let left = pos2(area.right() - 55.0, area.top() - 24.0);
        let right = left + vec2(36.0, 0.0);
        child(ui, Rect::from_min_max(left - vec2(18.0, 18.0), right + vec2(18.0, 18.0)), ("arrows", salt), |ui| {
            let prev = IconButton::new(icons::CARET_LEFT, t("Previous covers", "Előző borítók")).size(16.0);
            let next = IconButton::new(icons::CARET_RIGHT, t("More covers", "További borítók")).size(16.0);
            let step = (size + gap) * (n - 1) as f32;
            if prev.color(if offset > 0.0 { TEXT } else { white(0.38) }).at(ui, left).clicked() { offset -= step; }
            if next.color(if offset < end { TEXT } else { white(0.38) }).at(ui, right).clicked() { offset += step; }
        });
    }
    let goal = id.with("destination");
    let old = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0).clamp(0.0, end);
    if (offset - old).abs() > 0.1 {
        ui.data_mut(|d| d.insert_temp(goal, offset.clamp(0.0, end)));
    }
    if let Some(target) = ui.data(|d| d.get_temp::<f32>(goal)) {
        let dt = ui.input(|i| i.stable_dt.min(0.05));
        let target = target.clamp(0.0, end);
        offset = target + (old - target) * (-22.0 * dt).exp();
        if super::motion::still(ui) || (target - offset).abs() < 0.5 {
            offset = target;
            ui.data_mut(|d| d.remove::<f32>(goal));
        } else { ui.ctx().request_repaint(); }
    }
    child(ui, area.expand2(vec2(0.0, 4.0)), ("shelf", salt), |ui| {
        ui.add_space(4.0);
        let scroller = egui::ScrollArea::horizontal().id_salt(salt)
            .horizontal_scroll_offset(offset.clamp(0.0, end))
            .auto_shrink(false)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                let (strip, _) = ui.allocate_exact_size(vec2(w + end, h), Sense::hover());
                let first = ((area.left() - strip.left()) / (size + gap)).floor().max(0.0) as usize;
                for i in first..(first + n + 1).min(count) {
                    let c = get(app, i);
                    let r = Rect::from_min_size(strip.min + vec2(i as f32 * (size + gap), 0.0), vec2(size, h));
                    let res = ui.interact(r, ui.id().with(("cover", i)), Sense::click());
                    if card(app, ui, r, &c, &res) { play = Some(c); }
                    else if res.clicked() { open = Some(c); }
                }
            });
        ui.data_mut(|d| d.insert_temp(id, scroller.state.offset.x));
    });
    if let Some(c) = play {
        app.play_collection(&c);
    } else if let Some(c) = open {
        app.go(Page::Open(c));
    }
}

pub fn grid(app: &mut App, ui: &mut Ui, items: &[Collection]) {
    let gap = 14.0;
    let w = ui.available_width();
    let n = ((w + gap) / (156.0 + gap)).floor().max(1.0);
    let size = (w + gap) / n - gap;
    let h = size + 60.0;
    let lines = items.len().div_ceil(n as usize);
    let (area, _) = ui.allocate_exact_size(vec2(w, h * lines as f32), Sense::hover());
    let clip = ui.clip_rect();
    let mut open = None;
    let mut play = None;
    for (i, c) in items.iter().enumerate() {
        let (col, line) = (i % n as usize, i / n as usize);
        let r = Rect::from_min_size(area.min + vec2(col as f32 * (size + gap), line as f32 * h), vec2(size, size + 54.0));
        if !clip.intersects(r) {
            continue;
        }
        let res = ui.interact(r, ui.id().with(("card", &c.id)), Sense::click());
        if card(app, ui, r, c, &res) {
            play = Some(c.clone());
        } else if res.clicked() {
            open = Some(c.clone());
        }
    }
    if let Some(c) = play {
        app.play_collection(&c);
    } else if let Some(c) = open {
        app.go(Page::Open(c));
    }
}

/// Draws a cover with its name. True when its play button was pressed.
fn card(app: &mut App, ui: &mut Ui, r: Rect, c: &Collection, res: &egui::Response) -> bool {
    named(res, WidgetType::Button, &c.title);
    app.fonts.cover(&ui.ctx().clone(), &c.title);
    let round = c.kind == CollectionKind::Artist;
    let hot = ui.rect_contains_pointer(r) || res.has_focus();
    let (r, lift) = super::motion::rise(ui, res, r);
    let tint = if super::motion::cover_colours(ui) {
        c.art.as_ref().and_then(|a| app.covers.mood(a)).unwrap_or(app.mood)
    } else { app.mood }.accent.c32();
    glass(ui, r, 17, night(0.29));
    light::wash(ui, r, 17.0, tint.gamma_multiply(0.11 + 0.13 * lift), white(0.02 + 0.07 * lift));
    let pic = Rect::from_min_size(r.min + vec2(7.0, 7.0), vec2(r.width() - 14.0, r.width() - 14.0));
    let id = c.art.as_ref().and_then(|a| app.covers.get(ui.ctx(), a, r.width()));
    picture(ui, pic, if round { r.width() / 2.0 } else { 11.0 }, id, icons::MUSIC_NOTES);
    let here = app.player.from.as_deref() == Some(&c.id);
    let accent = app.mood.accent.c32();
    let (align, x) = if round { (Align2::CENTER_CENTER, r.center().x) } else { (Align2::LEFT_CENTER, r.left() + 12.0) };
    text(ui, pos2(x, pic.bottom() + 19.0), align, &c.title, bold(14.0), if here { accent } else { TEXT }, r.width() - 24.0);
    text(ui, pos2(x, pic.bottom() + 38.0), align, &about(c), body(12.5), FAINT, r.width() - 24.0);
    focus_ring(ui, res, 14);
    res.clone().on_hover_cursor(CursorIcon::PointingHand);
    if round {
        return false;
    }
    let b = pic.right_bottom() - vec2(28.0, 28.0);
    let hit = ui.interact(Rect::from_center_size(b, vec2(42.0, 42.0)), res.id.with("play"), Sense::click());
    named(&hit, WidgetType::Button, t("Play", "Lejátszás"));
    if !hot && !hit.has_focus() { return false; }
    ui.painter().circle_filled(b, if hit.hovered() { 22.0 } else { 20.0 }, accent);
    ui.painter().text(b, Align2::CENTER_CENTER, icons::fill::PLAY, icon_fill(18.0), INK);
    focus_ring(ui, &hit, 21);
    hit.on_hover_cursor(CursorIcon::PointingHand).clicked()
}


/// Home pairs a personal chart with the week's independent releases. Only
/// the eight visible entries of either chart belong to the playback list.
pub fn highlights(app: &mut App, ui: &mut Ui) {
    let counts = [app.spotify.top.ready(), app.audius.ready()].map(|list| list.map_or(0, |v| v.len().min(8)));
    let both = counts.iter().all(|n| *n > 0) && ui.available_width() >= 930.0;
    let width = if both { (ui.available_width() - 14.0) * 0.5 } else { ui.available_width() };
    let height = |n: usize| 97.0 + n as f32 * ROW;
    let mut origin: Option<egui::Pos2> = None;
    for (i, n) in counts.into_iter().enumerate() {
        if n == 0 { continue; }
        let start = if let Some(p) = origin { p + vec2(width + 14.0, 0.0) } else {
            ui.add_space(20.0);
            let h = height(if both { counts[0].max(counts[1]) } else { n });
            let outer = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover()).0;
            if both { origin = Some(outer.min); }
            outer.min
        };
        let r = Rect::from_min_size(start, vec2(width, height(n)));
        if !ui.is_rect_visible(r) { continue; }
        let (songs, heading, caption, texture, source) = if i == 0 {
            (app.spotify.top.ready(), t("On repeat", "Sokat hallgatod"), t("Your top songs on Spotify", "Kedvenceid a Spotify-on"), "embers", None)
        } else {
            (app.audius.ready(), t("This week on Audius", "A héten az Audiuson"), t("Popular tracks", "Népszerű dalok"), "curtain", Some(String::from("audius")))
        };
        let Some(songs) = songs else { continue };
        let songs = songs[..n].to_vec();
        glass(ui, r, 20, night(0.43));
        let header = Rect::from_min_size(r.min, vec2(r.width(), 82.0));
        light::plate(app, ui, header, 20, texture, 0.52);
        light::wash(ui, header, 20.0, night(0.67), night(0.16));
        text(ui, r.min + vec2(22.0, 30.0), Align2::LEFT_CENTER, heading, bold(21.0), TEXT, width - 94.0);
        text(ui, r.min + vec2(22.0, 55.0), Align2::LEFT_CENTER, caption, body(13.0), SOFT, width - 94.0);
        let inner = Rect::from_min_max(r.min + vec2(8.0, 88.0), r.max - vec2(8.0, 9.0));
        child(ui, r, ("home chart", i), |ui| {
            let b = IconButton::new(icons::fill::PLAY, t("Play chart", "Lista lejátszása")).fill().color(app.mood.accent.c32());
            let center = header.right_center() - vec2(39.0, 0.0);
            ui.painter().circle_filled(center, 20.0, night(0.62));
            if b.at(ui, center).clicked() { app.play(songs.clone(), 0, source.clone()); }
            child(ui, inner, "ranked", |ui| rows(app, ui, Rows { tracks: &songs, from: source, numbers: true, covers: true }));
        });
    }
}
