//! What's remembered between runs, in one small file.

use nj_core::{Source, Track};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub folders: Vec<PathBuf>,
    pub volume: f32,
    pub eq_on: bool,
    pub eq: [f32; 10],
    pub crossfade: f32,
    pub hungarian: Option<bool>,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub client_id: String,
    /// The full-screen scene, and the look of the now-playing page.
    pub scene: usize,
    pub player: usize,
    pub lyric_style: usize,
    pub theme: Theme,
    pub sidebar: bool,
    pub liked: Vec<Track>,
    /// Liked songs and stations that wait while Spotify is connected.
    pub aside: Vec<Track>,
    pub recent: Vec<Track>,
    pub country: Option<String>,
    pub auto_update: bool,
    /// The version that ran last.
    pub version: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

/// Where the colours come from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Theme {
    /// A hue in degrees for people who want the same colours for every song. `None`: from the cover.
    pub hue: Option<f32>,
    /// Flat, solid panels instead of glass.
    pub plain: bool,
    /// No drifting lights and no gliding: things change at once.
    pub still: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            folders: Vec::new(),
            volume: 0.7,
            eq_on: false,
            eq: [0.0; 10],
            crossfade: 0.0,
            hungarian: None,
            shuffle: false,
            repeat: Repeat::Off,
            client_id: String::new(),
            scene: 0,
            player: 0,
            lyric_style: 0,
            theme: Theme::default(),
            sidebar: true,
            liked: Vec::new(),
            aside: Vec::new(),
            recent: Vec::new(),
            country: None,
            auto_update: true,
            version: String::new(),
        }
    }
}

pub struct Dirs {
    pub data: PathBuf,
    pub cache: PathBuf,
}

impl Dirs {
    pub fn find() -> Self {
        let base = |win: &str, xdg: &str, home: &str| {
            let dir = if cfg!(windows) { std::env::var_os(win).map(PathBuf::from) } else { std::env::var_os(xdg).map(PathBuf::from) };
            dir.or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(home))).unwrap_or_else(std::env::temp_dir).join("Nightjar")
        };
        let data = base("APPDATA", "XDG_CONFIG_HOME", ".config");
        let cache = base("LOCALAPPDATA", "XDG_CACHE_HOME", ".cache");
        let _ = std::fs::create_dir_all(&data);
        let _ = std::fs::create_dir_all(&cache);
        Self { data, cache }
    }

    pub fn settings(&self) -> PathBuf {
        self.data.join("settings.json")
    }
    pub fn history(&self) -> PathBuf {
        self.data.join("listening.json")
    }
    pub fn songs(&self) -> PathBuf {
        self.cache.join("songs.json")
    }
    pub fn sign_in(&self) -> PathBuf {
        self.data.join("spotify.bin")
    }
    pub fn soloist(&self) -> PathBuf {
        self.cache.join("soloist")
    }
    pub fn soloist_data(&self) -> PathBuf {
        self.data.join("soloist")
    }
    pub fn soloist_exe(&self) -> Option<PathBuf> {
        nj_sources::soloist::installed(&self.soloist())
    }
    /// Left behind after a key was saved. The key itself is Soloist's to keep.
    pub fn soloist_key_mark(&self) -> PathBuf {
        self.data.join("soloist-key-saved")
    }
}

impl Settings {
    /// Spotify doesn't let other services play next to it, so theirs go aside while it's connected.
    pub fn set_aside(&mut self, spotify: bool) {
        if spotify {
            let (keep, aside) = std::mem::take(&mut self.liked).into_iter().partition(|t| !t.source.is_other_service());
            self.liked = keep;
            self.aside.splice(0..0, aside);
            self.recent.retain(|t| !t.source.is_other_service());
        } else {
            self.liked.append(&mut self.aside);
            // Nothing from Spotify stays behind once it's disconnected.
            self.recent.retain(|t| t.source != Source::Spotify);
        }
    }

    pub fn load(path: &Path) -> Self {
        let Ok(text) = std::fs::read(path) else { return Self::default() };
        serde_json::from_slice(&text).unwrap_or_else(|_| {
            // Keep the unreadable file for a look, and start fresh.
            let _ = std::fs::rename(path, path.with_extension("broken.json"));
            Self::default()
        })
    }

    pub fn save(&self, path: &Path) {
        let Ok(text) = serde_json::to_vec(self) else { return };
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_services_step_aside_for_spotify_and_come_back() {
        let song = |id: &str, source| Track { id: id.into(), source, title: id.into(), artist: String::new(), album: String::new(), duration_ms: 1, art: None, media: String::new(), track_no: 0, explicit: false };
        let ids = |l: &[Track]| l.iter().map(|t| t.id.clone()).collect::<Vec<_>>();
        let liked = vec![song("file", Source::Local), song("audius", Source::Audius), song("radio", Source::Radio)];
        let mut s = Settings { recent: liked.clone(), liked, ..Settings::default() };
        s.set_aside(true);
        assert_eq!(ids(&s.liked), ["file"]);
        assert_eq!(ids(&s.recent), ["file"]);
        // Starting again with Spotify connected changes nothing.
        s.set_aside(true);
        assert_eq!(ids(&s.aside), ["audius", "radio"]);
        s.set_aside(false);
        assert_eq!(ids(&s.liked), ["file", "audius", "radio"]);
        assert!(s.aside.is_empty());
    }
}
