//! What the middle of the window shows.

use super::lists::{Rows, grid, head, rows, shelf};
use super::widgets::*;
use super::{empty, hero, light, lists, settings};
use crate::app::{App, Load, Page};
use crate::icons;
use crate::lang::{songs, t};
use crate::theme::*;
use egui::{Align2, CursorIcon, Rect, Sense, Ui, WidgetType, pos2, vec2};
use nj_core::{Collection, CollectionKind, Source, Track};

pub fn draw(app: &mut App, ui: &mut Ui, area: Rect) {
    match app.page.clone() {
        Page::Home => scroll(ui, area, "home", |ui| home(app, ui, area)),
        Page::Liked => liked(app, ui, area),
        Page::Files => files(app, ui, area),
        Page::Audius => online(app, ui, area, Source::Audius),
        Page::Radio => online(app, ui, area, Source::Radio),
        Page::Queue => queue(app, ui, area),
        Page::Open(c) => open(app, ui, area, &c),
        Page::Search => search(app, ui, area),
        Page::Settings => settings::draw(app, ui, area),
        Page::Year(y) => super::year::draw(app, ui, area, y),
        Page::Lyrics => {
            empty(&mut app.covers, ui, area, icons::MICROPHONE_STAGE, t("Nothing is playing", "Nem szól semmi"),
                t("Start a song to see its words here.", "Indíts el egy számot a dalszöveghez."), None);
        }
    }
}

pub(super) fn scroll(ui: &mut Ui, area: Rect, salt: impl std::hash::Hash, add: impl FnOnce(&mut Ui)) {
    child(ui, area, &salt, |ui| {
        let fade = super::motion::fade_from(ui);
        let view = egui::ScrollArea::vertical().id_salt(&salt).auto_shrink(false).show(ui, |ui| {
            // Space for the scroll bar, so that it doesn't cover the lengths of the songs.
            ui.set_width(area.width() - if ui.ctx().content_rect().width() < 1050.0 { 10.0 } else { 16.0 });
            ui.spacing_mut().item_spacing.y = 0.0;
            add(ui);
            ui.add_space(12.0);
        });
        let y = view.state.offset.y;
        super::motion::fade_edges(ui, fade, area, y, view.content_size.y - area.height() - y);
    });
}

fn waiting(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 120.0), Sense::hover());
    spinner(ui, r.center() - vec2(0.0, 13.0), 12.0, IRIS);
    text(ui, r.center() + vec2(0.0, 12.0), Align2::CENTER_CENTER, t("Loading…", "Betöltés…"), body(14.0), SOFT, r.width());
}

/// Says what went wrong, with a way to try again.
fn failed(ui: &mut Ui, why: &str) -> bool {
    let h = ui.painter().layout(why.to_owned(), body(14.0), SOFT, ui.available_width() - 20.0).size().y;
    let (r, retry) = ui.allocate_exact_size(vec2(ui.available_width(), h + 74.0), Sense::hover());
    let p = paragraph(ui, pos2(r.left() + 4.0, r.top() + 12.0), why, body(14.0), SOFT, r.width() - 20.0);
    child(ui, r, retry.id, |ui| pill(ui, pos2(r.left() + 4.0, p.bottom() + 12.0), t("Try again", "Újra"), None, 34.0).clicked())
}

fn home(app: &mut App, ui: &mut Ui, area: Rect) {
    let w = ui.available_width();
    let shelf_h = (w + 12.0) / lists::shelf_columns(w) as f32 + 39.0;
    let room_for_banner = (area.height() - 238.0 - shelf_h - 5.0).max(190.0);
    let h = (area.height() * 0.34).clamp(190.0, 320.0).min(w * 0.32).min(room_for_banner);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    hero::draw(app, ui, r);
    if app.player.track().is_none() && app.others_on() {
        let (strip, _) = ui.allocate_exact_size(vec2(ui.available_width(), 96.0), Sense::hover());
        let w = (strip.width() - 12.0) / 2.0;
        for (i, glyph, name, sub, tint, page) in [
            (0, icons::RADIO, t("Radio", "Rádió"), t("Browse live stations", "Élő adások böngészése"), ICE, Page::Radio),
            (1, icons::GLOBE_SIMPLE, t("Audius", "Audius"), t("Discover independent artists", "Független előadók felfedezése"), ROSE, Page::Audius),
        ] {
            let r = Rect::from_min_size(strip.min + vec2(i as f32 * (w + 12.0), 16.0), vec2(w, 76.0));
            let res = ui.interact(r, ui.id().with(("source", i)), Sense::click());
            named(&res, WidgetType::Button, name);
            glass(ui, r, 16, night(0.26));
            light::wash(ui, r, 16.0, tint.gamma_multiply(if res.hovered() { 0.24 } else { 0.12 }), white(0.01));
            ui.painter().text(r.left_center() + vec2(34.0, 0.0), Align2::CENTER_CENTER, glyph, icon(26.0), tint);
            text(ui, r.left_center() + vec2(64.0, -10.0), Align2::LEFT_CENTER, name, bold(16.0), TEXT, w - 105.0);
            text(ui, r.left_center() + vec2(64.0, 11.0), Align2::LEFT_CENTER, sub, body(13.0), SOFT, w - 105.0);
            ui.painter().text(r.right_center() - vec2(22.0, 0.0), Align2::CENTER_CENTER, icons::CARET_RIGHT, icon(16.0), SOFT);
            focus_ring(ui, &res, 16);
            if res.on_hover_cursor(CursorIcon::PointingHand).clicked() { app.go(page); }
        }
    }
    // Songs from the last time, from every source.
    let mut recent: Vec<Track> = app.settings.recent.clone();
    if recent.len() < 6 {
        for t in app.spotify.recent.ready().into_iter().flatten() {
            if !recent.iter().any(|r| r.id == t.id) {
                recent.push(t.clone());
            }
        }
    }
    let playing = app.player.track().map(|t| t.id.clone());
    recent.retain(|t| Some(&t.id) != playing.as_ref());
    if !recent.is_empty() {
        head(ui, t("Play again", "Újra lejátszás"));
        tiles(app, ui, &recent);
    }
    if let Some(count) = app.spotify.playlists.ready().map(Vec::len).filter(|n| *n > 0) {
        head(ui, t("Your playlists", "Lejátszási listáid"));
        lists::shelf_by(app, ui, "playlists", count, |a, i| a.spotify.playlists.ready().unwrap()[i].clone());
    }
    super::year::banner(app, ui);
    if let Some(count) = app.spotify.albums.ready().map(Vec::len).filter(|n| *n > 0) {
        head(ui, t("Your albums", "Albumaid"));
        lists::shelf_by(app, ui, "albums", count, |a, i| a.spotify.albums.ready().unwrap()[i].clone());
    }
    let local = lists::album_index(app, ui);
    if !local.is_empty() {
        head(ui, t("Albums on this computer", "Albumok ezen a gépen"));
        lists::shelf_by(app, ui, "local albums", local.len(), |a, i| lists::album_at(a, local[i]));
    }
    lists::highlights(app, ui);
    let issues = [&app.spotify.playlists, &app.spotify.albums].into_iter().find_map(|s| {
        if let Load::Failed(why) = s { Some(why.clone()) } else { None }
    }).or_else(|| [&app.spotify.top, &app.spotify.recent].into_iter().find_map(|s| {
        if let Load::Failed(why) = s { Some(why.clone()) } else { None }
    }));
    if let Some(why) = issues {
        if failed(ui, &why) { app.load_spotify(); }
    } else if matches!(app.spotify.playlists, Load::Loading) || matches!(app.spotify.albums, Load::Loading)
        || matches!(app.spotify.top, Load::Loading) || matches!(app.spotify.recent, Load::Loading)
    {
        waiting(ui);
    }
    match &app.audius {
        Load::Ready(l) if l.is_empty() => message(ui, t("No songs this week.", "Ezen a héten nincs találat.")),
        Load::Ready(_) => {}
        Load::Loading => waiting(ui),
        Load::Failed(why) => {
            if failed(ui, why) {
                app.load_audius();
            }
        }
        Load::Empty => {}
    }
}

/// Wide, low buttons with a song each, in as many columns as fit.
fn tiles(app: &mut App, ui: &mut Ui, list: &[Track]) {
    let gap = 10.0;
    let w = ui.available_width();
    let cols = (w / 255.0).floor().clamp(2.0, 5.0) as usize;
    let list = &list[..list.len().min(cols * 2)];
    let (width, height) = ((w + gap) / cols as f32 - gap, 60.0);
    let lines = list.len().div_ceil(cols);
    let (area, _) = ui.allocate_exact_size(vec2(w, lines as f32 * (height + gap) - gap), Sense::hover());
    for (i, track) in list.iter().enumerate() {
        app.fonts.cover(&ui.ctx().clone(), &track.title);
        let r = Rect::from_min_size(area.min + vec2((i % cols) as f32 * (width + gap), (i / cols) as f32 * (height + gap)), vec2(width, height));
        let res = ui.interact(r, ui.id().with(("tile", i)), Sense::click());
        named(&res, WidgetType::Button, &track.title);
        if !ui.is_rect_visible(r) { continue; }
        let (r, lift) = super::motion::rise(ui, &res, r);
        let tint = if super::motion::cover_colours(ui) {
            track.art.as_ref().and_then(|a| app.covers.mood(a)).unwrap_or(app.mood)
        } else { app.mood }.accent.c32();
        glass(ui, r, 14, night(0.26));
        light::wash(ui, r, 14.0, tint.gamma_multiply(0.17 + lift * 0.11), white(0.045 + lift * 0.06));
        let pic = Rect::from_min_size(r.min + vec2(7.0, 7.0), vec2(46.0, 46.0));
        let id = track.art.as_ref().and_then(|a| app.covers.get(ui.ctx(), a, 46.0));
        picture(ui, pic, 9.0, id, if track.source == Source::Radio { icons::RADIO } else { icons::MUSIC_NOTES });
        let tw = r.right() - pic.right() - 24.0 - if res.hovered() { 26.0 } else { 0.0 };
        text(ui, pos2(pic.right() + 12.0, r.center().y - 9.0), Align2::LEFT_CENTER, &track.title, bold(14.0), TEXT, tw);
        text(ui, pos2(pic.right() + 12.0, r.center().y + 10.0), Align2::LEFT_CENTER, &track.artist, body(12.5), SOFT, tw);
        if res.hovered() {
            ui.painter().text(pos2(r.right() - 22.0, r.center().y), Align2::CENTER_CENTER, icons::fill::PLAY, icon_fill(17.0), app.mood.accent.c32());
        }
        focus_ring(ui, &res, 14);
        lists::queue_menu(app, track, &res);
        if res.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            app.play(list.to_vec(), i, None);
        }
    }
}

/// A coloured heading for each source. Play actions return the requested
/// starting index so the collection only has to be copied after activation.
fn title(app: &App, ui: &mut Ui, name: &str, under: &str, count: usize) -> Option<usize> {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 108.0), Sense::hover());
    let r = Rect::from_min_max(r.min, r.max - vec2(0.0, 10.0));
    let (glyph, color) = match app.page {
        Page::Liked => (icons::HEART, ROSE),
        Page::Radio => (icons::RADIO, ICE),
        Page::Files => (icons::FOLDER, app.mood.accent.c32()),
        Page::Queue => (icons::QUEUE, app.mood.accent.c32()),
        _ => (icons::GLOBE_SIMPLE, app.mood.accent.c32()),
    };
    glass(ui, r, 20, night(0.33));
    light::wash(ui, r, 20.0, color.gamma_multiply(0.13), white(0.0));
    let c = r.left_center() + vec2(47.0, 0.0);
    halo(ui, Rect::from_center_size(c, vec2(42.0, 42.0)), 20.0, 28, color.gamma_multiply(0.22));
    ui.painter().text(c, Align2::CENTER_CENTER, glyph, icon(32.0), color);
    let w = r.width() - if count > 0 { 324.0 } else { 108.0 };
    text(ui, r.left_center() + vec2(86.0, -11.0), Align2::LEFT_CENTER, name, bold(if w < 320.0 { 24.0 } else { 30.0 }), TEXT, w);
    text(ui, r.left_center() + vec2(86.0, 18.0), Align2::LEFT_CENTER, under, body(14.0), SOFT, w);
    if count > 0 { buttons(ui, r.right_center() - vec2(20.0 + button_width(ui), 19.0), count, app.mood.accent.c32()) }
    else { None }
}

fn button_width(ui: &Ui) -> f32 {
    text_width(ui, t("Play", "Lejátszás"), bold(13.0)) + text_width(ui, t("Shuffle", "Keverés"), bold(13.0)) + 76.4
}

fn buttons(ui: &mut Ui, at: egui::Pos2, count: usize, color: egui::Color32) -> Option<usize> {
    if count == 0 { return None; }
    let a = pill(ui, at, t("Play", "Lejátszás"), Some(color), 38.0);
    let b = pill(ui, pos2(a.rect.right() + 8.0, at.y), t("Shuffle", "Keverés"), None, 38.0);
    if a.clicked() { return Some(0); }
    if b.clicked() {
        // A separate flag is needed even if shuffle picked the first track.
        let seed = ui.input(|i| (i.time * 1000.0) as usize).wrapping_mul(7919);
        return Some(count + seed % count);
    }
    None
}

fn start(app: &mut App, tracks: Vec<Track>, index: usize, from: String) {
    if tracks.is_empty() { return; }
    if index >= tracks.len() {
        app.player.shuffle = true;
        app.save();
    }
    let i = index % tracks.len();
    app.play(tracks, i, Some(from));
}

fn filter_field(app: &mut App, ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
    let field = Rect::from_min_size(r.min + vec2(4.0, 2.0), vec2(280.0, 36.0));
    glass(ui, field, 18, night(0.36));
    ui.painter().text(pos2(field.left() + 18.0, field.center().y), Align2::CENTER_CENTER, icons::MAGNIFYING_GLASS, icon(15.0), SOFT);
    let inner = Rect::from_min_max(pos2(field.left() + 34.0, field.center().y - 9.0), pos2(field.right() - 14.0, field.center().y + 10.0));
    let res = child(ui, inner, "filter", |ui| {
        ui.add(egui::TextEdit::singleline(&mut app.filter).frame(egui::Frame::NONE).margin(0.0).desired_width(inner.width()).font(body(13.5)).hint_text(egui::RichText::new(t("Filter this list", "Szűrés ebben a listában")).color(FAINT)))
    });
    field_ring(ui, field, 18, &res, t("Filter this list", "Szűrés ebben a listában"));
}

#[derive(Clone, Copy)]
enum Library { Liked, Files, Open }

impl Library {
    fn len(self, app: &App) -> usize {
        match self {
            Self::Liked => app.settings.liked.len() + app.spotify.liked.len(),
            Self::Files => app.files.len(),
            Self::Open => app.tracks.ready().map_or(0, Vec::len),
        }
    }

    fn get(self, app: &App, i: usize) -> &Track {
        match self {
            Self::Liked => app.settings.liked.get(i).unwrap_or_else(|| &app.spotify.liked[i - app.settings.liked.len()]),
            Self::Files => &app.files[i],
            Self::Open => &app.tracks.ready().unwrap()[i],
        }
    }

    fn show(self, app: &mut App, ui: &mut Ui, from: &str, button: Option<usize>) {
        filter_field(app, ui);
        let q = plain(&app.filter);
        let n = self.len(app);
        let filtered: Option<Vec<usize>> = (!q.is_empty()).then(|| {
            (0..n).filter(|i| matches(self.get(app, *i), &q)).collect()
        });
        let count = filtered.as_ref().map_or(n, Vec::len);
        let index = |i: usize| filtered.as_ref().map_or(i, |list| list[i]);
        if count == 0 && !q.is_empty() {
            message(ui, t("No songs match this filter.", "Nincs a szűrésnek megfelelő szám."));
        }
        let play = lists::table(app, ui, count, true, true, |app, i| self.get(app, index(i)).clone());
        if let Some(i) = button {
            let l = (0..self.len(app)).map(|k| self.get(app, k).clone()).collect();
            start(app, l, i, from.to_owned());
        } else if let Some(i) = play && n == self.len(app) {
            let l = (0..count).map(|k| self.get(app, index(k)).clone()).collect();
            start(app, l, i, from.to_owned());
        }
    }
}

fn message(ui: &mut Ui, label: &str) {
    let r = ui.allocate_exact_size(vec2(ui.available_width(), 60.0), Sense::hover()).0;
    text(ui, r.center(), Align2::CENTER_CENTER, label, body(14.0), SOFT, r.width() - 20.0);
}

pub fn matches(t: &Track, plain_query: &str) -> bool {
    let all = plain(&format!("{} {} {}", t.title, t.artist, t.album));
    plain_query.split(' ').all(|w| all.contains(w))
}

/// Lower case without accents, so that "okor" finds "Ökör".
pub fn plain(s: &str) -> String {
    s.trim()
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ő' | 'ø' => 'o',
            'ú' | 'ù' | 'û' | 'ü' | 'ű' => 'u',
            'ç' | 'č' | 'ć' => 'c',
            'ñ' | 'ň' => 'n',
            'š' | 'ś' => 's',
            'ž' | 'ź' | 'ż' => 'z',
            c => c,
        })
        .collect()
}

fn liked(app: &mut App, ui: &mut Ui, area: Rect) {
    let total = app.settings.liked.len() + app.spotify.liked_total.unwrap_or(0).max(app.spotify.liked.len() as u32) as usize;
    if total == 0 && !app.spotify.liked_loading && app.spotify.liked_error.is_none() {
        empty(&mut app.covers, ui, area, icons::HEART, t("No liked songs yet", "Még nincs kedvelt szám"), t("Press the heart next to any song to keep it here.", "Nyomd meg a szívet egy szám mellett, és ide kerül."), None);
        return;
    }
    let more = app.spotify.liked_total.is_none_or(|t| (app.spotify.liked.len() as u32) < t) && app.spotify.client.is_some();
    scroll(ui, area, "liked", |ui| {
        let b = title(app, ui, t("Liked songs", "Kedvelt számok"), &songs(total), Library::Liked.len(app));
        Library::Liked.show(app, ui, "liked", b);
        if let Some(why) = app.spotify.liked_error.clone()
            && failed(ui, &why)
        {
            app.spotify.liked_total = None;
            app.more_liked();
        }
        // A filter can only look through what's loaded, so it asks for everything.
        if more {
            if ui.cursor().top() < area.bottom() + 900.0 || !app.filter.is_empty() {
                app.more_liked();
            }
            waiting(ui);
        }
    });
}

fn files(app: &mut App, ui: &mut Ui, area: Rect) {
    if app.files.is_empty() {
        if app.scanning.is_some() {
            scroll(ui, area, "files", waiting);
        } else if empty(&mut app.covers, ui, area, icons::FOLDER, t("No music found yet", "Még nem találtam zenét"), t("Choose the folders where you keep your songs.", "Válaszd ki a mappákat, ahol a zenéidet tartod."), Some((t("Add a folder", "Mappa hozzáadása"), app.mood.accent.c32()))) {
            settings::pick_folder(app);
        }
        return;
    }
    let n_files = app.files.len();
    let under = match app.scanning {
        Some(n) if n > 0 => t(format!("Looking through your folders: {n} songs so far"), format!("Mappák átnézése: eddig {n} szám")),
        _ => songs(n_files),
    };
    scroll(ui, area, "files", |ui| {
        let b = title(app, ui, t("On this computer", "Ezen a gépen"), &under, n_files);
        Library::Files.show(app, ui, "files", b);
    });
}

fn online(app: &mut App, ui: &mut Ui, area: Rect, source: Source) {
    let radio = source == Source::Radio;
    let (name, under) = if radio {
        (t("Radio", "Rádió"), t("Live stations from around the world. Some play their own ads.", "Élő adók a világ minden tájáról. Némelyik saját reklámot is ad."))
    } else {
        (t("Audius", "Audius"), t("Music from independent artists", "Független előadók zenéi"))
    };
    let list = if radio { app.radio.clone() } else { app.audius.clone() };
    scroll(ui, area, if radio { "radio" } else { "audius" }, |ui| {
        let b = title(app, ui, name, under, list.ready().filter(|_| !radio).map_or(0, Vec::len));
        if let Some(i) = b && let Some(l) = list.ready() { start(app, l.clone(), i, "audius".into()); }
        match list {
            Load::Ready(l) if l.is_empty() => message(ui, t("Nothing is available right now.", "Jelenleg nincs elérhető tartalom.")),
            Load::Ready(l) => rows(app, ui, Rows { tracks: &l, from: Some(if radio { "radio" } else { "audius" }.into()), numbers: !radio, covers: true }),
            Load::Loading | Load::Empty => waiting(ui),
            Load::Failed(why) => {
                if failed(ui, &why) {
                    if radio { app.load_radio() } else { app.load_audius() }
                }
            }
        }
    });
}

fn queue(app: &mut App, ui: &mut Ui, area: Rect) {
    let next = app.player.upcoming();
    if next.is_empty() {
        let hint = t("Right-click a song and choose “Add to the queue”.", "Kattints jobb gombbal egy számra, és válaszd a „Hozzáadás a sorhoz” lehetőséget.");
        empty(&mut app.covers, ui, area, icons::QUEUE, t("Nothing is up next", "Nincs következő szám"), hint, None);
        return;
    }
    scroll(ui, area, "queue", |ui| {
        let _ = title(app, ui, t("Up next", "Következik"), &songs(next.len()), 0);
        let w = ui.available_width();
        let (whole, _) = ui.allocate_exact_size(vec2(w, next.len() as f32 * super::lists::ROW), Sense::hover());
        let mut jump = None;
        let mut gone = None;
        let first = ((ui.clip_rect().top() - whole.top()) / lists::ROW).floor().max(0.0) as usize;
        let last = ((ui.clip_rect().bottom() - whole.top()) / lists::ROW).ceil().max(0.0) as usize;
        for i in first..last.min(next.len()) {
            let track = app.player.queue[next[i]].clone();
            app.fonts.cover(ui.ctx(), &track.title);
            let r = Rect::from_min_size(pos2(whole.left(), whole.top() + i as f32 * super::lists::ROW), vec2(w, super::lists::ROW));
            if !ui.clip_rect().intersects(r) {
                continue;
            }
            let res = ui.interact(r, ui.id().with(("next", i)), Sense::click());
            named(&res, WidgetType::Button, &track.title);
            let hot = ui.rect_contains_pointer(r);
            ui.painter().rect_filled(r.shrink2(vec2(0.0, 1.0)), 12, if hot { white(0.085) } else { night(0.19) });
            if track.duration_ms > 0 {
                text(ui, r.right_center() - vec2(62.0, 0.0), Align2::RIGHT_CENTER, &clock(track.duration_ms), body(13.0), FAINT, 55.0);
            }
            let pic = Rect::from_min_size(pos2(r.left() + 12.0, r.center().y - 21.0), vec2(42.0, 42.0));
            let id = track.art.as_ref().and_then(|a| app.covers.get(ui.ctx(), a, 42.0));
            picture(ui, pic, 8.0, id, icons::MUSIC_NOTES);
            text(ui, pos2(pic.right() + 14.0, r.center().y - 9.0), Align2::LEFT_CENTER, &track.title, bold(14.5), TEXT, w - 200.0);
            text(ui, pos2(pic.right() + 14.0, r.center().y + 10.0), Align2::LEFT_CENTER, &track.artist, body(13.0), SOFT, w - 200.0);
            focus_ring(ui, &res, 12);
            let taken = ui.push_id(i, |ui| IconButton::new(icons::X, t("Remove", "Eltávolítás")).size(15.0).at(ui, pos2(r.right() - 24.0, r.center().y)).clicked()).inner;
            if taken {
                gone = Some(i);
            } else if res.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                jump = Some(i);
            }
        }
        if let Some(i) = gone {
            app.player.drop_upcoming(i);
        } else if let Some(i) = jump {
            app.player.jump_upcoming(i);
            app.changed();
        }
    });
}

fn open(app: &mut App, ui: &mut Ui, area: Rect, c: &Collection) {
    app.fonts.cover(&ui.ctx().clone(), &c.title);
    scroll(ui, area, ("open", &c.id), |ui| {
        let h = if area.height() > 560.0 { 222.0 } else { 180.0 };
        let r = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover()).0;
        let artist = c.kind == CollectionKind::Artist;
        let side = h - 40.0;
        let pic = Rect::from_min_size(r.min + vec2(20.0, 20.0), vec2(side, side));
        let radius = if artist { side * 0.5 } else { 14.0 };
        let id = c.art.as_ref().and_then(|a| app.covers.get(ui.ctx(), a, side));
        let tint = if app.settings.theme.hue.is_some() { app.mood } else {
            c.art.as_ref().and_then(|a| app.covers.mood(a)).unwrap_or(app.mood)
        }.accent.c32();
        light::mist(app, ui, r, 22, c.art.as_ref(), 0.42);
        light::plate(app, ui, r, 22, "embers", 0.49);
        light::wash(ui, r, 22.0, night(0.37), night(0.71));
        let sky = Rect::from_min_max(pos2(r.right() - r.width() * 0.36, r.top() + 28.0), r.max - vec2(4.0, 24.0));
        light::flight(ui, sky, tint, None);
        glass(ui, r, 22, night(0.39));
        shadow(ui, pic, radius as u8, 24, egui::Color32::from_black_alpha(115));
        picture(ui, pic, radius, id, icons::MUSIC_NOTES);
        let x = pic.right() + 26.0;
        let w = r.right() - x - 24.0;
        let label = match c.kind {
            CollectionKind::Album => t("Album", "Album"),
            CollectionKind::Artist => t("Artist", "Előadó"),
            CollectionKind::Playlist => t("Playlist", "Lejátszási lista"),
        };
        let cy = r.center().y + if artist { 26.0 } else { 0.0 };
        text(ui, pos2(x, cy - 56.0), Align2::LEFT_CENTER, label, bold(13.0), tint, w);
        let size = if w > 540.0 && text_width(ui, &c.title, bold(40.0)) < w { 40.0 } else { 30.0 };
        text(ui, pos2(x, cy - 24.0), Align2::LEFT_CENTER, &c.title, bold(size), TEXT, w);
        let mut under = c.subtitle.clone();
        let n = app.tracks.ready().map(Vec::len).or(c.count.map(|n| n as usize));
        if let Some(n) = n && !artist {
            under = if under.is_empty() { songs(n) } else { format!("{under}  ·  {}", songs(n)) };
        }
        text(ui, pos2(x, cy + 10.0), Align2::LEFT_CENTER, &under, body(14.0), SOFT, w);
        ui.add_space(14.0);
        if artist {
            match app.artist_albums.clone() {
                Load::Ready(l) if l.is_empty() => message(ui, t("No albums found.", "Nem található album.")),
                Load::Ready(l) => { head(ui, t("Albums", "Albumok")); grid(app, ui, &l); }
                Load::Loading => waiting(ui),
                Load::Failed(why) => {
                    if failed(ui, &why) { app.go_back(); app.go(Page::Open(c.clone())); }
                }
                Load::Empty => message(ui, t("No albums found.", "Nem található album.")),
            }
            return;
        }
        let at = pos2(x, cy + 32.0);
        let n = Library::Open.len(app);
        if n > 0 {
            let b = buttons(ui, at, n, tint);
            Library::Open.show(app, ui, &c.id, b);
        } else {
            if c.source == Source::Spotify && pill(ui, at, t("Play", "Lejátszás"), Some(tint), 38.0).clicked() {
                app.play_whole(c);
            }
            match &app.tracks {
                Load::Loading => waiting(ui),
                Load::Failed(why) => {
                    let why = why.clone();
                    if failed(ui, &why) { app.go_back(); app.go(Page::Open(c.clone())); }
                }
                _ => message(ui, t("No songs to show.", "Nincs megjeleníthető szám.")),
            }
        }
    });
}

fn search(app: &mut App, ui: &mut Ui, area: Rect) {
    let q = plain(&app.search.text);
    if q.is_empty() {
        let others = app.others_on();
        empty(&mut app.covers, ui, area, icons::MAGNIFYING_GLASS, t("Search everything at once", "Keress mindenhol egyszerre"), if others { t("Your files, Audius and radio stations.", "A fájljaid, az Audius és a rádióadók.") } else { t("Your files and Spotify.", "A fájljaid és a Spotify.") }, None);
        return;
    }
    let mine: Vec<Track> = app.files.iter().filter(|t| matches(t, &q)).take(6).cloned().collect();
    let (spotify, audius, radio) = (app.search.spotify.clone(), app.search.audius.clone(), app.search.radio.clone());
    scroll(ui, area, "search", |ui| {
        let mut any = false;
        let mut busy = false;
        let mut problem = false;
        if !mine.is_empty() {
            any = true;
            head(ui, t("On this computer", "Ezen a gépen"));
            rows(app, ui, Rows { tracks: &mine[..mine.len().min(6)], from: None, numbers: false, covers: true });
        }
        match spotify {
            Load::Ready(f) => {
                if !f.tracks.is_empty() {
                    any = true;
                    head(ui, t("Songs on Spotify", "Számok a Spotify-on"));
                    rows(app, ui, Rows { tracks: &f.tracks, from: None, numbers: false, covers: true });
                }
                for (name, l) in [(t("Artists", "Előadók"), f.artists), (t("Albums", "Albumok"), f.albums), (t("Playlists", "Lejátszási listák"), f.playlists)] {
                    if !l.is_empty() {
                        any = true;
                        head(ui, name);
                        shelf(app, ui, name, &l);
                    }
                }
            }
            Load::Loading => busy = true,
            Load::Failed(why) => {
                problem = true;
                head(ui, t("Spotify", "Spotify"));
                if failed(ui, &why) {
                    app.search.asked.clear();
                    app.search.typed = Some(std::time::Instant::now());
                }
            }
            Load::Empty => {}
        }
        for (name, l, max) in [(t("Audius", "Audius"), audius, 8), (t("Radio stations", "Rádióadók"), radio, 8)] {
            match l {
                Load::Ready(l) if !l.is_empty() => {
                    any = true;
                    head(ui, name);
                    rows(app, ui, Rows { tracks: &l[..l.len().min(max)], from: None, numbers: false, covers: true });
                }
                Load::Loading => busy = true,
                Load::Failed(why) => {
                    problem = true;
                    head(ui, name);
                    if failed(ui, &why) {
                        app.search.asked.clear();
                        app.search.typed = Some(std::time::Instant::now());
                    }
                }
                _ => {}
            }
        }
        if busy || app.search.typed.is_some() {
            waiting(ui);
        } else if !any && !problem {
            let r = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 300.0));
            empty(&mut app.covers, ui, r, icons::MAGNIFYING_GLASS, t("Nothing found", "Nincs találat"), t("Check the spelling, or try fewer words.", "Ellenőrizd az írásmódot, vagy próbáld kevesebb szóval."), None);
        }
    });
}
