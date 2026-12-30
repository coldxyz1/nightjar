//! These cinema compositions share lyric timing, the transport and a thin
//! progress edge. Only the parts of a scene that change need to be redrawn.
use super::{chrome, light, room::{Sung, follow, lyric_line, rest}, widgets::*};
use crate::app::App;
use crate::icons;
use crate::lang::t;
use crate::theme::*;
use egui::{Align2, Color32, Key, Modifiers, Pos2, Rect, Stroke, Ui, Vec2, pos2, vec2};
use nj_core::{Lyrics, Source, Track};
use std::sync::Arc;
use std::time::Duration;

#[path = "gallery.rs"]
mod gallery;

pub const SCENES: usize = 16;

fn name(i: usize) -> &'static str {
    match i {
        0 => t("Night flight", "Éji repülés"),
        1 => t("Turntable", "Lemezjátszó"),
        2 => t("Verse", "Versszak"),
        3 => t("Record shelf", "Lemezpolc"),
        4 => t("Night clock", "Éjjeli óra"),
        5 => t("Artwork", "Borító"),
        6 => t("Sleeve notes", "Lemezfüzet"),
        7 => t("Broadside", "Plakát"),
        8 => t("Spotlight", "Reflektorfény"),
        9 => t("Echo tunnel", "Visszhang"),
        10 => t("Orbit", "Keringés"),
        11 => t("Messages", "Üzenetek"),
        12 => t("Last light", "Alkony"),
        13 => t("Postcard", "Képeslap"),
        14 => t("Constellation", "Csillagkép"),
        _ => t("Split screen", "Osztott kép"),
    }
}

struct Scene<'a> {
    all: Rect,
    k: f32,
    track: &'a Track,
    words: Option<Arc<Lyrics>>,
    line: Option<usize>,
    ms: u64,
    at: f32,
    playing: bool,
    tint: Color32,
}

pub fn draw(app: &mut App, ui: &mut Ui, all: Rect) {
    let Some(mut track) = app.player.track().cloned() else { return super::set_stage(app, false) };
    if let Some(title) = &app.player.station_title {
        track.artist = std::mem::replace(&mut track.title, title.clone());
    }
    let now = app.player.now();
    let (prev, next) = ui.input_mut(|i| (i.consume_key(Modifiers::NONE, Key::ArrowUp), i.consume_key(Modifiers::NONE, Key::ArrowDown)));
    let mut scene = app.settings.scene % SCENES;
    if prev || next {
        scene = (scene + if prev { SCENES - 1 } else { 1 }) % SCENES;
        app.settings.scene = scene;
        app.save();
    }
    let words = app.lyrics.ready().cloned().flatten().filter(|l| l.synced && !l.lines.is_empty());
    let line = words.as_ref().and_then(|w| w.line_at(now.position_ms));
    app.fonts.cover(ui.ctx(), &track.title);
    app.fonts.cover(ui.ctx(), &track.artist);
    if let Some(w) = &words {
        for l in w.lines.iter().skip(line.unwrap_or(0).saturating_sub(1)).take(3) { app.fonts.cover(ui.ctx(), &l.text); }
    }
    let s = Scene {
        all,
        k: (all.height() / 900.0).min(all.width() / 1400.0).clamp(0.55, 1.8),
        track: &track,
        line,
        words,
        ms: now.position_ms,
        at: super::room::progress(&now),
        playing: now.playing,
        tint: app.mood.accent.c32(),
    };
    let still = app.settings.theme.still;
    super::motion::anchor(ui, true, Rect::from_center_size(all.center(), Vec2::splat(all.height() * 0.48)));
    gallery::sky(app, ui, &s, scene);
    let k = super::motion::change(ui, "scene", egui::Id::new(scene), 0.23, still);
    let k = k.min(super::motion::song(ui));
    super::motion::enter(ui, k, |ui| match scene {
        0 => flight(app, ui, &s),
        1 => turntable(app, ui, &s),
        2 => verse(ui, &s),
        3 => jackets(app, ui, &s),
        4 => clock_face(app, ui, &s),
        5 => artwork(app, ui, &s),
        _ => gallery::draw(app, ui, &s, scene),
    });
    if scene != 5 && let Some(l) = s.words.as_ref().and_then(|w| s.line.and_then(|i| w.lines.get(i))) {
        let moving = l.text.is_empty() && s.ms < l.end_ms
            || l.words.iter().any(|w| w.start_ms <= s.ms + 80 && s.ms < w.end_ms);
        follow(ui, s.playing && moving);
    }
    if now.duration_ms > 0 {
        let rail = Rect::from_min_size(pos2(all.left(), all.bottom() - 3.0), vec2(all.width() * s.at, 3.0));
        light::wash(ui, rail, 0.0, IRIS, s.tint);
        if s.playing { ui.ctx().request_repaint_after(Duration::from_millis(135)); }
    }
    controls(app, ui, all);
}

fn controls(app: &mut App, ui: &mut Ui, all: Rect) {
    let (still, pointer, tab) = ui.input(|i| (i.pointer.time_since_last_movement(), i.pointer.hover_pos(), i.key_pressed(Key::Tab)));
    let near = pointer.is_some_and(|p| p.y > all.bottom() - 120.0 || p.y < all.top() + 70.0);
    let menu = egui::Id::new("cinema picker");
    let mut choosing = ui.data(|d| d.get_temp::<bool>(menu)).unwrap_or(false);
    let show = choosing || (pointer.is_some() && (still < 2.6 || near)) || tab || ui.memory(|m| m.focused().is_some());
    if !show {
        ui.ctx().set_cursor_icon(egui::CursorIcon::None);
        return;
    }
    if !near && still < 2.6 && app.player.now().playing {
        ui.ctx().request_repaint_after(Duration::from_secs_f32((2.61 - still).max(0.04)));
    }
    let r = Rect::from_center_size(pos2(all.center().x, all.bottom() - 62.0), vec2(716.0_f32.min(all.width() - 40.0), 80.0));
    shadow(ui, r, 26, 34, Color32::from_black_alpha(120));
    glass(ui, r, 26, night(0.90));
    chrome::transport(app, ui, r.center() - vec2(0.0, 11.0), 18.0, 42.0, true);
    let accent = app.mood.accent.c32();
    chrome::seek_line(app, ui, Rect::from_center_size(r.center() + vec2(0.0, 22.0), vec2(224.0, 4.0)), accent);
    let label = name(app.settings.scene % SCENES);
    let w = text_width(ui, label, bold(13.0)) + 30.6;
    if pill(ui, pos2(r.right() - w - 20.0, r.center().y - 17.0), label, None, 34.0)
        .on_hover_text(t("Change scene with the up and down keys", "Nézetváltás a fel és le nyíllal")).clicked() {
        choosing = !choosing;
    }
    if choosing {
        let names: Vec<_> = (0..SCENES).map(name).collect();
        let top = r.center_top() - vec2(0.0, 222.0);
        let panel = Rect::from_min_size(top - vec2(358.0, 0.0), vec2(716.0, 208.0));
        if let Some(i) = super::widgets::picker(ui, panel, &names, app.settings.scene % SCENES, 4) {
            app.settings.scene = i;
            app.save();
            choosing = false;
        }
        if ui.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !panel.contains(p) && !r.contains(p))) { choosing = false; }
    }
    ui.data_mut(|d| d.insert_temp(menu, choosing));
    if choosing {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Default);
    }
    if let Some(track) = app.player.track().cloned() {
        like(app, ui, &track, r.left_center() + vec2(38.0, 0.0));
    }
    if IconButton::new(icons::ARROWS_IN, t("Leave full screen (Esc)", "Kilépés a teljes képernyőből (Esc)"))
        .color(TEXT).at(ui, pos2(all.right() - 40.0, all.top() + 38.0)).clicked() {
        super::set_stage(app, false);
    }
}

fn cover(app: &mut App, ui: &Ui, track: &Track, r: Rect, radius: f32) {
    let id = track.art.as_ref().and_then(|a| app.covers.get(ui.ctx(), a, r.width()));
    shadow(ui, r, radius as u8, 44, Color32::from_black_alpha(140));
    picture(ui, r, radius, id, icons::MUSIC_NOTES);
}

fn credit(ui: &Ui, s: &Scene, center: Pos2, width: f32) {
    let large = s.k >= 1.2;
    text(ui, center, Align2::CENTER_CENTER, &s.track.title, bold(if large { 32.0 } else { 24.0 }), TEXT, width);
    text(ui, center + vec2(0.0, if large { 38.0 } else { 29.0 }), Align2::CENTER_CENTER, &s.track.artist,
        body(if large { 20.0 } else { 16.0 }), SOFT, width);
}

/// Fit on a short type scale, keeping both surrounding lines clear of the active one.
fn verse_block(ui: &mut Ui, s: &Scene, block: Rect, center: bool, italic: bool, big: bool) {
    let lines = s.words.as_ref().map(|w| &w.lines);
    let i = s.line.unwrap_or(0);
    let current = lines.and_then(|v| v.get(i));
    let shown = current.map_or(s.track.title.as_str(), |l| l.text.as_str());
    let w = block.width() - 16.0;
    let x = if center { block.center().x } else { block.left() + 8.0 };
    let mid = block.center().y;
    let align = if center { Align2::CENTER_CENTER } else { Align2::LEFT_CENTER };
    let mut font = bold(24.0);
    let mut height = 0.0;
    let max_size = (if big { 88.0 } else { 56.0 }) * s.k;
    for size in [96.0, 76.0, 60.0, 48.0, 38.0, 30.0, 24.0] {
        if size > max_size && size > 24.0 { continue; }
        font = if italic { serif(size) } else { bold(size) };
        let mut job = egui::text::LayoutJob::simple(shown.to_owned(), font.clone(), TEXT, w);
        for section in &mut job.sections { section.format.line_height = Some(size * 1.22); }
        height = ui.painter().layout_job(job).size().y.max(size * 1.22);
        if height < block.height() * 0.62 { break; }
    }
    let arrival = super::motion::change(ui, "stage line", egui::Id::new((s.line, &s.track.id)), 0.225, super::motion::still(ui));
    let y = mid - height * 0.5 + 15.0 * (1.0 - arrival);
    let small = if s.k < 0.85 { 16.0 } else { 22.0 };
    let gap = small * 1.8;
    let sung = Sung { font, width: w, center, lit: TEXT, dim: s.tint.lerp_to_gamma(Color32::from_rgb(135, 141, 177), 0.68) };
    child(ui, block, "cinema verse", |ui| {
        if let Some(l) = current {
            if let Some(before) = lines.and_then(|v| i.checked_sub(1).and_then(|j| v.get(j))) {
                text(ui, pos2(x, y - gap), align, &before.text, body(small), SOFT, w);
            }
            if l.text.is_empty() {
                let left = if center { x - sung.font.size * 0.7 } else { x + 12.0 };
                rest(ui, pos2(left, mid), l, s.ms, sung.font.size);
            } else {
                lyric_line(ui, pos2(x, y), l, s.line.map(|_| s.ms), &sung);
            }
            if let Some(after) = lines.and_then(|v| v.get(i + 1)) {
                text(ui, pos2(x, y + height + gap), align, &after.text, body(small), SOFT, w);
            }
        } else {
            text(ui, pos2(x, mid - 12.0), align, shown, sung.font.clone(), TEXT, w);
            text(ui, pos2(x, mid + sung.font.size * 0.8), align, &s.track.artist, body(small), SOFT, w);
        }
    });
}

fn flight(app: &mut App, ui: &mut Ui, s: &Scene) {
    let r = s.all;
    let at = |u: f32, v: f32| r.min + vec2(u * r.width(), v * r.height());
    stars(ui, r, 136, 0.95);
    let path = Rect::from_min_max(at(0.0, 0.61), at(1.0, 1.0));
    light::flight(ui, path, s.tint, Some(0.14 + s.at * 0.72));
    let side = (r.width() * 0.32).min(r.height() * 0.52);
    let jacket = Rect::from_center_size(at(0.254, 0.44), Vec2::splat(side));
    halo(ui, jacket, 28.0, 146, s.tint.gamma_multiply(0.26));
    super::motion::anchor(ui, true, jacket);
    cover(app, ui, s.track, jacket, 20.0);
    if s.words.is_some() {
        credit(ui, s, jacket.center_bottom() + vec2(0.0, 36.0 * s.k.max(0.85)), side + 45.0);
    }
    let block = Rect::from_min_max(at(0.47, 0.12), at(0.94, 0.78));
    verse_block(ui, s, block, false, false, false);
}

fn turntable(app: &mut App, ui: &mut Ui, s: &Scene) {
    let r = s.all;
    let side = (r.width() * 0.43).min(r.height() * 0.74);
    let disk = Rect::from_center_size(pos2(r.left() + r.width() * 0.28, r.center().y), Vec2::splat(side));
    halo(ui, disk, side * 0.5, 120, s.tint.gamma_multiply(0.20));
    super::motion::anchor(ui, true, disk.shrink(side * 0.31));
    light::vinyl(app, ui, disk, s.track.art.as_ref(), true);
    light::arm(ui, disk, s.at, s.playing);
    let x = r.left() + r.width() * 0.57;
    let end = r.right() - r.width() * 0.06;
    let block = Rect::from_min_max(pos2(x, disk.top()), pos2(end, disk.bottom() - 64.0 * s.k));
    verse_block(ui, s, block, false, true, false);
    if s.words.is_some() {
        ui.painter().line_segment([pos2(x, block.bottom()), pos2(end, block.bottom())], Stroke::new(1.0f32, white(0.25)));
        text(ui, pos2(x, block.bottom() + 20.0), Align2::LEFT_CENTER, &s.track.title, bold(18.0), TEXT, end - x);
        text(ui, pos2(x, block.bottom() + 44.0), Align2::LEFT_CENTER, &s.track.artist, body(15.0), SOFT, end - x);
    }
}

fn verse(ui: &mut Ui, s: &Scene) {
    let block = s.all.shrink2(vec2(s.all.width() * 0.11, s.all.height() * 0.16));
    let c = block.center_top() - vec2(0.0, 12.0);
    light::bird(ui, c, 42.0, s.tint);
    verse_block(ui, s, block, true, true, true);
    if s.words.is_some() {
        let by = format!("{}   ·   {}", s.track.title, s.track.artist);
        text(ui, block.center_bottom() + vec2(0.0, 12.0), Align2::CENTER_CENTER, &by, body(16.0), SOFT, block.width());
    }
}

fn jackets(app: &mut App, ui: &mut Ui, s: &Scene) {
    let r = s.all;
    let side = (r.width() * 0.26).min(r.height() * 0.43);
    let c = pos2(r.center().x, r.top() + r.height() * 0.345);
    let upcoming = app.player.upcoming();
    let mut neighbors = Vec::new();
    for index in upcoming {
        let track = &app.player.queue[index];
        if track.art != s.track.art && !neighbors.iter().any(|t: &Track| t.art == track.art) {
            neighbors.push(track.clone());
            if neighbors.len() == 6 { break; }
        }
    }
    for (i, track) in neighbors.iter().enumerate().rev() {
        let depth = (i / 2 + 1) as f32;
        let delta = if i & 1 == 0 { 1.0 } else { -1.0 };
        let pos = c + vec2(delta * side * (0.28 + depth * 0.43), 0.0);
        let back = Rect::from_center_size(pos, Vec2::splat(side * (1.0 - depth * 0.13)));
        cover(app, ui, track, back, 14.0);
        ui.painter().rect_filled(back, 14, night(depth * 0.17));
    }
    let pic = Rect::from_center_size(c, Vec2::splat(side));
    super::motion::anchor(ui, true, pic);
    cover(app, ui, s.track, pic, 18.0);
    if s.words.is_some() {
        let label = Rect::from_min_size(pic.left_bottom() + vec2(8.0, -58.0), vec2(side - 16.0, 50.0));
        glass(ui, label, 13, night(0.84));
        text(ui, label.center() - vec2(0.0, 9.0), Align2::CENTER_CENTER, &s.track.title, bold(15.0), TEXT, label.width() - 14.0);
        text(ui, label.center() + vec2(0.0, 10.0), Align2::CENTER_CENTER, &s.track.artist, body(13.0), SOFT, label.width() - 14.0);
    }
    let block = Rect::from_min_max(pos2(r.left() + r.width() * 0.08, pic.bottom() + 8.0), r.max - vec2(r.width() * 0.08, 32.0));
    verse_block(ui, s, block, true, false, false);
}

fn clock_face(app: &mut App, ui: &mut Ui, s: &Scene) {
    let (h, m, sec) = local_time();
    let r = s.all;
    let at = |u: f32, v: f32| r.min + vec2(u * r.width(), v * r.height());
    let size = if s.k < 0.85 { 48.0 } else if s.k > 1.3 { 88.0 } else { 68.0 };
    let stamp = format!("{h:02}:{m:02}");
    text(ui, at(0.5, 0.137), Align2::CENTER_CENTER, &stamp, bold(size), TEXT, r.width() * 0.38);
    let side = (0.25 * r.width()).min(0.40 * r.height());
    let pic = Rect::from_center_size(at(0.185, 0.48), Vec2::splat(side));
    super::motion::anchor(ui, true, pic);
    cover(app, ui, s.track, pic, 20.0);
    credit(ui, s, pic.center_bottom() + vec2(0.0, 30.0), side + 34.0);
    verse_block(ui, s, Rect::from_min_max(at(0.353, 0.235), at(0.718, 0.814)), false, false, false);
    let card = Rect::from_center_size(at(0.853, 0.512), vec2(r.width() * 0.225, (r.height() * 0.5).clamp(280.0, 424.0)));
    glass(ui, card, 24, night(0.56));
    let next = app.player.upcoming();
    let w = card.width();
    text(ui, card.min + vec2(18.0, 30.0), Align2::LEFT_CENTER, t("Up next", "Következik"), bold(18.0), s.tint, w - 34.0);
    if next.is_empty() {
        text(ui, card.center(), Align2::CENTER_CENTER, t("The queue is empty", "A sor üres"), body(14.0), SOFT, w - 18.0);
    }
    let stride = (card.height() - 66.0) / 4.0;
    for (i, &index) in next.iter().take(4).enumerate() {
        let tr = app.player.queue[index].clone();
        let row = Rect::from_min_size(card.min + vec2(9.0, 54.0 + stride * i as f32), vec2(w - 18.0, stride - 4.0));
        if i == 0 { light::wash(ui, row, 12.0, s.tint.gamma_multiply(0.23), white(0.035)); }
        let size = (stride - 17.0).min(58.0);
        let tile = Rect::from_center_size(row.left_center() + vec2(8.0 + size / 2.0, 0.0), Vec2::splat(size));
        let tex = tr.art.as_ref().and_then(|a| app.covers.get(ui.ctx(), a, size));
        picture(ui, tile, 8.0, tex, icons::MUSIC_NOTES);
        let width = row.right() - tile.right() - 17.0;
        text(ui, tile.right_center() + vec2(10.0, -9.0), Align2::LEFT_CENTER, &tr.title, bold(14.0), TEXT, width);
        text(ui, tile.right_center() + vec2(10.0, 10.0), Align2::LEFT_CENTER, &tr.artist, body(13.0), SOFT, width);
    }
    if s.playing { ui.ctx().request_repaint_after(Duration::from_secs(60 - u64::from(sec.min(59)))); }
}

fn artwork(app: &mut App, ui: &mut Ui, s: &Scene) {
    let r = s.all;
    let side = (r.height() * 0.64).min(r.width() * 0.58);
    let pic = Rect::from_center_size(r.center() - vec2(0.0, 44.0 * s.k), Vec2::splat(side));
    super::motion::anchor(ui, true, pic);
    if !app.settings.theme.still && s.track.source != Source::Spotify && app.player.has_spectrum() {
        let levels = app.player.spectrum();
        let dx = r.width() * 0.9 / levels.len() as f32;
        for (i, level) in levels.iter().enumerate() {
            let x = r.left() + r.width() * 0.05 + (i as f32 + 0.5) * dx;
            let h = 2.0 + level.clamp(0.0, 1.0) * r.height() * 0.58;
            let bar = Rect::from_center_size(pos2(x, pic.center().y), vec2(dx * 0.52, h));
            ui.painter().rect_filled(bar, 16, s.tint.gamma_multiply(0.32));
        }
        if s.playing { ui.ctx().request_repaint(); }
    } else {
        stars(ui, r.shrink(24.0), 122, 1.0);
    }
    halo(ui, pic, 22.0, 142, s.tint.gamma_multiply(0.31));
    cover(app, ui, s.track, pic, 20.0);
    credit(ui, s, pic.center_bottom() + vec2(0.0, 40.0 * s.k.max(0.8)), side + 36.0);
}

fn local_time() -> (u16, u16, u16) {
    #[cfg(windows)]
    {
        // SAFETY: it only fills in the structure it's given.
        let t = unsafe {
            let mut t = std::mem::zeroed();
            windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t);
            t
        };
        (t.wHour, t.wMinute, t.wSecond)
    }
    #[cfg(not(windows))]
    {
        let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        ((s / 3600 % 24) as u16, (s / 60 % 60) as u16, (s % 60) as u16)
    }
}
