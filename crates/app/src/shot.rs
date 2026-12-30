//! `--shot <page> <file.png> <width>x<height>x<scale>`: draws a page of the demo into a picture,
//! without a window. `--shot icon <file.png>` draws the app's mark.

use crate::app::{App, Page, Popup};
use crate::shell::Painter;
use egui::{Rect, vec2};

pub fn take(page: &str, file: &str, size: &str) {
    if page == "icon" {
        image::save_buffer(file, &crate::logo::draw(256), 256, 256, image::ExtendedColorType::Rgba8).expect("the icon is saved");
        return;
    }
    let mut n = size.split('x').map(|p| p.parse::<f32>().unwrap_or(1.0));
    let (w, h, scale) = (n.next().unwrap_or(1400.0), n.next().unwrap_or(900.0), n.next().unwrap_or(1.0));
    let ctx = egui::Context::default();
    let mut app = App::new(&ctx, true);
    let (page, more) = page.split_once(':').unwrap_or((page, ""));
    match page {
        "liked" => app.go(Page::Liked),
        "files" => app.go(Page::Files),
        "lyrics" => app.go(Page::Lyrics),
        "queue" => app.go(Page::Queue),
        "settings" => {
            app.go(Page::Settings);
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("settings tab"), more.parse::<usize>().unwrap_or(0)));
        }
        "look" => {
            app.settings.player = more.parse().unwrap_or(0);
            app.go(Page::Lyrics);
        }
        "theme" => app.settings.theme.hue = more.parse().ok(),
        "open" => app.go(Page::Open(crate::demo::playlists().remove(more.parse().unwrap_or(0)))),
        "search" => {
            app.search.text = more.into();
            app.search.asked = more.into();
            app.go(Page::Search);
        }
        "stage" => {
            app.settings.scene = more.parse().unwrap_or(0);
            app.stage = true;
        }
        "updated" => {
            app.go(Page::Settings);
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("settings tab"), 5usize));
            app.updates.state = crate::update::State::Ready("1.0.1".into());
        }
        "year" => app.go(Page::Year(2026)),
        "mini" => app.mini = true,
        "eq" => {
            app.popup = Some(Popup::Equalizer);
            app.settings.eq_on = true;
            app.settings.eq = [4.5, 3.5, 2.0, 0.0, -1.0, -0.5, 1.5, 3.0, 4.0, 4.0];
        }
        "sleep" => app.popup = Some(Popup::Sleep),
        "find" => {
            app.popup = Some(Popup::Find);
            app.find = more.into();
        }
        "song" => {
            let i: usize = more.parse().unwrap_or(3);
            app.play(crate::demo::tracks(nj_core::Source::Spotify), i, None);
            app.player.seek(app.player.now().duration_ms * (i as u64 * 7 % 10) / 10);
        }
        "first" => {
            app.player.queue.clear();
            app.player = crate::player::Player::new(crate::store::Dirs::find(), std::sync::Arc::new(|| {}));
            app.spotify = Default::default();
            app.files.clear();
            app.settings.recent.clear();
        }
        "hu" => {
            crate::lang::set_hungarian(true);
            app.go(Page::Settings);
        }
        _ => {}
    }
    let pixels = [(w * scale) as usize, (h * scale) as usize];
    let mut buffer = vec![0u32; pixels[0] * pixels[1]];
    let mut painter = Painter::new();
    let hover = std::env::var("HOVER").ok().and_then(|v| v.split_once(',').map(|(a, b)| egui::pos2(a.parse().unwrap(), b.parse().unwrap())));
    let mut spent = std::time::Duration::ZERO;
    let frames = 30;
    for i in 0..frames {
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(w, h))),
            time: Some(i as f64 * 0.05),
            ..Default::default()
        };
        input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point = Some(scale);
        if let Some(p) = hover {
            input.events.push(egui::Event::PointerMoved(p));
        }
        let start = std::time::Instant::now();
        let out = ctx.run_ui(input, |ui| crate::shell::App::ui(&mut app, ui));
        let laid_out = start.elapsed();
        let dirty = painter.paint(&mut buffer, pixels, &app.backdrop, out, &ctx);
        spent += start.elapsed();
        if std::env::var_os("TIMES").is_some() {
            println!("frame {i}: {:.2} ms ({:.2} to lay out), {} areas, {:.0}%", start.elapsed().as_secs_f64() * 1e3, laid_out.as_secs_f64() * 1e3, dirty.len(), dirty.iter().map(|r| r.area()).sum::<f32>() / buffer.len() as f32 * 100.0);
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    println!("{:.1} ms a frame", spent.as_secs_f64() * 1e3 / frames as f64);
    let rgb: Vec<u8> = buffer.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect();
    image::save_buffer(file, &rgb, pixels[0] as u32, pixels[1] as u32, image::ExtendedColorType::Rgb8).expect("the picture is saved");
}
