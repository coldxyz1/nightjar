//! What's drawn, from the outside in.

mod motion;
mod year;
mod appearance;
mod chrome;
mod hero;
mod lists;
mod light;
mod room;
mod looks;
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
    let arrival = motion::begin(app, ui);
    if app.mini {
        return chrome::mini(app, ui, all);
    }
    if app.stage {
        stage::draw(app, ui, all);
        motion::bridge(app, ui, true);
        return toasts(app, ui, all);
    }
    app.drift = 0.0;
    light::plate(app, ui, all, 0, "curtain", 0.19);
    let gap = if all.width() < 1050.0 { 10.0 } else { 16.0 };
    let frame = all.shrink(gap);
    let listening = app.page == Page::Lyrics && app.player.track().is_some();
    let playing = app.player.track().is_some();
    let bar = Rect::from_min_max(pos2(frame.left(), frame.bottom() - 80.0), frame.max);
    let bottom = if playing { bar.top() - 12.0 } else { frame.bottom() };
    let expanded = ui.data(|d| d.get_temp::<bool>(egui::Id::new("force wide"))).unwrap_or(false);
    let width = if !app.settings.sidebar || (all.width() < 990.0 && !expanded) { 66.0 } else { (all.width() * 0.185).clamp(222.0, 284.0) };
    let side = Rect::from_min_max(frame.min, pos2(frame.left() + width, bottom));
    // Keep controls above the page in paint order. The page never continues behind the dock.
    let mut surface = ui.new_child(egui::UiBuilder::new().max_rect(all).id_salt("surface"));
    if app.popup == Some(Popup::Find) {
        surface.disable();
        surface.set_opacity(0.86);
    }
    motion::anchor(ui, false, Rect::from_center_size(bar.left_center() + vec2(40.0, 0.0), vec2(56.0, 56.0)));
    if listening {
        let r = Rect::from_min_max(frame.min, pos2(frame.right(), bottom));
        motion::enter(&mut surface, arrival, |ui| room::draw(app, ui, r.translate(motion::slide(arrival))));
    } else {
        chrome::sidebar(app, &mut surface, side);
        let x = side.right() + gap;
        let y = frame.top() + if all.height() < 680.0 { 50.0 } else { 56.0 };
        let top = Rect::from_min_max(pos2(x, frame.top()), pos2(frame.right(), y));
        let body = Rect::from_min_max(pos2(x, y), pos2(all.right(), bottom));
        motion::enter(&mut surface, arrival, |ui| pages::draw(app, ui, body.translate(motion::slide(arrival))));
        chrome::top_bar(app, &mut surface, top);
    }
    if playing {
        child(&mut surface, bar.expand(11.0), "dock", |ui| chrome::player_bar(app, ui, bar));
    }
    motion::bridge(app, ui, false);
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
        glass(ui, r, 14, egui::Color32::from_rgb(31, 31, 64));
        if t.bad {
            ui.painter().rect_filled(Rect::from_min_size(r.min + vec2(8.0, 10.0), vec2(3.0, r.height() - 20.0)), 2, DANGER);
        }
        ui.painter().galley(r.min + vec2(18.0, 11.0), g, TEXT);
        y = r.top() - 10.0;
    }
    if !app.toasts.is_empty() && app.player.now().playing {
        // One wake for expiry, no animation loop.
        if let Some(wait) = app.toasts.iter().map(|t| {
            std::time::Duration::from_millis(if t.bad { 7000 } else { 3500 }).saturating_sub(t.since.elapsed())
        }).min() {
            ui.ctx().request_repaint_after(wait);
        }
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
        app.focus_search = app.popup.is_some();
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
            app.focus_search = false;
        } else if app.stage {
            let menu = egui::Id::new("cinema picker");
            if ui.data(|d| d.get_temp::<bool>(menu)).unwrap_or_default() {
                ui.data_mut(|d| d.insert_temp(menu, false));
            } else {
                set_stage(app, false);
            }
        } else if app.mini {
            app.mini = false;
            app.ask(Ask::Mini(false));
        } else if app.page == Page::Lyrics {
            app.go_back();
        }
    }
    if ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Extra1)) {
        app.go_back();
    }
    if ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Extra2)) {
        app.go_forward();
    }
    if app.popup == Some(Popup::Find) || ctx.egui_wants_keyboard_input() {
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
        room::toggle(app)
    }
}

pub fn set_stage(app: &mut App, on: bool) {
    if on == app.stage || on && app.player.track().is_none() {
        return;
    }
    app.stage = on;
    app.popup = None;
    if !on {
        app.fonts.forget_letters(&app.ctx);
    }
    app.ask(Ask::Fullscreen(on));
}

/// A short line in the middle of an empty page, with something to do about it.
fn empty(covers: &mut crate::covers::Covers, ui: &mut Ui, area: Rect, icon_name: &str, title: &str, hint: &str, action: Option<(&str, egui::Color32)>) -> bool {
    let side = (area.height() * 0.36).clamp(70.0, 192.0);
    let c = pos2(area.center().x, area.top() + (area.height() * 0.53).min(380.0));
    let illustration = Rect::from_center_size(c - vec2(0.0, side * 0.5 + 24.0), vec2(side, side));
    if area.height() > 270.0
        && let Some(id) = covers.get(ui.ctx(), &nj_core::Art::Url("asset:hush".into()), side)
    {
        picture(ui, illustration, 0.5 * side, Some(id), icon_name);
    } else {
        ui.painter().text(c - vec2(0.0, 44.0), Align2::CENTER_CENTER, icon_name, icon(44.0), IRIS);
    }
    text(ui, c, Align2::CENTER_CENTER, title, bold(20.0), TEXT, area.width());
    let g = ui.painter().layout_job({
        let mut j = egui::text::LayoutJob::simple(hint.to_owned(), body(14.0), SOFT, 420.0_f32.min(area.width() - 32.0));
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
