//! What the app knows, and what happens when something is pressed or arrives.

use crate::backdrop::{Backdrop, Look};
use crate::color::Mood;
use crate::covers::Covers;
use crate::history::{History, Summary};
use crate::jobs::Jobs;
use crate::lang::t;
use crate::player::{Notice, Player};
use crate::shell::Ask;
use crate::store::{Dirs, Repeat, Settings};
use crate::theme::Fonts;
use crate::update::{State, Updates};
use nj_core::*;
use nj_sources as src;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default)]
pub enum Load<T> {
    #[default]
    Empty,
    Loading,
    Ready(T),
    Failed(String),
}

impl<T> Load<T> {
    pub fn ready(&self) -> Option<&T> {
        if let Load::Ready(v) = self { Some(v) } else { None }
    }
    fn take(r: src::Result<T>) -> Self {
        match r {
            Ok(v) => Load::Ready(v),
            Err(e) => Load::Failed(e.0),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    Home,
    Liked,
    Files,
    Audius,
    Radio,
    Queue,
    Lyrics,
    Settings,
    /// The listening summary of a year.
    Year(u16),
    Open(Collection),
    Search,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Popup {
    Equalizer,
    Sleep,
    Find,
}

pub enum Msg {
    Scanned(Vec<Track>),
    Scanning(usize),
    Audius(src::Result<Vec<Track>>),
    Radio(src::Result<Vec<Track>>),
    FoundAudius(String, src::Result<Vec<Track>>),
    FoundRadio(String, src::Result<Vec<Track>>),
    FoundSpotify(String, src::Result<src::spotify::Found>),
    SignedIn(src::Result<src::spotify::Client>),
    Name(String),
    Playlists(src::Result<Vec<Collection>>),
    Albums(src::Result<Vec<Collection>>),
    Liked(u32, src::Result<(Vec<Track>, u32)>),
    Recent(src::Result<Vec<Track>>),
    Top(src::Result<Vec<Track>>),
    Tracks(String, src::Result<Vec<Track>>),
    ArtistAlbums(String, src::Result<Vec<Collection>>),
    IsLiked(String, bool),
    LikeFailed(String, bool, String),
    Lyrics(String, src::Result<Option<Lyrics>>),
    Waveform(String, Option<Vec<u8>>),
    SoloistBytes(u64, Option<u64>),
    SoloistReady(src::Result<PathBuf>),
    KeySaved(src::Result<()>),
    Release(src::Result<Option<src::update::Release>>),
    UpdateBytes(u64),
    Updated(src::Result<String>),
}

#[derive(Default)]
pub struct Spotify {
    pub client: Option<Arc<src::spotify::Client>>,
    pub name: String,
    pub signing_in: Option<Arc<AtomicBool>>,
    pub playlists: Load<Vec<Collection>>,
    pub albums: Load<Vec<Collection>>,
    pub liked: Vec<Track>,
    pub liked_total: Option<u32>,
    pub liked_loading: bool,
    pub liked_error: Option<String>,
    pub recent: Load<Vec<Track>>,
    pub top: Load<Vec<Track>>,
    /// Songs we know are liked or not.
    pub hearts: std::collections::HashMap<String, bool>,
    pub download: Option<(u64, Option<u64>)>,
    pub has_player: bool,
    pub has_key: bool,
    pub key_field: String,
}

#[derive(Default)]
pub struct Search {
    pub text: String,
    pub asked: String,
    pub typed: Option<Instant>,
    pub audius: Load<Vec<Track>>,
    pub radio: Load<Vec<Track>>,
    pub spotify: Load<src::spotify::Found>,
}

pub struct Toast {
    pub text: String,
    pub since: Instant,
    pub bad: bool,
}

pub struct App {
    pub ctx: egui::Context,
    pub player: Player,
    pub covers: Covers,
    pub fonts: Fonts,
    pub settings: Settings,
    pub dirs: Dirs,
    pub jobs: Jobs,
    tx: mpsc::Sender<Msg>,
    rx: mpsc::Receiver<Msg>,

    pub page: Page,
    pub back: Vec<Page>,
    pub forward: Vec<Page>,
    pub popup: Option<Popup>,
    pub find: String,
    pub find_at: usize,
    pub stage: bool,
    pub mini: bool,
    pub focus_search: bool,

    pub files: Vec<Track>,
    pub scanning: Option<usize>,
    pub audius: Load<Vec<Track>>,
    pub radio: Load<Vec<Track>>,
    pub spotify: Spotify,
    pub search: Search,
    pub filter: String,
    pub tracks: Load<Vec<Track>>,
    pub artist_albums: Load<Vec<Collection>>,
    pub lyrics: Load<Option<Arc<Lyrics>>>,
    pub waveform: Option<Vec<u8>>,
    pub history: History,
    /// The summary that `Page::Year` shows.
    pub year: Summary,
    /// When listening time was last added up, and where the song was.
    heard: (Instant, u64),

    pub mood: Mood,
    mood_from: Mood,
    mood_to: Mood,
    mood_since: Instant,
    pub backdrop: Backdrop,
    pub drift: f32,

    pub sleep_at: Option<Instant>,
    /// Sleep once this song is over.
    pub sleep_after: Option<String>,
    pub toasts: Vec<Toast>,
    pub updates: Updates,
    asks: Vec<Ask>,
    save_at: Option<Instant>,
    pub demo: bool,
    current: String,
    #[cfg(windows)]
    media_keys: Option<crate::media_keys::MediaKeys>,
}

pub fn liked_locally(s: &Settings, id: &str) -> bool {
    s.liked.iter().any(|t| t.id == id)
}

impl App {
    pub fn new(ctx: &egui::Context, demo: bool) -> Self {
        let dirs = Dirs::find();
        let mut settings = if demo { Settings::default() } else { Settings::load(&dirs.settings()) };
        crate::lang::set_hungarian(settings.hungarian.unwrap_or_else(crate::lang::system_is_hungarian) && !demo);
        settings.volume = settings.volume.clamp(0.0, 1.0);
        let fonts = Fonts::default();
        fonts.install(ctx);
        crate::theme::style(ctx);
        let c = ctx.clone();
        let mut player = Player::new(Dirs::find(), Arc::new(move || c.request_repaint()));
        player.volume = settings.volume;
        player.shuffle = settings.shuffle;
        player.repeat = settings.repeat;
        player.send_volume();
        player.set_eq(settings.eq_on, settings.eq);
        player.set_crossfade(settings.crossfade);
        let (tx, rx) = mpsc::channel();
        let covers = Covers::new(dirs.cache.join("covers"));
        let dusk = Mood::dusk();
        let history = if demo { History::demo(&crate::demo::tracks(Source::Spotify), 2026) } else { History::load(dirs.history()) };
        let mut app = Self {
            ctx: ctx.clone(),
            player,
            covers,
            fonts,
            dirs,
            jobs: Jobs::new("worker", 3, false),
            tx,
            rx,
            page: Page::Home,
            back: Vec::new(),
            forward: Vec::new(),
            popup: None,
            find: String::new(),
            find_at: 0,
            stage: false,
            mini: false,
            focus_search: false,
            files: Vec::new(),
            scanning: None,
            audius: Load::Empty,
            radio: Load::Empty,
            spotify: Spotify::default(),
            search: Search::default(),
            filter: String::new(),
            tracks: Load::Empty,
            artist_albums: Load::Empty,
            lyrics: Load::Empty,
            waveform: None,
            history,
            year: Summary::default(),
            heard: (Instant::now(), 0),
            mood: dusk,
            mood_from: dusk,
            mood_to: dusk,
            mood_since: Instant::now(),
            backdrop: Backdrop::new(),
            drift: 0.0,
            sleep_at: None,
            sleep_after: None,
            toasts: Vec::new(),
            updates: Updates::default(),
            asks: Vec::new(),
            save_at: None,
            demo,
            current: String::new(),
            settings,
            #[cfg(windows)]
            media_keys: None,
        };
        if demo {
            app.fill_demo();
        } else {
            app.start_up();
        }
        app
    }

    fn start_up(&mut self) {
        self.spotify.has_player = self.dirs.soloist_exe().is_some();
        self.spotify.has_key = self.dirs.soloist_key_mark().is_file();
        self.files = src::library::load_cached(&self.dirs.songs());
        let fresh = !self.dirs.settings().is_file();
        self.greet_version(fresh);
        let first = self.settings.folders.is_empty() && fresh;
        if first
            && let Some(music) = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(|h| PathBuf::from(h).join("Music"))
            && music.is_dir()
        {
            self.settings.folders.push(music);
            self.save();
        }
        self.scan();
        if let Some(c) = src::spotify::Client::restore(self.dirs.sign_in()) {
            self.spotify.client = Some(Arc::new(c));
            self.settle_services();
            self.load_spotify();
        } else {
            self.settle_services();
            self.load_audius();
        }
    }

    fn fill_demo(&mut self) {
        use crate::demo;
        self.spotify.name = "Vera".into();
        self.spotify.has_player = true;
        self.spotify.has_key = true;
        self.spotify.playlists = Load::Ready(demo::playlists());
        self.spotify.albums = Load::Ready(demo::albums());
        self.spotify.liked = demo::tracks(Source::Spotify);
        self.spotify.liked_total = Some(self.spotify.liked.len() as u32);
        let mut recent = demo::tracks(Source::Spotify);
        recent.rotate_left(3);
        self.spotify.recent = Load::Ready(recent);
        self.files = demo::tracks(Source::Local);
        self.audius = Load::Ready(demo::tracks(Source::Audius));
        self.player.demo = Some((false, Instant::now(), 0));
        self.player.volume = 0.6;
        self.player.play_list(demo::tracks(Source::Spotify), 0, Some("demo-list:0".into()));
        self.player.seek(47_500);
        self.waveform = Some((0..240).map(|i| {
            let x = i as f32;
            let shape = 0.45 + 0.3 * (x / 240.0 * 9.0).sin().abs() + 0.15 * (x * 0.31).sin();
            let fine = 0.62 + 0.38 * ((x * 12.9898).sin() * 43758.547).fract().abs();
            let ends = (x / 14.0).min((240.0 - x) / 20.0).clamp(0.12, 1.0);
            (shape * fine * ends * 255.0).clamp(8.0, 255.0) as u8
        }).collect());
        self.lyrics = Load::Ready(Some(Arc::new(src::lyrics::parse_lrc(demo::WORDS, 224_000))));
        self.current = "demo:0".into();
        self.refresh_mood();
    }

    /// Runs something that waits on a worker, and brings the answer back.
    pub fn work(&self, job: impl FnOnce() -> Msg + Send + 'static) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        self.jobs.run(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
    }

    pub fn sender(&self) -> mpsc::Sender<Msg> {
        self.tx.clone()
    }

    pub fn save(&mut self) {
        if !self.demo && self.save_at.is_none() {
            self.save_at = Some(Instant::now() + Duration::from_secs(2));
            self.ctx.request_repaint_after(Duration::from_millis(2050));
        }
    }

    pub fn save_now(&mut self) {
        self.save_at = None;
        if self.demo {
            return;
        }
        self.history.save();
        self.settings.volume = self.player.volume;
        self.settings.shuffle = self.player.shuffle;
        self.settings.repeat = self.player.repeat;
        self.settings.save(&self.dirs.settings());
    }

    pub fn ask(&mut self, a: Ask) {
        self.asks.push(a);
    }
    pub fn take_asks(&mut self) -> Vec<Ask> {
        std::mem::take(&mut self.asks)
    }

    pub fn say(&mut self, text: impl Into<String>, bad: bool) {
        let text = text.into();
        self.toasts.retain(|t| t.text != text);
        if self.toasts.len() > 2 {
            self.toasts.remove(0);
        }
        self.toasts.push(Toast { text, since: Instant::now(), bad });
    }

    pub fn go(&mut self, page: Page) {
        if self.page == page {
            return;
        }
        let old = std::mem::replace(&mut self.page, page);
        self.back.push(old);
        if self.back.len() > 40 {
            self.back.remove(0);
        }
        self.forward.clear();
        self.arrive();
    }

    pub fn go_back(&mut self) {
        if let Some(p) = self.back.pop() {
            let old = std::mem::replace(&mut self.page, p);
            self.forward.push(old);
            self.arrive();
        }
    }

    pub fn go_forward(&mut self) {
        if let Some(p) = self.forward.pop() {
            let old = std::mem::replace(&mut self.page, p);
            self.back.push(old);
            self.arrive();
        }
    }

    fn arrive(&mut self) {
        self.filter.clear();
        match self.page.clone() {
            Page::Radio if !matches!(self.radio, Load::Ready(_) | Load::Loading) => self.load_radio(),
            Page::Audius if !matches!(self.audius, Load::Ready(_) | Load::Loading) => self.load_audius(),
            Page::Open(c) => self.load_collection(&c),
            Page::Year(y) => self.year = self.history.summary(y),
            _ => {}
        }
    }

    pub fn scan(&mut self) {
        if self.demo || self.scanning.is_some() {
            return;
        }
        self.scanning = Some(0);
        let (folders, cache, tx, ctx) = (self.settings.folders.clone(), self.dirs.songs(), self.tx.clone(), self.ctx.clone());
        self.work(move || {
            let last = std::cell::Cell::new(Instant::now());
            Msg::Scanned(src::library::scan(&folders, &cache, &|n| {
                if last.get().elapsed() > Duration::from_millis(200) {
                    last.set(Instant::now());
                    let _ = tx.send(Msg::Scanning(n));
                    ctx.request_repaint();
                }
            }))
        });
    }

    pub fn load_audius(&mut self) {
        self.audius = Load::Loading;
        self.work(|| Msg::Audius(src::audius::trending()));
    }

    pub fn load_radio(&mut self) {
        self.radio = Load::Loading;
        let country = self.settings.country.clone().or_else(|| (self.settings.hungarian.unwrap_or_else(crate::lang::system_is_hungarian)).then(|| "HU".into()));
        self.work(move || Msg::Radio(src::radio::popular(country.as_deref())));
    }

    pub fn load_spotify(&mut self) {
        let Some(c) = self.spotify.client.clone() else { return };
        self.spotify.playlists = Load::Loading;
        self.spotify.recent = Load::Loading;
        let a = c.clone();
        self.work(move || Msg::Playlists(a.playlists()));
        let a = c.clone();
        self.work(move || Msg::Recent(a.recent()));
        let a = c.clone();
        self.work(move || Msg::Name(a.name().unwrap_or_default()));
        let a = c.clone();
        self.work(move || Msg::Albums(a.albums()));
        self.work(move || Msg::Top(c.top_tracks()));
        self.spotify.liked.clear();
        self.spotify.liked_total = None;
        self.more_liked();
    }

    /// Loads the next page of liked songs.
    pub fn more_liked(&mut self) {
        let Some(c) = self.spotify.client.clone() else { return };
        let have = self.spotify.liked.len() as u32;
        if self.spotify.liked_loading || self.spotify.liked_total.is_some_and(|t| have >= t) {
            return;
        }
        self.spotify.liked_loading = true;
        self.spotify.liked_error = None;
        self.work(move || Msg::Liked(have, c.liked(have)));
    }

    pub fn sign_in(&mut self) {
        let id = self.settings.client_id.trim().to_owned();
        let cancel = Arc::new(AtomicBool::new(false));
        self.spotify.signing_in = Some(cancel.clone());
        self.save();
        let store = self.dirs.sign_in();
        // Not a worker: it waits for the person, for up to minutes.
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let r = src::spotify::Client::login(&id, store, &|url| open(url), &cancel);
            let _ = tx.send(Msg::SignedIn(r));
            ctx.request_repaint();
        });
    }

    pub fn cancel_sign_in(&mut self) {
        if let Some(c) = self.spotify.signing_in.take() {
            c.store(true, Ordering::Relaxed);
        }
    }

    pub fn sign_out(&mut self) {
        if let Some(c) = self.spotify.client.take() {
            // It may have to wait for a request that's under way.
            std::thread::spawn(move || c.logout());
        }
        let (p, k) = (self.spotify.has_player, self.spotify.has_key);
        self.spotify = Spotify { has_player: p, has_key: k, ..Spotify::default() };
        if self.player.track().is_some_and(|t| t.source == Source::Spotify) {
            self.player.clear();
        }
        self.player.stop_soloist();
        self.settle_services();
        self.load_audius();
    }

    /// Spotify's rules don't let an app mix it with another streaming service. While it's connected
    /// there's Spotify and the person's own files; without it there's Audius and radio.
    pub fn others_on(&self) -> bool {
        self.spotify.client.is_none()
    }

    /// Whether lyrics can be looked up for a song at all.
    pub fn has_words(&self, t: &Track) -> bool {
        self.demo || matches!(t.source, Source::Local | Source::Audius)
    }

    fn settle_services(&mut self) {
        let spotify = !self.others_on();
        self.settings.set_aside(spotify);
        self.save();
        if spotify {
            let other = |p: &Page| matches!(p, Page::Audius | Page::Radio);
            self.back.retain(|p| !other(p));
            self.forward.retain(|p| !other(p));
            if other(&self.page) {
                self.page = Page::Home;
            }
            self.audius = Load::Empty;
            self.radio = Load::Empty;
            if self.player.queue.iter().any(|t| t.source.is_other_service()) {
                self.player.clear();
            }
        }
        self.search = Search { text: std::mem::take(&mut self.search.text), typed: Some(Instant::now()), ..Search::default() };
    }

    pub fn get_soloist(&mut self) {
        self.player.stop_soloist();
        self.spotify.download = Some((0, None));
        let (dir, tx, ctx) = (self.dirs.soloist(), self.tx.clone(), self.ctx.clone());
        self.work(move || {
            let last = std::cell::Cell::new(Instant::now());
            Msg::SoloistReady(src::soloist::install(&dir, &|n, of| {
                if last.get().elapsed() > Duration::from_millis(100) {
                    last.set(Instant::now());
                    let _ = tx.send(Msg::SoloistBytes(n, of));
                    ctx.request_repaint();
                }
            }))
        });
    }

    pub fn save_key(&mut self) {
        let Some(exe) = self.dirs.soloist_exe() else { return };
        self.player.stop_soloist();
        let key = std::mem::take(&mut self.spotify.key_field);
        let (data, mark) = (self.dirs.soloist_data(), self.dirs.soloist_key_mark());
        self.work(move || {
            let r = src::soloist::save_key(&exe, &data, key.trim());
            if r.is_ok() {
                let _ = std::fs::write(&mark, b"");
            }
            Msg::KeySaved(r)
        });
    }

    pub fn can_play_spotify(&self) -> bool {
        self.demo || self.spotify.has_player && self.spotify.has_key
    }

    pub fn play(&mut self, tracks: Vec<Track>, start: usize, from: Option<String>) {
        if tracks.get(start).is_some_and(|t| t.source == Source::Spotify) && !self.can_play_spotify() {
            self.say(t("Finish the Spotify setup first.", "Előbb fejezd be a Spotify beállítását."), true);
            return self.go(Page::Settings);
        }
        self.player.play_list(tracks, start, from);
        self.changed();
    }

    pub fn play_whole(&mut self, c: &Collection) {
        if !self.can_play_spotify() {
            self.say(t("Finish the Spotify setup first.", "Előbb fejezd be a Spotify beállítását."), true);
            return self.go(Page::Settings);
        }
        self.player.play_whole(c);
        self.changed();
    }

    /// Plays a playlist or an album that isn't open.
    pub fn play_collection(&mut self, c: &Collection) {
        if self.demo {
            let mut l = crate::demo::tracks(Source::Spotify);
            let n = c.title.len() % l.len();
            l.rotate_left(n);
            return self.play(l, 0, Some(c.id.clone()));
        }
        if c.source == Source::Spotify {
            // Spotify's player can play it as a whole at once. Opening it lists the songs.
            self.play_whole(c);
        } else {
            let l = self.album_songs(c);
            self.play(l, 0, Some(c.id.clone()));
        }
    }

    pub fn album_songs(&self, c: &Collection) -> Vec<Track> {
        let mut l: Vec<Track> = self.files.iter().filter(|t| local_album_id(t) == c.id).cloned().collect();
        l.sort_by_key(|t| t.track_no);
        l
    }

    fn load_collection(&mut self, c: &Collection) {
        self.artist_albums = Load::Empty;
        if self.demo {
            let mut l = crate::demo::tracks(Source::Spotify);
            if c.kind == CollectionKind::Album { l.retain(|t| t.album == c.title) } else { let n = c.title.len() % l.len(); l.rotate_left(n) }
            self.tracks = Load::Ready(l);
            return;
        }
        if c.source == Source::Local {
            self.tracks = Load::Ready(self.album_songs(c));
            return;
        }
        let Some(client) = self.spotify.client.clone() else { return };
        let id = c.id.clone();
        if c.kind == CollectionKind::Artist {
            self.tracks = Load::Empty;
            self.artist_albums = Load::Loading;
            self.work(move || {
                let r = client.artist_albums(&id);
                Msg::ArtistAlbums(id, r)
            });
        } else {
            self.tracks = Load::Loading;
            let c = c.clone();
            self.work(move || Msg::Tracks(id, client.tracks(&c)));
        }
    }

    pub fn is_liked(&self, t: &Track) -> bool {
        if t.source == Source::Spotify {
            return self.spotify.hearts.get(&t.id).copied().unwrap_or_else(|| self.spotify.liked.iter().any(|l| l.id == t.id));
        }
        liked_locally(&self.settings, &t.id)
    }

    pub fn toggle_like(&mut self, t: &Track) {
        let on = !self.is_liked(t);
        if t.source != Source::Spotify {
            if on { self.settings.liked.insert(0, t.clone()) } else { self.settings.liked.retain(|l| l.id != t.id) }
            return self.save();
        }
        self.spotify.hearts.insert(t.id.clone(), on);
        if on {
            self.spotify.liked.insert(0, t.clone());
        } else {
            self.spotify.liked.retain(|l| l.id != t.id);
        }
        if let Some(n) = &mut self.spotify.liked_total {
            *n = if on { *n + 1 } else { n.saturating_sub(1) };
        }
        let Some(c) = self.spotify.client.clone() else { return };
        let id = t.id.clone();
        self.work(move || match c.set_liked(&id, on) {
            Ok(()) => Msg::IsLiked(id, on),
            Err(e) => Msg::LikeFailed(id, !on, e.0),
        });
    }

    /// Asks every source for what was typed, once the typing pauses.
    pub fn search_when_ready(&mut self) {
        let text = self.search.text.trim().to_owned();
        if text == self.search.asked {
            return;
        }
        let Some(typed) = self.search.typed else { return };
        let wait = Duration::from_millis(380);
        if typed.elapsed() < wait {
            return self.ctx.request_repaint_after(wait - typed.elapsed());
        }
        self.search.typed = None;
        self.search.asked = text.clone();
        if text.chars().count() < 2 || self.demo {
            self.search.audius = Load::Empty;
            self.search.radio = Load::Empty;
            self.search.spotify = Load::Empty;
            return;
        }
        if let Some(c) = self.spotify.client.clone() {
            self.search.spotify = Load::Loading;
            self.work(move || Msg::FoundSpotify(text.clone(), c.search(&text)));
        } else {
            self.search.audius = Load::Loading;
            self.search.radio = Load::Loading;
            let q = text.clone();
            self.work(move || Msg::FoundAudius(q.clone(), src::audius::search(&q)));
            self.work(move || Msg::FoundRadio(text.clone(), src::radio::search(&text)));
        }
    }

    fn take(&mut self, m: Msg) {
        match m {
            Msg::Scanning(n) => self.scanning = Some(n),
            Msg::Scanned(l) => {
                self.scanning = None;
                self.files = l;
            }
            // Asked for before Spotify was connected.
            Msg::Audius(_) | Msg::Radio(_) | Msg::FoundAudius(..) | Msg::FoundRadio(..) if !self.others_on() => {}
            Msg::Audius(r) => self.audius = Load::take(r),
            Msg::Radio(r) => self.radio = Load::take(r),
            Msg::FoundAudius(q, r) if q == self.search.asked => self.search.audius = Load::take(r),
            Msg::FoundRadio(q, r) if q == self.search.asked => self.search.radio = Load::take(r),
            Msg::FoundSpotify(q, r) if q == self.search.asked => self.search.spotify = Load::take(r),
            Msg::FoundAudius(..) | Msg::FoundRadio(..) | Msg::FoundSpotify(..) => {}
            Msg::SignedIn(r) => {
                let cancelled = self.spotify.signing_in.take().is_none_or(|c| c.load(Ordering::Relaxed));
                match r {
                    Ok(c) => {
                        self.spotify.client = Some(Arc::new(c));
                        self.settle_services();
                        self.say(t("Spotify is connected.", "A Spotify csatlakoztatva."), false);
                        self.load_spotify();
                    }
                    Err(_) if cancelled => {}
                    Err(e) => self.say(e.0, true),
                }
            }
            Msg::Name(n) => self.spotify.name = n,
            Msg::Playlists(r) => {
                if let Err(e) = &r {
                    self.say(e.0.clone(), true);
                }
                self.spotify.playlists = Load::take(r);
            }
            Msg::Albums(r) => self.spotify.albums = Load::take(r),
            Msg::Recent(r) => self.spotify.recent = Load::take(r),
            Msg::Top(r) => self.spotify.top = Load::take(r),
            Msg::Liked(from, r) => {
                self.spotify.liked_loading = false;
                match r {
                    Ok((l, total)) if from as usize == self.spotify.liked.len() => {
                        // An empty page before the end would be asked for forever.
                        self.spotify.liked_total = Some(if l.is_empty() { from } else { total });
                        self.spotify.liked.extend(l);
                    }
                    Ok(_) => {}
                    Err(e) => {
                        self.spotify.liked_error = Some(e.0);
                        self.spotify.liked_total = Some(self.spotify.liked.len() as u32);
                    }
                }
            }
            Msg::Tracks(id, r) => {
                if matches!(&self.page, Page::Open(c) if c.id == id) {
                    self.tracks = Load::take(r);
                }
            }
            Msg::ArtistAlbums(id, r) => {
                if matches!(&self.page, Page::Open(c) if c.id == id) {
                    self.artist_albums = Load::take(r);
                }
            }
            Msg::IsLiked(id, on) => {
                self.spotify.hearts.insert(id, on);
            }
            Msg::LikeFailed(id, was, why) => {
                self.spotify.hearts.insert(id, was);
                self.say(why, true);
            }
            Msg::Lyrics(id, r) if id == self.current => self.lyrics = Load::take(r.map(|l| l.map(Arc::new))),
            Msg::Waveform(id, w) if id == self.current => self.waveform = w,
            Msg::Lyrics(..) | Msg::Waveform(..) => {}
            Msg::SoloistBytes(n, of) => self.spotify.download = Some((n, of)),
            Msg::SoloistReady(r) => {
                self.spotify.download = None;
                self.spotify.has_player = self.dirs.soloist_exe().is_some();
                if let Err(e) = r {
                    self.say(e.0, true);
                }
            }
            Msg::Release(r) => self.take_release(r),
            Msg::UpdateBytes(n) => {
                if let State::Getting(_, done) = &mut self.updates.state {
                    *done = n;
                }
            }
            Msg::Updated(r) => self.updated(r),
            Msg::KeySaved(r) => match r {
                Ok(()) => {
                    self.spotify.has_key = true;
                    self.player.start_soloist();
                    self.say(t("Key saved.", "A kulcs elmentve."), false);
                }
                Err(e) => self.say(e.0, true),
            },
        }
    }

    /// Another song is on: get its words, its shape and its colours.
    pub fn changed(&mut self) {
        let Some(track) = self.player.track().cloned() else { return };
        #[cfg(windows)]
        if let Some(k) = &mut self.media_keys {
            k.song(&track, self.player.station_title.as_deref());
        }
        let title = match &self.player.station_title {
            Some(s) => format!("{s} – {}", track.title),
            None if track.artist.is_empty() => track.title.clone(),
            None => format!("{} – {}", track.title, track.artist),
        };
        self.asks.push(Ask::Title(title));
        if track.id == self.current {
            return;
        }
        if self.sleep_after.as_ref().is_some_and(|s| *s != track.id) {
            self.sleep_after = None;
            self.player.pause();
        }
        self.current = track.id.clone();
        self.settings.recent.retain(|r| r.id != track.id);
        self.settings.recent.insert(0, track.clone());
        self.settings.recent.truncate(24);
        self.save();
        self.refresh_mood();
        if self.demo {
            return;
        }
        self.waveform = None;
        self.lyrics = Load::Ready(None);
        // Spotify's rules don't allow another service's lyrics next to its songs.
        if matches!(track.source, Source::Local | Source::Audius) && track.duration_ms > 0 {
            self.lyrics = Load::Loading;
            let (tr, dir) = (track.clone(), self.dirs.cache.join("lyrics"));
            self.work(move || Msg::Lyrics(tr.id.clone(), src::lyrics::find(&tr, &dir)));
        }
        if track.source == Source::Local {
            let (id, path) = (track.id.clone(), PathBuf::from(&track.media));
            self.work(move || Msg::Waveform(id, nj_engine::waveform(&path, 240)));
        }
        if let (Source::Spotify, Some(c), false) = (track.source, self.spotify.client.clone(), self.spotify.hearts.contains_key(&track.id)) {
            let id = track.id;
            self.work(move || {
                let on = c.is_liked(&id).unwrap_or(false);
                Msg::IsLiked(id, on)
            });
        }
    }

    fn refresh_mood(&mut self) {
        let own = self.settings.theme.hue;
        let target = match self.player.track().and_then(|t| t.art.clone()) {
            _ if own.is_some() => Mood::of_hue(own.unwrap_or_default()),
            Some(art) => {
                self.covers.get(&self.ctx.clone(), &art, 40.0);
                match self.covers.mood(&art) {
                    Some(m) => m,
                    None => return,
                }
            }
            None => Mood::dusk(),
        };
        if target != self.mood_to {
            self.mood_from = self.mood;
            self.mood_to = target;
            self.mood_since = Instant::now();
        }
    }

    /// Everything that isn't drawing. Runs before each frame.
    pub fn update(&mut self) {
        let ctx = self.ctx.clone();
        self.covers.begin(&ctx);
        while let Ok(m) = self.rx.try_recv() {
            self.take(m);
        }
        let notices = self.player.tick();
        for n in notices {
            match n {
                Notice::Changed => self.changed(),
                Notice::Problem(why) => self.say(why, true),
                Notice::PairingNeeded => {
                    self.say(t("Pick “Nightjar” in the Spotify app’s device list once.", "Válaszd ki egyszer a „Nightjar”-t a Spotify app eszközlistájában."), false);
                    self.go(Page::Settings);
                }
                Notice::Expired => {
                    self.say(t("Spotify’s player needs its regular update. Getting it now.", "A Spotify lejátszója frissítésre szorul. Letöltöm."), false);
                    self.get_soloist();
                }
            }
        }
        self.add_up();
        self.update_when_due();
        if let Some(d) = self.player.next_check() {
            ctx.request_repaint_after(d);
        }
        if let Some(at) = self.sleep_at {
            if at <= Instant::now() {
                self.sleep_at = None;
                self.player.pause();
            } else {
                ctx.request_repaint_after(at - Instant::now());
            }
        }
        if self.save_at.is_some_and(|s| s <= Instant::now()) {
            self.save_now();
        }
        self.refresh_mood();
        self.search_when_ready();
        let k = (self.mood_since.elapsed().as_secs_f32() / 0.9).min(1.0);
        if k < 1.0 || self.mood != self.mood_to {
            let e = 1.0 - (1.0 - k).powi(3);
            self.mood = if k >= 1.0 || self.demo { self.mood_to } else { self.mood_from.mix(self.mood_to, e) };
            if self.mood != self.mood_to {
                ctx.request_repaint();
            }
        }
        self.backdrop.set(Look { left: self.mood.left, right: self.mood.right, glow: if self.stage { 1.0 } else { 0.72 }, drift: self.drift });
        #[cfg(windows)]
        if let Some(k) = &mut self.media_keys {
            for what in k.poll() {
                use crate::media_keys::Key;
                match what {
                    Key::Toggle => self.player.toggle(),
                    Key::Play if !self.player.now().playing => self.player.toggle(),
                    Key::Pause => self.player.pause(),
                    Key::Next => self.player.next(),
                    Key::Previous => self.player.previous(),
                    Key::Play => {}
                }
                self.changed();
            }
        }
        #[cfg(windows)]
        {
            let now = self.player.now();
            if let Some(k) = &mut self.media_keys {
                k.state(now.playing, now.position_ms);
            }
        }
    }

    /// Notes how long the song has been heard since the last time. Runs every few seconds.
    fn add_up(&mut self) {
        if self.demo {
            return;
        }
        let now = self.player.now();
        let passed = self.heard.0.elapsed();
        if passed < Duration::from_secs(5) {
            return;
        }
        // Back at the start: it's playing again.
        if now.position_ms + 4000 < self.heard.1 && now.position_ms < 15_000 {
            self.history.restart();
        }
        self.heard = (Instant::now(), now.position_ms);
        // After a longer pause between frames, nobody knows how much of it was heard.
        // Spotify's rules don't allow counting what's played there.
        if now.playing && !now.loading && passed < Duration::from_secs(90)
            && let Some(t) = self.player.track().filter(|t| t.source != Source::Spotify)
        {
            let c = crate::clock::now();
            self.history.listen(t, passed.as_millis() as u64, (c.year, c.month, c.hour));
            self.save();
        }
    }

    #[cfg(windows)]
    pub fn connect_media_keys(&mut self, window: &winit::window::Window) {
        self.media_keys = crate::media_keys::MediaKeys::new(window, self.ctx.clone());
    }

    pub fn toggle_shuffle(&mut self) {
        let on = !self.player.shuffle;
        self.player.set_shuffle(on);
        self.save();
    }

    pub fn cycle_repeat(&mut self) {
        self.player.cycle_repeat();
        self.save();
    }

    pub fn repeat_name(&self) -> &'static str {
        match self.player.repeat {
            Repeat::Off => t("Repeat: off", "Ismétlés: ki"),
            Repeat::All => t("Repeat: all", "Ismétlés: mind"),
            Repeat::One => t("Repeat: this song", "Ismétlés: ez a szám"),
        }
    }
}

pub fn local_album_id(t: &Track) -> String {
    // The folder keeps two albums with the same name apart.
    let folder = std::path::Path::new(&t.media).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    format!("local-album:{folder}/{}", t.album)
}

/// Opens a web page in the person's browser.
pub fn open(url: &str) {
    if !(url.starts_with("https://") || url.starts_with("http://127.0.0.1")) {
        return;
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let wide = |s: &str| std::ffi::OsStr::new(s).encode_wide().chain([0]).collect::<Vec<u16>>();
        let (verb, target) = (wide("open"), wide(url));
        // SAFETY: both strings end in zero and outlive the call.
        unsafe {
            windows_sys::Win32::UI::Shell::ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), target.as_ptr(), std::ptr::null(), std::ptr::null(), 1);
        }
    }
    #[cfg(not(windows))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}
