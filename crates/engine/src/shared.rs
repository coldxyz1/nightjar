//! State shared between the audio callback, the decoding threads and the window without locks.

use std::sync::OnceLock;
use std::sync::atomic::{
    AtomicBool, AtomicU32, AtomicU64,
    Ordering::{Acquire, Relaxed, Release},
    fence,
};
use std::time::Instant;

pub fn now_ns() -> u64 {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    // Starts at 100 s so that "a little earlier" never underflows.
    EPOCH.get_or_init(Instant::now).elapsed().as_nanos() as u64 + 100_000_000_000
}

/// Ties a stretch of a counter to the time at which it's heard. One writer, any readers.
#[derive(Default)]
pub struct Anchor {
    seq: AtomicU32,
    time: AtomicU64,
    len: AtomicU64,
    from: AtomicU64,
    to: AtomicU64,
}

impl Anchor {
    pub fn set(&self, time: u64, len: u64, from: u64, to: u64) {
        let seq = self.seq.load(Relaxed);
        self.seq.store(seq.wrapping_add(1), Relaxed);
        fence(Release);
        self.time.store(time, Relaxed);
        self.len.store(len, Relaxed);
        self.from.store(from, Relaxed);
        self.to.store(to, Relaxed);
        self.seq.store(seq.wrapping_add(2), Release);
    }

    pub fn at(&self, now: u64) -> u64 {
        loop {
            let seq = self.seq.load(Acquire);
            let (time, len) = (self.time.load(Relaxed), self.len.load(Relaxed));
            let (from, to) = (self.from.load(Relaxed), self.to.load(Relaxed));
            fence(Acquire);
            if seq & 1 == 1 || self.seq.load(Relaxed) != seq {
                std::hint::spin_loop();
                continue;
            }
            if len == 0 || to <= from {
                return to;
            }
            let speed = (to - from) as f64 / len as f64;
            return if now >= time {
                from + (((now - time) as f64 * speed) as u64).min(to - from)
            } else {
                from.saturating_sub(((time - now) as f64 * speed) as u64)
            };
        }
    }
}

/// One uninterrupted run of a song through a ring buffer. Counts are frames at the song's rate.
pub struct VoiceShared {
    pub id: u64,
    pub rate: u32,
    pub capacity: u64,
    /// How much must be buffered before it starts.
    pub prebuffer: u64,
    /// Position in the song of the first frame in the ring.
    pub base: AtomicU64,
    pub written: AtomicU64,
    pub read: AtomicU64,
    /// Everything has been written.
    pub done: AtomicBool,
    pub waiting: AtomicBool,
    /// Length of the whole song, 0 when unknown.
    pub total: AtomicU64,
    pub anchor: Anchor,
}

impl VoiceShared {
    pub fn new(id: u64, rate: u32, capacity: u64, prebuffer: u64, base: u64, total: u64) -> Self {
        Self {
            id,
            rate,
            capacity,
            prebuffer,
            base: AtomicU64::new(base),
            written: AtomicU64::new(0),
            read: AtomicU64::new(0),
            done: AtomicBool::new(false),
            waiting: AtomicBool::new(true),
            total: AtomicU64::new(total),
            anchor: Anchor::default(),
        }
    }

    pub fn position_ms(&self) -> u64 {
        let frame = self.anchor.at(now_ns()).max(self.base.load(Relaxed));
        frame * 1000 / u64::from(self.rate)
    }

    pub fn is_low(&self) -> bool {
        let filled = self
            .written
            .load(Relaxed)
            .saturating_sub(self.read.load(Relaxed));
        filled * 10 < self.capacity * 7 && !self.done.load(Relaxed)
    }
}

pub const TAP: usize = 16384;

/// What the window sets and the callback reads, and the samples for the spectrum.
pub struct Params {
    /// Linear gain, after the perceptual curve.
    pub volume: AtomicU32,
    pub eq: [AtomicU32; 10],
    pub preamp: AtomicU32,
    pub crossfade: AtomicU32,
    /// False while paused.
    pub open: AtomicBool,
    pub rate: AtomicU32,
    pub beats: AtomicU32,
    pub silent: AtomicBool,
    pub tap: Box<[AtomicU32]>,
    pub tap_anchor: Anchor,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            volume: AtomicU32::new(1f32.to_bits()),
            eq: Default::default(),
            preamp: AtomicU32::new(0),
            crossfade: AtomicU32::new(0),
            open: AtomicBool::new(true),
            rate: AtomicU32::new(48_000),
            beats: AtomicU32::new(0),
            silent: AtomicBool::new(true),
            tap: (0..TAP).map(|_| AtomicU32::new(0)).collect(),
            tap_anchor: Anchor::default(),
        }
    }
}

pub fn load(value: &AtomicU32) -> f32 {
    f32::from_bits(value.load(Relaxed))
}

pub fn store(value: &AtomicU32, new: f32) {
    value.store(new.to_bits(), Relaxed);
}
