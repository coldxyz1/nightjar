//! Nightbook is a local listening diary. Chapters share a cover spread.
use super::{empty, light, motion, pages, widgets::*};
use crate::app::{App, Page};
use crate::icons;
use crate::lang::t;
use crate::theme::*;
use egui::{Align2, CursorIcon, Id, Rect, Sense, Ui, Vec2, WidgetType, pos2, vec2};

pub fn latest(app: &App) -> u16 {
    app.history.years().last().copied().unwrap_or_else(|| crate::clock::now().year)
}

fn title() -> &'static str { t("Nightbook", "Évkönyv") }

fn line(ui: &mut Ui, h: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover()).0
}

pub fn banner(app: &mut App, ui: &mut Ui) {
    ui.add_space(20.0);
    let r = line(ui, 124.0);
    if !ui.is_rect_visible(r) { return; }
    let yr = latest(app);
    let name = t("Your year in music", "Az éved zenében");
    let res = ui.interact(r, ui.id().with("nightbook"), Sense::click());
    named(&res, WidgetType::Button, name);
    let (r, hot) = motion::rise(ui, &res, r);
    glass(ui, r, 20, night(0.5));
    light::plate(app, ui, r, 20, "embers", 0.75);
    let accent = app.mood.accent.c32();
    light::wash(ui, r, 20.0, night(0.68), accent.gamma_multiply(0.10 + hot * 0.12));
    let cut = Rect::from_min_max(pos2(r.center().x - 55.0, r.top() + 8.0), r.max - vec2(32.0, 6.0));
    light::flight(ui, cut, accent, Some(0.24));
    text(ui, r.left_center() + vec2(28.0, -16.0), Align2::LEFT_CENTER, title(), serif(38.0), TEXT, r.width() * 0.4);
    text(ui, r.left_center() + vec2(30.0, 23.0), Align2::LEFT_CENTER, name, bold(15.0), accent, r.width() * 0.4);
    text(ui, r.right_center() - vec2(76.0, 0.0), Align2::RIGHT_CENTER, &yr.to_string(), bold(62.0), TEXT, 205.0);
    ui.painter().text(r.right_center() - vec2(36.0 - 4.0 * hot, 0.0), Align2::CENTER_CENTER, icons::CARET_RIGHT, icon(22.0), TEXT);
    focus_ring(ui, &res, 20);
    if res.on_hover_cursor(CursorIcon::PointingHand).clicked() { app.go(Page::Year(yr)); }
}

pub fn draw(app: &mut App, ui: &mut Ui, area: Rect, year: u16) {
    let area = area.shrink2(vec2(((area.width() - 1280.0) * 0.5).max(0.0), 0.0));
    let top = Rect::from_min_size(area.min, vec2(area.width() - 16.0, 64.0));
    text(ui, top.left_center() + vec2(6.0, 0.0), Align2::LEFT_CENTER, title(), serif(33.0), TEXT, 193.0);
    let years = app.history.years();
    let x = top.right() - 80.0;
    let y = top.center().y;
    text(ui, pos2(x, y), Align2::CENTER_CENTER, &year.to_string(), bold(21.0), app.mood.accent.c32(), 70.0);
    for (offset, other, glyph, name) in [
        (-58.0, years.iter().rev().find(|&&v| v < year), icons::CARET_LEFT, t("Earlier year", "Korábbi év")),
        (58.0, years.iter().find(|&&v| v > year), icons::CARET_RIGHT, t("Later year", "Későbbi év"))
    ] {
        if let Some(&v) = other
            && IconButton::new(glyph, name).at(ui, pos2(x + offset, y)).clicked()
        {
            app.go(Page::Year(v));
            return;
        }
    }
    let body = Rect::from_min_max(top.left_bottom(), area.max);
    if app.year.plays == 0 && app.year.minutes == 0 {
        let others = app.others_on();
        if empty(&mut app.covers, ui, body, icons::MOON, t("Your first page is waiting", "Még üres az első oldal"),
            if others { t("Listen on this computer to start your year in music.", "Hallgass zenét ezen a gépen az évkönyv elindításához.") }
            else { t("Play your own files to start it. Spotify’s rules don’t allow counting its songs.", "A saját fájljaid lejátszásával indul. A Spotify szabályai nem engedik a számai mérését.") },
            Some((t("Find music", "Zenekeresés"), app.mood.accent.c32())))
        { app.go(Page::Home); }
        return;
    }
    let key = Id::new("year chapter");
    let mut tab = ui.data(|d| d.get_temp::<usize>(key)).unwrap_or_default();
    let tabs = Rect::from_center_size(top.center() + vec2(12.0, 0.0), vec2((top.width() - 380.0).clamp(268.0, 398.0), 36.0));
    let names = [t("Overview", "Áttekintés"), t("Songs", "Dalok"), t("Artists", "Előadók")];
    if let Some(i) = segment(ui, tabs, &names, tab, "chapters") {
        tab = i;
        ui.data_mut(|d| d.insert_temp(key, i));
    }
    let k = motion::change(ui, "spread", Id::new((year, tab)), 0.26, motion::still(ui));
    motion::enter(ui, k, |ui| pages::scroll(ui, body.translate(motion::slide(k)), ("chapter", year, tab), |ui| {
        let w = ui.available_width();
        let h = (w * 0.34).clamp(266.0, 406.0);
        let r = line(ui, h);
        if ui.is_rect_visible(r) { spread(app, ui, r, tab, k); }
        ui.add_space(16.0);
        if tab == 0 {
            let r = line(ui, 234.0);
            let half = (w - 14.0) * 0.5;
            let a = Rect::from_min_size(r.min, vec2(half, r.height()));
            chart(ui, a, &app.year.by_month, t("By month", "Hónapok"), k);
            chart(ui, a.translate(vec2(half + 14.0, 0.0)), &app.year.by_hour, t("By hour", "Napszakok"), k);
        } else {
            ranking(app, ui, tab);
        }
    }));
}

fn spread(app: &mut App, ui: &Ui, r: Rect, tab: usize, k: f32) {
    let accent = app.mood.accent.c32();
    glass(ui, r, 26, night(0.58));
    light::plate(app, ui, r, 26, if tab == 1 { "curtain" } else { "embers" }, 0.85);
    light::wash(ui, r, 26.0, night(0.75), app.mood.right.alpha(0.18));
    let a = &app.year;
    let unit = t("min", "perc");
    let (caption, main, sub) = match tab {
        1 if !a.top_songs.is_empty() => {
            let song = &a.top_songs[0];
            (t("Most played song", "Legtöbbet játszott dal"), song.title.clone(), song.artist.clone())
        }
        2 if !a.top_artists.is_empty() => {
            let (name, mins, _) = &a.top_artists[0];
            (t("Most heard artist", "Legtöbbet hallgatott előadó"), name.clone(), format!("{mins} {unit}"))
        }
        _ => (t("Time with music", "Zenehallgatás"), a.minutes.to_string(), t("minutes of listening", "perc zene").into()),
    };
    let p = r.left_center() + vec2(r.width() * 0.052, -26.0);
    let w = r.width() * 0.46;
    let size = (r.height() * if tab == 0 { 0.28 } else { 0.17 }).min(96.0);
    let fit = (size * (w / text_width(ui, &main, bold(size)).max(1.0)).min(1.0)).max(22.0);
    text(ui, p - vec2(0.0, size * 0.64 + 14.0), Align2::LEFT_CENTER, caption, bold(16.0), accent, w);
    text(ui, p, Align2::LEFT_CENTER, &main, bold(fit), TEXT, w);
    text(ui, p + vec2(0.0, size * 0.57 + 13.0), Align2::LEFT_CENTER, &sub, serif(21.0), SOFT, w);
    for (i, (v, label)) in [(a.plays, t("Plays", "Lejátszások")), (a.songs, t("Songs", "Dalok")), (a.artists, t("Artists", "Előadók"))].into_iter().enumerate() {
        let pos = pos2(p.x + i as f32 * w / 3.0, r.bottom() - 50.0);
        text(ui, pos, Align2::LEFT_CENTER, &v.to_string(), bold(23.0), TEXT, w / 3.0);
        text(ui, pos + vec2(0.0, 23.0), Align2::LEFT_CENTER, label, body(13.0), SOFT, w / 3.0);
    }
    let side = (r.height() * 0.64).min(r.width() * 0.26);
    let center = r.center() + vec2(r.width() * 0.246, 0.0);
    light::orb(ui, center, side * 0.54, side * 0.62, accent.gamma_multiply(0.32));
    if a.top_songs.is_empty() || (tab == 2 && a.top_artists.is_empty()) {
        let pic = Rect::from_center_size(center, Vec2::splat(side));
        let id = app.covers.get(ui.ctx(), &nj_core::Art::Url("asset:hush".into()), side);
        picture(ui, pic, side / 2.0, id, icons::MOON);
    }
    for i in [2, 1, 0] {
        let art = if tab == 2 { a.top_artists.get(i).map(|v| v.2.as_ref()) }
            else { a.top_songs.get(i).map(|v| v.art.as_ref()) };
        let Some(art) = art else { continue };
        let shift = [Vec2::ZERO, vec2(0.36, -0.22), vec2(-0.33, 0.22)][i];
        let pic = Rect::from_center_size(center + shift * (side * k), Vec2::splat(side * if i == 0 { 1.0 } else { 0.8 }));
        shadow(ui, pic, 14, 30, night(0.8));
        ui.painter().rect_filled(pic.expand(2.0), 16, white(0.45));
        picture(ui, pic, 14.0, art.and_then(|v| app.covers.get(ui.ctx(), v, pic.width())), icons::MUSIC_NOTES);
    }
    light::glint(ui, center + vec2(-0.55, -0.45) * side, 12.0, TEXT);
    light::bird(ui, center + vec2(0.58, 0.44) * side, 48.0, accent);
}

fn chart(ui: &Ui, r: Rect, values: &[u32], name: &str, k: f32) {
    glass(ui, r, 20, night(0.48));
    let inner = r.shrink(22.0);
    let max = values.iter().copied().max().unwrap_or(0).max(1);
    let accent = motion::accent(ui);
    text(ui, inner.min, Align2::LEFT_TOP, name, bold(20.0), TEXT, inner.width() * 0.62);
    text(ui, inner.right_top(), Align2::RIGHT_TOP, t("Minutes", "Perc"), body(13.0), SOFT, inner.width() * 0.35);
    let step = inner.width() / values.len() as f32;
    let months = values.len() == 12;
    let labels = t("Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec", "Jan Feb Már Ápr Máj Jún Júl Aug Sze Okt Nov Dec");
    for (i, &v) in values.iter().enumerate() {
        let x = inner.left() + step * (i as f32 + 0.5);
        let y = inner.bottom() - 26.0;
        let h = (116.0 * k * v as f32 / max as f32).max(3.0);
        let w = (step * 0.64).min(24.0);
        let bar = Rect::from_min_size(pos2(x - w * 0.5, y - h), vec2(w, h));
        let label = if months { labels.split_whitespace().nth(i).unwrap_or_default().to_owned() } else { format!("{i:02}h") };
        let res = ui.interact(bar.expand2(vec2(1.5, 2.0)), ui.id().with((name, i)), Sense::hover());
        let value = format!("{label} · {v} {}", t("min", "perc"));
        named(&res, WidgetType::Label, &value);
        let tint = if v == max || res.hovered() { TEXT } else { accent.gamma_multiply(0.36 + h / 200.0) };
        ui.painter().rect_filled(bar, 7, tint);
        if (months && (step > 28.0 || i & 1 == 0)) || (!months && i & 3 == 0) {
            text(ui, pos2(x, y + 18.0), Align2::CENTER_CENTER, &label, body(12.0), SOFT, 34.0);
        }
        res.on_hover_text(value);
    }
}

fn ranking(app: &mut App, ui: &mut Ui, tab: usize) {
    let a = &app.year;
    let len = if tab == 1 { a.top_songs.len() } else { a.top_artists.len() };
    if len == 0 {
        let r = line(ui, 90.0);
        text(ui, r.center(), Align2::CENTER_CENTER, t("Keep listening to see favourites here.", "Hallgass még zenét a kedvencekhez."), body(16.0), TEXT, r.width());
    }
    let cols = if ui.available_width() > 900.0 { 3 } else { 2 };
    for start in (0..len).step_by(cols) {
        let row = line(ui, 90.0);
        if !ui.is_rect_visible(row) { continue; }
        let step = (row.width() + 10.0) / cols as f32;
        for i in start..(start + cols).min(len) {
            let r = Rect::from_min_size(row.min + vec2(step * (i - start) as f32, 0.0), vec2(step - 10.0, 80.0));
            let (name, art, sub) = if tab == 1 {
                let v = &a.top_songs[i];
                (&v.title, &v.art, format!("{} · {} {}", v.artist, v.plays, t("plays", "lejátszás")))
            } else {
                let (name, minutes, art) = &a.top_artists[i];
                (name, art, format!("{minutes} {}", t("min", "perc")))
            };
            glass(ui, r, 16, night(0.42));
            let pic = Rect::from_min_size(r.min + Vec2::splat(9.0), Vec2::splat(62.0));
            picture(ui, pic, if tab == 1 { 10.0 } else { 31.0 }, art.as_ref().and_then(|v| app.covers.get(ui.ctx(), v, 62.0)), icons::MUSIC_NOTES);
            let p = pic.right_center() + vec2(13.0, -10.0);
            text(ui, p, Align2::LEFT_CENTER, name, bold(16.0), TEXT, r.width() - 134.0);
            text(ui, p + vec2(0.0, 21.0), Align2::LEFT_CENTER, &sub, body(13.0), SOFT, r.width() - 134.0);
            text(ui, r.right_center() - vec2(14.0, 0.0), Align2::RIGHT_CENTER, &(i + 1).to_string(), serif(22.0), motion::accent(ui), 35.0);
        }
    }
}
