//! A compact settings index and an independently scrolling detail pane.
use super::{light, pages, popups, widgets::*};
use crate::app::{App, Page, open};
use crate::icons;
use crate::lang::t;
use crate::theme::*;
use egui::{Align2, Color32, CursorIcon, Id, Rect, Sense, Ui, WidgetType, pos2, vec2};
use nj_sources::soloist::Phase;

pub const SPOTIFY: usize = 2;

fn line(ui: &mut Ui, h: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover()).0
}

pub fn open_category(app: &mut App, ui: &Ui, index: usize) {
    remember(ui, index);
    app.go(Page::Settings);
}

fn remember(ui: &Ui, index: usize) {
    ui.data_mut(|d| {
        d.insert_temp(Id::new("settings tab"), index);
        d.insert_temp(Id::new("settings page"), index);
    });
}

pub fn draw(app: &mut App, ui: &mut Ui, area: Rect) {
    let labels = [
        (icons::SLIDERS_HORIZONTAL, t("Playback", "Lejátszás"), IRIS),
        (icons::FOLDER, t("Music folders", "Zenemappák"), ICE),
        (icons::MUSIC_NOTES, t("Spotify Premium", "Spotify Premium"), Color32::from_rgb(123, 236, 199)),
        (icons::GLOBE_SIMPLE, t("Language", "Nyelv"), ROSE),
        (icons::SIDEBAR_SIMPLE, t("Keyboard", "Billentyűk"), Color32::from_rgb(255, 197, 138)),
        (icons::MOON, t("About", "Névjegy"), SOFT),
        (icons::GLOBE_SIMPLE, t("Appearance", "Megjelenés"), app.mood.accent.c32()),
    ];
    let key = Id::new("settings tab");
    let default = if !app.can_play_spotify() || matches!(app.player.soloist_phase(), Some(Phase::NeedsPairing)) { SPOTIFY } else { 0 };
    let mut tab = ui.data(|d| d.get_temp::<usize>(Id::new("settings page")).or_else(|| d.get_temp::<usize>(key))).unwrap_or(default).min(labels.len() - 1);
    let margin = ((area.width() - 1040.0) * 0.5).max(0.0);
    let r = area.shrink2(vec2(margin, 0.0));
    let compact = r.width() < 754.0;
    let nav_w = if compact { 56.0 } else { 198.0 };
    let nav = Rect::from_min_size(r.min + vec2(0.0, 6.0), vec2(nav_w, if compact { 328.0 } else { 382.0 }));
    glass(ui, nav, 20, night(0.34));
    if !compact {
        text(ui, nav.min + vec2(18.0, 34.0), Align2::LEFT_CENTER, t("Settings", "Beállítások"), bold(24.0), TEXT, nav_w - 32.0);
    }
    for (i, &(glyph, name, color)) in labels.iter().enumerate() {
        let y = nav.top() + if compact { 8.0 } else { 62.0 } + i as f32 * 44.0;
        let row = Rect::from_min_size(pos2(nav.left() + 7.0, y), vec2(nav.width() - 14.0, 42.0));
        let res = ui.interact(row, key.with(i), Sense::click());
        named(&res, WidgetType::Button, name);
        let (hot, down) = super::motion::feedback(ui, &res);
        let selected = super::motion::ease(ui, res.id.with("active"), u8::from(i == tab) as f32, 0.18);
        light::wash(ui, row.shrink(down), 12.0, color.gamma_multiply(hot * 0.09 + selected * 0.20), white(0.045 * (hot + selected)));
        let c = row.left_center() + vec2(21.0, 0.0);
        ui.painter().rect_filled(Rect::from_center_size(c, vec2(28.0, 28.0)), 9, color.gamma_multiply(0.17));
        ui.painter().text(c, Align2::CENTER_CENTER, glyph, icon(17.0), color);
        if !compact {
            text(ui, c + vec2(24.0, 0.0), Align2::LEFT_CENTER, name, if i == tab { bold(14.0) } else { body(14.0) }, TEXT, row.width() - 51.0);
        }
        focus_ring(ui, &res, 12);
        let res = res.on_hover_cursor(CursorIcon::PointingHand);
        let res = if compact { res.on_hover_text(name) } else { res };
        if res.clicked() {
            tab = i;
        }
    }
    remember(ui, tab);
    if tab == 4 { app.fonts.cover(ui.ctx(), "←→↑↓"); }
    let pane = Rect::from_min_max(pos2(nav.right() + if compact { 10.0 } else { 20.0 }, nav.top()), r.max);
    pages::scroll(ui, pane, ("settings", tab), |ui| {
        let top = line(ui, 62.0);
        let (glyph, name, shade) = labels[tab];
        let c = top.left_center() + vec2(21.0, -2.0);
        halo(ui, Rect::from_center_size(c, vec2(28.0, 28.0)), 13.0, 24, shade.gamma_multiply(0.30));
        ui.painter().rect_filled(Rect::from_center_size(c, vec2(38.0, 38.0)), 13, shade);
        ui.painter().text(c, Align2::CENTER_CENTER, glyph, icon(22.0), INK);
        text(ui, c + vec2(33.0, 0.0), Align2::LEFT_CENTER, name, bold(26.0), TEXT, top.width() - 60.0);
        match tab {
            0 => playback(app, ui),
            1 => folders(app, ui),
            2 => spotify(app, ui),
            3 => language(app, ui),
            4 => shortcuts(ui),
            6 => super::appearance::draw(app, ui),
            _ => about(app, ui),
        }
    });
}

fn playback(app: &mut App, ui: &mut Ui) {
    let accent = app.mood.accent.c32();
    let r = line(ui, 366.0);
    glass(ui, r, 20, night(0.36));
    light::wash(ui, r, 20.0, IRIS.gamma_multiply(0.09), white(0.02));
    child(ui, r, "sound controls", |ui| popups::equalizer(app, ui, r));
    ui.add_space(12.0);
    let r = line(ui, 86.0);
    glass(ui, r, 16, night(0.3));
    text(ui, pos2(r.left() + 20.0, r.top() + 22.0), Align2::LEFT_CENTER, t("Crossfade", "Átúsztatás"), bold(14.5), TEXT, 200.0);
    let x = app.settings.crossfade;
    let says = if x < 0.5 { t("Off. Songs follow each other without a gap.", "Ki. A számok szünet nélkül követik egymást.").into() } else { t(format!("{x:.0} seconds between your own songs and Audius"), format!("{x:.0} másodperc a saját számok és az Audius között")) };
    paragraph(ui, pos2(r.left() + 20.0, r.top() + 36.0), &says, body(13.0), SOFT, r.width() - 260.0);
    let (new, _) = slider(ui, Rect::from_center_size(pos2(r.right() - 116.0, r.center().y), vec2(180.0, 4.0)), t("Crossfade", "Átúsztatás"), x / 12.0, accent, 1.0 / 12.0);
    if let Some(v) = new {
        app.settings.crossfade = (v * 12.0).round();
        app.player.set_crossfade(app.settings.crossfade);
        app.save();
    }
}

fn language(app: &mut App, ui: &mut Ui) {
    let accent = app.mood.accent.c32();
    let r = line(ui, 40.0);
    let hu = t(false, true);
    if pill(ui, r.min + vec2(4.0, 0.0), t("English", "English"), (!hu).then_some(accent), 36.0).clicked() {
        app.settings.hungarian = Some(false);
        crate::lang::set_hungarian(false);
        app.save();
    }
    if pill(ui, r.min + vec2(100.0, 0.0), t("Magyar", "Magyar"), hu.then_some(accent), 36.0).clicked() {
        app.settings.hungarian = Some(true);
        crate::lang::set_hungarian(true);
        app.save();
    }
}

fn shortcuts(ui: &mut Ui) {
    let keys = [
        (t("Space", "Szóköz"), t("Play or pause", "Lejátszás vagy szünet")),
        (t("Ctrl ← →", "Ctrl ← →"), t("Previous or next song", "Előző vagy következő szám")),
        (t("← →", "← →"), t("Back or forward 5 seconds", "5 másodperc vissza vagy előre")),
        (t("Ctrl K", "Ctrl K"), t("Play or go to anything", "Bármi lejátszása vagy megnyitása")),
        (t("Ctrl F", "Ctrl F"), t("Search everywhere", "Keresés mindenhol")),
        (t("L", "L"), t("Lyrics", "Dalszöveg")),
        (t("F", "F"), t("Full screen", "Teljes képernyő")),
        (t("↑ ↓", "↑ ↓"), t("Change full-screen scene", "Teljes képernyős nézet váltása")),
        (t("M", "M"), t("Mute", "Némítás")),
    ];
    for (k, what) in keys {
        let r = line(ui, 46.0);
        ui.painter().rect_filled(r.shrink2(vec2(0.0, 2.0)), 10, night(0.28));
        keycap(ui, r.left_center() + vec2(54.0, 0.0), k);
        text(ui, pos2(r.left() + 110.0, r.center().y), Align2::LEFT_CENTER, what, body(13.5), SOFT, r.width() - 126.0);
    }

}

fn about(app: &mut App, ui: &mut Ui) {
    let tile = line(ui, 140.0);
    glass(ui, tile, 20, night(0.44));
    light::plate(app, ui, tile, 20, "curtain", 0.62);
    light::wash(ui, tile, 20.0, night(0.63), night(0.12));
    let path = Rect::from_min_max(pos2(tile.left() + tile.width() * 0.56, tile.top() + 8.0), tile.max - vec2(12.0, 7.0));
    light::flight(ui, path, app.mood.accent.c32(), Some(0.60));
    let pic = Rect::from_min_size(tile.min + vec2(24.0, 30.0), vec2(80.0, 80.0));
    let id = super::chrome::logo_texture(ui);
    ui.painter().image(id, pic, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), egui::Color32::WHITE);
    text(ui, pic.right_center() + vec2(22.0, 0.0), Align2::LEFT_CENTER, t("Nightjar", "Nightjar"), bold(34.0), TEXT, tile.width() - 150.0);
    ui.add_space(18.0);
    let r = line(ui, 60.0);
    text(ui, pos2(r.left() + 4.0, r.top() + 8.0), Align2::LEFT_CENTER, &t(format!("Version {}. Free and open source, MIT license.", env!("CARGO_PKG_VERSION")), format!("{} verzió. Ingyenes és nyílt forráskódú, MIT licenc.", env!("CARGO_PKG_VERSION"))), body(13.5), SOFT, r.width());
    if pill(ui, pos2(r.left() + 4.0, r.top() + 24.0), t("Source code", "Forráskód"), None, 34.0).clicked() {
        open("https://github.com/coldxyz1/nightjar");
    }
    ui.add_space(14.0);
    updates(app, ui);
}

fn updates(app: &mut App, ui: &mut Ui) {
    use crate::update::{State, supported};
    let accent = app.mood.accent.c32();
    let ready = matches!(app.updates.state, State::Ready(_));
    let busy = matches!(app.updates.state, State::Looking | State::Getting(..));
    let mb = |n: u64| n as f64 / 1e6;
    let (says, button) = match &app.updates.state {
        _ if !supported() && !app.demo => (t("You built this version yourself, so it doesn’t update itself.", "Ezt a verziót te fordítottad, ezért nem frissíti magát.").to_owned(), None),
        State::Idle => (t("Nightjar looks for new versions every few hours.", "A Nightjar pár óránként keres új verziót.").to_owned(), Some(t("Check now", "Keresés most"))),
        State::Looking => (t("Looking for a new version…", "Új verzió keresése…").to_owned(), None),
        State::UpToDate => (t("This is the newest version.", "Ez a legújabb verzió.").to_owned(), Some(t("Check now", "Keresés most"))),
        State::Found(v) => (t(format!("Version {} is out.", v.version), format!("Megjelent a {} verzió.", v.version)), Some(t("Update", "Frissítés"))),
        State::Getting(v, n) => (t(format!("Getting version {}: {:.1} MB", v.version, mb(*n)), format!("A {} verzió letöltése: {:.1} MB", v.version, mb(*n))), None),
        State::Ready(v) => (t(format!("Version {v} is ready."), format!("A {v} verzió készen áll.")), Some(t("Restart", "Újraindítás"))),
        State::Failed(why) => (why.clone(), Some(t("Try again", "Újra"))),
    };
    let label = if ready { t("Ready to update", "Frissítésre kész") } else { t("Updates", "Frissítések") };
    let btn_width = button.map_or(0.0, |name| text_width(ui, name, bold(13.0)) + 54.0);
    let room = (ui.available_width() - btn_width - 112.0).max(130.0);
    let info = ui.painter().layout(says, body(14.0), SOFT, room);
    let height = (info.size().y + 79.0).max(110.0);
    let r = line(ui, height);
    glass(ui, r, 19, night(0.50));
    let tone = if matches!(app.updates.state, State::Failed(_)) { DANGER } else { accent };
    light::wash(ui, r, 19.0, tone.gamma_multiply(if ready { 0.19 } else { 0.09 }), white(0.012));
    let center = r.min + vec2(45.0, 49.0);
    let badge = Rect::from_center_size(center, vec2(48.0, 48.0));
    if ready { halo(ui, badge, 24.0, 28, tone.gamma_multiply(0.28)); }
    ui.painter().circle_filled(center, 24.0, tone.gamma_multiply(0.19));
    if busy { spinner(ui, center, 15.0, tone); }
    else {
        let glyph = if ready || matches!(app.updates.state, State::UpToDate) { icons::CHECK } else { icons::REPEAT };
        ui.painter().text(center, Align2::CENTER_CENTER, glyph, icon(24.0), tone);
    }
    if ready { light::glint(ui, badge.right_top(), 7.0, TEXT); }
    let at = r.min + vec2(86.0, 35.0);
    text(ui, at, Align2::LEFT_CENTER, label, bold(18.0), TEXT, room);
    ui.painter().galley(at + vec2(0.0, 15.0), info, SOFT);
    if let Some(name) = button {
        let button_pos = pos2(r.right() - btn_width + 1.0, r.center().y - 19.0);
        if pill(ui, button_pos, name, Some(accent), 38.0).clicked() && !app.demo {
            match app.updates.state {
                State::Ready(_) => app.restart(),
                State::Found(_) => app.get_update(),
                _ => app.look_for_update(true),
            }
        }
    }
    if supported() {
        let r = line(ui, 48.0);
        let name = t("Update automatically", "Automatikus frissítés");
        text(ui, pos2(r.left() + 20.0, r.center().y), Align2::LEFT_CENTER, name, body(14.0), TEXT, r.width() - 100.0);
        if switch(ui, pos2(r.right() - 38.0, r.center().y), name, app.settings.auto_update, accent) {
            app.settings.auto_update = !app.settings.auto_update;
            app.save();
            if app.settings.auto_update {
                app.get_update_if_found();
            }
        }
    }
}

pub fn pick_folder(app: &mut App) {
    if let Some(f) = crate::pick::folder() && !app.settings.folders.contains(&f) {
        app.settings.folders.push(f);
        app.save();
        app.scan();
    }
}

fn folders(app: &mut App, ui: &mut Ui) {
    if app.settings.folders.is_empty() {
        let r = line(ui, 66.0);
        paragraph(ui, r.min + vec2(4.0, 4.0), t("Choose a folder to find music on this computer.", "Válassz egy mappát a gépen tárolt zenéidhez."), body(14.0), SOFT, r.width() - 10.0);
    }
    let list = app.settings.folders.clone();
    let mut gone = None;
    for (i, f) in list.iter().enumerate() {
        let r = line(ui, 46.0);
        glass(ui, r.shrink2(vec2(0.0, 2.0)), 14, night(0.3));
        ui.painter().text(pos2(r.left() + 24.0, r.center().y), Align2::CENTER_CENTER, icons::FOLDER, icon(18.0), SOFT);
        text(ui, pos2(r.left() + 46.0, r.center().y), Align2::LEFT_CENTER, &f.to_string_lossy(), body(14.0), TEXT, r.width() - 110.0);
        if ui.push_id(i, |ui| IconButton::new(icons::X, t("Remove", "Eltávolítás")).size(15.0).at(ui, pos2(r.right() - 24.0, r.center().y)).clicked()).inner {
            gone = Some(i);
        }
    }
    if let Some(i) = gone {
        app.settings.folders.remove(i);
        app.save();
        app.scan();
    }
    let r = line(ui, 44.0);
    let add = t("Add a folder", "Mappa hozzáadása");
    if pill(ui, r.min + vec2(4.0, 6.0), add, Some(app.mood.accent.c32()), 34.0).clicked() {
        pick_folder(app);
    }
    if !list.is_empty() {
        let w = text_width(ui, add, bold(13.0)) + 42.0;
        if pill(ui, r.min + vec2(4.0 + w, 6.0), t("Look for new songs", "Új számok keresése"), None, 34.0).clicked() {
            app.scan();
        }
    }
    if let Some(n) = app.scanning {
        let r = line(ui, 36.0);
        text(ui, pos2(r.right() - 4.0, r.top() + 16.0), Align2::RIGHT_CENTER, &t(format!("{n} songs so far"), format!("eddig {n} szám")), body(13.0), SOFT, 200.0);
    }
}

/// A numbered card. `room` is kept free on the right for a button.
fn step(ui: &Ui, r: Rect, n: usize, done: bool, [title, under]: [&str; 2], accent: egui::Color32, room: f32) -> f32 {
    glass(ui, r, 16, night(0.3));
    let c = pos2(r.left() + 32.0, r.top() + 32.0);
    if done {
        ui.painter().circle_filled(c, 14.0, accent);
        ui.painter().text(c, Align2::CENTER_CENTER, icons::CHECK, icon(16.0), INK);
    } else {
        ui.painter().circle_stroke(c, 13.5, egui::Stroke::new(1.5f32, white(0.35)));
        text(ui, c, Align2::CENTER_CENTER, &n.to_string(), bold(13.5), TEXT, 20.0);
    }
    let x = r.left() + 62.0;
    text(ui, pos2(x, r.top() + 24.0), Align2::LEFT_CENTER, title, bold(15.0), TEXT, r.width() - 90.0);
    paragraph(ui, pos2(x, r.top() + 37.0), under, body(13.0), SOFT, r.width() - 84.0 - room).bottom()
}

fn field(ui: &mut Ui, r: Rect, name: &str, value: &mut String, hint: &str, secret: bool) -> bool {
    glass(ui, r, 12, night(0.36));
    let inner = Rect::from_min_max(pos2(r.left() + 14.0, r.center().y - 9.0), pos2(r.right() - 14.0, r.center().y + 10.0));
    let res = child(ui, inner, name, |ui| {
        ui.add(egui::TextEdit::singleline(value).password(secret).frame(egui::Frame::NONE).margin(0.0).desired_width(inner.width()).font(body(13.5)).hint_text(egui::RichText::new(hint).color(FAINT)))
    });
    field_ring(ui, r, 12, &res, hint);
    res.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

/// Everything goes through Spotify's own pages and its own player, so it takes a few steps, once.
fn spotify(app: &mut App, ui: &mut Ui) {
    let accent = app.mood.accent.c32();
    let intro = line(ui, 84.0);
    paragraph(ui, intro.min + vec2(4.0, 0.0), t("Set up once, in about five minutes. Songs play through Soloist, Spotify’s own player, so your account has to be Premium. Spotify doesn’t allow other services next to it, so Audius and radio step aside while it’s connected.", "Egyszer kell beállítani, nagyjából öt perc. A számok a Soloiston, a Spotify saját lejátszóján szólnak, ezért Premium fiók kell hozzá. A Spotify nem enged más szolgáltatást maga mellé, ezért amíg csatlakoztatva van, az Audius és a rádió eltűnik."), body(13.5), SOFT, intro.width() - 10.0);
    let gap = |ui: &mut Ui| ui.add_space(8.0);

    // 1: the library.
    let on = app.spotify.client.is_some();
    let compact = ui.available_width() < 620.0;
    let r = line(ui, if on { 88.0 } else if compact { 224.0 } else { 206.0 });
    if on {
        let who = if app.spotify.name.is_empty() { t("Connected", "Csatlakoztatva").into() } else { t(format!("Connected as {}", app.spotify.name), format!("Csatlakoztatva: {}", app.spotify.name)) };
        step(ui, r, 1, true, [t("Your library", "A könyvtárad"), &who], accent, 130.0);
        let label = t("Disconnect", "Leválasztás");
        let w = text_width(ui, label, bold(13.0)) + 31.0;
        if pill(ui, pos2(r.right() - w - 18.0, r.top() + 19.0), label, None, 34.0).clicked() {
            app.sign_out();
        }
    } else {
        let how = t(
            "In Spotify’s dashboard choose “Create app”. Any name and description will do. Paste the address below as its Redirect URI, press “Add”, and save. Then copy the Client ID here.",
            "A Spotify felületén válaszd a „Create app” gombot. A név és a leírás bármi lehet. Másold be az alábbi címet Redirect URI-nak, nyomd meg az „Add” gombot, és mentsd el. Aztán másold ide a Client ID-t.",
        );
        let y = step(ui, r, 1, false, [t("Your library", "A könyvtárad"), how], accent, 0.0) + 12.0;
        let x = r.left() + 62.0;
        let a = t("Open the dashboard", "Felület megnyitása");
        if pill(ui, pos2(x, y), a, None, 32.0).clicked() {
            open("https://developer.spotify.com/dashboard");
        }
        let w = text_width(ui, a, bold(13.0)) + 36.8;
        if pill(ui, pos2(x + w, y), t("Copy the address", "Cím másolása"), None, 32.0).clicked() {
            ui.ctx().copy_text(nj_sources::spotify::REDIRECT_URI.into());
            app.say(t("Copied. Paste it as the Redirect URI.", "Kimásolva. Illeszd be Redirect URI-nak."), false);
        }
        let f = Rect::from_min_size(pos2(x, y + 44.0), vec2((r.width() - 216.0).min(360.0), 36.0));
        let mut id = app.settings.client_id.clone();
        let enter = field(ui, f, "client id", &mut id, t("Client ID", "Client ID"), false);
        if id != app.settings.client_id {
            app.settings.client_id = id.trim().into();
            app.save();
        }
        if app.spotify.signing_in.is_some() {
            spinner(ui, pos2(f.right() + 26.0, f.center().y), 9.0, SOFT);
            if pill(ui, pos2(f.right() + 46.0, f.top() + 1.0), t("Cancel", "Mégse"), None, 34.0).clicked() {
                app.cancel_sign_in();
            }
        } else {
            let ok = app.settings.client_id.len() == 32 && app.settings.client_id.bytes().all(|b| b.is_ascii_hexdigit());
            let press = pill(ui, pos2(f.right() + 10.0, f.top() + 1.0), t("Connect", "Csatlakozás"), ok.then_some(accent), 34.0).clicked();
            if (press || enter) && ok {
                app.sign_in();
            } else if press || enter {
                app.say(t("The Client ID is 32 letters and numbers long.", "A Client ID 32 betűből és számból áll."), true);
            }
        }
    }
    gap(ui);

    // 2: the player.
    let r = line(ui, if compact { 160.0 } else { 126.0 });
    let has = app.spotify.has_player;
    let about = t(
        "Soloist is made by Spotify and comes straight from them. By downloading it you accept Spotify’s Terms of Use. It uses about 60 MB while it plays, and Nightjar closes it after ten quiet minutes.",
        "A Soloistot a Spotify készíti, és közvetlenül tőlük töltődik le. A letöltéssel elfogadod a Spotify felhasználási feltételeit. Lejátszás közben kb. 60 MB memóriát használ, és tíz csendes perc után a Nightjar bezárja.",
    );
    step(ui, r, 2, has, [t("Spotify’s player", "A Spotify lejátszója"), about], accent, 110.0);
    let b = pos2(r.right(), r.top() + 14.0);
    if let Some((n, of)) = app.spotify.download {
        let label = match of {
            Some(of) if of > 0 => format!("{} %", n * 100 / of),
            _ => format!("{} MB", n >> 20),
        };
        text(ui, b + vec2(-20.0, 14.0), Align2::RIGHT_CENTER, &label, bold(13.0), TEXT, 80.0);
    } else {
        let label = if has { t("Update", "Frissítés") } else { t("Download", "Letöltés") };
        let w = text_width(ui, label, bold(13.0)) + 29.0;
        if pill(ui, b - vec2(w + 18.0, 0.0), label, (!has).then_some(accent), 32.0).clicked() {
            app.get_soloist();
        }
    }
    gap(ui);

    // 3: its key.
    let key = app.spotify.has_key;
    let r = line(ui, if key { 82.0 } else if compact { 184.0 } else { 158.0 });
    if key {
        step(ui, r, 3, true, [t("The player’s key", "A lejátszó kulcsa"), t("Saved by Soloist on this computer", "A Soloist elmentette ezen a gépen")], accent, 110.0);
        let label = t("Change", "Csere");
        let w = text_width(ui, label, bold(13.0)) + 31.0;
        if pill(ui, pos2(r.right() - w - 18.0, r.top() + 19.0), label, None, 34.0).clicked() {
            app.spotify.has_key = false;
        }
    } else {
        let y = step(ui, r, 3, false, [t("The player’s key", "A lejátszó kulcsa"), t("On the same dashboard, open “Spotify Soloist API Key” and generate one. It’s like a password: Nightjar hands it to Soloist and doesn’t keep it.", "Ugyanazon a felületen nyisd meg a „Spotify Soloist API Key” oldalt, és hozz létre egyet. Olyan, mint egy jelszó: a Nightjar átadja a Soloistnak, és nem tárolja.")], accent, 0.0) + 12.0;
        let x = r.left() + 62.0;
        let f = Rect::from_min_size(pos2(x, y), vec2((r.width() - 216.0).min(360.0), 36.0));
        let mut v = std::mem::take(&mut app.spotify.key_field);
        let enter = field(ui, f, "soloist key", &mut v, t("Paste the key", "Illeszd be a kulcsot"), true);
        app.spotify.key_field = v;
        let ok = has && !app.spotify.key_field.trim().is_empty();
        let press = pill(ui, pos2(f.right() + 10.0, f.top() + 1.0), t("Save", "Mentés"), ok.then_some(accent), 34.0).clicked();
        if (press || enter) && ok {
            app.save_key();
        } else if press && !has {
            app.say(t("Download the player first.", "Előbb töltsd le a lejátszót."), true);
        }
    }
    gap(ui);

    // 4: pairing.
    let phase = app.player.soloist_phase();
    let paired = matches!(phase, Some(Phase::Ready)) || app.demo;
    let r = line(ui, if paired { 82.0 } else if compact { 148.0 } else { 118.0 });
    let says = match &phase {
        Some(Phase::NeedsPairing) => t("Waiting. Open the Spotify app on your phone or this computer, tap the device icon, and pick “Nightjar”. Both have to be on the same network.", "Várakozás. Nyisd meg a Spotify appot a telefonodon vagy ezen a gépen, koppints az eszköz ikonra, és válaszd a „Nightjar”-t. Mindkettőnek ugyanazon a hálózaton kell lennie."),
        Some(Phase::Ready) => t("Paired. Spotify songs play right here.", "Párosítva. A Spotify számok itt szólnak."),
        Some(Phase::Starting) => t("Starting the player…", "A lejátszó indul…"),
        _ if app.demo => t("Paired. Spotify songs play right here.", "Párosítva. A Spotify számok itt szólnak."),
        _ => t("Lets Spotify know this player is yours. In the Spotify app, tap the device icon and pick “Nightjar”. If Windows asks about the network, allow it.", "Ebből tudja a Spotify, hogy ez a te lejátszód. A Spotify appban koppints az eszköz ikonra, és válaszd a „Nightjar”-t. Ha a Windows a hálózatról kérdez, engedélyezd."),
    };
    step(ui, r, 4, paired, [t("Pairing", "Párosítás"), says], accent, 110.0);
    match phase {
        Some(Phase::NeedsPairing | Phase::Starting) => spinner(ui, pos2(r.right() - 34.0, r.top() + 30.0), 10.0, accent),
        None if has && key && !app.demo
            && pill(ui, pos2(r.right() - 110.0, r.top() + 14.0), t("Start", "Indítás"), Some(accent), 32.0).clicked() =>
        {
            app.player.start_soloist();
        }
        _ => {}
    }
}
