//! The preview uses the same cover, ink, material and controls as the player.
use super::{light, widgets::*};
use crate::app::App;
use crate::color::Mood;
use crate::icons;
use crate::lang::t;
use crate::theme::*;
use egui::{Align2, Rect, Sense, Ui, Vec2, pos2, vec2};

fn line(ui: &mut Ui, h: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover()).0
}

pub fn draw(app: &mut App, ui: &mut Ui) {
    let before = app.settings.theme;
    let mut theme = before;
    let accent = app.mood.accent.c32();
    let preview = line(ui, 146.0);
    glass(ui, preview, 21, night(0.58));
    light::plate(app, ui, preview, 21, "curtain", 0.62);
    light::wash(ui, preview, 21.0, app.mood.left.alpha(0.70), app.mood.right.alpha(0.55));
    let flight = Rect::from_min_max(pos2(preview.center().x, preview.top() + 8.0), preview.max - vec2(15.0, 5.0));
    light::flight(ui, flight, accent, Some(0.59));
    let pic = Rect::from_min_size(preview.min + Vec2::splat(21.0), Vec2::splat(104.0));
    let track = app.player.track();
    let art = track.and_then(|v| v.art.as_ref()).cloned().unwrap_or_else(|| nj_core::Art::Url("asset:tide".into()));
    let id = app.covers.get(ui.ctx(), &art, 104.0);
    shadow(ui, pic, 14, 24, night(0.6));
    picture(ui, pic, 14.0, id, icons::MUSIC_NOTES);
    let at = pic.right_top() + vec2(22.0, 18.0);
    let width = preview.width() - 179.0;
    text(ui, at, Align2::LEFT_CENTER, track.map_or(t("Nightjar", "Nightjar"), |v| v.title.as_str()), bold(23.0), TEXT, width);
    text(ui, at + vec2(0.0, 26.0), Align2::LEFT_CENTER, track.map_or(t("Preview", "Előnézet"), |v| v.artist.as_str()), body(15.0), SOFT, width);
    let c = at + vec2(15.0, 74.0);
    ui.painter().circle_filled(c, 15.0, accent);
    ui.painter().text(c, Align2::CENTER_CENTER, icons::fill::PLAY, icon_fill(14.0), INK);
    for (w, colour) in [(1.0, white(0.2)), (0.42, accent)] {
        let bar = Rect::from_min_size(c + vec2(27.0, -2.0), vec2((width - 48.0).min(260.0) * w, 4.0));
        ui.painter().rect_filled(bar, 2, colour);
    }
    ui.add_space(12.0);
    let r = line(ui, 138.0);
    glass(ui, r, 18, night(0.42));
    let label = t("Colour", "Szín");
    text(ui, r.min + vec2(21.0, 32.0), Align2::LEFT_CENTER, label, bold(17.0), TEXT, 136.0);
    let modes = [t("From cover", "Borítóról"), t("Custom", "Egyéni")];
    let tabs = Rect::from_min_size(r.right_top() + vec2(-274.0, 14.0), vec2(256.0, 36.0));
    let hue_id = egui::Id::new("last hue");
    let hue = before.hue.or_else(|| ui.data(|d| d.get_temp::<f32>(hue_id))).unwrap_or(282.0);
    if let Some(i) = segment(ui, tabs, &modes, usize::from(before.hue.is_some()), "palette") {
        theme.hue = (i == 1).then_some(hue);
    }
    let strip = Rect::from_min_size(r.min + vec2(26.0, 71.0), vec2(r.width() - 116.0, 10.0));
    for i in 0..36 {
        let x = i as f32;
        let a = Mood::of_hue(10.0 * x).accent.c32();
        let b = Mood::of_hue(10.0 * (x + 1.0)).accent.c32();
        let part = Rect::from_min_size(strip.min + vec2(strip.width() * x / 36.0, 0.0), vec2(strip.width() / 36.0 + 0.4, strip.height()));
        light::wash(ui, part, 0.0, a, b);
    }
    let rail = strip.translate(vec2(0.0, 23.0));
    if let (Some(v), _) = slider(ui, rail, t("Hue", "Árnyalat"), hue / 360.0, accent, 1.0 / 360.0) {
        theme.hue = Some((v * 360.0).round());
    }
    let value = theme.hue.map_or_else(|| t("Auto", "Autom.").to_owned(), |d| format!("{d:.0}°"));
    text(ui, r.right_center() + vec2(-18.0, 18.0), Align2::RIGHT_CENTER, &value, bold(14.0), TEXT, 65.0);
    ui.add_space(12.0);
    let r = line(ui, 122.0);
    glass(ui, r, 18, night(0.42));
    for (i, label, hint, value) in [
        (0, t("Solid panels", "Tömör panelek"), t("Use opaque surfaces throughout Nightjar.", "Átlátszatlan felületek az egész alkalmazásban."), &mut theme.plain),
        (1, t("Reduce motion", "Kevesebb mozgás"), t("Skip transitions and stop decorative motion.", "Átmenetek és díszítő mozgások nélkül."), &mut theme.still)
    ] {
        let p = r.min + vec2(21.0, 22.0 + i as f32 * 60.0);
        text(ui, p, Align2::LEFT_CENTER, label, bold(15.0), TEXT, r.width() - 115.0);
        text(ui, p + vec2(0.0, 20.0), Align2::LEFT_CENTER, hint, body(13.0), SOFT, r.width() - 115.0);
        if switch(ui, pos2(r.right() - 42.0, p.y + 10.0), label, *value, accent) { *value = !*value; }
    }
    ui.add_space(12.0);
    let r = line(ui, 104.0);
    glass(ui, r, 18, night(0.42));
    text(ui, r.min + vec2(21.0, 25.0), Align2::LEFT_CENTER, t("Lyric motion", "Dalszöveg mozgása"), bold(16.0), TEXT, r.width() - 42.0);
    let styles = [t("Letter glow", "Fénylés"), t("Word pop", "Ugrás"), t("Karaoke", "Karaoke"), t("Slide", "Csúszás")];
    let group = Rect::from_min_size(r.min + vec2(17.0, 47.0), vec2(r.width() - 34.0, 38.0));
    let style = segment(ui, group, &styles, app.settings.lyric_style % 4, "lyric effects");
    if theme != before || style.is_some() {
        if let Some(h) = theme.hue { ui.data_mut(|d| d.insert_temp(hue_id, h)); }
        if let Some(s) = style { app.settings.lyric_style = s; }
        app.settings.theme = theme;
        app.save();
        ui.ctx().request_repaint();
    }
}
