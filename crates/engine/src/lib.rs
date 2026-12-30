//! Plays files and web streams: decode, equalizer, crossfade, output.
//!
//! The window calls the methods below from its drawing thread, so none of them may block.
//!
//! Every open song has a thread that reads and decodes it into a small ring (`deck`). The audio
//! callback takes the sound from there, joins or fades songs and applies the equalizer (`mixer`).
//! One more thread opens and closes songs and the sound device (`control`); it sleeps when
//! nothing plays.

mod control;
mod deck;
mod decode;
mod eq;
mod mixer;
mod net;
mod output;
mod resample;
mod shared;
mod source;
mod spectrum;
#[cfg(test)]
mod tests;

use control::{Ask, Control, Front, Message, Place, Timing};
use output::{Output, Speakers};
use shared::Params;
use spectrum::Analyzer;
use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};

#[derive(Clone, Debug, PartialEq)]
pub enum Media {
    File(PathBuf),
    Stream { url: String, live: bool },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Idle,
    Loading,
    Playing,
    Paused,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub state: State,
    /// The number given to the current song by `play` or `prepare`.
    pub token: u64,
    pub position_ms: u64,
    /// 0 when unknown or live.
    pub duration_ms: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The prepared song took over (gapless or crossfade).
    Advanced {
        token: u64,
    },
    /// The song finished and nothing was prepared.
    Ended {
        token: u64,
    },
    /// The song can't be played.
    Failed {
        token: u64,
        message: String,
    },
    /// There's nothing to play sound on. Other songs won't fare better.
    NoDevice {
        token: u64,
        message: String,
    },
    /// A radio station announced what it's playing.
    StreamTitle {
        token: u64,
        title: String,
    },
}

/// Band centers of the equalizer, in Hz.
pub const EQ_BANDS: [f32; 10] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];
/// How many bars `spectrum` gives.
pub const BARS: usize = 48;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Eq {
    pub on: bool,
    /// Gain per band in dB, -12 to 12.
    pub gains: [f32; 10],
}

pub struct Engine {
    sender: Sender<Message>,
    front: Arc<Front>,
    params: Arc<Params>,
    analyzer: Mutex<Option<Analyzer>>,
}

impl Engine {
    /// Never fails: without a sound device, `play` reports `Event::NoDevice`.
    /// `wake` is called from other threads when there's something new to draw.
    pub fn new(wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self::with(Box::new(Speakers), Timing::default(), wake)
    }

    fn with(output: Box<dyn Output>, timing: Timing, wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        let (sender, inbox) = channel();
        let params = Arc::new(Params::default());
        let front = Arc::new(Front::default());
        let (theirs, params2, front2) = (sender.clone(), params.clone(), front.clone());
        // Without this thread nothing plays, but the window still works.
        let _ = std::thread::Builder::new()
            .name("nj-control".into())
            .stack_size(512 * 1024)
            .spawn(move || {
                Control::new(inbox, theirs, output, timing, params2, front2, wake).run();
            });
        Self {
            sender,
            front,
            params,
            analyzer: Mutex::new(None),
        }
    }

    /// Starts a song now, crossfading from the current one if a crossfade is set.
    /// Forgets the prepared song.
    pub fn play(&self, token: u64, media: Media, start_ms: u64) {
        let live = matches!(media, Media::Stream { live: true, .. });
        self.ask(
            Ask::Play {
                token,
                media,
                start_ms,
            },
            |front| {
                front.state = State::Loading;
                front.token = token;
                front.duration_ms = 0;
                front.live = live;
                front.place = Place::At(if live { 0 } else { start_ms });
            },
        );
    }

    /// The song to continue with, without a gap. `None` forgets it.
    /// If it can't be opened, `Advanced` and then `Failed` come when its turn is there.
    pub fn prepare(&self, next: Option<(u64, Media)>) {
        self.ask(Ask::Prepare(next), |_| {});
    }

    pub fn pause(&self) {
        self.ask(Ask::Pause, |front| {
            if matches!(front.state, State::Playing | State::Loading) {
                front.state = State::Paused;
                front.place = Place::At(front.place.ms());
            }
        });
    }

    pub fn resume(&self) {
        self.ask(Ask::Resume, |front| {
            if front.state == State::Paused {
                front.state = State::Playing;
                front.place = Place::At(front.place.ms());
            }
        });
    }

    pub fn stop(&self) {
        self.ask(Ask::Stop, |front| {
            front.state = State::Idle;
            front.token = 0;
            front.duration_ms = 0;
            front.place = Place::Start;
        });
    }

    /// Does nothing for live radio.
    pub fn seek(&self, ms: u64) {
        self.ask(Ask::Seek(ms), |front| {
            if front.state != State::Idle && !front.live {
                front.place = Place::At(ms);
            }
        });
    }

    /// 0.0 to 1.0, as the slider shows it. The engine applies a perceptual curve.
    pub fn set_volume(&self, volume: f32) {
        let volume = if volume.is_finite() {
            volume.clamp(0.0, 1.0)
        } else {
            0.0
        };
        shared::store(&self.params.volume, volume.powi(3));
    }

    pub fn set_eq(&self, eq: Eq) {
        let gain = |gain: f32| {
            if eq.on && gain.is_finite() {
                gain.clamp(-12.0, 12.0)
            } else {
                0.0
            }
        };
        let gains = eq.gains.map(gain);
        shared::store(
            &self.params.preamp,
            if gains == [0.0; 10] {
                0.0
            } else {
                eq::preamp(&gains)
            },
        );
        for (slot, gain) in self.params.eq.iter().zip(gains) {
            shared::store(slot, gain);
        }
    }

    /// 0 turns it off and leaves gapless playback. At most 30.
    pub fn set_crossfade(&self, seconds: f32) {
        let seconds = if seconds.is_finite() {
            seconds.clamp(0.0, 30.0)
        } else {
            0.0
        };
        self.params
            .crossfade
            .store((seconds * 1000.0) as u32, Relaxed);
    }

    pub fn snapshot(&self) -> Snapshot {
        self.front.snapshot()
    }

    pub fn events(&self) -> Vec<Event> {
        std::mem::take(&mut self.front.lock().events)
    }

    /// How loud each part of the sound is right now, 0.0 to 1.0, low to high. All zero when silent.
    pub fn spectrum(&self) -> [f32; BARS] {
        let mut analyzer = self.analyzer.lock().unwrap_or_else(PoisonError::into_inner);
        analyzer
            .get_or_insert_with(Analyzer::new)
            .bars(&self.params)
    }

    /// Whether everything asked for has been handled.
    #[cfg(test)]
    fn is_settled(&self) -> bool {
        self.front.lock().waiting == 0
    }

    /// `expect` shows what will happen until the control thread gets to it.
    fn ask(&self, ask: Ask, expect: impl FnOnce(&mut control::Inner)) {
        let mut front = self.front.lock();
        if self.sender.send(Message::Ask(ask)).is_ok() {
            front.waiting += 1;
            expect(&mut front);
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.sender.send(Message::Quit);
    }
}

/// The loudness of a file in `n` equal slices, 0 to 255. Blocking: call it from a worker thread.
pub fn waveform(path: &std::path::Path, n: usize) -> Option<Vec<u8>> {
    decode::waveform(path, n)
}
