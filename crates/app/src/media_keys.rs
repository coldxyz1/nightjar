//! The media keys, and the song in Windows' own volume and lock screens.

use nj_core::{Art, Track};
use souvlaki::{MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig};
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub enum Key {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
}

pub struct MediaKeys {
    controls: MediaControls,
    pressed: mpsc::Receiver<Key>,
    told: (bool, Instant),
}

impl MediaKeys {
    pub fn new(window: &winit::window::Window, ctx: egui::Context) -> Option<Self> {
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let RawWindowHandle::Win32(h) = window.window_handle().ok()?.as_raw() else { return None };
        let mut controls = MediaControls::new(PlatformConfig { dbus_name: "nightjar", display_name: "Nightjar", hwnd: Some(h.hwnd.get() as _) }).ok()?;
        let (tx, pressed) = mpsc::channel();
        controls
            .attach(move |e| {
                let k = match e {
                    MediaControlEvent::Play => Key::Play,
                    MediaControlEvent::Pause | MediaControlEvent::Stop => Key::Pause,
                    MediaControlEvent::Toggle => Key::Toggle,
                    MediaControlEvent::Next => Key::Next,
                    MediaControlEvent::Previous => Key::Previous,
                    _ => return,
                };
                let _ = tx.send(k);
                ctx.request_repaint();
            })
            .ok()?;
        Some(Self { controls, pressed, told: (false, Instant::now()) })
    }

    pub fn poll(&mut self) -> Vec<Key> {
        self.pressed.try_iter().collect()
    }

    pub fn song(&mut self, t: &Track, station: Option<&str>) {
        let cover = match &t.art {
            Some(Art::Url(u)) if u.starts_with("https://") => Some(u.as_str()),
            _ => None,
        };
        let _ = self.controls.set_metadata(MediaMetadata {
            title: Some(station.unwrap_or(&t.title)),
            artist: Some(if station.is_some() { &t.title } else { &t.artist }),
            album: Some(&t.album),
            cover_url: cover,
            duration: (t.duration_ms > 0).then(|| Duration::from_millis(t.duration_ms)),
        });
        self.told.1 = Instant::now() - Duration::from_secs(60);
    }

    pub fn state(&mut self, playing: bool, ms: u64) {
        if self.told.0 == playing && self.told.1.elapsed() < Duration::from_secs(5) {
            return;
        }
        self.told = (playing, Instant::now());
        let progress = Some(MediaPosition(Duration::from_millis(ms)));
        let _ = self.controls.set_playback(if playing { MediaPlayback::Playing { progress } } else { MediaPlayback::Paused { progress } });
    }
}
