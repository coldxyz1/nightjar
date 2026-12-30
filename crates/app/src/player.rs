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

pub struct Player {
    engine: Engine,
    soloist: Option<Soloist>,
    wake: Wake,
    dirs: Dirs,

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
    token: u64,
    prepared: Option<(u64, usize)>,
    handed_over: Option<usize>,
    /// To play as soon as Soloist is ready.
    waiting: Option<String>,
    /// We asked for a change, so the next one that Soloist reports is ours.
    expecting: Option<Instant>,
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
        Self {
            engine: Engine::new(wake.clone()),
            soloist: None,
            wake,
            dirs,
            queue: Vec::new(),
            order: Vec::new(),
            at: 0,
            shuffle: false,
            repeat: Repeat::Off,
            from: None,
            follow: None,
            token: 0,
            prepared: None,
            handed_over: None,
            waiting: None,
            expecting: None,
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
        self.handed_over = None;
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
            self.engine.play(self.token, Self::media(&t), ms);
            self.prepare();
        }
    }

    fn spotify(&mut self, uri: String) {
        self.soloist_used = Instant::now();
        self.expecting = Some(Instant::now());
        self.last_uri.clear();
        self.near_end = false;
        if self.demo.is_some() {
            return;
        }
        if self.soloist.is_none()
            && let Some(exe) = self.dirs.soloist_exe()
        {
            let s = Soloist::start(exe, self.dirs.soloist_data(), self.dirs.cache.join("soloist-cache"), self.wake.clone());
            self.soloist = Some(s);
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
        if let (None, Some(exe)) = (&self.soloist, self.dirs.soloist_exe()) {
            self.soloist = Some(Soloist::start(exe, self.dirs.soloist_data(), self.dirs.cache.join("soloist-cache"), self.wake.clone()));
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
            self.expecting = Some(Instant::now());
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
            self.expecting = Some(Instant::now());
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
                    if let Some((t, n)) = self.prepared.take()
                        && t == token
                    {
                        self.at = n;
                        self.prepare();
                        out.push(Notice::Changed);
                    }
                }
                Event::Ended { token } if token == self.token || self.prepared.is_none() => {
                    if let Some(n) = self.next_index() {
                        self.at = n;
                        self.start(0);
                        out.push(Notice::Changed);
                    }
                }
                Event::Ended { .. } => {}
                Event::Failed { token, message } => {
                    out.push(Notice::Problem(message));
                    if self.prepared.is_some_and(|p| p.0 == token) {
                        // Only the next song is broken. It's skipped when its turn comes.
                        self.prepared = None;
                    } else if token == self.token && self.at + 1 < self.order.len() && self.track().is_some_and(|t| t.source != Source::Radio) {
                        self.at += 1;
                        self.start(0);
                        out.push(Notice::Changed);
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
                    self.expecting = Some(Instant::now());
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
        if self.expecting.is_some_and(|t| t.elapsed() > Duration::from_secs(8)) {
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
                    let ours = self.expecting.take().is_some_and(|t| t.elapsed() < Duration::from_secs(8));
                    if self.follow.is_some() {
                        self.follow = snap.track.clone().or(self.follow.take());
                        out.push(Notice::Changed);
                    } else if ours {
                    } else if let Some(n) = self.handed_over.take() {
                        self.at = n;
                        self.near_end = false;
                        out.push(Notice::Changed);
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
                self.handed_over = Some(n);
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
            return self.soloist.is_some().then_some(Duration::from_secs(30));
        }
        let left = now.duration_ms.saturating_sub(now.position_ms);
        Some(match left {
            0..=500 => Duration::from_millis(40),
            501..=2000 => Duration::from_millis((left - 300).min(250)),
            _ => Duration::from_millis((left - 1500).clamp(250, 1000)),
        })
    }
}
