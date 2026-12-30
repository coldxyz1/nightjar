//! Full screen. Six scenes for the song that's on. Press the arrows or the name to change them.

use super::chrome;
use super::hero::hills;
use super::pages::{Sung, follow, lyric_line, rest};
use super::widgets::*;
use crate::app::App;
use crate::icons;
use crate::lang::t;
use crate::theme::*;
use egui::{Align2, Color32, Key, Modifiers, Pos2, Rect, Ui, pos2, vec2};
use nj_core::{Lyrics, Track};
use std::sync::Arc;
use std::time::Duration;

pub const SCENES: usize = 6;

fn name(i: usize) -> &'static str {
    match i {
        0 => t("Moonrise", "Holdkelte"),
        1 => t("Liner notes", "Lemezborító"),
        2 => t("One line", "Egy sor"),
        3 => t("Treetops", "Lombkorona"),
        4 => t("Night clock", "Éjjeli óra"),
        _ => t("Still", "Csend"),
    }
}

struct Scene<'a> {
    all: Rect,
    /// A unit that grows with the screen: 1 at 900 points high.
    k: f32,
    track: &'a Track,
    words: Option<Arc<Lyrics>>,
    line: Option<usize>,
    ms: u64,
    playing: bool,
}

pub fn draw(app: &mut App, ui: &mut Ui, all: Rect) {
    let Some(track) = app.player.track().cloned() else { return super::set_stage(app, false) };
    let now = app.player.now();
    let (left, right) = ui.input_mut(|i| (i.consume_key(Modifiers::NONE, Key::ArrowUp), i.consume_key(Modifiers::NONE, Key::ArrowDown)));
    if left {
        app.settings.scene = (app.settings.scene + SCENES - 1) % SCENES;
    }
    if right {
        app.settings.scene = (app.settings.scene + 1) % SCENES;
    }
    // The sky drifts slowly. A new picture ten times a second is enough for that.
    if now.playing && !app.demo {
        app.drift = (ui.input(|i| i.time) * 10.0).floor() as f32 / 10.0;
        ui.ctx().request_repaint_after(Duration::from_millis(100));
    }
    let words = app.lyrics.ready().cloned().flatten().filter(|l| l.synced);
    if let Some(w) = &words {
        app.fonts.cover(&ui.ctx().clone(), &w.lines.iter().map(|l| l.text.as_str()).collect::<String>());
    }
    let s = Scene {
        all,
        k: (all.height() / 900.0).min(all.width() / 1400.0).clamp(0.5, 2.4),
        track: &track,
        line: words.as_ref().and_then(|w| w.line_at(now.position_ms)),
        words,
        ms: now.position_ms,
        playing: now.playing,
    };
    match app.settings.scene {
        0 => moonrise(app, ui, &s),
        1 => liner(app, ui, &s),
        2 => one_line(app, ui, &s),
        3 => treetops(app, ui, &s),
        4 => night_clock(app, ui, &s),
        _ => still(app, ui, &s),
    }
    if s.words.is_some() && !matches!(app.settings.scene, 4 | 5) {
        follow(ui, now.playing);
    }
    controls(app, ui, all);
}

/// Buttons that show up when the mouse moves.
fn controls(app: &mut App, ui: &mut Ui, all: Rect) {
    let still = ui.input(|i| i.pointer.time_since_last_movement());
    let near = ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| p.y > all.bottom() - 120.0 || p.y < all.top() + 70.0);
    let show = (still < 2.6 || near) && !app.demo && ui.input(|i| i.pointer.hover_pos().is_some()) || app.toasts.iter().any(|t| t.bad);
    if !show {
        ui.ctx().set_cursor_icon(egui::CursorIcon::None);
        return;
    }
    ui.ctx().request_repaint_after(Duration::from_millis(300));
    let w = 640.0f32.min(all.width() - 40.0);
    let r = Rect::from_center_size(pos2(all.center().x, all.bottom() - 62.0), vec2(w, 76.0));
    shadow(ui, r, 38, 34, Color32::from_black_alpha(120));
    ui.painter().rect_filled(r, 38, Color32::from_rgba_unmultiplied(24, 25, 43, 225));
    glass(ui, r, 38, Color32::TRANSPARENT);
    chrome::transport(app, ui, pos2(r.center().x, r.center().y - 11.0), 18.0, 42.0, true);
    seek_and_scene(app, ui, r);
    if IconButton::new(icons::ARROWS_IN, t("Leave full screen (Esc)", "Kilépés a teljes képernyőből (Esc)")).color(TEXT).at(ui, pos2(all.right() - 40.0, all.top() + 38.0)).clicked() {
        super::set_stage(app, false);
    }
}

fn seek_and_scene(app: &mut App, ui: &mut Ui, r: Rect) {
    let accent = app.mood.accent.c32();
    chrome::seek_line(app, ui, Rect::from_center_size(pos2(r.center().x, r.center().y + 23.0), vec2(260.0, 4.0)), accent);
    let label = name(app.settings.scene);
    let w = text_width(ui, label, bold(13.0)) + 30.6;
    if pill(ui, pos2(r.right() - w - 20.0, r.center().y - 17.0), label, None, 34.0).on_hover_text(t("Another scene (up and down keys)", "Másik jelenet (fel és le nyilak)")).clicked() {
        app.settings.scene = (app.settings.scene + 1) % SCENES;
        app.save();
    }
    let track = app.player.track().cloned();
    if let Some(track) = track {
        let liked = app.is_liked(&track);
        let b = if liked { IconButton::new(icons::fill::HEART, t("Unlike", "Kedvelés visszavonása")).fill().color(accent) } else { IconButton::new(icons::HEART, t("Like", "Kedvelés")) };
        if b.at(ui, pos2(r.left() + 40.0, r.center().y)).clicked() {
            app.toggle_like(&track);
        }
    }
}

fn cover(app: &mut App, ui: &Ui, s: &Scene, r: Rect, radius: f32) {
    let id = s.track.art.as_ref().and_then(|a| app.covers.get(ui.ctx(), a, r.width()));
    picture(ui, r, radius, id, icons::MUSIC_NOTES);
}

fn credit(ui: &Ui, s: &Scene, pos: Pos2, anchor: Align2, size: f32, width: f32) {
    let down = if anchor.y() == egui::Align::Max { -1.0 } else { 0.0 };
    text(ui, pos + vec2(0.0, down * size * 1.25), anchor, &s.track.title, bold(size), TEXT, width);
    text(ui, pos + vec2(0.0, (1.0 + down) * size * 1.35), anchor, &s.track.artist, body(size * 0.72), SOFT, width);
}

/// The cover climbs over the horizon behind the words.
fn moonrise(app: &mut App, ui: &mut Ui, s: &Scene) {
    let k = s.k;
    let now = app.player.now();
    let at = if now.duration_ms > 0 { s.ms as f32 / now.duration_ms as f32 } else { 0.5 };
    stars(ui, s.all, 90, 0.7);
    let radius = 150.0 * k;
    let base = s.all.bottom() - 90.0 * k;
    let x = egui::lerp(s.all.left() + radius * 1.5..=s.all.right() - radius * 1.5, at);
    let y = base - 40.0 * k - s.all.height() * 0.50 * (std::f32::consts::PI * (0.10 + 0.8 * at)).sin();
    let disc = Rect::from_center_size(pos2(x, y), vec2(radius * 2.0, radius * 2.0));
    halo(ui, disc, radius, 200, app.mood.accent.alpha(0.30));
    cover(app, ui, s, disc, radius);
    for (depth, (rise, wave, shade)) in [(150.0, 5.0, 0.42), (84.0, 8.0, 0.26)].into_iter().enumerate() {
        let points: Vec<(Pos2, Color32)> = (0..=120)
            .map(|i| {
                let u = i as f32 / 120.0;
                let h = 0.6 + 0.26 * (u * wave + depth as f32 * 2.0 + 0.6).sin() + 0.14 * (u * wave * 2.7 + depth as f32).sin();
                (pos2(egui::lerp(s.all.left()..=s.all.right(), u), s.all.bottom() - rise * k * h - 20.0 * k), app.mood.right.mix(crate::color::Rgb(0.05, 0.055, 0.11), 1.0 - shade).c32())
            })
            .collect();
        hills(ui, &points, s.all.bottom(), Color32::from_rgb(13, 14, 26));
    }
    if let Some(w) = &s.words {
        // The current line and its neighbours, on the sky, away from the moon's height.
        let font = bold(54.0 * k);
        let width = s.all.width() * 0.74;
        let top = s.all.top() + 90.0 * k;
        let i = s.line.unwrap_or(0);
        let l = &w.lines[i];
        let x = s.all.center().x;
        if l.text.is_empty() {
            rest(ui, pos2(x - 38.0 * k, top + 40.0 * k), l, s.ms, 54.0 * k);
        } else {
            veil(ui, Rect::from_center_size(pos2(x, top + 60.0 * k), vec2(width * 0.9, 190.0 * k)));
            let h = lyric_line(ui, pos2(x, top), l, s.line.map(|_| s.ms), &Sung { font, width, center: true, lit: TEXT, dim: white(0.45) });
            if let Some(n) = w.lines.get(i + 1).filter(|n| !n.text.is_empty()) {
                lyric_line(ui, pos2(x, top + h + 16.0 * k), n, None, &Sung { font: bold(28.0 * k), width, center: true, lit: TEXT, dim: white(0.45) });
            }
        }
    }
    credit(ui, s, pos2(s.all.left() + 56.0 * k, s.all.bottom() - 40.0 * k), Align2::LEFT_BOTTOM, 26.0 * k, s.all.width() * 0.5);
}

/// Darkens the sky a little behind words, with soft edges.
fn veil(ui: &Ui, r: Rect) {
    halo(ui, r.shrink(r.height() * 0.25), r.height() * 0.25, 220, Color32::from_rgba_unmultiplied(10, 11, 22, 120));
}

/// The cover on one page and the words on the other, set like a booklet.
fn liner(app: &mut App, ui: &mut Ui, s: &Scene) {
    let k = s.k;
    let side = (s.all.height() * 0.66).min(s.all.width() * 0.42);
    let pic = Rect::from_center_size(pos2(s.all.left() + s.all.width() * 0.27, s.all.center().y), vec2(side, side));
    shadow(ui, pic, 10, 120, Color32::from_black_alpha(130));
    cover(app, ui, s, pic, 10.0 * k);
    let x = pic.right() + 80.0 * k;
    let width = s.all.right() - x - 70.0 * k;
    let accent = app.mood.accent;
    let bottom = pic.bottom();
    text(ui, pos2(x, bottom - 30.0 * k), Align2::LEFT_BOTTOM, &s.track.title, bold(22.0 * k), TEXT, width);
    text(ui, pos2(x, bottom), Align2::LEFT_BOTTOM, &s.track.artist, body(17.0 * k), SOFT, width);
    let Some(w) = &s.words else {
        let g = ui.painter().layout(s.track.title.clone(), serif(78.0 * k), accent.c32(), width);
        ui.painter().galley(pos2(x, pic.top()), g, TEXT);
        return;
    };
    let i = s.line.unwrap_or(0);
    let mut y = pic.top() + side * 0.10;
    if let Some(b) = i.checked_sub(1).map(|b| &w.lines[b]).filter(|b| !b.text.is_empty()) {
        let h = lyric_line(ui, pos2(x, y), b, None, &Sung { font: body(22.0 * k), width, center: false, lit: TEXT, dim: white(0.45) });
        y += h + 22.0 * k;
    } else {
        y += 48.0 * k;
    }
    let l = &w.lines[i];
    if l.text.is_empty() {
        rest(ui, pos2(x + 8.0, y + 40.0 * k), l, s.ms, 60.0 * k);
        y += 110.0 * k;
    } else {
        let h = lyric_line(ui, pos2(x, y), l, s.line.map(|_| s.ms), &Sung { font: serif(68.0 * k), width, center: false, lit: accent.c32(), dim: accent.alpha(0.36) });
        y += h + 26.0 * k;
    }
    if let Some(n) = w.lines.get(i + 1).filter(|n| !n.text.is_empty())
        && y < bottom - 110.0 * k
    {
        lyric_line(ui, pos2(x, y), n, None, &Sung { font: body(22.0 * k), width, center: false, lit: TEXT, dim: white(0.45) });
    }
}

/// Nothing but the line that's being sung, as large as it fits.
fn one_line(app: &mut App, ui: &mut Ui, s: &Scene) {
    let k = s.k;
    let width = s.all.width() - 180.0 * k;
    let l = s.words.as_ref().map(|w| &w.lines[s.line.unwrap_or(0)]);
    let accent = app.mood.accent;
    match l {
        Some(l) if l.text.is_empty() => rest(ui, s.all.center() - vec2(84.0 * k, 20.0 * k), l, s.ms, 120.0 * k),
        l => {
            let shown = l.map_or(&s.track.title, |l| &l.text);
            let mut size = 190.0 * k;
            let mut h;
            loop {
                let g = ui.painter().layout(shown.clone(), bold(size), TEXT, width);
                h = g.size().y;
                // One word on a line must not be broken, and it all has to fit.
                let longest = shown.split_whitespace().max_by_key(|w| w.chars().count()).unwrap_or("");
                if size < 40.0 * k || h < s.all.height() * 0.62 && text_width(ui, longest, bold(size)) < width {
                    break;
                }
                size *= 0.9;
            }
            let pos = pos2(s.all.left() + 90.0 * k, s.all.center().y - h / 2.0 - 20.0 * k);
            let sung = Sung { font: bold(size), width, center: false, lit: TEXT, dim: accent.alpha(0.30) };
            match l {
                Some(l) => lyric_line(ui, pos, l, s.line.map(|_| s.ms), &sung),
                None => {
                    ui.painter().galley(pos, ui.painter().layout(shown.clone(), bold(size), TEXT, width), TEXT);
                    0.0
                }
            };
        }
    }
    let pic = Rect::from_min_size(pos2(s.all.left() + 90.0 * k, s.all.bottom() - 116.0 * k), vec2(64.0 * k, 64.0 * k));
    cover(app, ui, s, pic, 32.0 * k);
    credit(ui, s, pos2(pic.right() + 18.0 * k, pic.top() + 8.0 * k), Align2::LEFT_TOP, 22.0 * k, width * 0.6);
}

/// The sound itself as a line of trees. Spotify's player keeps its sound to itself, so there the
/// trees sway on their own.
fn treetops(app: &mut App, ui: &mut Ui, s: &Scene) {
    let k = s.k;
    let real = app.player.has_spectrum();
    let bars = if real { app.player.spectrum() } else { [0.0; nj_engine::BARS] };
    let time = if s.playing { s.ms as f32 / 1000.0 } else { 0.0 };
    let n = nj_engine::BARS;
    let level = |i: usize| if real { bars[i] } else { 0.30 + 0.12 * (i as f32 * 0.5 + time * 0.5).sin() + 0.07 * (i as f32 * 1.3 - time * 0.33).sin() };
    let base = s.all.bottom();
    let radius = 170.0 * k;
    let moon = Rect::from_center_size(pos2(s.all.center().x, s.all.center().y + 40.0 * k), vec2(radius * 2.0, radius * 2.0));
    halo(ui, moon, radius, 200, app.mood.accent.alpha(0.30));
    cover(app, ui, s, moon, radius);
    // Low notes in the middle, high ones to both sides.
    for (row, (height, shade)) in [(0.50, 0.50), (0.34, 0.24)].into_iter().enumerate() {
        let count = n * 2;
        let w = s.all.width() / count as f32;
        for j in 0..count {
            let from_mid = (j as f32 + 0.5 - n as f32).abs() - 0.5 + row as f32 * 1.5;
            let v = level((from_mid.round() as usize).min(n - 1));
            let h = (26.0 * k + v * s.all.height() * height) * if (j + row) % 2 == 0 { 1.0 } else { 0.86 };
            let x = s.all.left() + (j as f32 + 0.5 + row as f32 * 0.5) * w;
            let c = app.mood.left.mix(app.mood.accent, v * 0.5).mix(crate::color::Rgb(0.05, 0.055, 0.11), 1.0 - shade);
            // A tree: narrow at the top, as wide as its place at the foot.
            ui.painter().add(egui::Shape::convex_polygon(
                vec![pos2(x, base - h), pos2(x + w * 0.34, base - h * 0.62), pos2(x + w * 0.62, base), pos2(x - w * 0.62, base), pos2(x - w * 0.34, base - h * 0.62)],
                c.c32(),
                egui::Stroke::NONE,
            ));
        }
    }
    credit(ui, s, pos2(s.all.center().x, s.all.top() + 64.0 * k), Align2::CENTER_TOP, 40.0 * k, s.all.width() * 0.8);
    if s.playing {
        ui.ctx().request_repaint_after(Duration::from_millis(if real { 33 } else { 60 }));
    }
}

fn night_clock(app: &mut App, ui: &mut Ui, s: &Scene) {
    let k = s.k;
    let (h, m, sec) = local_time();
    text(ui, s.all.center() - vec2(0.0, 50.0 * k), Align2::CENTER_CENTER, &format!("{h}:{m:02}"), bold(300.0 * k), app.mood.accent.c32(), s.all.width());
    let pic = Rect::from_center_size(pos2(s.all.center().x, s.all.center().y + 190.0 * k), vec2(76.0 * k, 76.0 * k));
    let w = text_width(ui, &s.track.title, bold(24.0 * k)).max(text_width(ui, &s.track.artist, body(17.3 * k))).min(s.all.width() * 0.5);
    let pic = pic.translate(vec2(-(w + 20.0 * k) / 2.0, 0.0));
    cover(app, ui, s, pic, 38.0 * k);
    credit(ui, s, pos2(pic.right() + 20.0 * k, pic.top() + 10.0 * k), Align2::LEFT_TOP, 24.0 * k, w + 4.0);
    ui.ctx().request_repaint_after(Duration::from_secs(61 - sec.min(60) as u64));
}

/// Only the cover, for looking at.
fn still(app: &mut App, ui: &mut Ui, s: &Scene) {
    let k = s.k;
    let side = s.all.height() * 0.68;
    let pic = Rect::from_center_size(s.all.center() - vec2(0.0, 36.0 * k), vec2(side, side));
    halo(ui, pic, 20.0, 200, app.mood.accent.alpha(0.22));
    cover(app, ui, s, pic, 18.0 * k);
    credit(ui, s, pos2(s.all.center().x, pic.bottom() + 28.0 * k), Align2::CENTER_TOP, 24.0 * k, s.all.width() * 0.8);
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
