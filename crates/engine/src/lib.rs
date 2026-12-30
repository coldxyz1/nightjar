//! Plays files and web streams: decode, equalizer, crossfade, output.
//!
//! The window calls the methods below from its drawing thread, so none of them may block.

use std::path::PathBuf;
use std::sync::Arc;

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
    Advanced { token: u64 },
    /// The song finished and nothing was prepared.
    Ended { token: u64 },
    Failed { token: u64, message: String },
    /// A radio station announced what it's playing.
    StreamTitle { token: u64, title: String },
}

/// Band centers of the equalizer, in Hz.
pub const EQ_BANDS: [f32; 10] =
    [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
/// How many bars `spectrum` gives.
pub const BARS: usize = 48;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Eq {
    pub on: bool,
    /// Gain per band in dB, -12 to 12.
    pub gains: [f32; 10],
}

pub struct Engine;

impl Engine {
    /// Never fails: without a sound device, `play` reports `Event::Failed`.
    /// `wake` is called from other threads when there's something new to draw.
    pub fn new(_wake: Arc<dyn Fn() + Send + Sync>) -> Self { todo!() }
    /// Starts a song now, crossfading from the current one if a crossfade is set.
    pub fn play(&self, _token: u64, _media: Media, _start_ms: u64) { todo!() }
    /// The song to continue with, without a gap. `None` forgets it.
    pub fn prepare(&self, _next: Option<(u64, Media)>) { todo!() }
    pub fn pause(&self) { todo!() }
    pub fn resume(&self) { todo!() }
    pub fn stop(&self) { todo!() }
    pub fn seek(&self, _ms: u64) { todo!() }
    /// 0.0 to 1.0, as the slider shows it. The engine applies a perceptual curve.
    pub fn set_volume(&self, _volume: f32) { todo!() }
    pub fn set_eq(&self, _eq: Eq) { todo!() }
    /// 0 turns it off and leaves gapless playback.
    pub fn set_crossfade(&self, _seconds: f32) { todo!() }
    pub fn snapshot(&self) -> Snapshot { todo!() }
    pub fn events(&self) -> Vec<Event> { todo!() }
    /// How loud each part of the sound is right now, 0.0 to 1.0, low to high. All zero when silent.
    pub fn spectrum(&self) -> [f32; BARS] { todo!() }
}

/// The loudness of a file in `n` equal slices, 0 to 255. Blocking: call it from a worker thread.
pub fn waveform(_path: &std::path::Path, _n: usize) -> Option<Vec<u8>> { todo!() }
