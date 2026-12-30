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
    if super::motion::plain(ui) {
        p.rect_filled(r, radius, Color32::from_rgb(28, 31, 57).lerp_to_gamma(Color32::from_rgb(49, 50, 80), if fill.r() > 15 { 0.85 } else { 0.2 }));
        p.rect_stroke(r, radius, Stroke::new(1.0f32, white(0.14)), StrokeKind::Inside);
        return;
    }
    p.rect_filled(r, radius, fill);
    super::light::wash(ui, r.shrink(0.5), radius as f32, white(0.046), IRIS.gamma_multiply(0.018));
    p.rect_stroke(r.shrink(0.5), radius, Stroke::new(1.0f32, white(0.13)), StrokeKind::Middle);
    let inset = (radius as f32).min(r.width() / 2.0);
    p.line_segment([pos2(r.left() + inset, r.top() + 0.5), pos2(r.right() - inset, r.top() + 0.5)], Stroke::new(1.0f32, white(0.14)));
}

pub fn shadow(ui: &Ui, r: Rect, radius: u8, blur: u8, color: Color32) {
    ui.painter().add(egui::Shadow { offset: [0, (blur / 4) as i8], blur, spread: 0, color }.as_shape(r, CornerRadius::same(radius)));
}

/// Light around something, the same on every side.
pub fn halo(ui: &Ui, r: Rect, radius: f32, blur: u8, color: Color32) {
    if radius > 200.0 && radius * 2.0 > r.width() - 2.0 {
        return super::light::orb(ui, r.center(), radius, blur as f32, color);
    }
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
        // A dark inner keyline keeps focus visible even on the pearl play button.
        let outer = r.rect.shrink(1.0);
        ui.painter().rect_stroke(outer.shrink(1.5), radius.saturating_sub(2), Stroke::new(2.0f32, INK), StrokeKind::Middle);
        ui.painter().rect_stroke(outer, radius, Stroke::new(2.0f32, TEXT), StrokeKind::Middle);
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
        let (hot, down) = super::motion::feedback(ui, &res);
        let color = self.color.lerp_to_gamma(TEXT, hot * 0.55);
        let center = center + vec2(0.0, down * 1.5 - hot);
        if hot + down > 0.0 {
            ui.painter().circle_filled(center, r.width() * (0.50 - down * 0.06), white(0.11 * hot + 0.09 * down));
        }
        let size = self.size.round();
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
    let (hot, down) = super::motion::feedback(ui, &res);
    let r = r.translate(vec2(0.0, down * 1.5 - hot)).shrink(down * 1.2);
    let radius = (height / 2.0) as u8;
    if let Some(c) = on {
        let start = c.lerp_to_gamma(TEXT, 0.33 + 0.38 * hot);
        let end = c.lerp_to_gamma(IRIS, 0.46);
        super::light::wash(ui, r, radius as f32, start, if res.hovered() { end.lerp_to_gamma(TEXT, 0.58) } else { end });
        ui.painter().rect_stroke(r, radius, Stroke::new(1.0f32, white(0.32)), StrokeKind::Inside);
    } else {
        glass(ui, r, radius, white(0.045 + 0.10 * hot + 0.08 * down));
    }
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
    let thumb = pos2(x, r.center().y);
    if active {
        ui.painter().circle_filled(thumb, 10.0, color.gamma_multiply(0.2));
    }
    ui.painter().circle_filled(thumb, if active { 6.0 } else { 4.5 }, TEXT);
    focus_ring(ui, &res, 8);
    (new, res.on_hover_cursor(CursorIcon::PointingHand))
}

pub fn switch(ui: &mut Ui, center: Pos2, name: &str, on: bool, color: Color32) -> bool {
    let r = Rect::from_center_size(center, vec2(42.0, 24.0));
    let res = ui.interact(r.expand(6.0), ui.id().with(("switch", name)), Sense::click());
    res.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, on, name));
    let k = super::motion::ease(ui, res.id.with("switch"), if on { 1.0 } else { 0.0 }, 0.18);
    if res.hovered() {
        ui.painter().rect_filled(r.expand(4.0), 16, white(0.10));
    }
    ui.painter().rect_filled(r, 12, white(0.16).lerp_to_gamma(color, k));
    let x = egui::lerp(r.left() + 12.0..=r.right() - 12.0, k);
    ui.painter().circle_filled(pos2(x, center.y), 8.5, TEXT.lerp_to_gamma(INK, k));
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
            ui.painter().text(r.center(), Align2::CENTER_CENTER, stand_in, icon(if r.width() > 100.0 { 44.0 } else { 18.0 }), white(0.35));
        }
    }
    ui.painter().rect_stroke(r, radius, Stroke::new(1.0f32, white(0.135)), StrokeKind::Inside);
}

/// A steady wing identifies the active track even without access to its audio.
pub fn playing_mark(ui: &Ui, center: Pos2, color: Color32, moving: bool) {
    if moving {
        super::light::bird(ui, center, 22.0, color);
    } else {
        ui.painter().text(center, Align2::CENTER_CENTER, crate::icons::fill::PAUSE, icon_fill(14.0), color);
    }
}

/// A static waiting mark. The worker wakes the window when data arrives.
pub fn spinner(ui: &Ui, center: Pos2, radius: f32, color: Color32) {
    for i in 0..3 {
        ui.painter().circle_filled(center + vec2((i as f32 - 1.0) * radius * 0.8, 0.0),
            radius * 0.22, color.gamma_multiply(0.52 + i as f32 * 0.23));
    }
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
    let dt = ui.input(|i| i.stable_dt.clamp(0.001, 0.045));
    let (mut value, mut velocity) = ui.data(|d| d.get_temp::<(f32, f32)>(id)).unwrap_or((target, 0.0));
    // Exact integration of a critically damped spring, independent of refresh rate.
    let omega = 7.0 / seconds;
    let x = value - target;
    let b = velocity + omega * x;
    let decay = (-omega * dt).exp();
    value = target + (x + b * dt) * decay;
    velocity = (velocity - omega * b * dt) * decay;
    if super::motion::still(ui) || x.abs() > 560.0 || ((value - target).abs() < 0.2 && velocity.abs() < 6.0) {
        value = target;
        velocity = 0.0;
    } else { ui.ctx().request_repaint(); }
    ui.data_mut(|d| d.insert_temp(id, (value, velocity)));
    value
}

pub fn field_ring(ui: &Ui, r: Rect, radius: u8, res: &Response, label: &str) {
    named(res, WidgetType::TextEdit, label);
    if res.has_focus() || ui.rect_contains_pointer(r) {
        let color = if res.has_focus() { IRIS } else { white(0.32) };
        ui.painter().rect_stroke(r, radius, Stroke::new(1.5f32, color), StrokeKind::Inside);
    }
}

pub fn like(app: &mut crate::app::App, ui: &mut Ui, track: &nj_core::Track, at: Pos2) -> bool {
    use crate::{icons, lang::t};
    let heart = if app.is_liked(track) {
        IconButton::new(icons::fill::HEART, t("Unlike", "Kedvelés visszavonása")).fill().color(ROSE)
    } else {
        IconButton::new(icons::HEART, t("Like", "Kedvelés"))
    };
    if heart.size(18.0).at(ui, at).clicked() {
        app.toggle_like(track);
        return true;
    }
    false
}

pub fn keycap(ui: &Ui, center: Pos2, label: &str) {
    let w = text_width(ui, label, body(12.0)) + 15.0;
    let r = Rect::from_center_size(center, vec2(w, 22.0));
    ui.painter().rect_filled(r, 6, white(0.055));
    ui.painter().rect_stroke(r, 6, Stroke::new(1.0f32, white(0.12)), StrokeKind::Inside);
    text(ui, center, Align2::CENTER_CENTER, label, body(12.0), SOFT, w);
}

/// One travelling highlight, stable hit rectangles.
pub fn segment(ui: &mut Ui, r: Rect, labels: &[&str], selected: usize, salt: &str) -> Option<usize> {
    let key = ui.id().with(salt);
    let w = r.width() / labels.len() as f32;
    let h = r.height();
    let x = super::motion::ease(ui, key.with("position"), selected as f32, 0.2);
    glass(ui, r, (h / 2.0) as u8, night(0.45));
    let tab = |i: f32| Rect::from_min_size(r.min + vec2(i * w, 0.0), vec2(w, h)).shrink(2.5);
    let tint = super::motion::accent(ui);
    super::light::wash(ui, tab(x), h * 0.5, TEXT, tint);
    let mut choice = None;
    for (i, &label) in labels.iter().enumerate() {
        let area = tab(i as f32);
        let res = ui.interact(area, key.with(i), Sense::click());
        named(&res, WidgetType::Button, label);
        let (hot, down) = super::motion::feedback(ui, &res);
        if hot > 0.0 { ui.painter().rect_filled(area.shrink(down), (h * 0.5) as u8, white(hot * 0.10)); }
        let c = if (x - i as f32).abs() < 0.48 { INK } else { TEXT };
        text(ui, area.center() + vec2(0.0, down), Align2::CENTER_CENTER, label, bold(13.0), c, w - 9.0);
        focus_ring(ui, &res, (h * 0.5) as u8);
        if res.on_hover_cursor(CursorIcon::PointingHand).clicked() { choice = Some(i); }
    }
    choice
}

pub fn picker(ui: &mut Ui, panel: Rect, names: &[&str], selected: usize, columns: usize) -> Option<usize> {
    let id = ui.id().with(("picker", names.len()));
    ui.interact(panel, id, Sense::CLICK | Sense::DRAG);
    shadow(ui, panel, 20, 32, Color32::from_black_alpha(128));
    glass(ui, panel, 20, night(0.965));
    let inner = panel.shrink(10.0);
    let size = vec2(inner.width() / columns as f32, inner.height() / names.len().div_ceil(columns) as f32);
    let mut picked = None;
    for (i, &label) in names.iter().enumerate() {
        let r = Rect::from_min_size(inner.min + size * vec2((i % columns) as f32, (i / columns) as f32), size).shrink(2.0);
        let res = ui.interact(r, id.with(i), Sense::click());
        named(&res, WidgetType::Button, label);
        let (hot, down) = super::motion::feedback(ui, &res);
        let on = i == selected;
        let tint = super::motion::accent(ui);
        ui.painter().rect_filled(r.shrink(down), 12, if on { tint } else { white(0.035 + hot * 0.096) });
        text(ui, r.center(), Align2::CENTER_CENTER, label, bold(14.0), if on { INK } else { TEXT }, r.width() - 12.0);
        focus_ring(ui, &res, 12);
        if res.on_hover_cursor(CursorIcon::PointingHand).clicked() { picked = Some(i); }
    }
    picked
}
