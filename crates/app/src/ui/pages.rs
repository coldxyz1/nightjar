//! What the middle of the window shows.

use super::lists::{Rows, grid, head, rows, shelf};
use super::widgets::*;
use super::{empty, hero, settings};
use crate::app::{App, Load, Page};
use crate::icons;
use crate::lang::{songs, t};
use crate::theme::*;
use egui::{Align2, CursorIcon, Rect, Sense, Ui, WidgetType, pos2, vec2};
use nj_core::{Collection, CollectionKind, Lyrics, Source, Track};

/// Room at the end of every page for the player bar that floats over it.
const FOOT: f32 = 112.0;

pub fn draw(app: &mut App, ui: &mut Ui, area: Rect) {
    match app.page.clone() {
        Page::Lyrics => return lyrics(app, ui, area),
        Page::Settings => return scroll(ui, area, "settings", |ui| settings::draw(app, ui)),
        _ => {}
    }
    match app.page.clone() {
        Page::Home => scroll(ui, area, "home", |ui| home(app, ui, area)),
        Page::Liked => liked(app, ui, area),
        Page::Files => files(app, ui, area),
        Page::Audius => online(app, ui, area, Source::Audius),
        Page::Radio => online(app, ui, area, Source::Radio),
        Page::Queue => queue(app, ui, area),
        Page::Open(c) => open(app, ui, area, &c),
        Page::Search => search(app, ui, area),
        Page::Lyrics | Page::Settings | Page::Year(_) => {}
    }
}

fn scroll(ui: &mut Ui, area: Rect, salt: impl std::hash::Hash, add: impl FnOnce(&mut Ui)) {
    child(ui, area, &salt, |ui| {
        egui::ScrollArea::vertical().id_salt(&salt).auto_shrink(false).show(ui, |ui| {
            // Space for the scroll bar, so that it doesn't cover the lengths of the songs.
            ui.set_width(area.width() - 16.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            add(ui);
            ui.add_space(FOOT);
        });
    });
}

fn waiting(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 120.0), Sense::hover());
    spinner(ui, r.center(), 12.0, SOFT);
}

/// Says what went wrong, with a way to try again.
fn failed(ui: &mut Ui, why: &str) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 100.0), Sense::hover());
    let p = paragraph(ui, pos2(r.left() + 4.0, r.top() + 12.0), why, body(14.0), SOFT, r.width() - 20.0);
    pill(ui, pos2(r.left() + 4.0, p.bottom() + 12.0), t("Try again", "Újra"), None, 34.0).clicked()
}

fn home(app: &mut App, ui: &mut Ui, area: Rect) {
    let h = (area.height() * 0.42).clamp(230.0, 330.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    hero::draw(app, ui, r);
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
    if let Some(l) = app.spotify.playlists.ready().filter(|l| !l.is_empty()).cloned() {
        head(ui, t("Your playlists", "Lejátszási listáid"));
        shelf(app, ui, "playlists", &l);
    }
    if let Some(l) = app.spotify.albums.ready().filter(|l| !l.is_empty()).cloned() {
        head(ui, t("Your albums", "Albumaid"));
        shelf(app, ui, "albums", &l);
    }
    let local = app.local_albums();
    if !local.is_empty() {
        head(ui, t("Albums on this computer", "Albumok ezen a gépen"));
        shelf(app, ui, "local albums", &local[..local.len().min(60)]);
    }
    if let Some(l) = app.spotify.top.ready().filter(|l| !l.is_empty()).cloned() {
        head(ui, t("What you play most on Spotify", "Amit a legtöbbet hallgatsz Spotify-on"));
        rows(app, ui, Rows { tracks: &l[..l.len().min(8)], from: None, numbers: false, covers: true });
    }
    head(ui, t("Popular on Audius this week", "Népszerű az Audiuson a héten"));
    match app.audius.clone() {
        Load::Ready(l) => rows(app, ui, Rows { tracks: &l[..l.len().min(8)], from: Some("audius".into()), numbers: false, covers: true }),
        Load::Loading => waiting(ui),
        Load::Failed(why) => {
            if failed(ui, &why) {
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
    let cols = (w / 270.0).floor().clamp(1.0, 4.0) as usize;
    let list = &list[..list.len().min(cols * 2)];
    let (width, height) = ((w + gap) / cols as f32 - gap, 60.0);
    let lines = list.len().div_ceil(cols);
    let (area, _) = ui.allocate_exact_size(vec2(w, lines as f32 * (height + gap)), Sense::hover());
    for (i, track) in list.iter().enumerate() {
        app.fonts.cover(&ui.ctx().clone(), &track.title);
        let r = Rect::from_min_size(area.min + vec2((i % cols) as f32 * (width + gap), (i / cols) as f32 * (height + gap)), vec2(width, height));
        let res = ui.interact(r, ui.id().with(("tile", i)), Sense::click());
        named(&res, WidgetType::Button, &track.title);
        ui.painter().rect_filled(r, 14, white(if res.hovered() { 0.12 } else { 0.065 }));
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
        if res.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            app.play(list.to_vec(), i, None);
        }
    }
}

/// A page's name, what's in it, and its buttons.
fn title(app: &mut App, ui: &mut Ui, name: &str, under: &str, play: Option<(&[Track], Option<String>)>) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 92.0), Sense::hover());
    text(ui, pos2(r.left() + 4.0, r.top() + 30.0), Align2::LEFT_CENTER, name, bold(32.0), TEXT, r.width() - 260.0);
    text(ui, pos2(r.left() + 4.0, r.top() + 60.0), Align2::LEFT_CENTER, under, body(14.0), SOFT, r.width() - 260.0);
    if let Some((tracks, from)) = play
        && !tracks.is_empty()
    {
        buttons(app, ui, pos2(r.right() - 4.0, r.top() + 24.0), tracks, from);
    }
}

fn buttons(app: &mut App, ui: &mut Ui, right_top: egui::Pos2, tracks: &[Track], from: Option<String>) {
    let (a, b) = (t("Play", "Lejátszás"), t("Shuffle", "Keverés"));
    let wa = text_width(ui, a, bold(13.0)) + 34.2;
    let wb = text_width(ui, b, bold(13.0)) + 34.2;
    if pill(ui, right_top - vec2(wb, 0.0), b, None, 38.0).clicked() {
        app.player.shuffle = true;
        app.save();
        let start = (app.player.now().position_ms as usize).wrapping_mul(7919).wrapping_add(std::process::id() as usize + ui.input(|i| i.time * 1000.0) as usize) % tracks.len();
        app.play(tracks.to_vec(), start, from.clone());
    }
    if pill(ui, right_top - vec2(wa + wb + 8.0, 0.0), a, Some(app.mood.accent.c32()), 38.0).clicked() {
        app.play(tracks.to_vec(), 0, from);
    }
}

fn filter_field(app: &mut App, ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
    let field = Rect::from_min_size(r.min + vec2(4.0, 2.0), vec2(280.0, 36.0));
    ui.painter().rect_filled(field, 18, white(0.065));
    ui.painter().text(pos2(field.left() + 18.0, field.center().y), Align2::CENTER_CENTER, icons::MAGNIFYING_GLASS, icon(15.0), SOFT);
    let inner = Rect::from_min_max(pos2(field.left() + 34.0, field.center().y - 9.0), pos2(field.right() - 14.0, field.center().y + 10.0));
    child(ui, inner, "filter", |ui| {
        ui.add(egui::TextEdit::singleline(&mut app.filter).frame(egui::Frame::NONE).margin(0.0).desired_width(inner.width()).font(body(13.5)).hint_text(egui::RichText::new(t("Filter this list", "Szűrés ebben a listában")).color(FAINT)));
    });
}

fn filtered(app: &App, l: &[Track]) -> Vec<Track> {
    let q = plain(&app.filter);
    if q.is_empty() {
        return l.to_vec();
    }
    l.iter().filter(|t| matches(t, &q)).cloned().collect()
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
    let own = app.settings.liked.clone();
    let from_spotify = app.spotify.liked.clone();
    let total = own.len() + app.spotify.liked_total.unwrap_or(0).max(from_spotify.len() as u32) as usize;
    if total == 0 && !app.spotify.liked_loading {
        empty(ui, area, icons::HEART, t("No liked songs yet", "Még nincs kedvelt szám"), t("Press the heart next to any song to keep it here.", "Nyomd meg a szívet egy szám mellett, és ide kerül."), None);
        return;
    }
    let mut l = own;
    l.extend(from_spotify);
    let more = app.spotify.liked_total.is_none_or(|t| (app.spotify.liked.len() as u32) < t) && app.spotify.client.is_some();
    scroll(ui, area, "liked", |ui| {
        title(app, ui, t("Liked songs", "Kedvelt számok"), &songs(total), Some((&l, Some("liked".into()))));
        filter_field(app, ui);
        let shown = filtered(app, &l);
        rows(app, ui, Rows { tracks: &shown, from: Some("liked".into()), numbers: true, covers: true });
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
        } else if empty(ui, area, icons::FOLDER, t("No music found yet", "Még nem találtam zenét"), t("Choose the folders where you keep your songs.", "Válaszd ki a mappákat, ahol a zenéidet tartod."), Some((t("Add a folder", "Mappa hozzáadása"), app.mood.accent.c32()))) {
            app.go(Page::Settings);
        }
        return;
    }
    let l = app.files.clone();
    let under = match app.scanning {
        Some(n) if n > 0 => t(format!("Looking through your folders: {n} songs so far"), format!("Mappák átnézése: eddig {n} szám")),
        _ => songs(l.len()),
    };
    scroll(ui, area, "files", |ui| {
        title(app, ui, t("On this computer", "Ezen a gépen"), &under, Some((&l, Some("files".into()))));
        filter_field(app, ui);
        let shown = filtered(app, &l);
        rows(app, ui, Rows { tracks: &shown, from: Some("files".into()), numbers: true, covers: true });
    });
}

fn online(app: &mut App, ui: &mut Ui, area: Rect, source: Source) {
    let radio = source == Source::Radio;
    let (name, under) = if radio {
        (t("Radio", "Rádió"), t("Live stations from around the world. Some play their own ads.", "Élő adók a világ minden tájáról. Némelyik saját reklámot is ad."))
    } else {
        ("Audius", t("Full songs, free, straight from independent artists.", "Teljes számok, ingyen, független előadóktól."))
    };
    let list = if radio { app.radio.clone() } else { app.audius.clone() };
    scroll(ui, area, if radio { "radio" } else { "audius" }, |ui| {
        title(app, ui, name, under, list.ready().filter(|_| !radio).map(|l| (&l[..], Some("audius".into()))));
        match list {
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
    let next: Vec<Track> = app.player.upcoming().iter().map(|i| app.player.queue[*i].clone()).collect();
    if next.is_empty() {
        let hint = t("Right-click a song and choose “Add to the queue”.", "Kattints jobb gombbal egy számra, és válaszd a „Hozzáadás a sorhoz” lehetőséget.");
        empty(ui, area, icons::QUEUE, t("Nothing is up next", "Nincs következő szám"), hint, None);
        return;
    }
    scroll(ui, area, "queue", |ui| {
        title(app, ui, t("Up next", "Következik"), &songs(next.len()), None);
        let w = ui.available_width();
        let (whole, _) = ui.allocate_exact_size(vec2(w, next.len() as f32 * super::lists::ROW), Sense::hover());
        let mut jump = None;
        let mut gone = None;
        for (i, track) in next.iter().enumerate() {
            let r = Rect::from_min_size(pos2(whole.left(), whole.top() + i as f32 * super::lists::ROW), vec2(w, super::lists::ROW));
            if !ui.clip_rect().intersects(r) {
                continue;
            }
            let res = ui.interact(r, ui.id().with(("next", i)), Sense::click());
            named(&res, WidgetType::Button, &track.title);
            let hot = ui.rect_contains_pointer(r);
            if hot {
                ui.painter().rect_filled(r.shrink2(vec2(0.0, 1.0)), 12, white(0.065));
            }
            let pic = Rect::from_min_size(pos2(r.left() + 12.0, r.center().y - 21.0), vec2(42.0, 42.0));
            let id = track.art.as_ref().and_then(|a| app.covers.get(ui.ctx(), a, 42.0));
            picture(ui, pic, 8.0, id, icons::MUSIC_NOTES);
            text(ui, pos2(pic.right() + 14.0, r.center().y - 9.0), Align2::LEFT_CENTER, &track.title, bold(14.5), TEXT, w - 200.0);
            text(ui, pos2(pic.right() + 14.0, r.center().y + 10.0), Align2::LEFT_CENTER, &track.artist, body(13.0), SOFT, w - 200.0);
            focus_ring(ui, &res, 12);
            let taken = ui.push_id(i, |ui| hot && IconButton::new(icons::X, t("Remove", "Eltávolítás")).size(15.0).at(ui, pos2(r.right() - 24.0, r.center().y)).clicked()).inner;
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
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 214.0), Sense::hover());
        let pic = Rect::from_min_size(r.min + vec2(4.0, 6.0), vec2(184.0, 184.0));
        let radius = if c.kind == CollectionKind::Artist { 92.0 } else { 18.0 };
        shadow(ui, pic, radius as u8, 40, egui::Color32::from_black_alpha(110));
        let id = c.art.as_ref().and_then(|a| app.covers.get(ui.ctx(), a, 184.0));
        picture(ui, pic, radius, id, icons::MUSIC_NOTES);
        let x = pic.right() + 28.0;
        let w = r.right() - x - 8.0;
        let mut size = 44.0;
        while size > 24.0 && text_width(ui, &c.title, bold(size)) > w {
            size -= 2.0;
        }
        text(ui, pos2(x, pic.top() + 58.0), Align2::LEFT_CENTER, &c.title, bold(size), TEXT, w);
        let list = app.tracks.clone();
        let mut under = c.subtitle.clone();
        let n = list.ready().map(|l| l.len()).or(c.count.map(|n| n as usize));
        if let Some(n) = n {
            under = if under.is_empty() { songs(n) } else { format!("{under}, {}", songs(n)) };
        }
        text(ui, pos2(x, pic.top() + 100.0), Align2::LEFT_CENTER, &under, body(15.0), SOFT, w);
        let wb = text_width(ui, t("Play", "Lejátszás"), bold(13.0)) + text_width(ui, t("Shuffle", "Keverés"), bold(13.0)) + 76.4;
        let at = pos2(x + wb, pic.top() + 126.0);
        match &list {
            Load::Ready(l) if !l.is_empty() => buttons(app, ui, at, &l.clone(), Some(c.id.clone())),
            _ if c.kind != CollectionKind::Artist => {
                if pill(ui, pos2(x, pic.top() + 126.0), t("Play", "Lejátszás"), Some(app.mood.accent.c32()), 38.0).clicked() {
                    app.play_whole(c);
                }
            }
            _ => {}
        }
        if c.kind == CollectionKind::Artist {
            match app.artist_albums.clone() {
                Load::Ready(l) => {
                    head(ui, t("Albums", "Albumok"));
                    grid(app, ui, &l);
                }
                Load::Loading => waiting(ui),
                Load::Failed(why) => {
                    failed(ui, &why);
                }
                Load::Empty => {}
            }
            return;
        }
        match list {
            Load::Ready(l) => rows(app, ui, Rows { tracks: &l, from: Some(c.id.clone()), numbers: true, covers: c.kind != CollectionKind::Album }),
            Load::Loading => waiting(ui),
            Load::Failed(why) => {
                paragraph(ui, ui.cursor().min + vec2(4.0, 12.0), &why, body(14.0), SOFT, area.width() - 60.0);
            }
            Load::Empty => {}
        }
    });
}

fn search(app: &mut App, ui: &mut Ui, area: Rect) {
    let q = plain(&app.search.text);
    if q.is_empty() {
        empty(ui, area, icons::MAGNIFYING_GLASS, t("Search everything at once", "Keress mindenhol egyszerre"), t("Your files, Spotify, Audius and radio stations.", "A fájljaid, a Spotify, az Audius és a rádióadók."), None);
        return;
    }
    let pool: Vec<Track> = if app.demo { crate::demo::tracks(Source::Local) } else { app.files.clone() };
    let mine: Vec<Track> = pool.iter().filter(|t| matches(t, &q)).take(30).cloned().collect();
    let (spotify, audius, radio) = (app.search.spotify.clone(), app.search.audius.clone(), app.search.radio.clone());
    scroll(ui, area, "search", |ui| {
        let mut any = false;
        let mut busy = false;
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
                head(ui, "Spotify");
                let p = paragraph(ui, ui.cursor().min + vec2(4.0, 0.0), &why, body(14.0), SOFT, area.width() - 60.0);
                ui.add_space(p.height() + 8.0);
            }
            Load::Empty => {}
        }
        for (name, l, max) in [("Audius", audius, 8), (t("Radio stations", "Rádióadók"), radio, 8)] {
            match l {
                Load::Ready(l) if !l.is_empty() => {
                    any = true;
                    head(ui, name);
                    rows(app, ui, Rows { tracks: &l[..l.len().min(max)], from: None, numbers: false, covers: true });
                }
                Load::Loading => busy = true,
                _ => {}
            }
        }
        if busy || app.search.typed.is_some() {
            waiting(ui);
        } else if !any {
            let r = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 300.0));
            empty(ui, r, icons::MAGNIFYING_GLASS, t("Nothing found", "Nincs találat"), t("Check the spelling, or try fewer words.", "Ellenőrizd az írásmódot, vagy próbáld kevesebb szóval."), None);
        }
    });
}

/// Draws a line of lyrics with the part that's been sung lit up, and returns its height.
pub struct Sung {
    pub font: egui::FontId,
    pub width: f32,
    pub center: bool,
    pub lit: egui::Color32,
    pub dim: egui::Color32,
}

pub fn lyric_line(ui: &Ui, pos: egui::Pos2, l: &nj_core::LyricLine, ms: Option<u64>, s: &Sung) -> f32 {
    use egui::text::{LayoutJob, TextFormat};
    let mut job = LayoutJob::default();
    job.wrap.max_width = s.width;
    if s.center {
        job.halign = egui::Align::Center;
    }
    let mut add = |part: &str, c| job.append(part, 0.0, TextFormat { font_id: s.font.clone(), color: c, line_height: Some(s.font.size * 1.22), ..Default::default() });
    match ms {
        None => add(&l.text, s.dim),
        Some(ms) => {
            let mut done = 0;
            for w in &l.words {
                if w.from > done {
                    add(&l.text[done..w.from], s.dim);
                }
                // Each word brightens over its own time, a little ahead of the voice.
                let k = ((ms as f32 + 60.0 - w.start_ms as f32) / (w.end_ms.saturating_sub(w.start_ms).clamp(80, 900) as f32)).clamp(0.0, 1.0);
                add(&l.text[w.from..w.to], s.dim.lerp_to_gamma(s.lit, k));
                done = w.to;
            }
            if done < l.text.len() {
                add(&l.text[done..], if l.words.is_empty() { s.lit } else { s.dim });
            }
        }
    }
    let g = ui.painter().layout_job(job);
    let h = g.size().y;
    ui.painter().galley(pos, g, s.lit);
    h
}

pub fn no_lyrics(app: &App) -> (&'static str, &'static str) {
    match app.lyrics {
        Load::Loading => (t("Looking for the words…", "Keresem a szöveget…"), ""),
        Load::Failed(_) => (t("The lyrics didn’t load", "A dalszöveg nem töltődött be"), t("Check your connection. They’re asked for again with the next song.", "Ellenőrizd a kapcsolatot. A következő számnál újra megpróbálom.")),
        _ => (t("No lyrics for this one", "Ehhez nincs dalszöveg"), t("Lyrics come from the file, a .lrc next to it, or lrclib.net.", "A szöveg a fájlból, a mellette lévő .lrc-ből vagy az lrclib.net-ről jön.")),
    }
}

/// How often lyrics are redrawn while a word is being lit.
pub fn follow(ui: &Ui, playing: bool) {
    if playing {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    }
}

fn lyrics(app: &mut App, ui: &mut Ui, area: Rect) {
    let Some(track) = app.player.track().cloned() else {
        empty(ui, area, icons::MICROPHONE_STAGE, t("Nothing is playing", "Nem szól semmi"), t("Start a song to see its words here.", "Indíts el egy számot, és itt látod a szövegét."), None);
        return;
    };
    let words: Option<std::sync::Arc<Lyrics>> = app.lyrics.ready().cloned().flatten();
    let side = (area.width() * 0.32).clamp(200.0, 320.0);
    let show_cover = area.width() > 700.0;
    let left = if show_cover { side + 48.0 } else { 0.0 };
    if show_cover {
        let top = area.top() + ((area.height() - FOOT - side - 70.0) / 2.0).max(4.0);
        let pic = Rect::from_min_size(pos2(area.left() + 16.0, top), vec2(side, side));
        halo(ui, pic, 22.0, 90, app.mood.accent.alpha(0.18));
        let id = track.art.as_ref().and_then(|a| app.covers.get(ui.ctx(), a, side));
        picture(ui, pic, 22.0, id, icons::MUSIC_NOTES);
        text(ui, pos2(pic.left() + 2.0, pic.bottom() + 28.0), Align2::LEFT_CENTER, &track.title, bold(20.0), TEXT, side);
        text(ui, pos2(pic.left() + 2.0, pic.bottom() + 52.0), Align2::LEFT_CENTER, &track.artist, body(14.5), SOFT, side);
    }
    let col = Rect::from_min_max(pos2(area.left() + left + 16.0, area.top()), pos2(area.right() - 28.0, area.bottom()));
    let Some(words) = words else {
        let (a, b) = no_lyrics(app);
        empty(ui, col, icons::MICROPHONE_STAGE, a, b, None);
        return;
    };
    app.fonts.cover(&ui.ctx().clone(), &words.lines.iter().map(|l| l.text.as_str()).collect::<String>());
    if !words.synced {
        return scroll(ui, col, "plain lyrics", |ui| {
            ui.add_space(20.0);
            for l in &words.lines {
                let h = lyric_line(ui, ui.cursor().min, l, None, &Sung { font: body(19.0), width: col.width() - 20.0, center: false, lit: TEXT, dim: TEXT });
                ui.add_space(h.max(22.0) + 6.0);
            }
        });
    }
    let now = app.player.now();
    let current = words.line_at(now.position_ms);
    let font = bold((col.width() / 21.0).clamp(22.0, 32.0));
    // Where every line goes, to bring the current one to the middle.
    let key = ui.id().with(("lyric heights", &track.id, col.width() as i32, words.lines.len()));
    let tops: std::sync::Arc<Vec<f32>> = ui.data(|d| d.get_temp(key)).unwrap_or_else(|| {
        let mut y = 0.0;
        let mut v = vec![0.0];
        for l in &words.lines {
            let h = if l.text.is_empty() { font.size * 1.2 } else { ui.painter().layout(l.text.clone(), font.clone(), TEXT, col.width() - 20.0).size().y * 1.06 };
            y += h + font.size * 0.62;
            v.push(y);
        }
        let v = std::sync::Arc::new(v);
        ui.data_mut(|d| d.insert_temp(key, v.clone()));
        v
    });
    let middle = (area.height() - FOOT) * 0.40;
    let target = tops[current.unwrap_or(0)];
    // The wheel looks around. After a few seconds it goes back to the song.
    let look = ui.id().with("lyric look");
    let mut around: Option<(f32, f64)> = ui.data(|d| d.get_temp(look));
    let time = ui.input(|i| i.time);
    if ui.rect_contains_pointer(col) {
        let d = ui.input(|i| i.smooth_scroll_delta.y);
        if d != 0.0 {
            let from = around.map_or(target, |a| a.0);
            around = Some(((from - d).clamp(0.0, *tops.last().unwrap()), time));
        }
    }
    around = around.filter(|a| time - a.1 < 4.0);
    ui.data_mut(|d| match around {
        Some(a) => {
            d.insert_temp(look, a);
        }
        None => d.remove::<(f32, f64)>(look),
    });
    let at = glide(ui, ui.id().with(("lyric at", &track.id)), around.map_or(target, |a| a.0), if around.is_some() { 0.06 } else { 0.45 });
    let mut jump = None;
    child(ui, col, "lyrics", |ui| {
        for (i, l) in words.lines.iter().enumerate() {
            let y = area.top() + middle + tops[i] - at;
            let h = tops[i + 1] - tops[i];
            if y > area.bottom() - 60.0 || y + h < area.top() {
                continue;
            }
            // Lines fade towards the edges of the page.
            let edge = ((y - area.top()) / 90.0).clamp(0.0, 1.0) * ((area.bottom() - FOOT + 10.0 - y) / 110.0).clamp(0.0, 1.0);
            let r = Rect::from_min_size(pos2(col.left(), y), vec2(col.width() - 20.0, h));
            let res = ui.interact(r, ui.id().with(("line", i)), Sense::click());
            named(&res, WidgetType::Button, &l.text);
            let on = current == Some(i);
            let past = current.is_some_and(|c| i < c);
            let dim = if on { 0.42 } else if res.hovered() { 0.7 } else if past { 0.26 } else { 0.40 };
            if l.text.is_empty() {
                if on {
                    rest(ui, pos2(r.left() + 6.0, y + font.size * 0.6), l, now.position_ms, font.size);
                }
                continue;
            }
            lyric_line(ui, r.min, l, on.then_some(now.position_ms), &Sung { font: font.clone(), width: r.width(), center: false, lit: TEXT.gamma_multiply(edge), dim: white(dim * edge) });
            if res.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                jump = Some(l.start_ms);
            }
        }
    });
    if let Some(ms) = jump {
        app.player.seek(ms);
    }
    if current.is_some() || words.lines.first().is_some_and(|l| l.start_ms < now.position_ms + 1500) {
        follow(ui, now.playing);
    }
}

/// Three dots that fill up while only the music plays.
pub fn rest(ui: &Ui, pos: egui::Pos2, l: &nj_core::LyricLine, ms: u64, size: f32) {
    let k = ms.saturating_sub(l.start_ms) as f32 / l.end_ms.saturating_sub(l.start_ms).max(1) as f32 * 3.0;
    for i in 0..3 {
        let on = (k - i as f32).clamp(0.0, 1.0);
        ui.painter().circle_filled(pos + vec2(i as f32 * size * 0.7, 0.0), size * 0.16, white(0.25 + 0.7 * on));
    }
}
