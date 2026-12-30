//! Folders, Spotify, sound and language.

use super::lists::head;
use super::widgets::*;
use crate::app::{App, open};
use crate::icons;
use crate::lang::t;
use crate::theme::*;
use egui::{Align2, Rect, Sense, Ui, pos2, vec2};
use nj_sources::soloist::Phase;

const WIDTH: f32 = 700.0;

fn line(ui: &mut Ui, h: f32) -> Rect {
    let w = ui.available_width().min(WIDTH);
    ui.allocate_exact_size(vec2(w, h), Sense::hover()).0
}

pub fn draw(app: &mut App, ui: &mut Ui) {
    let accent = app.mood.accent.c32();
    let r = line(ui, 66.0);
    text(ui, pos2(r.left() + 4.0, r.top() + 30.0), Align2::LEFT_CENTER, t("Settings", "Beállítások"), bold(32.0), TEXT, r.width());
    folders(app, ui);
    spotify(app, ui);

    head(ui, t("Sound", "Hang"));
    let r = line(ui, 72.0);
    glass(ui, r, 16, night(0.3));
    text(ui, pos2(r.left() + 20.0, r.center().y - 9.0), Align2::LEFT_CENTER, t("Crossfade", "Átúsztatás"), bold(14.5), TEXT, 200.0);
    let x = app.settings.crossfade;
    let says = if x < 0.5 { t("Off. Songs follow each other without a gap.", "Ki. A számok szünet nélkül követik egymást.").into() } else { t(format!("{x:.0} seconds between your own songs and Audius"), format!("{x:.0} másodperc a saját számok és az Audius között")) };
    text(ui, pos2(r.left() + 20.0, r.center().y + 11.0), Align2::LEFT_CENTER, &says, body(13.0), SOFT, r.width() - 260.0);
    let (new, _) = slider(ui, Rect::from_center_size(pos2(r.right() - 116.0, r.center().y), vec2(180.0, 4.0)), t("Crossfade", "Átúsztatás"), x / 12.0, accent, 1.0 / 12.0);
    if let Some(v) = new {
        app.settings.crossfade = (v * 12.0).round();
        app.player.set_crossfade(app.settings.crossfade);
        app.save();
    }

    head(ui, t("Language", "Nyelv"));
    let r = line(ui, 40.0);
    let hu = t(false, true);
    if pill(ui, r.min + vec2(4.0, 0.0), "English", (!hu).then_some(accent), 36.0).clicked() {
        app.settings.hungarian = Some(false);
        crate::lang::set_hungarian(false);
        app.save();
    }
    if pill(ui, r.min + vec2(100.0, 0.0), "Magyar", hu.then_some(accent), 36.0).clicked() {
        app.settings.hungarian = Some(true);
        crate::lang::set_hungarian(true);
        app.save();
    }

    head(ui, t("Keys", "Billentyűk"));
    let keys = [
        ("Space", t("Play or pause", "Lejátszás vagy szünet")),
        ("Ctrl ← →", t("Previous or next song", "Előző vagy következő szám")),
        ("← →", t("Back or forward 5 seconds", "5 másodperc vissza vagy előre")),
        ("Ctrl K", t("Play or go to anything", "Bármi lejátszása vagy megnyitása")),
        ("Ctrl F", t("Search everywhere", "Keresés mindenhol")),
        ("L", t("Lyrics", "Dalszöveg")),
        ("F", t("Full screen", "Teljes képernyő")),
        ("M", t("Mute", "Némítás")),
    ];
    for (k, what) in keys {
        let r = line(ui, 30.0);
        text(ui, pos2(r.left() + 4.0, r.center().y), Align2::LEFT_CENTER, k, bold(13.5), TEXT, 100.0);
        text(ui, pos2(r.left() + 110.0, r.center().y), Align2::LEFT_CENTER, what, body(13.5), SOFT, 400.0);
    }
    head(ui, "Nightjar");
    let r = line(ui, 60.0);
    text(ui, pos2(r.left() + 4.0, r.top() + 8.0), Align2::LEFT_CENTER, &t(format!("Version {}. Free and open source, MIT license.", env!("CARGO_PKG_VERSION")), format!("{} verzió. Ingyenes és nyílt forráskódú, MIT licenc.", env!("CARGO_PKG_VERSION"))), body(13.5), SOFT, r.width());
    if pill(ui, pos2(r.left() + 4.0, r.top() + 24.0), t("Source code", "Forráskód"), None, 34.0).clicked() {
        open("https://github.com/coldxyz1/nightjar");
    }
}

fn folders(app: &mut App, ui: &mut Ui) {
    head(ui, t("Music folders", "Zenemappák"));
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
    if pill(ui, r.min + vec2(4.0, 6.0), add, None, 34.0).clicked()
        && let Some(f) = crate::pick::folder()
        && !app.settings.folders.contains(&f)
    {
        app.settings.folders.push(f);
        app.save();
        app.scan();
    }
    if !list.is_empty() {
        let w = text_width(ui, add, bold(13.0)) + 38.0;
        if pill(ui, r.min + vec2(4.0 + w, 6.0), t("Look for new songs", "Új számok keresése"), None, 34.0).clicked() {
            app.scan();
        }
    }
    if let Some(n) = app.scanning {
        text(ui, pos2(r.right() - 4.0, r.top() + 23.0), Align2::RIGHT_CENTER, &t(format!("{n} songs so far"), format!("eddig {n} szám")), body(13.0), SOFT, 200.0);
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
    ui.painter().rect_filled(r, 12, white(0.075));
    let inner = Rect::from_min_max(pos2(r.left() + 14.0, r.center().y - 9.0), pos2(r.right() - 14.0, r.center().y + 10.0));
    let res = child(ui, inner, name, |ui| {
        ui.add(egui::TextEdit::singleline(value).password(secret).frame(egui::Frame::NONE).margin(0.0).desired_width(inner.width()).font(body(13.5)).hint_text(egui::RichText::new(hint).color(FAINT)))
    });
    if res.has_focus() {
        ui.painter().rect_stroke(r, 12, egui::Stroke::new(1.5f32, white(0.35)), egui::StrokeKind::Inside);
    }
    res.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

/// Everything goes through Spotify's own pages and its own player, so it takes a few steps, once.
fn spotify(app: &mut App, ui: &mut Ui) {
    head(ui, "Spotify Premium");
    let accent = app.mood.accent.c32();
    let intro = line(ui, 46.0);
    paragraph(ui, intro.min + vec2(4.0, 0.0), t("Set up once, in about five minutes. Songs play through Soloist, Spotify’s own player, so your account has to be Premium.", "Egyszer kell beállítani, nagyjából öt perc. A számok a Soloiston, a Spotify saját lejátszóján szólnak, ezért Premium fiók kell hozzá."), body(13.5), SOFT, intro.width() - 10.0);
    let gap = |ui: &mut Ui| ui.add_space(8.0);

    // 1: the library.
    let on = app.spotify.client.is_some();
    let r = line(ui, if on { 72.0 } else { 194.0 });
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
            "In Spotify’s dashboard choose “Create app”. Any name will do. Paste the address below as its Redirect URI, tick “Web API”, and save. Then copy the Client ID here.",
            "A Spotify felületén válaszd a „Create app” gombot. A név bármi lehet. Másold be az alábbi címet Redirect URI-nak, pipáld be a „Web API”-t, és mentsd el. Aztán másold ide a Client ID-t.",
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
        let f = Rect::from_min_size(pos2(x, y + 44.0), vec2(320.0, 36.0));
        let mut id = app.settings.client_id.clone();
        let enter = field(ui, f, "client id", &mut id, "Client ID", false);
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
    let r = line(ui, 112.0);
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
    let r = line(ui, if key { 72.0 } else { 162.0 });
    if key {
        step(ui, r, 3, true, [t("The player’s key", "A lejátszó kulcsa"), t("Saved by Soloist on this computer", "A Soloist elmentette ezen a gépen")], accent, 110.0);
        let label = t("Change", "Csere");
        let w = text_width(ui, label, bold(13.0)) + 31.0;
        if pill(ui, pos2(r.right() - w - 18.0, r.top() + 19.0), label, None, 34.0).clicked() {
            app.spotify.has_key = false;
        }
    } else {
        let y = step(ui, r, 3, false, [t("The player’s key", "A lejátszó kulcsa"), t("On the same dashboard, open “Soloist API Key” and create one. It’s like a password: Nightjar hands it to Soloist and doesn’t keep it.", "Ugyanazon a felületen nyisd meg a „Soloist API Key” oldalt, és hozz létre egyet. Olyan, mint egy jelszó: a Nightjar átadja a Soloistnak, és nem tárolja.")], accent, 0.0) + 12.0;
        let x = r.left() + 62.0;
        let f = Rect::from_min_size(pos2(x, y), vec2(320.0, 36.0));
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
    let r = line(ui, if paired { 72.0 } else { 112.0 });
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
        None if has && key && !app.demo => {
            if pill(ui, pos2(r.right() - 110.0, r.top() + 14.0), t("Start", "Indítás"), Some(accent), 32.0).clicked() {
                app.player.start_soloist();
            }
        }
        _ => {}
    }
}
