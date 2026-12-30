//! The listening room. Both views keep the same transport and keyboard controls.
use super::{empty, light, pages, widgets::*};
use crate::app::{App, Load, Page};
use crate::icons;
use crate::lang::t;
use crate::theme::*;
use egui::{Align2, Color32, CursorIcon, Id, Rect, Sense, Ui, Vec2, WidgetType, pos2, vec2};
use nj_core::{Lyrics, Track};
use std::sync::Arc;

fn record(ui: &Ui) -> bool {
    ui.data(|d| d.get_temp::<bool>(Id::new("record view"))).unwrap_or(false)
}

pub fn open(app: &mut App, ui: &Ui, vinyl: bool) {
    ui.data_mut(|d| d.insert_temp(Id::new("record view"), vinyl));
    app.go(Page::Lyrics);
}

pub fn toggle(app: &mut App, ui: &Ui) {
    if app.page == Page::Lyrics && !record(ui) { app.go_back(); }
    else { open(app, ui, false); }
}

pub fn draw(app: &mut App, ui: &mut Ui, area: Rect) {
    let Some(track) = app.player.track().cloned() else { return };
    let art = track.art.as_ref();
    let accent = app.mood.accent.c32();
    let vinyl = record(ui);
    light::mist(app, ui, area, 26, art, 0.39);
    light::wash(ui, area, 26.0, night(0.35), night(0.70));
    stars(ui, area.shrink(24.0), 74, 0.90);
    let trail = Rect::from_min_max(pos2(area.left() + 6.0, area.bottom() - area.height() * 0.47), area.max - vec2(6.0, 20.0));
    light::flight(ui, trail, accent, None);
    light::wash(ui, area, 26.0, night(0.22), night(0.65));
    glass(ui, area, 26, Color32::TRANSPARENT);
    let y = area.top() + 36.0;
    let back = IconButton::new(icons::CARET_LEFT, t("Back (Esc)", "Vissza (Esc)"))
        .at(ui, pos2(area.left() + 34.0, y));
    if back.clicked() { app.go_back(); }
    text(ui, pos2(area.left() + 60.0, y), Align2::LEFT_CENTER, t("Now playing", "Most szól"), bold(14.0), TEXT, 190.0);
    let a = t("Lyrics", "Dalszöveg");
    let b = t("Vinyl", "Bakelit");
    let x = area.center().x - (text_width(ui, a, bold(13.0)) + text_width(ui, b, bold(13.0)) + 68.0) * 0.5;
    let first = pill(ui, pos2(x, y - 17.0), a, (!vinyl).then_some(TEXT), 34.0);
    let second = pill(ui, pos2(first.rect.right() + 7.0, y - 17.0), b, vinyl.then_some(TEXT), 34.0);
    if first.clicked() || second.clicked() { open(app, ui, second.clicked()); }
    if IconButton::new(icons::ARROWS_OUT, t("Full screen (F)", "Teljes képernyő (F)"))
        .at(ui, pos2(area.right() - 36.0, y)).clicked() {
        super::set_stage(app, true);
    }
    let body_rect = Rect::from_min_max(area.min + vec2(20.0, 66.0), area.max - vec2(20.0, 20.0));
    if vinyl { return turntable(app, ui, body_rect, &track); }
    let side = (body_rect.width() * 0.31).min(body_rect.height() - 94.0).min(490.0);
    let center = pos2(body_rect.left() + body_rect.width() * 0.207, body_rect.center().y - 38.0);
    let pic = Rect::from_center_size(center, Vec2::splat(side));
    halo(ui, pic, 24.0, 96, app.mood.accent.alpha(0.27));
    shadow(ui, pic, 20, 40, Color32::from_black_alpha(128));
    let id = art.and_then(|a| app.covers.get(ui.ctx(), a, side));
    picture(ui, pic, 20.0, id, icons::MUSIC_NOTES);
    let station = app.player.station_title.as_deref().unwrap_or(&track.title);
    let under = if app.player.station_title.is_some() { &track.title } else { &track.artist };
    text(ui, pic.left_bottom() + vec2(2.0, 30.0), Align2::LEFT_CENTER, station, bold(22.0), TEXT, side);
    text(ui, pic.left_bottom() + vec2(2.0, 56.0), Align2::LEFT_CENTER, under, body(15.0), SOFT, side);
    let col = Rect::from_min_max(pos2(body_rect.left() + body_rect.width() * 0.41, body_rect.top()), body_rect.max - vec2(14.0, 0.0));
    let Some(words) = app.lyrics.ready().cloned().flatten().filter(|w| !w.lines.is_empty()) else {
        let (a, b) = no_lyrics(app);
        empty(ui, col, icons::MICROPHONE_STAGE, a, b, None);
        return;
    };
    lyrics(app, ui, col, &track, words);
}

/// How much of the song is over, from 0 to 1. A station has no end, so it stays at the start.
pub fn progress(now: &crate::player::Now) -> f32 {
    if now.duration_ms == 0 { 0.0 } else { (now.position_ms as f32 / now.duration_ms as f32).clamp(0.0, 1.0) }
}

fn turntable(app: &mut App, ui: &mut Ui, r: Rect, track: &Track) {
    let now = app.player.now();
    let side = (r.width() * 0.43).min(r.height() * 0.85);
    let disk = Rect::from_center_size(pos2(r.left() + r.width() * 0.28, r.center().y), Vec2::splat(side));
    halo(ui, disk, side * 0.5, 98, app.mood.left.alpha(0.50));
    light::vinyl(app, ui, disk, track.art.as_ref(), true);
    light::arm(ui, disk, progress(&now), now.playing);
    let x = r.left() + r.width() * 0.57;
    let w = r.width() * 0.38;
    let y = r.center().y;
    let cover = Rect::from_min_size(pos2(x, y - 128.0), Vec2::splat(72.0));
    let tex = track.art.as_ref().and_then(|a| app.covers.get(ui.ctx(), a, cover.width()));
    picture(ui, cover, 10.0, tex, icons::MUSIC_NOTES);
    text(ui, pos2(x, y - 15.0), Align2::LEFT_CENTER, app.player.station_title.as_deref().unwrap_or(&track.title),
        bold(if w > 420.0 { 40.0 } else { 30.0 }), TEXT, w);
    text(ui, pos2(x, y + 22.0), Align2::LEFT_CENTER, &track.artist, body(18.0), SOFT, w);
    text(ui, pos2(x, y + 50.0), Align2::LEFT_CENTER, &track.album, body(14.0), FAINT, w);
    if let Some(words) = app.lyrics.ready().and_then(|w| w.as_ref())
        && let Some(i) = words.line_at(now.position_ms)
    {
        let l = &words.lines[i];
        let block = Rect::from_min_max(pos2(x, y + 84.0), pos2(x + w, r.bottom() - 8.0));
        child(ui, block, "vinyl lyric", |ui| {
            lyric_line(ui, block.min, l, Some(now.position_ms), &Sung { font: serif(24.0), width: w, center: false, lit: TEXT, dim: FAINT });
        });
        follow(ui, now.playing);
    }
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
    // The positions come from the shaped text, so the glow also follows a
    // word across a wrap and respects both byte offsets and non-Latin titles.
    if let Some(ms) = ms
        && let Some(word) = l.words.iter().find(|w| w.start_ms <= ms && ms < w.end_ms)
    {
        let mut byte = 0;
        for row in &g.rows {
            let mut bounds = Rect::NOTHING;
            for glyph in &row.glyphs {
                if byte >= word.from && byte < word.to {
                    let x = pos.x + row.pos.x + glyph.pos.x;
                    let y = pos.y + row.pos.y;
                    bounds.extend_with(pos2(x, y));
                    bounds.extend_with(pos2(x + glyph.advance_width, y + row.size.y));
                }
                byte += glyph.chr.len_utf8();
            }
            if row.ends_with_newline { byte += 1; }
            if bounds.is_positive() {
                let glow = bounds.shrink2(vec2(0.0, s.font.size * 0.12));
                halo(ui, glow, s.font.size * 0.44, 32, IRIS.gamma_multiply(0.46));
                halo(ui, glow, s.font.size * 0.44, 14, ICE.gamma_multiply(0.14));
            }
        }
    }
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

/// Keeps the lyrics moving with every refresh of the screen while a word is being lit.
pub fn follow(ui: &Ui, playing: bool) {
    if playing {
        ui.ctx().request_repaint();
    }
}

fn lyrics(app: &mut App, ui: &mut Ui, col: Rect, track: &Track, words: Arc<Lyrics>) {
    let installed = Id::new(("lyric fonts", &track.id));
    if !ui.data(|d| d.get_temp::<bool>(installed)).unwrap_or(false) {
        for line in &words.lines { app.fonts.cover(ui.ctx(), &line.text); }
        ui.data_mut(|d| d.insert_temp(installed, true));
    }
    if !words.synced {
        return pages::scroll(ui, col, ("plain lyrics", &track.id), |ui| {
            ui.add_space(16.0);
            for l in &words.lines {
                let g = ui.painter().layout(l.text.clone(), body(20.0), TEXT, col.width() - 30.0);
                let r = ui.allocate_exact_size(vec2(col.width() - 30.0, g.size().y.max(24.0) + 10.0), Sense::hover()).0;
                if ui.is_rect_visible(r) { ui.painter().galley(r.min, g, TEXT); }
            }
        });
    }
    let now = app.player.now();
    let current = words.line_at(now.position_ms);
    let size = if col.width() > 900.0 { 38.0 } else if col.width() > 620.0 { 30.0 } else { 22.0 };
    let font = bold(size);
    let width = col.width() - 28.0;
    let gap = size * 0.78;
    // Keep one set of line breaks. Resizing should replace it, not retain one per pixel.
    let key = ui.id().with("lyric heights");
    let layout = Id::new((&track.id, width.to_bits(), ui.ctx().pixels_per_point().to_bits(), words.lines.len()));
    let cached = ui.data(|d| d.get_temp::<(Id, Arc<Vec<f32>>)>(key));
    let tops = if let Some((id, heights)) = cached && id == layout {
        heights
    } else {
        let mut y = 0.0;
        let mut v = vec![0.0];
        for l in &words.lines {
            let mut job = egui::text::LayoutJob::simple(l.text.clone(), font.clone(), TEXT, width);
            for section in &mut job.sections { section.format.line_height = Some(size * 1.22); }
            y += ui.painter().layout_job(job).size().y.max(size * 1.22) + gap;
            v.push(y);
        }
        let v = Arc::new(v);
        ui.data_mut(|d| d.insert_temp(key, (layout, v.clone())));
        v
    };
    let focus = current.unwrap_or(0);
    let target = (tops[focus] + tops[focus + 1]) * 0.5;
    let look = ui.id().with(("lyric look", &track.id));
    let mut around: Option<(f32, f64)> = ui.data(|d| d.get_temp(look));
    let time = ui.input(|i| i.time);
    if ui.rect_contains_pointer(col) {
        let d = ui.input(|i| i.smooth_scroll_delta.y);
        if d != 0.0 {
            let from = around.map_or(target, |a| a.0);
            around = Some(((from - d).clamp(0.0, *tops.last().unwrap()), time));
        }
    }
    around = around.filter(|a| !now.playing || time - a.1 < 4.0);
    ui.data_mut(|d| match around {
        Some(a) => {
            d.insert_temp(look, a);
        }
        None => d.remove::<(f32, f64)>(look),
    });
    let target = around.map_or(target, |a| a.0);
    let at = if now.playing { glide(ui, look.with("at"), target, if around.is_some() { 0.06 } else { 0.44 }) } else { target };
    let mut jump = None;
    child(ui, col, "lyrics", |ui| {
        let top = col.center().y - at;
        let start = tops.partition_point(|y| top + *y < col.top()).saturating_sub(1);
        for (i, l) in words.lines.iter().enumerate().skip(start) {
            let y = top + tops[i];
            if y > col.bottom() { break; }
            let h = tops[i + 1] - tops[i];
            let on = current == Some(i);
            let r = Rect::from_min_size(pos2(col.left() + 4.0, y), vec2(col.width() - 8.0, h));
            if l.text.is_empty() {
                if on { rest(ui, r.center() - vec2(size * 0.7, 0.0), l, now.position_ms, size); }
                continue;
            }
            let res = ui.interact(r, ui.id().with(("line", i)), Sense::click());
            named(&res, WidgetType::Button, &l.text);
            let distance = ((r.center().y - col.center().y).abs() / (col.height() * 0.5)).min(1.0);
            let dim = if res.hovered() { TEXT } else if on { Color32::from_rgb(180, 172, 214) }
                else { SOFT.lerp_to_gamma(Color32::from_rgb(167, 168, 204), distance.sqrt()) };
            if res.hovered() { ui.painter().rect_filled(r.shrink(2.0), 12, white(0.065)); }
            if on {
                let mark = pos2(r.left() + 8.0, r.center().y);
                light::glint(ui, mark, 7.0, ICE);
            }
            lyric_line(ui, pos2(col.center().x, y + gap * 0.5), l, on.then_some(now.position_ms),
                &Sung { font: font.clone(), width, center: true, lit: Color32::WHITE, dim });
            focus_ring(ui, &res, 12);
            if res.on_hover_cursor(CursorIcon::PointingHand).clicked() { jump = Some(l.start_ms); }
        }
    });
    if let Some(ms) = jump {
        app.player.seek(ms);
        ui.data_mut(|d| d.remove::<(f32, f64)>(look));
    }
    if let Some(i) = current {
        let line = &words.lines[i];
        let animating = line.text.is_empty() && now.position_ms < line.end_ms
            || line.words.iter().any(|w| w.start_ms <= now.position_ms + 80 && now.position_ms < w.end_ms);
        follow(ui, now.playing && animating);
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
