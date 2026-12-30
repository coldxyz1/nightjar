//! The listening room. All views keep the same transport and keyboard controls.
use super::{empty, light, pages, widgets::*};
use crate::app::{App, Load, Page};
use crate::icons;
use crate::lang::t;
use crate::theme::*;
use egui::{Align2, Color32, CursorIcon, Id, Rect, Sense, Ui, Vec2, WidgetType, pos2, vec2};
use nj_core::{Lyrics, Track};
use std::sync::Arc;

fn choose(app: &mut App, index: usize) {
    if app.settings.player != index {
        app.settings.player = index;
        app.save();
    }
}

pub fn open(app: &mut App, vinyl: bool) {
    choose(app, usize::from(vinyl));
    app.go(Page::Lyrics);
}

pub fn toggle(app: &mut App) {
    if app.page == Page::Lyrics && app.settings.player == 0 { app.go_back(); }
    else { open(app, false); }
}

pub fn draw(app: &mut App, ui: &mut Ui, area: Rect) {
    let Some(track) = app.player.track().cloned() else { return };
    let art = track.art.as_ref();
    let accent = app.mood.accent.c32();
    let names = super::looks::names();
    let look = app.settings.player % names.len();
    let vinyl = matches!(look, 1 | 2 | 7);
    light::mist(app, ui, area, 26, art, 0.39);
    light::plate(app, ui, area, 26, if vinyl { "embers" } else { "curtain" }, 0.59);
    light::wash(ui, area, 26.0, night(0.20), night(0.43));
    stars(ui, area.shrink(24.0), 74, 0.90);
    let trail = Rect::from_min_max(pos2(area.left() + 6.0, area.bottom() - area.height() * 0.47), area.max - vec2(6.0, 20.0));
    light::flight(ui, trail, accent, None);
    light::wash(ui, area, 26.0, night(0.18), night(0.51));
    glass(ui, area, 26, Color32::TRANSPARENT);
    let y = area.top() + 36.0;
    let back = IconButton::new(icons::CARET_LEFT, t("Back (Esc)", "Vissza (Esc)"))
        .at(ui, pos2(area.left() + 34.0, y));
    if back.clicked() { app.go_back(); }
    text(ui, pos2(area.left() + 60.0, y), Align2::LEFT_CENTER, t("Now playing", "Most szól"), bold(14.0), TEXT, 190.0);
    let w = (area.width() - 370.0).min(824.0);
    let group = Rect::from_center_size(pos2(area.center().x + 25.0, y), vec2(w, 36.0));
    if w >= 704.0 {
        if let Some(i) = segment(ui, group, &names, look, "record styles") { choose(app, i); }
    } else {
        let compact = Rect::from_center_size(group.center(), vec2(390.0, 34.0));
        let base = (look / 4) * 4;
        if let Some(i) = segment(ui, compact, &names[base..base + 4], look - base, "compact styles") {
            choose(app, base + i);
        }
        if IconButton::new(icons::CARET_LEFT, t("Previous look", "Előző nézet")).at(ui, compact.left_center() - vec2(23.0, 0.0)).clicked() {
            choose(app, (look + names.len() - 1) % names.len());
        }
        if IconButton::new(icons::CARET_RIGHT, t("Next look", "Következő nézet")).at(ui, compact.right_center() + vec2(23.0, 0.0)).clicked() {
            choose(app, (look + 1) % names.len());
        }
    }
    if IconButton::new(icons::ARROWS_OUT, t("Full screen (F)", "Teljes képernyő (F)"))
        .at(ui, pos2(area.right() - 36.0, y)).clicked() {
        super::set_stage(app, true);
    }
    let body_rect = Rect::from_min_max(area.min + vec2(20.0, 66.0), area.max - vec2(20.0, 20.0));
    let k = super::motion::change(ui, "player look", Id::new(look), 0.22, app.settings.theme.still).min(super::motion::song(ui));
    let body_rect = body_rect.translate(super::motion::slide(k));
    super::motion::enter(ui, k, |ui| {
        if look == 0 { words_view(app, ui, body_rect, &track); }
        else { super::looks::draw(app, ui, body_rect, &track, look); }
    });
}

fn words_view(app: &mut App, ui: &mut Ui, body_rect: Rect, track: &Track) {
    let art = track.art.as_ref();
    let side = (body_rect.width() * 0.31).min(body_rect.height() - 94.0).min(490.0);
    let center = pos2(body_rect.left() + body_rect.width() * 0.207, body_rect.center().y - 38.0);
    let pic = Rect::from_center_size(center, Vec2::splat(side));
    super::motion::anchor(ui, false, pic);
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
        empty(&mut app.covers, ui, col, icons::MICROPHONE_STAGE, a, b, None);
        return;
    };
    lyrics(app, ui, col, track, words);
}

/// How much of the song is over, from 0 to 1. A station has no end, so it stays at the start.
pub fn progress(now: &crate::player::Now) -> f32 {
    if now.duration_ms == 0 { 0.0 } else { (now.position_ms as f32 / now.duration_ms as f32).clamp(0.0, 1.0) }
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
    sing(ui, pos, l, ms, s, false)
}

/// The same galley supplies both the silhouette and the sharp text. Timings
/// are UTF-8 byte ranges, while the reveal travels through laid-out letters.
pub fn sing(ui: &Ui, pos: egui::Pos2, l: &nj_core::LyricLine, ms: Option<u64>, s: &Sung, mixed: bool) -> f32 {
    use egui::text::{LayoutJob, TextFormat};
    let mut job = LayoutJob::default();
    job.wrap.max_width = s.width;
    if s.center { job.halign = egui::Align::Center; }
    let style = super::motion::style(ui);
    let still = super::motion::still(ui);
    let mut byte = 0;
    let mut active = None;
    let mut pulse = 0.0;
    let mut add = |part: &str, color: Color32, italic: bool| {
        let font = if italic { serif(s.font.size) } else { s.font.clone() };
        job.append(part, 0.0, TextFormat { font_id: font, color, line_height: Some(s.font.size * 1.22), ..Default::default() });
    };
    if let Some(at) = ms {
        for (index, word) in l.words.iter().enumerate() {
            if word.from > byte { add(&l.text[byte..word.from], s.dim, false); }
            let part = &l.text[word.from..word.to];
            let italic = mixed && index % 3 == 1;
            if at >= word.end_ms { add(part, s.lit, italic); }
            else if at < word.start_ms { add(part, s.dim, italic); }
            else {
                let t = (at - word.start_ms) as f32 / word.end_ms.saturating_sub(word.start_ms).max(1) as f32;
                pulse = (t * std::f32::consts::PI).sin();
                let letters = part.chars().count().max(1) as f32;
                let mut end = word.from;
                for (i, (off, ch)) in part.char_indices().enumerate() {
                    let k = if still || style == 1 { 1.0 } else if style == 2 { 0.0 }
                        else { (t * letters - i as f32 + 0.45).clamp(0.0, 1.0) };
                    if k > 0.0 { end = word.from + off + ch.len_utf8(); }
                    add(&part[off..off + ch.len_utf8()], s.dim.lerp_to_gamma(s.lit, k), italic);
                }
                active = Some((word.from, word.to, end, t));
            }
            byte = word.to;
        }
    }
    if byte < l.text.len() {
        add(&l.text[byte..], if ms.is_some() && l.words.is_empty() { s.lit } else { s.dim }, false);
    }
    let mut g = ui.painter().layout_job(job);
    let h = g.size().y;
    let mut pos = pos;
    if let Some((from, to, end, fraction)) = active {
        // Lift the ink of this word without changing the shaped line or its breaks.
        let lift = if !still && style == 1 { pulse * s.font.size * 0.105 } else { 0.0 };
        if lift > 0.0 {
            let mut cursor = 0;
            for placed in &mut Arc::make_mut(&mut g).rows {
                let row = Arc::make_mut(&mut placed.row);
                for glyph in &row.glyphs {
                    if (from..to).contains(&cursor) && glyph.uv_rect.size.x > 0.0 {
                        let j = glyph.first_vertex as usize;
                        if let Some(quad) = row.visuals.mesh.vertices.get_mut(j..j + 4) {
                            for vertex in quad { vertex.pos.y -= lift; }
                        }
                    }
                    cursor += glyph.chr.len_utf8();
                }
                cursor += usize::from(placed.ends_with_newline);
            }
        }
        if !still && style == 3 {
            let since = ms.unwrap_or_default().saturating_sub(l.start_ms) as f32;
            pos.x += (1.0 - since / 220.0).max(0.0).powi(2) * s.font.size * 0.6;
        }
        let mut offset = 0;
        let tint = super::motion::accent(ui).lerp_to_gamma(ICE, 0.34);
        let karaoke = style == 2 && !still;
        for row in &g.rows {
            let mut bounds = Rect::NOTHING;
            let mut edge = f32::NEG_INFINITY;
            let mut start = 0;
            let mut stop = 0;
            for glyph in &row.glyphs {
                let next = offset + glyph.chr.len_utf8();
                if offset >= from && offset < to {
                    if !bounds.is_positive() { start = offset; }
                    stop = next;
                    let p = pos + row.pos.to_vec2() + vec2(glyph.pos.x, 0.0);
                    bounds.extend_with(p);
                    bounds.extend_with(p + vec2(glyph.advance_width, row.size.y));
                    if offset < end { edge = bounds.right(); }
                }
                offset = next;
            }
            if row.ends_with_newline { offset += 1; }
            if !bounds.is_positive() { continue; }
            if karaoke {
                let count = l.text[from..to].chars().count() as f32;
                let prior = l.text.get(from..start).unwrap_or_default().chars().count() as f32;
                let row_len = l.text.get(start..stop).unwrap_or_default().chars().count().max(1) as f32;
                edge = bounds.left() + bounds.width() * ((fraction * count - prior) / row_len).clamp(0.0, 1.0);
            }
            if edge <= bounds.left() { continue; }
            bounds.max.x = edge;
            let glow = bounds.translate(vec2(0.0, -lift)).expand2(vec2(1.0, 1.0));
            for i in 0..12 {
                let d = if i < 6 { 0.060 } else { 0.138 };
                let delta = Vec2::angled(i as f32 * std::f32::consts::FRAC_PI_3 + if i < 6 { 0.0 } else { 0.52 }) * (s.font.size * d);
                let c = tint.gamma_multiply(if i < 6 { 0.14 } else { 0.064 });
                ui.painter().with_clip_rect(glow.translate(delta)).galley_with_override_text_color(pos + delta, g.clone(), c);
            }
        }
        ui.painter().galley(pos, g.clone(), s.lit);
        if karaoke {
            // A continuous wipe across each wrapped part of the word.
            let mut n = 0;
            let count = l.text[from..to].chars().count() as f32;
            let mut lit = fraction * count;
            for row in &g.rows {
                let mut mask = Rect::NOTHING;
                for glyph in &row.glyphs {
                    if (from..to).contains(&n) && lit > 0.0 {
                        let p = pos + row.pos.to_vec2() + vec2(glyph.pos.x, 0.0);
                        mask.extend_with(p);
                        mask.extend_with(p + vec2(glyph.advance_width * lit.min(1.0), row.size.y));
                        lit -= 1.0;
                    }
                    n += glyph.chr.len_utf8();
                }
                if row.ends_with_newline { n += 1; }
                if mask.is_positive() { ui.painter().with_clip_rect(mask).galley_with_override_text_color(pos, g.clone(), s.lit); }
            }
        }
    } else { ui.painter().galley(pos, g, s.lit); }
    h
}

pub fn no_lyrics(app: &App) -> (&'static str, &'static str) {
    match app.lyrics {
        Load::Loading => (t("Looking for the words…", "Keresem a szöveget…"), ""),
        Load::Failed(_) => (t("The lyrics didn’t load", "A dalszöveg nem töltődött be"), t("Check your connection. They’re asked for again with the next song.", "Ellenőrizd a kapcsolatot. A következő számnál újra megpróbálom.")),
        _ if app.player.track().is_some_and(|t| t.source == nj_core::Source::Spotify) => (t("No lyrics from Spotify", "A Spotify nem ad dalszöveget"), t("Spotify doesn’t share its lyrics with other players, and doesn’t allow anyone else’s next to its songs.", "A Spotify nem adja ki a dalszövegeit más lejátszóknak, és mástól származót sem enged a számai mellé.")),
        _ => (t("No lyrics for this one", "Ehhez nincs dalszöveg"), t("Lyrics come from the file, a .lrc next to it, or lrclib.net.", "A szöveg a fájlból, a mellette lévő .lrc-ből vagy az lrclib.net-ről jön.")),
    }
}

/// Keeps the lyrics moving with every refresh of the screen while a word is being lit.
pub fn follow(ui: &Ui, playing: bool) {
    if playing && !super::motion::still(ui) {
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
    let at = if now.playing { glide(ui, look.with("at"), target, if around.is_some() { 0.14 } else { 0.27 }) } else { target };
    let mut jump = None;
    let fade = super::motion::fade_from(ui);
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
            let dim = if res.hovered() { TEXT } else if on { super::motion::accent(ui).lerp_to_gamma(FAINT, 0.6) }
                else { Color32::from_rgb(177, 182, 218).lerp_to_gamma(Color32::from_rgb(132, 138, 177), distance.sqrt()) };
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
    super::motion::fade_edges(ui, fade, col, at - col.height() / 2.0, tops[words.lines.len()] - at - col.height() / 2.0);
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
