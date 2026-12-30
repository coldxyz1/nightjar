//! What's drawn, from the outside in.

mod chrome;
mod hero;
mod lists;
mod pages;
mod popups;
mod settings;
mod stage;
pub mod widgets;

use crate::app::{App, Page, Popup};
use crate::shell::Ask;
use crate::theme::*;
use egui::{Align2, Key, Modifiers, Rect, Ui, pos2, vec2};
use widgets::*;

pub fn draw(app: &mut App, ui: &mut Ui) {
    let all = ui.max_rect();
    keys(app, ui);
    if app.mini {
        return chrome::mini(app, ui, all);
    }
    if app.stage {
        stage::draw(app, ui, all);
        return toasts(app, ui, all);
    }
    app.drift = 0.0;
    let gap = 12.0;
    let side = if app.settings.sidebar { 236.0 } else { 64.0 };
    let left = Rect::from_min_max(all.min + vec2(gap, gap), pos2(all.left() + gap + side, all.bottom() - gap));
    chrome::sidebar(app, ui, left);
    let main = Rect::from_min_max(pos2(left.right() + gap, all.top()), all.max);
    let top = Rect::from_min_max(main.min, pos2(main.right() - gap, main.top() + 64.0));
    let body = Rect::from_min_max(pos2(main.left(), top.bottom()), main.max);
    // The songs still to load when scrolling, and rows, need to know how much the bar hides.
    let bar = Rect::from_min_max(pos2(main.left(), all.bottom() - gap - 76.0), pos2(all.right() - gap, all.bottom() - gap));
    pages::draw(app, ui, body);
    chrome::top_bar(app, ui, top);
    chrome::player_bar(app, ui, bar);
    popups::draw(app, ui, bar, all);
    toasts(app, ui, all);
}

fn toasts(app: &mut App, ui: &mut Ui, all: Rect) {
    app.toasts.retain(|t| t.since.elapsed().as_secs_f32() < if t.bad { 7.0 } else { 3.5 });
    let mut y = all.bottom() - 112.0;
    for t in app.toasts.iter().rev() {
        let width = (all.width() - 120.0).min(520.0);
        let g = ui.painter().layout(t.text.clone(), body(14.0), TEXT, width);
        let r = Rect::from_center_size(pos2(all.center().x, y - g.size().y / 2.0), g.size() + vec2(36.0, 22.0));
        shadow(ui, r, 14, 24, egui::Color32::from_black_alpha(120));
        ui.painter().rect_filled(r, 14, egui::Color32::from_rgb(44, 46, 72));
        if t.bad {
            ui.painter().rect_filled(Rect::from_min_size(r.min + vec2(8.0, 10.0), vec2(3.0, r.height() - 20.0)), 2, DANGER);
        }
        ui.painter().galley(r.min + vec2(18.0, 11.0), g, TEXT);
        y = r.top() - 10.0;
    }
    if !app.toasts.is_empty() {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(400));
    }
}

fn keys(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let (ctrl_k, ctrl_f, f11) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::COMMAND, Key::K),
            i.consume_key(Modifiers::COMMAND, Key::F),
            i.consume_key(Modifiers::NONE, Key::F11),
        )
    });
    if ctrl_k && !app.mini && !app.stage {
        app.popup = if app.popup == Some(Popup::Find) { None } else { Some(Popup::Find) };
        app.find.clear();
        app.find_at = 0;
        app.focus_search = true;
    }
    if ctrl_f && !app.mini && !app.stage {
        app.popup = None;
        app.go(Page::Search);
        app.focus_search = true;
    }
    if f11 && !app.mini {
        set_stage(app, !app.stage);
    }
    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        if app.popup.take().is_some() {
        } else if app.stage {
            set_stage(app, false);
        } else if app.mini {
            app.mini = false;
            app.ask(Ask::Mini(false));
        }
    }
    if ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Extra1)) {
        app.go_back();
    }
    if ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Extra2)) {
        app.go_forward();
    }
    if ctx.egui_wants_keyboard_input() {
        return;
    }
    let focused = ctx.memory(|m| m.focused().is_some());
    let act = |mods: Modifiers, key: Key| ctx.input_mut(|i| i.consume_key(mods, key));
    if act(Modifiers::COMMAND, Key::ArrowRight) {
        app.player.next();
        app.changed();
    }
    if act(Modifiers::COMMAND, Key::ArrowLeft) {
        app.player.previous();
        app.changed();
    }
    if !focused && act(Modifiers::NONE, Key::Space) {
        app.player.toggle();
    }
    if !focused {
        let now = app.player.now();
        if act(Modifiers::NONE, Key::ArrowRight) {
            app.player.seek((now.position_ms + 5000).min(now.duration_ms));
        }
        if act(Modifiers::NONE, Key::ArrowLeft) {
            app.player.seek(now.position_ms.saturating_sub(5000));
        }
    }
    if act(Modifiers::NONE, Key::M) {
        app.player.toggle_mute();
    }
    if act(Modifiers::NONE, Key::F) && !app.mini {
        set_stage(app, !app.stage);
    }
    if act(Modifiers::NONE, Key::L) && !app.mini && !app.stage {
        if app.page == Page::Lyrics { app.go_back() } else { app.go(Page::Lyrics) }
    }
}

pub fn set_stage(app: &mut App, on: bool) {
    if on == app.stage || on && app.player.track().is_none() {
        return;
    }
    app.stage = on;
    app.popup = None;
    app.ask(Ask::Fullscreen(on));
}

/// A short line in the middle of an empty page, with something to do about it.
fn empty(ui: &mut Ui, area: Rect, icon_name: &str, title: &str, hint: &str, action: Option<(&str, egui::Color32)>) -> bool {
    let c = pos2(area.center().x, area.top() + (area.height() * 0.36).min(240.0));
    ui.painter().text(c - vec2(0.0, 44.0), Align2::CENTER_CENTER, icon_name, icon(44.0), white(0.4));
    text(ui, c, Align2::CENTER_CENTER, title, bold(20.0), TEXT, area.width());
    let g = ui.painter().layout_job({
        let mut j = egui::text::LayoutJob::simple(hint.to_owned(), body(14.0), SOFT, 420.0);
        j.halign = egui::Align::Center;
        j
    });
    let h = g.size().y;
    ui.painter().galley(c + vec2(0.0, 20.0), g, SOFT);
    if let Some((label, color)) = action {
        let w = text_width(ui, label, bold(13.0)) + 34.0;
        return pill(ui, pos2(c.x - w / 2.0, c.y + 38.0 + h), label, Some(color), 38.0).clicked();
    }
    false
}
