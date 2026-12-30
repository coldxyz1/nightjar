//! Rows of songs, and shelves of covers.

use super::widgets::*;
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

pub const ROW: f32 = 58.0;

pub struct Rows<'a> {
    pub tracks: &'a [Track],
    pub from: Option<String>,
    pub numbers: bool,
    pub covers: bool,
}

pub fn head(ui: &mut Ui, s: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
    text(ui, pos2(r.left() + 4.0, r.bottom() - 20.0), Align2::LEFT_CENTER, s, bold(19.0), TEXT, r.width());
}

/// Songs, one below the other. Only the ones in view are made, however long the list is.
pub fn rows(app: &mut App, ui: &mut Ui, list: Rows) {
    let top = ui.cursor().top();
    let width = ui.available_width();
    let (area, _) = ui.allocate_exact_size(vec2(width, ROW * list.tracks.len() as f32), Sense::hover());
    let clip = ui.clip_rect();
    let first = ((clip.top() - top) / ROW).floor().max(0.0) as usize;
    let last = (((clip.bottom() - top) / ROW).ceil().max(0.0) as usize).min(list.tracks.len());
    let mut play = None;
    for i in first..last {
        let r = Rect::from_min_size(pos2(area.left(), top + ROW * i as f32), vec2(width, ROW));
        if row(app, ui, r, &list.tracks[i], i, &list) {
            play = Some(i);
        }
    }
    if let Some(i) = play {
        app.play(list.tracks.to_vec(), i, list.from.clone());
    }
}

fn row(app: &mut App, ui: &mut Ui, r: Rect, track: &Track, i: usize, list: &Rows) -> bool {
    app.fonts.cover(&ui.ctx().clone(), &format!("{}{}{}", track.title, track.artist, track.album));
    let accent = app.mood.accent.c32();
    let current = app.player.track().is_some_and(|t| t.id == track.id);
    let res = ui.interact(r, ui.id().with(("row", i, &track.id)), Sense::click());
    named(&res, WidgetType::Button, &format!("{} – {}", track.title, track.artist));
    let hot = ui.rect_contains_pointer(r) || res.has_focus();
    if hot {
        ui.painter().rect_filled(r.shrink2(vec2(0.0, 1.0)), 12, white(0.065));
    }
    let y = r.center().y;
    let mut x = r.left() + 12.0;
    if list.numbers {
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
    if list.covers {
        let pic = Rect::from_min_size(pos2(x, y - 21.0), vec2(42.0, 42.0));
        let id = track.art.as_ref().and_then(|a| app.covers.get(ui.ctx(), a, 42.0));
        picture(ui, pic, 8.0, id, if track.source == Source::Radio { icons::RADIO } else { icons::MUSIC_NOTES });
        if !list.numbers && (current || hot) {
            ui.painter().rect_filled(pic, 8, night(0.55));
            if current {
                playing_mark(ui, pic.center(), accent, app.player.now().playing);
            } else {
                ui.painter().text(pic.center(), Align2::CENTER_CENTER, icons::fill::PLAY, icon_fill(16.0), TEXT);
            }
        }
        x += 56.0;
    }
    let right = r.right() - 14.0;
    let wide = r.width() > 640.0;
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
    if (hot || liked) && r.width() > 420.0 {
        let b = if liked { IconButton::new(icons::fill::HEART, t("Unlike", "Kedvelés visszavonása")).fill().color(accent) } else { IconButton::new(icons::HEART, t("Like", "Kedvelés")) };
        let clicked = ui.push_id(i, |ui| b.size(17.0).at(ui, pos2(right - 66.0, y)).clicked()).inner;
        if clicked {
            app.toggle_like(track);
        }
    }
    focus_ring(ui, &res, 12);
    let res = res.on_hover_cursor(CursorIcon::PointingHand);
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
    });
    res.clicked()
}

/// Covers side by side. Scrolls sideways with Shift and the wheel, or by dragging.
pub fn shelf(app: &mut App, ui: &mut Ui, salt: &str, items: &[Collection]) {
    let size = 156.0;
    let mut open = None;
    let mut play = None;
    egui::ScrollArea::horizontal().id_salt(salt).auto_shrink([false, true]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            for c in items {
                let (r, res) = ui.allocate_exact_size(vec2(size, size + 54.0), Sense::click());
                if !ui.is_rect_visible(r) {
                    continue;
                }
                if card(app, ui, r, c, &res) {
                    play = Some(c.clone());
                } else if res.clicked() {
                    open = Some(c.clone());
                }
            }
        });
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
    let pic = Rect::from_min_size(r.min, vec2(r.width(), r.width()));
    let id = c.art.as_ref().and_then(|a| app.covers.get(ui.ctx(), a, r.width()));
    picture(ui, pic, if round { r.width() / 2.0 } else { 14.0 }, id, icons::MUSIC_NOTES);
    let here = app.player.from.as_deref() == Some(&c.id);
    let accent = app.mood.accent.c32();
    let (align, x) = if round { (Align2::CENTER_CENTER, r.center().x) } else { (Align2::LEFT_CENTER, r.left() + 2.0) };
    text(ui, pos2(x, pic.bottom() + 19.0), align, &c.title, bold(14.0), if here { accent } else { TEXT }, r.width() - 4.0);
    text(ui, pos2(x, pic.bottom() + 38.0), align, &about(c), body(12.5), FAINT, r.width() - 4.0);
    focus_ring(ui, res, 14);
    res.clone().on_hover_cursor(CursorIcon::PointingHand);
    let hot = ui.rect_contains_pointer(r);
    if !hot || round {
        return false;
    }
    let b = pic.right_bottom() - vec2(28.0, 28.0);
    let hit = ui.interact(Rect::from_center_size(b, vec2(42.0, 42.0)), ui.id().with(("card play", &c.id)), Sense::click());
    named(&hit, WidgetType::Button, t("Play", "Lejátszás"));
    ui.painter().circle_filled(b, if hit.hovered() { 22.0 } else { 20.0 }, accent);
    ui.painter().text(b, Align2::CENTER_CENTER, icons::fill::PLAY, icon_fill(18.0), INK);
    hit.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
