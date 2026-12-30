//! The small parts everything else is made of.

use crate::theme::*;
use egui::text::{LayoutJob, TextWrapping};
use egui::{Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, WidgetType, pos2, vec2};

/// Text on one line, cut with "…" when it doesn't fit. Returns where it went.
pub fn text(ui: &Ui, pos: Pos2, anchor: Align2, s: &str, font: FontId, color: Color32, width: f32) -> Rect {
    let mut job = LayoutJob::simple_singleline(s.to_owned(), font, color);
    job.wrap = TextWrapping { max_width: width.max(1.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    let g = ui.painter().layout_job(job);
    let r = anchor.anchor_size(pos, g.size());
    ui.painter().galley(r.min, g, color);
    r
}

/// Text on several lines.
pub fn paragraph(ui: &Ui, pos: Pos2, s: &str, font: FontId, color: Color32, width: f32) -> Rect {
    let g = ui.painter().layout(s.to_owned(), font, color, width);
    let r = Rect::from_min_size(pos, g.size());
    ui.painter().galley(pos, g, color);
    r
}

pub fn text_width(ui: &Ui, s: &str, font: FontId) -> f32 {
    ui.painter().layout_no_wrap(s.to_owned(), font, TEXT).size().x
}

/// A pane of dark glass: see-through, with light caught on its upper edge.
pub fn glass(ui: &Ui, r: Rect, radius: u8, fill: Color32) {
    let p = ui.painter();
    p.rect_filled(r, radius, fill);
    p.rect_stroke(r.shrink(0.5), radius, Stroke::new(1.0f32, white(0.075)), StrokeKind::Middle);
    let inset = radius as f32;
    p.line_segment([pos2(r.left() + inset, r.top() + 0.5), pos2(r.right() - inset, r.top() + 0.5)], Stroke::new(1.0f32, white(0.10)));
}

pub fn shadow(ui: &Ui, r: Rect, radius: u8, blur: u8, color: Color32) {
    ui.painter().add(egui::Shadow { offset: [0, (blur / 4) as i8], blur, spread: 0, color }.as_shape(r, CornerRadius::same(radius)));
}

/// Light around something, the same on every side.
pub fn halo(ui: &Ui, r: Rect, radius: f32, blur: u8, color: Color32) {
    ui.painter().add(egui::Shadow { offset: [0, 0], blur, spread: 0, color }.as_shape(r, CornerRadius::same(radius.min(255.0) as u8)));
}

/// A few stars, always in the same places. They're left out near the horizon.
pub fn stars(ui: &Ui, r: Rect, n: u32, low: f32) {
    let mut s = 0x9e37_79b9u32;
    let mut next = || {
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        (s >> 8) as f32 / 16_777_216.0
    };
    for _ in 0..n {
        let (u, v, k) = (next(), next(), next());
        let p = pos2(r.left() + r.width() * u, r.top() + (r.height() * low) * v);
        ui.painter().circle_filled(p, 0.6 + k * 0.8, white((0.12 + 0.4 * k * k) * (1.0 - v * 0.8)));
    }
}

pub fn focus_ring(ui: &Ui, r: &Response, radius: u8) {
    if r.has_focus() {
        ui.painter().rect_stroke(r.rect.expand(2.0), radius.saturating_add(2), Stroke::new(2.0f32, TEXT), StrokeKind::Middle);
    }
}

pub fn named(r: &Response, kind: WidgetType, name: &str) {
    r.widget_info(|| WidgetInfo::labeled(kind, true, name));
}

pub struct IconButton<'a> {
    pub icon: &'a str,
    pub fill: bool,
    pub size: f32,
    pub color: Color32,
    pub name: &'a str,
}

impl<'a> IconButton<'a> {
    pub fn new(icon: &'a str, name: &'a str) -> Self {
        Self { icon, fill: false, size: 20.0, color: SOFT, name }
    }
    pub fn fill(mut self) -> Self {
        self.fill = true;
        self
    }
    pub fn size(mut self, s: f32) -> Self {
        self.size = s;
        self
    }
    pub fn color(mut self, c: Color32) -> Self {
        self.color = c;
        self
    }
    pub fn at(self, ui: &mut Ui, center: Pos2) -> Response {
        let r = Rect::from_center_size(center, Vec2::splat((self.size + 14.0).max(30.0)));
        let id = ui.id().with(("icon", self.name, self.icon));
        let mut res = ui.interact(r, id, Sense::click());
        named(&res, WidgetType::Button, self.name);
        let color = if res.hovered() && self.color == SOFT { TEXT } else { self.color };
        if res.hovered() {
            ui.painter().circle_filled(center, r.width() / 2.0, white(0.09));
        }
        let size = if res.is_pointer_button_down_on() { self.size * 0.9 } else { self.size };
        let font = if self.fill { icon_fill(size) } else { icon(size) };
        ui.painter().text(center, Align2::CENTER_CENTER, self.icon, font, color);
        focus_ring(ui, &res, (r.width() / 2.0) as u8);
        res = res.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(self.name);
        res
    }
}

/// A pill with a word on it. `on` fills it with the given colour.
pub fn pill(ui: &mut Ui, min: Pos2, label: &str, on: Option<Color32>, height: f32) -> Response {
    let font = bold(13.0);
    let w = text_width(ui, label, font.clone()) + height * 0.9;
    let r = Rect::from_min_size(min, vec2(w, height));
    let res = ui.interact(r, ui.id().with(("pill", label)), Sense::click());
    named(&res, WidgetType::Button, label);
    let radius = (height / 2.0) as u8;
    match on {
        Some(c) => ui.painter().rect_filled(r, radius, if res.hovered() { c.lerp_to_gamma(Color32::WHITE, 0.18) } else { c }),
        None => ui.painter().rect_filled(r, radius, white(if res.hovered() { 0.15 } else { 0.08 })),
    };
    text(ui, r.center(), Align2::CENTER_CENTER, label, font, if on.is_some() { INK } else { TEXT }, w);
    focus_ring(ui, &res, radius);
    res.on_hover_cursor(CursorIcon::PointingHand)
}

/// A line to drag along. Returns the new value while it's dragged or clicked.
pub fn slider(ui: &mut Ui, r: Rect, name: &str, value: f32, color: Color32, step: f32) -> (Option<f32>, Response) {
    let hit = r.expand2(vec2(6.0, 9.0));
    let res = ui.interact(hit, ui.id().with(("slider", name)), Sense::click_and_drag());
    res.widget_info(|| WidgetInfo::slider(true, value as f64, name));
    let mut new = None;
    if (res.dragged() || res.clicked())
        && let Some(p) = res.interact_pointer_pos()
    {
        new = Some(((p.x - r.left()) / r.width()).clamp(0.0, 1.0));
    }
    if res.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(res.id, egui::EventFilter { horizontal_arrows: true, ..Default::default() }));
        let d = ui.input(|i| i.num_presses(egui::Key::ArrowRight) as f32 - i.num_presses(egui::Key::ArrowLeft) as f32);
        if d != 0.0 {
            new = Some((value + d * step).clamp(0.0, 1.0));
        }
    }
    let v = new.unwrap_or(value).clamp(0.0, 1.0);
    let active = res.hovered() || res.dragged() || res.has_focus();
    let line = Rect::from_center_size(r.center(), vec2(r.width(), if active { 5.0 } else { 4.0 }));
    ui.painter().rect_filled(line, 3, white(0.16));
    let x = r.left() + r.width() * v;
    ui.painter().rect_filled(Rect::from_min_max(line.min, pos2(x.max(line.left() + 0.5), line.max.y)), 3, if active { color } else { color.gamma_multiply(0.9) });
    if active {
        ui.painter().circle_filled(pos2(x, r.center().y), 6.5, Color32::WHITE);
    }
    focus_ring(ui, &res, 8);
    (new, res.on_hover_cursor(CursorIcon::PointingHand))
}

pub fn switch(ui: &mut Ui, center: Pos2, name: &str, on: bool, color: Color32) -> bool {
    let r = Rect::from_center_size(center, vec2(42.0, 24.0));
    let res = ui.interact(r.expand(6.0), ui.id().with(("switch", name)), Sense::click());
    res.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, on, name));
    let k = ui.ctx().animate_bool(res.id, on);
    ui.painter().rect_filled(r, 12, white(0.16).lerp_to_gamma(color, k));
    let x = egui::lerp(r.left() + 12.0..=r.right() - 12.0, k);
    ui.painter().circle_filled(pos2(x, center.y), 8.5, if on { INK } else { TEXT });
    focus_ring(ui, &res, 12);
    res.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// A place for the picture until it's there, and the picture.
pub fn picture(ui: &Ui, r: Rect, radius: f32, id: Option<egui::TextureId>, stand_in: &str) {
    let radius = CornerRadius::same(radius.min(255.0) as u8);
    match id {
        Some(id) => {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter().add(egui::epaint::RectShape::filled(r, radius, Color32::WHITE).with_texture(id, uv));
        }
        None => {
            ui.painter().rect_filled(r, radius, white(0.08));
            ui.painter().text(r.center(), Align2::CENTER_CENTER, stand_in, icon(r.width() * 0.4), white(0.35));
        }
    }
}

/// Small moving bars that mark the song that's playing.
pub fn playing_mark(ui: &Ui, center: Pos2, color: Color32, moving: bool) {
    let t = if moving { ui.input(|i| i.time) as f32 } else { 0.0 };
    for i in 0..3 {
        let k = if moving { 0.55 + 0.45 * (t * (5.0 + i as f32 * 1.3) + i as f32 * 2.0).sin() } else { 0.3 };
        let h = 3.0 + 10.0 * k;
        let x = center.x + (i as f32 - 1.0) * 5.0;
        ui.painter().rect_filled(Rect::from_min_max(pos2(x - 1.5, center.y + 6.5 - h), pos2(x + 1.5, center.y + 6.5)), 1, color);
    }
    if moving {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(90));
    }
}

pub fn spinner(ui: &Ui, center: Pos2, radius: f32, color: Color32) {
    let t = ui.input(|i| i.time) as f32 * 5.0;
    let points: Vec<Pos2> = (0..=16).map(|i| center + radius * Vec2::angled(t + i as f32 / 16.0 * 4.2)).collect();
    ui.painter().add(egui::Shape::line(points, Stroke::new(2.0f32, color)));
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
}

pub fn clock(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

pub fn child<R>(ui: &mut Ui, r: Rect, salt: impl std::hash::Hash, add: impl FnOnce(&mut Ui) -> R) -> R {
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt(salt).layout(egui::Layout::top_down(egui::Align::Min)));
    c.set_clip_rect(r.intersect(ui.clip_rect()));
    add(&mut c)
}

/// Eases a value towards a target, so things glide instead of jumping.
pub fn glide(ui: &Ui, id: Id, target: f32, seconds: f32) -> f32 {
    let (now, dt) = ui.input(|i| (i.time, i.stable_dt.min(0.05)));
    let (mut v, last): (f32, f64) = ui.data(|d| d.get_temp(id)).unwrap_or((target, now));
    if now - last > 0.4 {
        // It wasn't on screen. Start where it should be.
        if (v - target).abs() > 400.0 { v = target; }
    }
    v += (target - v) * (1.0 - (-dt / seconds * 4.0).exp());
    if (v - target).abs() < 0.3 { v = target } else { ui.ctx().request_repaint(); }
    ui.data_mut(|d| d.insert_temp(id, (v, now)));
    v
}
