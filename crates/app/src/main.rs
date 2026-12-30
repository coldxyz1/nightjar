#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod backdrop;
mod clock;
mod color;
mod covers;
mod demo;
mod history;
mod icons;
mod jobs;
mod lang;
mod logo;
#[cfg(windows)]
mod media_keys;
mod pick;
mod pictures;
mod player;
mod shell;
mod shot;
mod store;
mod theme;
mod ui;
mod update;

use app::App;
use egui::vec2;

impl shell::App for App {
    fn ui(&mut self, ui: &mut egui::Ui) {
        self.update();
        ui::draw(self, ui);
    }
    fn background(&mut self) {
        self.update();
    }
    fn backdrop(&mut self) -> &backdrop::Backdrop {
        &self.backdrop
    }
    fn asks(&mut self) -> Vec<shell::Ask> {
        self.take_asks()
    }
    fn window_created(&mut self, _window: &winit::window::Window) {
        #[cfg(windows)]
        if !self.demo {
            self.connect_media_keys(_window);
        }
    }
    fn hidden(&mut self, hidden: bool) {
        if hidden {
            self.covers.shrink();
        }
    }
    fn closing(&mut self) {
        self.save_now();
        self.player.stop_soloist();
    }
}

fn main() {
    update::remember_program();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |a: &str| args.iter().any(|x| x == a);
    if has("--version") {
        println!("Nightjar {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if let Some(i) = args.iter().position(|a| a == "--shot") {
        let get = |n: usize, d: &str| args.get(i + n).cloned().unwrap_or(d.into());
        return shot::take(&get(1, "home"), &get(2, "shot.png"), &get(3, "1400x900x1"));
    }
    if has("--update") {
        return update::now();
    }
    let demo = has("--demo");
    if let Err(e) = shell::run(vec2(1320.0, 840.0), has("--stats"), |ctx, _| App::new(ctx, demo)) {
        eprintln!("Nightjar couldn't start: {e}");
        std::process::exit(1);
    }
    update::restart_if_asked();
}
