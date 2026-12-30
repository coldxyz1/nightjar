//! One queue over two players: our own engine for files, Audius and radio, and Spotify's Soloist
//! for Spotify songs.

use crate::store::{Dirs, Repeat};
use nj_core::{Collection, Source, Track};
use nj_engine::{Engine, Event, Media, State};
use nj_sources::soloist::{self, Phase, Soloist};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Soloist plays something of its own choice after a song unless the next one is already waiting
/// there, so the next Spotify song is handed over this long before the end.
const HAND_OVER_MS: u64 = 8000;
/// With nothing to hand over, it's paused this long before the end instead.
const CUT_MS: u64 = 350;
/// Soloist takes about 60 MB, so it's closed when it hasn't played for a while.
const REST: Duration = Duration::from_secs(10 * 60);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Now {
    pub playing: bool,
    pub loading: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
}

pub enum Notice {
    /// Another song started.
    Changed,
    Problem(String),
    /// Soloist waits for the person to pick it in the Spotify app.
    PairingNeeded,
    Expired,
}

type Wake = Arc<dyn Fn() + Send + Sync>;

/// Our own engine, or a stand-in for tests.
trait Deck {
    fn play(&self, token: u64, media: Media, ms: u64);
    fn prepare(&self, next: Option<(u64, Media)>);
    fn pause(&self);
    fn resume(&self);
    fn stop(&self);
    fn seek(&self, ms: u64);
    fn set_volume(&self, v: f32);
    fn set_eq(&self, eq: nj_engine::Eq);
    fn set_crossfade(&self, s: f32);
    fn snapshot(&self) -> nj_engine::Snapshot;
    fn events(&self) -> Vec<Event>;
    fn spectrum(&self) -> [f32; nj_engine::BARS];
}

/// Spotify's player, or a stand-in for tests.
trait SpotifyDeck {
    fn play(&self, uri: &str);
    fn pause(&self);
    fn resume(&self);
    fn next(&self);
    fn previous(&self);
    fn seek(&self, ms: u64);
    fn set_volume(&self, v: u8);
    fn queue(&self, uri: &str);
    fn snapshot(&self) -> soloist::Snapshot;
    fn events(&self) -> Vec<soloist::Event>;
}

macro_rules! pass_on {
    ($deck:ident for $real:ty { $(fn $f:ident($($a:ident: $t:ty),*) $(-> $r:ty)?;)* }) => {
        impl $deck for $real {
            $(fn $f(&self, $($a: $t),*) $(-> $r)? { <$real>::$f(self, $($a),*) })*
        }
    };
}
pass_on!(Deck for Engine {
    fn play(token: u64, media: Media, ms: u64);
    fn prepare(next: Option<(u64, Media)>);
    fn pause();
    fn resume();
    fn stop();
    fn seek(ms: u64);
    fn set_volume(v: f32);
    fn set_eq(eq: nj_engine::Eq);
    fn set_crossfade(s: f32);
    fn snapshot() -> nj_engine::Snapshot;
    fn events() -> Vec<Event>;
    fn spectrum() -> [f32; nj_engine::BARS];
});
pass_on!(SpotifyDeck for Soloist {
    fn play(uri: &str);
    fn pause();
    fn resume();
    fn next();
    fn previous();
    fn seek(ms: u64);
    fn set_volume(v: u8);
    fn queue(uri: &str);
    fn snapshot() -> soloist::Snapshot;
    fn events() -> Vec<soloist::Event>;
});

/// Starts Spotify's player, if it's installed.
type StartSoloist = Box<dyn Fn() -> Option<Box<dyn SpotifyDeck>>>;

pub struct Player {
    engine: Box<dyn Deck>,
    soloist: Option<Box<dyn SpotifyDeck>>,
    launch: StartSoloist,

    pub queue: Vec<Track>,
    /// The order the queue is played in, as indexes into it.
    order: Vec<usize>,
    at: usize,
    pub shuffle: bool,
    pub repeat: Repeat,
    /// Which list the queue came from.
    pub from: Option<String>,

    /// Spotify plays a list on its own (its songs aren't ours to see), or someone picked a song on their phone.
    follow: Option<Track>,
    /// The last number given to a song for the engine, and the number of the one that's playing.
    token: u64,
    playing_token: u64,
    prepared: Option<(u64, usize)>,
    /// The song that already waits in Spotify's own queue.
    handed_over: Option<String>,
    /// To play as soon as Soloist is ready.
    waiting: Option<String>,
    /// We asked for a song: when, and when Soloist first reported a change. Changes until shortly
    /// after that are ours, and not someone's choice on their phone.
    expecting: Option<(Instant, Option<Instant>)>,
    clock: Box<dyn Fn() -> Instant>,
    last_uri: String,
    near_end: bool,
    soloist_used: Instant,
    pairing_told: bool,
    paused_engine: bool,
    pub volume: f32,
    pub muted: bool,
    pub station_title: Option<String>,
    seed: u64,
    pub demo: Option<(bool, Instant, u64)>,
}

fn is_spotify(t: &Track) -> bool {
    t.source == Source::Spotify
}

impl Player {
    pub fn new(dirs: Dirs, wake: Wake) -> Self {
        let engine = Engine::new(wake.clone());
        let launch = move || {
            let s = Soloist::start(dirs.soloist_exe()?, dirs.soloist_data(), dirs.cache.join("soloist-cache"), wake.clone());
            Some(Box::new(s) as Box<dyn SpotifyDeck>)
        };
        Self::with(Box::new(engine), Box::new(launch))
    }

    fn with(engine: Box<dyn Deck>, launch: StartSoloist) -> Self {
        Self {
            engine,
            soloist: None,
            launch,
            queue: Vec::new(),
            order: Vec::new(),
            at: 0,
            shuffle: false,
            repeat: Repeat::Off,
            from: None,
            follow: None,
            token: 0,
            playing_token: 0,
            prepared: None,
            handed_over: None,
            waiting: None,
            expecting: None,
            clock: Box::new(Instant::now),
            last_uri: String::new(),
            near_end: false,
            soloist_used: Instant::now(),
            pairing_told: false,
            paused_engine: false,
            volume: 0.7,
            muted: false,
            station_title: None,
            seed: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64) | 1,
            demo: None,
        }
    }

    pub fn track(&self) -> Option<&Track> {
        self.follow.as_ref().or_else(|| self.order.get(self.at).and_then(|i| self.queue.get(*i)))
    }

    fn on_soloist(&self) -> bool {
        self.follow.is_some() || self.track().is_some_and(is_spotify)
    }

    pub fn now(&self) -> Now {
        let Some(t) = self.track() else { return Now::default() };
        if let Some((playing, since, from)) = self.demo {
            let moved = if playing { since.elapsed().as_millis() as u64 } else { 0 };
            return Now { playing, loading: false, position_ms: (from + moved).min(t.duration_ms), duration_ms: t.duration_ms };
        }
        if self.on_soloist() {
            if self.waiting.is_some() {
                return Now { playing: true, loading: true, position_ms: 0, duration_ms: t.duration_ms };
            }
            let Some(s) = &self.soloist else { return Now { duration_ms: t.duration_ms, ..Now::default() } };
            let s = s.snapshot();
            Now {
                playing: s.playing || s.buffering,
                loading: s.buffering,
                position_ms: s.position_ms,
                duration_ms: if s.duration_ms > 0 { s.duration_ms } else { t.duration_ms },
            }
        } else {
            let s = self.engine.snapshot();
            Now {
                playing: matches!(s.state, State::Playing | State::Loading) && !self.paused_engine,
                loading: s.state == State::Loading,
                position_ms: s.position_ms,
                duration_ms: if s.duration_ms > 0 { s.duration_ms } else { t.duration_ms },
            }
        }
    }

    pub fn spectrum(&self) -> [f32; nj_engine::BARS] {
        if let Some((playing, ..)) = self.demo {
            let t = self.now().position_ms as f32 / 1000.0;
            return std::array::from_fn(|i| {
                let x = i as f32;
                let fall = 1.0 - x / nj_engine::BARS as f32 * 0.62;
                let k = 0.5 + 0.3 * (x * 0.55 + t * 2.1).sin() + 0.2 * (x * 1.7 - t * 3.3).sin();
                if playing { (fall * k).clamp(0.03, 1.0) } else { 0.0 }
            });
        }
        self.engine.spectrum()
    }

    /// Only our own engine can see the sound. Spotify's plays by itself.
    pub fn has_spectrum(&self) -> bool {
        self.demo.is_some() || !self.on_soloist()
    }

    /// The songs still to come, with their places in the queue.
    pub fn upcoming(&self) -> Vec<usize> {
        if self.follow.is_some() {
            return Vec::new();
        }
        self.order.get(self.at + 1..).unwrap_or(&[]).to_vec()
    }

    pub fn play_list(&mut self, tracks: Vec<Track>, start: usize, from: Option<String>) {
        if tracks.is_empty() {
            return;
        }
        let start = start.min(tracks.len() - 1);
        self.queue = tracks;
        self.from = from;
        self.order = (0..self.queue.len()).collect();
        self.at = start;
        if self.shuffle {
            self.mix(start);
        }
        self.start(0);
    }

    /// Stops, and forgets the queue.
    pub fn clear(&mut self) {
        self.engine.stop();
        if let Some(s) = &self.soloist {
            s.pause();
        }
        self.queue.clear();
        self.order.clear();
        self.at = 0;
        self.from = None;
        self.follow = None;
        self.prepared = None;
        self.waiting = None;
        self.station_title = None;
    }

    /// Lets Spotify play a list whose songs it doesn't show us.
    pub fn play_whole(&mut self, c: &Collection) {
        self.queue.clear();
        self.order.clear();
        self.at = 0;
        self.from = Some(c.id.clone());
        self.follow = Some(Track {
            id: c.id.clone(),
            source: Source::Spotify,
            title: c.title.clone(),
            artist: c.subtitle.clone(),
            album: String::new(),
            duration_ms: 0,
            art: c.art.clone(),
            media: c.id.clone(),
            track_no: 0,
            explicit: false,
        });
        self.engine.stop();
        self.spotify(c.id.clone());
    }

    fn random(&mut self, n: usize) -> usize {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed >> 11) as usize % n.max(1)
    }

    /// Shuffles, with one song kept as the current one.
    fn mix(&mut self, first: usize) {
        self.order = (0..self.queue.len()).filter(|i| *i != first).collect();
        for i in (1..self.order.len()).rev() {
            let j = self.random(i + 1);
            self.order.swap(i, j);
        }
        self.order.insert(0, first);
        self.at = 0;
    }

    pub fn set_shuffle(&mut self, on: bool) {
        self.shuffle = on;
        let Some(&current) = self.order.get(self.at) else { return };
        if on {
            self.mix(current);
        } else {
            self.order = (0..self.queue.len()).collect();
            self.at = current;
        }
        self.plan_changed();
    }

    pub fn cycle_repeat(&mut self) {
        self.repeat = match self.repeat {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        };
        self.plan_changed();
    }

    /// What was prepared may not be what comes next any more.
    fn plan_changed(&mut self) {
        if self.prepared.take().is_some() {
            self.engine.prepare(None);
        }
        self.prepare();
    }

    pub fn add(&mut self, t: Track, next: bool) {
        self.queue.push(t);
        let i = self.queue.len() - 1;
        if self.order.is_empty() {
            self.order.push(i);
            self.at = 0;
            return self.start(0);
        }
        if next { self.order.insert(self.at + 1, i) } else { self.order.push(i) }
        self.plan_changed();
    }

    /// Takes the song at a place in the upcoming list out of it.
    pub fn drop_upcoming(&mut self, n: usize) {
        if self.at + 1 + n < self.order.len() {
            self.order.remove(self.at + 1 + n);
            self.plan_changed();
        }
    }

    pub fn jump_upcoming(&mut self, n: usize) {
        if self.at + 1 + n < self.order.len() {
            self.at += 1 + n;
            self.start(0);
        }
    }

    fn media(t: &Track) -> Media {
        match t.source {
            Source::Local => Media::File(PathBuf::from(&t.media)),
            Source::Radio => Media::Stream { url: t.media.clone(), live: true },
            _ => Media::Stream { url: t.media.clone(), live: false },
        }
    }

    fn start(&mut self, ms: u64) {
        self.follow = None;
        self.prepared = None;
        self.waiting = None;
        self.station_title = None;
        self.paused_engine = false;
        let Some(t) = self.track().cloned() else { return };
        if self.demo.is_some() {
            self.demo = Some((true, Instant::now(), ms));
            return;
        }
        if is_spotify(&t) {
            self.engine.stop();
            self.spotify(t.media);
        } else {
            if let Some(s) = &self.soloist {
                s.pause();
            }
            self.token += 1;
            self.playing_token = self.token;
            self.engine.play(self.token, Self::media(&t), ms);
            self.prepare();
        }
    }

    fn spotify(&mut self, uri: String) {
        // The song handed over earlier would come up after this one. Nothing can take it out of
        // Spotify's queue, except going to it.
        if self.handed_over.take().is_some()
            && let Some(s) = &self.soloist
        {
            s.next();
        }
        self.soloist_used = Instant::now();
        self.expecting = Some(((self.clock)(), None));
        self.last_uri.clear();
        self.near_end = false;
        if self.demo.is_some() {
            return;
        }
        if self.soloist.is_none() {
            self.soloist = (self.launch)();
            self.pairing_told = false;
        }
        match &self.soloist {
            Some(s) if s.snapshot().phase == Phase::Ready => {
                s.set_volume((self.level() * 100.0).round() as u8);
                s.play(&uri);
            }
            _ => self.waiting = Some(uri),
        }
    }

    pub fn soloist_phase(&self) -> Option<Phase> {
        self.soloist.as_ref().map(|s| s.snapshot().phase)
    }

    /// Starts Soloist without playing, so that it shows up in the Spotify app for pairing.
    pub fn start_soloist(&mut self) {
        if self.soloist.is_none() {
            self.soloist = (self.launch)();
            self.soloist_used = Instant::now();
            self.pairing_told = true;
        }
    }

    pub fn stop_soloist(&mut self) {
        self.soloist = None;
        self.waiting = None;
    }

    fn next_index(&self) -> Option<usize> {
        match self.repeat {
            Repeat::One => Some(self.at),
            _ if self.at + 1 < self.order.len() => Some(self.at + 1),
            Repeat::All if !self.order.is_empty() => Some(0),
            _ => None,
        }
    }

    /// Gets the engine ready to go on without a gap.
    fn prepare(&mut self) {
        if self.demo.is_some() || self.on_soloist() || self.prepared.is_some() {
            return;
        }
        let Some(n) = self.next_index() else { return };
        let Some(t) = self.order.get(n).and_then(|i| self.queue.get(*i)) else { return };
        if is_spotify(t) || t.source == Source::Radio || self.track().is_some_and(|t| t.source == Source::Radio) {
            return;
        }
        let media = Self::media(t);
        self.token += 1;
        self.prepared = Some((self.token, n));
        self.engine.prepare(Some((self.token, media)));
    }

    pub fn toggle(&mut self) {
        if let Some((playing, since, from)) = self.demo {
            let at = if playing { from + since.elapsed().as_millis() as u64 } else { from };
            self.demo = Some((!playing, Instant::now(), at));
            return;
        }
        let playing = self.now().playing;
        if self.on_soloist() {
            if playing && self.waiting.is_some() {
                self.waiting = None;
                return;
            }
            self.soloist_used = Instant::now();
            match (&self.soloist, playing) {
                (Some(s), true) => s.pause(),
                (Some(s), false) if !s.snapshot().uri.is_empty() => s.resume(),
                // Soloist was closed while it rested.
                _ => {
                    if let Some(t) = self.track() {
                        let uri = t.media.clone();
                        self.spotify(uri);
                    }
                }
            }
        } else if self.track().is_some() {
            if playing {
                self.paused_engine = true;
                self.engine.pause();
            } else if self.engine.snapshot().state == State::Idle {
                self.start(0);
            } else {
                self.paused_engine = false;
                self.engine.resume();
            }
        }
    }

    pub fn pause(&mut self) {
        if self.now().playing {
            self.toggle();
        }
    }

    pub fn next(&mut self) {
        if self.follow.is_some() {
            self.expecting = Some(((self.clock)(), None));
            if let Some(s) = &self.soloist {
                s.next();
            }
            return;
        }
        let next = match self.repeat {
            Repeat::One if self.at + 1 < self.order.len() => Some(self.at + 1),
            _ => self.next_index(),
        };
        if let Some(n) = next {
            self.at = n;
            self.start(0);
        }
    }

    pub fn previous(&mut self) {
        if self.follow.is_some() {
            self.expecting = Some(((self.clock)(), None));
            if let Some(s) = &self.soloist {
                s.previous();
            }
            return;
        }
        if self.now().position_ms > 4000 || self.at == 0 {
            return self.seek(0);
        }
        self.at -= 1;
        self.start(0);
    }

    pub fn seek(&mut self, ms: u64) {
        if let Some((playing, ..)) = self.demo {
            self.demo = Some((playing, Instant::now(), ms));
        } else if self.on_soloist() {
            self.near_end = false;
            if let Some(s) = &self.soloist {
                s.seek(ms);
            }
        } else if self.track().is_some_and(|t| t.source != Source::Radio) {
            self.engine.seek(ms);
        }
    }

    fn level(&self) -> f32 {
        if self.muted { 0.0 } else { self.volume }
    }

    pub fn set_volume(&mut self, v: f32) {
        self.volume = v.clamp(0.0, 1.0);
        self.muted = false;
        self.send_volume();
    }

    pub fn toggle_mute(&mut self) {
        self.muted = !self.muted;
        self.send_volume();
    }

    pub fn send_volume(&self) {
        self.engine.set_volume(self.level());
        if let Some(s) = &self.soloist {
            s.set_volume((self.level() * 100.0).round() as u8);
        }
    }

    pub fn set_eq(&self, on: bool, gains: [f32; 10]) {
        self.engine.set_eq(nj_engine::Eq { on, gains });
    }

    pub fn set_crossfade(&self, seconds: f32) {
        self.engine.set_crossfade(seconds);
    }

    /// Looks after both players. Call it every frame; `next_check` says when it's needed again.
    pub fn tick(&mut self) -> Vec<Notice> {
        let mut out = Vec::new();
        if let Some((true, ..)) = self.demo {
            if self.now().position_ms >= self.now().duration_ms {
                self.next();
                out.push(Notice::Changed);
            }
            return out;
        }
        for e in self.engine.events() {
            match e {
                Event::Advanced { token } => {
                    if let Some((t, n)) = self.prepared
                        && t == token
                    {
                        self.prepared = None;
                        self.playing_token = token;
                        self.at = n;
                        self.prepare();
                        out.push(Notice::Changed);
                    }
                }
                Event::Ended { token } if token == self.playing_token && !self.on_soloist() => {
                    if let Some(n) = self.next_index() {
                        self.at = n;
                        self.start(0);
                        out.push(Notice::Changed);
                    }
                }
                Event::Ended { .. } => {}
                Event::Failed { token, message } if token == self.playing_token && !self.on_soloist() => {
                    out.push(Notice::Problem(message));
                    let station = self.track().is_some_and(|t| t.source == Source::Radio);
                    if self.at + 1 < self.order.len() && !station {
                        self.at += 1;
                        self.start(0);
                        out.push(Notice::Changed);
                    }
                }
                Event::Failed { .. } => {}
                Event::NoDevice { message, .. } => {
                    if !self.on_soloist() {
                        out.push(Notice::Problem(message));
                    }
                }
                Event::StreamTitle { title, .. } => {
                    self.station_title = Some(title).filter(|t| !t.trim().is_empty());
                    out.push(Notice::Changed);
                }
            }
        }
        self.tick_soloist(&mut out);
        out
    }

    fn tick_soloist(&mut self, out: &mut Vec<Notice>) {
        let Some(s) = &self.soloist else {
            if self.waiting.take().is_some() {
                out.push(Notice::PairingNeeded);
            }
            return;
        };
        let snap = s.snapshot();
        match &snap.phase {
            Phase::Ready => {
                if let Some(uri) = self.waiting.take() {
                    s.set_volume((self.level() * 100.0).round() as u8);
                    s.play(&uri);
                    self.expecting = Some(((self.clock)(), None));
                }
            }
            Phase::NeedsPairing if !self.pairing_told => {
                self.pairing_told = true;
                out.push(Notice::PairingNeeded);
            }
            Phase::Expired => {
                self.stop_soloist();
                out.push(Notice::Expired);
                return;
            }
            Phase::Failed(why) => {
                let why = why.clone();
                self.stop_soloist();
                out.push(Notice::Problem(why));
                return;
            }
            _ => {}
        }
        let time = (self.clock)();
        let over = |(asked, seen): (Instant, Option<Instant>)| match seen {
            Some(seen) => time - seen > Duration::from_millis(1500),
            None => time - asked > Duration::from_secs(15),
        };
        if self.expecting.is_some_and(over) {
            self.expecting = None;
        }
        let left = snap.duration_ms.saturating_sub(snap.position_ms);
        for e in s.events() {
            match e {
                soloist::Event::TrackChanged { uri } => {
                    if uri == self.last_uri {
                        continue;
                    }
                    self.last_uri = uri;
                    let ours = self.expecting.is_some();
                    if let Some((_, seen)) = &mut self.expecting {
                        seen.get_or_insert(time);
                    }
                    if self.follow.is_some() {
                        self.follow = snap.track.clone().or(self.follow.take());
                        out.push(Notice::Changed);
                    } else if ours {
                    } else if let Some(uri) = self.handed_over.take() {
                        self.near_end = false;
                        let next = self.next_index();
                        let planned = next.and_then(|n| self.order.get(n)).is_some_and(|i| self.queue[*i].media == uri);
                        let Some(n) = next else {
                            s.pause();
                            return;
                        };
                        self.at = n;
                        out.push(Notice::Changed);
                        if !planned {
                            // The queue was changed after the hand-over.
                            self.start(0);
                            return;
                        }
                    } else if self.near_end {
                        // It went on to a song of its own choice.
                        self.near_end = false;
                        match self.next_index() {
                            Some(n) => {
                                self.at = n;
                                self.start(0);
                                out.push(Notice::Changed);
                            }
                            None => s.pause(),
                        }
                        return;
                    } else if snap.playing {
                        // Someone picked a song in the Spotify app. Go along with it.
                        self.engine.stop();
                        self.follow = snap.track.clone();
                        self.from = None;
                        out.push(Notice::Changed);
                    }
                }
                // It ended a little before the length it gave.
                soloist::Event::Stopped if self.near_end && self.follow.is_none() && self.handed_over.is_none() && self.on_soloist() => {
                    self.near_end = false;
                    if let Some(n) = self.next_index() {
                        self.at = n;
                        self.start(0);
                        out.push(Notice::Changed);
                        return;
                    }
                }
                soloist::Event::Stopped => {}
                soloist::Event::Error(why) => out.push(Notice::Problem(why)),
            }
        }
        // A list that Spotify plays by itself: its first song may be known only after the start.
        if let (Some(f), Some(t)) = (&self.follow, &snap.track)
            && f.id != t.id
            && t.id == self.last_uri
        {
            self.follow = Some(t.clone());
            out.push(Notice::Changed);
        }
        if !self.on_soloist() {
            if snap.playing && self.follow.is_none() && self.last_uri == snap.uri {
                s.pause();
            }
            if self.soloist_used.elapsed() > REST {
                self.soloist = None;
            }
            return;
        }
        if snap.playing {
            self.soloist_used = Instant::now();
        } else if self.soloist_used.elapsed() > REST && self.waiting.is_none() {
            self.soloist = None;
            return;
        }
        if self.follow.is_some() || !snap.playing || snap.duration_ms == 0 || self.expecting.is_some() {
            return;
        }
        let next = self.next_index();
        if left < HAND_OVER_MS && self.handed_over.is_none() && !self.near_end {
            self.near_end = true;
            if let Some(n) = next
                && self.repeat != Repeat::One
                && let Some(t) = self.order.get(n).and_then(|i| self.queue.get(*i))
                && is_spotify(t)
            {
                s.queue(&t.media);
                self.handed_over = Some(t.media.clone());
            }
        }
        if left < CUT_MS && self.handed_over.is_none() {
            if self.repeat == Repeat::One {
                s.seek(0);
                self.near_end = false;
                return;
            }
            s.pause();
            if let Some(n) = next {
                self.at = n;
                self.start(0);
                out.push(Notice::Changed);
            }
        }
    }

    /// How soon `tick` has to run again even if nothing on screen moves.
    pub fn next_check(&self) -> Option<Duration> {
        if self.waiting.is_some() || self.expecting.is_some() {
            return Some(Duration::from_millis(250));
        }
        let now = self.now();
        if !self.on_soloist() || !now.playing || self.demo.is_some() {
            return (self.soloist.is_some() || now.playing).then_some(Duration::from_secs(30));
        }
        let left = now.duration_ms.saturating_sub(now.position_ms);
        Some(match left {
            0..=500 => Duration::from_millis(40),
            501..=2000 => Duration::from_millis((left - 300).min(250)),
            _ => Duration::from_millis((left - 1500).clamp(250, 1000)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// Both players at once, with a clock that only moves when a test says so.
    #[derive(Default)]
    struct World {
        log: Vec<String>,
        time: u64,
        // Our engine.
        song: Option<(u64, u64)>,
        next: Option<u64>,
        paused: bool,
        events: Vec<Event>,
        // Spotify's.
        launched: usize,
        phase: Phase,
        uri: String,
        ms: u64,
        playing: bool,
        queued: Vec<String>,
        spotify_events: Vec<soloist::Event>,
        /// Spotify sometimes plays another edition of the song, under another address.
        relink: bool,
    }
    type Shared = Rc<RefCell<World>>;
    struct Ours(Shared);
    struct Theirs(Shared);
    const LEN: u64 = 60_000;

    impl World {
        fn spotify_starts(&mut self, uri: &str) {
            self.uri = if self.relink { format!("{uri}-other") } else { uri.into() };
            self.ms = 0;
            self.playing = true;
            self.spotify_events.push(soloist::Event::TrackChanged { uri: self.uri.clone() });
        }
    }

    impl Deck for Ours {
        fn play(&self, token: u64, media: Media, ms: u64) {
            let mut w = self.0.borrow_mut();
            let name = match media {
                Media::File(p) => p.to_string_lossy().into_owned(),
                Media::Stream { url, .. } => url,
            };
            w.log.push(format!("engine {name}"));
            w.song = Some((token, ms));
            w.next = None;
            w.paused = false;
        }
        fn prepare(&self, next: Option<(u64, Media)>) {
            self.0.borrow_mut().next = next.map(|n| n.0);
        }
        fn pause(&self) {
            self.0.borrow_mut().paused = true;
        }
        fn resume(&self) {
            self.0.borrow_mut().paused = false;
        }
        fn stop(&self) {
            let mut w = self.0.borrow_mut();
            w.song = None;
            w.next = None;
        }
        fn seek(&self, ms: u64) {
            if let Some(s) = &mut self.0.borrow_mut().song {
                s.1 = ms;
            }
        }
        fn set_volume(&self, _: f32) {}
        fn set_eq(&self, _: nj_engine::Eq) {}
        fn set_crossfade(&self, _: f32) {}
        fn snapshot(&self) -> nj_engine::Snapshot {
            let w = self.0.borrow();
            match w.song {
                Some((token, ms)) => nj_engine::Snapshot { state: if w.paused { State::Paused } else { State::Playing }, token, position_ms: ms, duration_ms: LEN },
                None => Default::default(),
            }
        }
        fn events(&self) -> Vec<Event> {
            std::mem::take(&mut self.0.borrow_mut().events)
        }
        fn spectrum(&self) -> [f32; nj_engine::BARS] {
            [0.0; nj_engine::BARS]
        }
    }

    impl SpotifyDeck for Theirs {
        fn play(&self, uri: &str) {
            let mut w = self.0.borrow_mut();
            w.log.push(format!("spotify {uri}"));
            w.spotify_starts(uri);
        }
        fn pause(&self) {
            self.0.borrow_mut().playing = false;
        }
        fn resume(&self) {
            self.0.borrow_mut().playing = true;
        }
        fn next(&self) {
            let mut w = self.0.borrow_mut();
            let next = if w.queued.is_empty() { "spotify:track:theirs".into() } else { w.queued.remove(0) };
            w.spotify_starts(&next);
        }
        fn previous(&self) {}
        fn seek(&self, ms: u64) {
            self.0.borrow_mut().ms = ms;
        }
        fn set_volume(&self, _: u8) {}
        fn queue(&self, uri: &str) {
            let mut w = self.0.borrow_mut();
            w.log.push(format!("hand over {uri}"));
            w.queued.push(uri.into());
        }
        fn snapshot(&self) -> soloist::Snapshot {
            let w = self.0.borrow();
            let track = (!w.uri.is_empty()).then(|| song(&w.uri, Source::Spotify));
            soloist::Snapshot { phase: w.phase.clone(), playing: w.playing, position_ms: w.ms, duration_ms: if w.uri.is_empty() { 0 } else { LEN }, uri: w.uri.clone(), track, ..Default::default() }
        }
        fn events(&self) -> Vec<soloist::Event> {
            std::mem::take(&mut self.0.borrow_mut().spotify_events)
        }
    }

    fn song(id: &str, source: Source) -> Track {
        Track { id: id.into(), source, title: id.into(), artist: String::new(), album: String::new(), duration_ms: LEN, art: None, media: id.into(), track_no: 0, explicit: false }
    }

    struct Test {
        w: Shared,
        p: Player,
    }

    impl Test {
        fn new() -> Self {
            let w: Shared = Rc::new(RefCell::new(World { phase: Phase::Ready, ..Default::default() }));
            let l = w.clone();
            let launch = move || {
                l.borrow_mut().launched += 1;
                Some(Box::new(Theirs(l.clone())) as Box<dyn SpotifyDeck>)
            };
            let mut p = Player::with(Box::new(Ours(w.clone())), Box::new(launch));
            let (c, zero) = (w.clone(), Instant::now());
            p.clock = Box::new(move || zero + Duration::from_millis(c.borrow().time));
            Self { p, w }
        }

        /// Names starting with `s` are on Spotify, the others are files.
        fn play(&mut self, names: &[&str], start: usize) {
            let l = names.iter().map(|n| song(n, if n.starts_with('s') { Source::Spotify } else { Source::Local })).collect();
            self.p.play_list(l, start, None);
            self.p.tick();
        }

        /// Lets time pass in steps of 100 ms, the way both players would.
        fn run(&mut self, ms: u64) {
            for _ in 0..ms / 100 {
                {
                    let mut w = self.w.borrow_mut();
                    w.time += 100;
                    if !w.paused
                        && let Some((token, at)) = w.song
                    {
                        if at + 100 < LEN {
                            w.song = Some((token, at + 100));
                        } else if let Some(n) = w.next.take() {
                            w.song = Some((n, 0));
                            w.events.push(Event::Advanced { token: n });
                        } else {
                            w.song = None;
                            w.events.push(Event::Ended { token });
                        }
                    }
                    if w.playing {
                        w.ms += 100;
                        if w.ms >= LEN {
                            let next = if w.queued.is_empty() { "spotify:track:its-own-choice".into() } else { w.queued.remove(0) };
                            w.spotify_starts(&next);
                        }
                    }
                }
                self.p.tick();
            }
        }

        fn on(&self) -> String {
            self.p.track().map(|t| t.id.clone()).unwrap_or_default()
        }

        fn sounding(&self) -> (bool, bool) {
            let w = self.w.borrow();
            (w.song.is_some() && !w.paused, w.playing)
        }

        fn log(&self) -> String {
            self.w.borrow().log.join(", ")
        }
    }

    #[test]
    fn files_go_on_without_a_gap() {
        let mut t = Test::new();
        t.play(&["a", "b", "c"], 0);
        t.run(61_000);
        assert_eq!(t.on(), "b");
        t.run(60_000);
        assert_eq!(t.on(), "c");
        // Only the first was started. The engine moved on by itself.
        assert_eq!(t.log(), "engine a");
        t.run(61_000);
        assert!(!t.p.now().playing);
        assert_eq!(t.w.borrow().launched, 0, "Spotify's player isn't started for files");
    }

    #[test]
    fn spotify_songs_are_handed_over_before_the_end() {
        for relink in [false, true] {
            let mut t = Test::new();
            t.w.borrow_mut().relink = relink;
            t.play(&["s1", "s2", "s3"], 0);
            t.run(61_000);
            assert_eq!(t.on(), "s2");
            t.run(60_000);
            assert_eq!(t.on(), "s3");
            assert_eq!(t.log(), "spotify s1, hand over s2, hand over s3");
        }
    }

    #[test]
    fn spotify_doesnt_go_on_to_its_own_choice_at_the_end() {
        let mut t = Test::new();
        t.play(&["s1"], 0);
        t.run(70_000);
        assert_eq!((t.on().as_str(), t.p.now().playing), ("s1", false));
        assert_eq!(t.log(), "spotify s1");
    }

    #[test]
    fn songs_from_both_players_follow_each_other() {
        let mut t = Test::new();
        t.play(&["a", "s1", "b"], 0);
        t.run(60_300);
        assert_eq!(t.on(), "s1");
        assert_eq!(t.sounding(), (false, true));
        t.run(60_500);
        assert_eq!(t.on(), "b");
        assert_eq!(t.sounding(), (true, false));
        assert_eq!(t.log(), "engine a, spotify s1, engine b");
    }

    #[test]
    fn choosing_another_song_in_the_last_seconds_drops_the_one_handed_over() {
        let mut t = Test::new();
        t.play(&["s1", "s2", "s3", "s4"], 0);
        t.run(55_000);
        assert!(t.log().ends_with("hand over s2"));
        t.p.jump_upcoming(1);
        assert_eq!(t.on(), "s3");
        t.run(60_800);
        assert_eq!(t.on(), "s4", "{}", t.log());
        t.run(1_000);
        assert_eq!(t.w.borrow().uri, "s4", "{}", t.log());
    }

    #[test]
    fn a_song_picked_on_the_phone_is_followed() {
        let mut t = Test::new();
        t.play(&["s1", "s2"], 0);
        t.run(20_000);
        t.w.borrow_mut().spotify_starts("spotify:track:from-phone");
        t.run(300);
        assert_eq!(t.on(), "spotify:track:from-phone");
        // Spotify is in charge until something is chosen here.
        t.run(60_000);
        assert_eq!(t.on(), "spotify:track:its-own-choice");
        t.play(&["a"], 0);
        t.run(300);
        assert_eq!((t.on().as_str(), t.sounding()), ("a", (true, false)));
    }

    #[test]
    fn broken_files_are_skipped_even_after_a_gapless_change() {
        let mut t = Test::new();
        t.play(&["a", "broken", "c"], 0);
        t.run(60_100);
        assert_eq!(t.on(), "broken");
        let token = t.w.borrow().song.unwrap().0;
        t.w.borrow_mut().events.push(Event::Failed { token, message: "no".into() });
        let n = t.p.tick();
        assert_eq!(t.on(), "c");
        assert!(n.iter().any(|n| matches!(n, Notice::Problem(_))));
    }

    #[test]
    fn without_a_sound_device_the_queue_stays_where_it_is() {
        let mut t = Test::new();
        t.play(&["a", "b", "c"], 0);
        let token = t.w.borrow().song.unwrap().0;
        t.w.borrow_mut().song = None;
        t.w.borrow_mut().events.push(Event::NoDevice { token, message: "none".into() });
        let n = t.p.tick();
        assert!(matches!(n[..], [Notice::Problem(_)]));
        assert_eq!((t.on().as_str(), t.p.now().playing), ("a", false));
        // Pressing Play tries again.
        t.p.toggle();
        assert_eq!(t.log(), "engine a, engine a");
    }

    #[test]
    fn repeat_one_repeats_on_both_players() {
        for name in ["a", "s1"] {
            let mut t = Test::new();
            t.play(&[name, "b"], 0);
            t.p.repeat = Repeat::One;
            t.p.plan_changed();
            t.run(130_000);
            assert_eq!(t.on(), name);
            assert!(t.p.now().playing);
            t.p.next();
            assert_eq!(t.on(), "b", "Next still goes on");
        }
    }

    #[test]
    fn a_song_waits_for_pairing_and_then_plays() {
        let mut t = Test::new();
        t.w.borrow_mut().phase = Phase::NeedsPairing;
        t.p.play_list(vec![song("s1", Source::Spotify)], 0, None);
        assert!(t.p.tick().iter().any(|n| matches!(n, Notice::PairingNeeded)));
        assert!(t.p.tick().is_empty(), "it's said once");
        assert!(t.p.now().loading);
        t.w.borrow_mut().phase = Phase::Ready;
        t.run(500);
        assert_eq!(t.log(), "spotify s1");
        assert!(t.p.now().playing && !t.p.now().loading);
    }

    #[test]
    fn shuffle_keeps_the_song_and_plays_each_once() {
        let mut t = Test::new();
        t.play(&["a", "b", "c", "d", "e"], 2);
        t.p.set_shuffle(true);
        assert_eq!(t.on(), "c");
        let mut seen = vec![t.on()];
        while !t.p.upcoming().is_empty() {
            t.p.next();
            seen.push(t.on());
        }
        seen.sort();
        assert_eq!(seen, ["a", "b", "c", "d", "e"]);
        let last = t.on();
        t.p.set_shuffle(false);
        assert_eq!(t.on(), last);
    }

    #[test]
    fn the_queue_can_change_while_the_next_song_is_ready() {
        let mut t = Test::new();
        t.play(&["a", "b"], 0);
        t.p.add(song("x", Source::Local), true);
        t.run(60_100);
        assert_eq!(t.on(), "x");
        t.p.drop_upcoming(0);
        t.run(60_100);
        assert!(!t.p.now().playing);
    }

    #[test]
    fn a_song_added_in_the_last_seconds_still_comes_next() {
        for new in ["s9", "x"] {
            let mut t = Test::new();
            t.play(&["s1", "s2"], 0);
            t.run(56_000);
            let from = if new == "x" { Source::Local } else { Source::Spotify };
            t.p.add(song(new, from), true);
            t.run(4_500);
            assert_eq!(t.on(), new, "{}", t.log());
            assert_eq!(t.sounding(), (new == "x", new != "x"));
            t.run(61_000);
            assert_eq!(t.on(), "s2", "{}", t.log());
            assert_eq!(t.w.borrow().uri, "s2");
        }
    }

    #[test]
    fn pausing_works_on_both_players() {
        for name in ["a", "s1"] {
            let mut t = Test::new();
            t.play(&[name], 0);
            t.run(9_000);
            t.p.toggle();
            assert!(!t.p.now().playing);
            assert_eq!(t.sounding(), (false, false));
            t.run(3_000);
            t.p.toggle();
            t.run(100);
            assert!(t.p.now().playing);
            assert_eq!(t.log().matches(name).count(), 1, "it goes on instead of starting over");
        }
    }
}
