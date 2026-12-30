//! Motion is retargetable. Each finite transition owns its start time, so
//! stopping the event loop for a minute cannot slow the next press down.
use crate::app::{App, Page};
use crate::store::Theme;
use egui::{Id, Rect, Response, Ui, Vec2, vec2};

#[derive(Clone, Copy, Default)]
struct Frame {
    theme: Theme,
    song: f32,
    style: usize,
    accent: egui::Color32,
}

fn frame(ui: &Ui) -> Frame {
    ui.data(|d| d.get_temp(Id::new("visual frame"))).unwrap_or_default()
}

pub fn still(ui: &Ui) -> bool { frame(ui).theme.still }
pub fn style(ui: &Ui) -> usize { frame(ui).style }
pub fn accent(ui: &Ui) -> egui::Color32 { frame(ui).accent }
pub fn plain(ui: &Ui) -> bool { frame(ui).theme.plain }
pub fn song(ui: &Ui) -> f32 { frame(ui).song }
pub fn cover_colours(ui: &Ui) -> bool { frame(ui).theme.hue.is_none() }

pub fn begin(app: &App, ui: &Ui) -> f32 {
    let theme = app.settings.theme;
    crate::color::STILL.set(theme.still);
    let key = Id::new("visual frame");
    let track = app.player.track().map(|t| (&t.id, &app.player.station_title));
    let song = change(ui, "song", Id::new(track), 0.26, theme.still);
    ui.data_mut(|d| d.insert_temp(key, Frame { theme, song, style: app.settings.lyric_style % 4, accent: app.mood.accent.c32() }));
    let page = match &app.page {
        Page::Year(y) => Id::new(y),
        Page::Open(c) => Id::new(&c.id),
        _ => Id::new(std::mem::discriminant(&app.page)),
    };
    change(ui, "page", page, 0.21, theme.still)
}

pub fn change(ui: &Ui, slot: &str, value: Id, seconds: f32, snap: bool) -> f32 {
    let now = ui.input(|i| i.time);
    let id = Id::new(("arrival", slot));
    let old = ui.data(|d| d.get_temp::<(Id, f64)>(id));
    let start = match old {
        _ if snap => -1.0,
        Some((last, t)) if last == value => t,
        Some(_) => now,
        None => now - 1.0,
    };
    if old != Some((value, start)) { ui.data_mut(|d| d.insert_temp(id, (value, start))); }
    let f = ((now - start) as f32 / seconds).clamp(0.0, 1.0);
    if f < 1.0 { ui.ctx().request_repaint(); }
    1.0 - (1.0 - f).powi(3)
}

pub fn ease(ui: &Ui, id: Id, to: f32, seconds: f32) -> f32 {
    let now = ui.input(|i| i.time);
    let (a, b, start, v) = ui.data(|d| d.get_temp::<(f32, f32, f64, f32)>(id)).unwrap_or((to, to, now, to));
    let (a, start) = if b == to { (a, start) } else { (v, now) };
    let t = ((now - start) as f32 / seconds).clamp(0.0, 1.0);
    let x = if t >= 1.0 || a == to || still(ui) { to } else {
        ui.ctx().request_repaint();
        to + (a - to) * (1.0 - t).powi(3)
    };
    ui.data_mut(|d| d.insert_temp(id, (if x == to { to } else { a }, to, start, x)));
    x
}

pub fn feedback(ui: &Ui, r: &Response) -> (f32, f32) {
    (ease(ui, r.id.with("over"), u8::from(r.hovered() || r.has_focus()) as f32, 0.16),
     ease(ui, r.id.with("down"), u8::from(r.is_pointer_button_down_on()) as f32, 0.12))
}

pub fn rise(ui: &Ui, res: &Response, r: Rect) -> (Rect, f32) {
    let (over, press) = feedback(ui, res);
    (r.translate(vec2(0.0, press * 3.0 - over * 3.0)).shrink(press), over)
}

pub fn enter(ui: &mut Ui, k: f32, draw: impl FnOnce(&mut Ui)) {
    let mut body = ui.new_child(egui::UiBuilder::new().id_salt("page body").max_rect(ui.max_rect()));
    body.multiply_opacity(0.32 + 0.68 * k);
    draw(&mut body);
}

pub fn slide(k: f32) -> Vec2 { vec2(0.0, (1.0 - k) * 13.0) }

/// Call it before drawing something that scrolls, and `fade_edges` after it.
pub fn fade_from(ui: &Ui) -> egui::layers::ShapeIdx { ui.painter().add(egui::Shape::Noop) }

/// Lets the ends of a list fade into whatever is behind it. `top` and `bottom` are how much of the
/// list is hidden there.
pub fn fade_edges(ui: &Ui, from: egui::layers::ShapeIdx, r: Rect, top: f32, bottom: f32) {
    let height = (r.height() * 0.18).min(38.0);
    let how = |hidden: f32| (hidden / 20.0).clamp(0.0, 1.0);
    let mark = |start| egui::Shape::Callback(egui::epaint::PaintCallback {
        rect: r,
        callback: std::sync::Arc::new(nj_raster::Fade { start, top: how(top), bottom: how(bottom), height }),
    });
    ui.painter().set(from, mark(true));
    ui.painter().add(mark(false));
}

/// Both ends are stored in viewport fractions because entering cinema can
/// resize the native window. Only the small piece of art moves between them.
pub fn anchor(ui: &Ui, cinema: bool, r: Rect) {
    let a = ui.ctx().content_rect();
    if !a.intersects(r) { return; }
    let norm = (r.center() - a.min) / a.size();
    ui.data_mut(|d| d.insert_temp(Id::new(("jacket", cinema)), (norm, r.width() / a.height())));
}

pub fn bridge(app: &mut App, ui: &Ui, cinema: bool) {
    let k = change(ui, "cinema", Id::new(cinema), 0.26, app.settings.theme.still);
    if k >= 1.0 { return; }
    let Some(art) = app.player.track().and_then(|t| t.art.clone()) else { return };
    let a = ui.ctx().content_rect();
    let get = |side: bool| ui.data(|d| d.get_temp::<(Vec2, f32)>(Id::new(("jacket", side))))
        .unwrap_or(if side { (vec2(0.5, 0.5), 0.5) } else { (vec2(0.05, 0.94), 0.06) });
    let (from, size) = get(!cinema);
    let (to, end) = get(cinema);
    let center = a.min + (from + (to - from) * k) * a.size();
    let w = a.height() * (size + (end - size) * k);
    let r = Rect::from_center_size(center, Vec2::splat(w));
    if let Some(id) = app.covers.get(ui.ctx(), &art, 280.0) {
        let opacity = ((1.0 - k) * 5.0).min(1.0);
        let uv = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
        ui.painter().add(egui::epaint::RectShape::filled(r, 16, crate::theme::white(opacity)).with_texture(id, uv));
    }
}
