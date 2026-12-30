//! What runs in the audio callback: reads the songs from their rings, joins or fades them, and
//! applies the equalizer and the volume. It never allocates, waits or does I/O.

use crate::eq::Equalizer;
use crate::resample::{Resampler, Table};
use crate::shared::{Params, TAP, VoiceShared, load, store};
use rtrb::{Consumer, Producer, PushError, RingBuffer};
use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;
use std::sync::atomic::Ordering::{Acquire, Relaxed};

const BLOCK: usize = 256;
const LEAVING: usize = 8;
/// Short fades take this part of a second.
const QUICK: u32 = 100;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Fade {
    Flat,
    /// Plays on until the song that replaces it is ready.
    Hold,
    In {
        at: u32,
        len: u32,
    },
    Out {
        at: u32,
        len: u32,
        from: f32,
    },
    Dead,
}

impl Fade {
    fn gain(self) -> f32 {
        match self {
            Fade::Flat | Fade::Hold => 1.0,
            Fade::In { at, len } => (at as f32 / len as f32 * FRAC_PI_2).sin(),
            Fade::Out { at, len, from } => from * (at as f32 / len as f32 * FRAC_PI_2).cos(),
            Fade::Dead => 0.0,
        }
    }

    fn step(&mut self) {
        match self {
            Fade::In { at, len } => {
                *at += 1;
                if at >= len {
                    *self = Fade::Flat;
                }
            }
            Fade::Out { at, len, .. } => {
                *at += 1;
                if at >= len {
                    *self = Fade::Dead;
                }
            }
            _ => {}
        }
    }

    fn leave(&mut self, len: u32) {
        *self = Fade::Out {
            at: 0,
            len: len.max(1),
            from: self.gain(),
        };
    }
}

pub struct Voice {
    pub shared: Arc<VoiceShared>,
    ring: Consumer<f32>,
    resampler: Option<Resampler>,
    fade: Fade,
    /// Extra gain for running dry and starting in the middle of a song.
    dip: f32,
    /// How long to crossfade from the voice it replaces.
    enter: u32,
    begun: bool,
    running: bool,
    flushed: bool,
    taken: u64,
}

impl Voice {
    /// `soft` fades the first milliseconds in, for starting in the middle of a song.
    pub fn new(
        shared: Arc<VoiceShared>,
        ring: Consumer<f32>,
        table: Option<Arc<Table>>,
        soft: bool,
        enter: u32,
    ) -> Self {
        Self {
            shared,
            ring,
            resampler: table.map(Resampler::new),
            fade: Fade::Flat,
            dip: if soft { 0.0 } else { 1.0 },
            enter,
            begun: false,
            running: false,
            flushed: false,
            taken: 0,
        }
    }

    fn ratio(&self) -> f64 {
        self.resampler.as_ref().map_or(1.0, |r| r.table.ratio())
    }

    fn buffered(&self) -> u64 {
        self.ring.slots() as u64 / 2
    }

    fn ready(&self) -> bool {
        self.shared.done.load(Acquire) || self.buffered() >= self.shared.prebuffer
    }

    fn exhausted(&self) -> bool {
        self.shared.done.load(Acquire) && self.ring.slots() == 0
    }

    fn position(&self) -> u64 {
        let pending = self.resampler.as_ref().map_or(0, Resampler::pending);
        self.shared.base.load(Relaxed) + self.taken.saturating_sub(pending)
    }

    /// Output frames until the end of the song, when that's known.
    fn remaining(&self) -> Option<u64> {
        let total = self.shared.total.load(Relaxed);
        let frames = if self.shared.done.load(Acquire) {
            self.buffered() + self.resampler.as_ref().map_or(0, Resampler::pending)
        } else if total > 0 {
            total.saturating_sub(self.position())
        } else {
            return None;
        };
        Some((frames as f64 * self.ratio()) as u64)
    }

    fn pull(&mut self, out: &mut [f32]) -> usize {
        let Some(resampler) = &mut self.resampler else {
            let n = out.len().min(self.ring.slots() & !1);
            if self.ring.pop_entire_slice(&mut out[..n]).is_err() {
                return 0;
            }
            self.taken += n as u64 / 2;
            self.shared.read.store(self.taken, Relaxed);
            return n / 2;
        };
        let mut frames = 0;
        loop {
            frames += resampler.pull(&mut out[frames * 2..]);
            if frames * 2 >= out.len() {
                break;
            }
            let n = (resampler.space() * 2).min(self.ring.slots() & !1);
            let Ok(chunk) = self.ring.read_chunk(n) else {
                break;
            };
            if n == 0 {
                break;
            }
            let (a, b) = chunk.as_slices();
            resampler.push(a);
            resampler.push(b);
            chunk.commit_all();
            self.taken += n as u64 / 2;
        }
        self.shared.read.store(self.taken, Relaxed);
        frames
    }

    /// Adds the next frames to `out` and returns how many there were.
    fn add(&mut self, out: &mut [f32], quick: u32) -> usize {
        let mut scratch = [0f32; BLOCK * 2];
        let frames = out.len() / 2;
        let done = self.shared.done.load(Acquire);
        let ahead = (self.buffered() as f64 * self.ratio()) as usize;
        let dry = !done && ahead < frames + quick as usize;
        let got = self.pull(&mut scratch[..frames * 2]);
        if self.fade == Fade::Flat && self.dip == 1.0 && !dry {
            out.iter_mut()
                .zip(&scratch[..got * 2])
                .for_each(|(o, x)| *o += x);
            return got;
        }
        let step = if dry {
            -self.dip / got.max(1) as f32
        } else {
            1.0 / quick as f32
        };
        for (o, x) in out
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .zip(scratch[..got * 2].as_chunks::<2>().0)
        {
            self.dip = (self.dip + step).clamp(0.0, 1.0);
            let gain = self.fade.gain() * self.dip;
            o[0] += x[0] * gain;
            o[1] += x[1] * gain;
            self.fade.step();
        }
        if dry {
            self.running = false;
            self.dip = 0.0;
        }
        got
    }
}

pub enum Command {
    /// Replaces the current song with this one as soon as it has something to play.
    Play {
        voice: Voice,
        epoch: u32,
    },
    /// Continue with this one at the end.
    Next(Voice),
    DropNext {
        epoch: u32,
    },
    /// Silences what's playing.
    Cut {
        drop_next: bool,
        epoch: u32,
    },
}

/// `epoch` tells the reader whether the note was written before its last command.
pub enum Note {
    Advanced { voice: u64, epoch: u32 },
    Ended { voice: u64, epoch: u32 },
    Retired(Voice),
}

pub struct Mixer {
    params: Arc<Params>,
    commands: Consumer<Command>,
    notes: Producer<Note>,
    rate: u32,
    quick: u32,
    epoch: u32,
    current: Option<Voice>,
    next: Option<Voice>,
    leaving: [Option<Voice>; LEAVING],
    /// The last song ended by itself and nothing has been asked for since.
    ended: bool,
    eq: Equalizer,
    gate: f32,
    volume: f32,
    tapped: u64,
}

impl Mixer {
    pub fn new(params: Arc<Params>) -> (Self, Producer<Command>, Consumer<Note>) {
        let (sender, commands) = RingBuffer::new(32);
        let (notes, reader) = RingBuffer::new(32);
        let rate = params.rate.load(Relaxed);
        let mixer = Self {
            volume: load(&params.volume),
            params,
            commands,
            notes,
            rate,
            quick: rate / QUICK,
            epoch: 0,
            current: None,
            next: None,
            leaving: Default::default(),
            ended: false,
            eq: Equalizer::new(rate),
            gate: 1.0,
            tapped: 0,
        };
        (mixer, sender, reader)
    }

    /// For a new device. Not called from the callback.
    pub fn set_rate(&mut self, rate: u32, mut table: impl FnMut(u32) -> Option<Arc<Table>>) {
        self.params.rate.store(rate, Relaxed);
        if rate == self.rate {
            return;
        }
        self.rate = rate;
        self.quick = rate / QUICK;
        self.eq = Equalizer::new(rate);
        let leaving = self.leaving.iter_mut().flatten();
        for voice in leaving.chain(&mut self.current).chain(&mut self.next) {
            voice.resampler = table(voice.shared.rate).map(Resampler::new);
        }
    }

    /// Does what the callback would do with commands, for when it isn't running.
    pub fn apply_now(&mut self, command: Command) {
        self.take_commands();
        self.apply(command);
        self.gate = if self.params.open.load(Acquire) {
            1.0
        } else {
            0.0
        };
        self.report();
    }

    fn take_commands(&mut self) {
        while let Ok(command) = self.commands.pop() {
            self.apply(command);
        }
    }

    fn apply(&mut self, command: Command) {
        match command {
            Command::Play { voice, epoch } => {
                self.new_epoch(epoch);
                self.ended = false;
                if let Some(mut old) = self.current.take() {
                    if voice.enter > 0 && old.begun && self.gate > 0.0 {
                        self.hurry_leaving();
                        old.fade = Fade::Hold;
                    } else {
                        self.dismiss(&mut old);
                    }
                    self.put_leaving(old);
                }
                if self.leaving.iter().all(Option::is_none) {
                    self.volume = load(&self.params.volume);
                }
                self.current = Some(voice);
            }
            Command::Next(voice) => {
                if self.ended {
                    self.ended = false;
                    self.note_advanced(&voice);
                    self.current = Some(voice);
                } else {
                    self.drop_next();
                    self.next = Some(voice);
                }
            }
            Command::DropNext { epoch } => {
                self.new_epoch(epoch);
                self.drop_next();
            }
            Command::Cut { drop_next, epoch } => {
                self.new_epoch(epoch);
                self.ended = false;
                self.hurry_leaving();
                if let Some(mut old) = self.current.take() {
                    self.dismiss(&mut old);
                    self.put_leaving(old);
                }
                if drop_next {
                    self.drop_next();
                }
            }
        }
    }

    fn new_epoch(&mut self, epoch: u32) {
        if epoch != self.epoch {
            self.epoch = epoch;
            self.ended = false;
        }
    }

    fn drop_next(&mut self) {
        if let Some(mut voice) = self.next.take() {
            voice.fade = Fade::Dead;
            self.put_leaving(voice);
        }
    }

    fn dismiss(&self, voice: &mut Voice) {
        if voice.begun && self.gate > 0.0 {
            voice.fade.leave(self.quick);
        } else {
            voice.fade = Fade::Dead;
        }
    }

    fn hurry_leaving(&mut self) {
        let quick = self.quick;
        for voice in self.leaving.iter_mut().flatten() {
            match voice.fade {
                Fade::Dead => {}
                Fade::Out { at, len, .. } if len - at <= quick => {}
                _ => voice.fade.leave(quick),
            }
        }
    }

    fn put_leaving(&mut self, voice: Voice) {
        let free = self.leaving.iter().position(Option::is_none);
        let slot = free.unwrap_or_else(|| {
            let dead = self
                .leaving
                .iter()
                .position(|v| v.as_ref().is_some_and(|v| v.fade == Fade::Dead));
            dead.unwrap_or(0)
        });
        self.leaving[slot] = Some(voice);
    }

    fn note_advanced(&mut self, voice: &Voice) {
        let note = Note::Advanced {
            voice: voice.shared.id,
            epoch: self.epoch,
        };
        let _ = self.notes.push(note);
    }

    /// Hands finished voices back, to be freed elsewhere.
    fn report(&mut self) {
        for slot in &mut self.leaving {
            if slot.as_ref().is_some_and(|v| v.fade == Fade::Dead)
                && let Some(voice) = slot.take()
                && let Err(PushError::Full(Note::Retired(voice))) =
                    self.notes.push(Note::Retired(voice))
            {
                *slot = Some(voice);
            }
        }
    }

    /// Fills `out` with interleaved stereo whose first frame is heard at `heard`.
    pub fn render(&mut self, out: &mut [f32], mut heard: u64) {
        self.params.beats.fetch_add(1, Relaxed);
        let open = self.params.open.load(Acquire);
        self.take_commands();
        let mut rest = out;
        while !rest.is_empty() {
            let mut frames = (rest.len() / 2).min(BLOCK);
            if !open && self.gate > 0.0 {
                frames = frames
                    .min((self.gate * self.quick as f32).ceil() as usize)
                    .max(1);
            }
            let (part, tail) = rest.split_at_mut(frames * 2);
            rest = tail;
            let length = frames as u64 * 1_000_000_000 / u64::from(self.rate);
            self.block(part, open, heard, length);
            heard += length;
        }
        self.report();
    }

    fn block(&mut self, out: &mut [f32], open: bool, heard: u64, length: u64) {
        out.fill(0.0);
        let before = self.current.as_ref().map(|v| (v.shared.id, v.position()));
        let nothing = self.current.is_none() && self.leaving.iter().flatten().next().is_none();
        if nothing || (!open && self.gate == 0.0) {
            self.gate = if open { 1.0 } else { 0.0 };
            self.volume = load(&self.params.volume);
            self.leaving
                .iter_mut()
                .flatten()
                .for_each(|v| v.fade = Fade::Dead);
            if let Some((_, at)) = before
                && let Some(voice) = &self.current
            {
                voice.shared.anchor.set(heard, length, at, at);
            }
            self.params.silent.store(true, Relaxed);
            self.params
                .tap_anchor
                .set(heard, length, self.tapped, self.tapped);
            return;
        }

        self.mix_leaving(out);
        self.mix_current(out);

        if let Some(voice) = &self.current {
            let to = voice.position();
            let from = match before {
                Some((id, at)) if id == voice.shared.id => at,
                _ => voice.shared.base.load(Relaxed),
            };
            voice.shared.anchor.set(heard, length, from.min(to), to);
            voice.shared.waiting.store(!voice.running, Relaxed);
        }
        self.finish(out, open, heard, length);
    }

    fn mix_leaving(&mut self, out: &mut [f32]) {
        let quick = self.quick;
        for voice in self.leaving.iter_mut().flatten() {
            if voice.fade != Fade::Dead && voice.add(out, quick) * 2 < out.len() {
                voice.fade = Fade::Dead;
            }
        }
    }

    fn mix_current(&mut self, out: &mut [f32]) {
        let frames = out.len() / 2;
        let mut at = 0;
        while at < frames {
            if !self.begin_current() {
                return;
            }
            let mut want = frames - at;
            match self.until_crossfade() {
                Some(0) => {
                    self.crossfade(&mut out[at * 2..]);
                    continue;
                }
                Some(left) => want = want.min(left),
                None => {}
            }
            let quick = self.quick;
            let Some(voice) = &mut self.current else {
                return;
            };
            let got = voice.add(&mut out[at * 2..(at + want) * 2], quick);
            at += got;
            if got == want {
                continue;
            }
            if !voice.exhausted() {
                voice.running = false;
                voice.dip = 0.0;
                return;
            }
            self.pass_the_end();
        }
    }

    /// False when there's no current song or it has nothing to play yet.
    fn begin_current(&mut self) -> bool {
        let quick = self.quick;
        let Some(voice) = &mut self.current else {
            return false;
        };
        if voice.running {
            return true;
        }
        if !voice.ready() {
            return false;
        }
        voice.running = true;
        if !voice.begun {
            voice.begun = true;
            let enter = voice.enter.max(quick);
            for old in self
                .leaving
                .iter_mut()
                .flatten()
                .filter(|v| v.fade == Fade::Hold)
            {
                old.fade.leave(enter);
                voice.fade = Fade::In { at: 0, len: enter };
            }
        }
        true
    }

    /// Frames until the next song has to start fading in.
    fn until_crossfade(&self) -> Option<usize> {
        let setting = u64::from(self.params.crossfade.load(Relaxed)) * u64::from(self.rate) / 1000;
        if setting == 0 {
            return None;
        }
        let next = self.next.as_ref().filter(|next| next.ready())?;
        let left = self.current.as_ref()?.remaining()?;
        Some(left.saturating_sub(self.fade_length(setting, next)) as usize)
    }

    fn fade_length(&self, setting: u64, next: &Voice) -> u64 {
        match next.shared.total.load(Relaxed) {
            0 => setting,
            total => setting.min((total as f64 * next.ratio() / 2.0) as u64),
        }
    }

    fn crossfade(&mut self, out: &mut [f32]) {
        let (Some(mut old), Some(mut next)) = (self.current.take(), self.next.take()) else {
            return;
        };
        let setting = u64::from(self.params.crossfade.load(Relaxed)) * u64::from(self.rate) / 1000;
        let left = old.remaining().unwrap_or(0);
        let len = left
            .min(self.fade_length(setting, &next))
            .max(u64::from(self.quick)) as u32;
        old.fade.leave(len);
        next.fade = Fade::In { at: 0, len };
        next.begun = true;
        next.running = true;
        if old.add(out, self.quick) * 2 < out.len() {
            old.fade = Fade::Dead;
        }
        self.note_advanced(&next);
        self.current = Some(next);
        self.put_leaving(old);
    }

    /// The current song has no more input.
    fn pass_the_end(&mut self) {
        let Some(voice) = &mut self.current else {
            return;
        };
        let shares_filter = |a: &Voice, b: &Voice| match (&a.resampler, &b.resampler) {
            (Some(a), Some(b)) => Arc::ptr_eq(&a.table, &b.table),
            _ => false,
        };
        match &mut self.next {
            // The filter runs on across the join, so nothing is lost between the songs.
            Some(next) if !voice.flushed && shares_filter(voice, next) => {
                std::mem::swap(&mut voice.resampler, &mut next.resampler);
            }
            _ => {
                if let Some(resampler) = voice.resampler.as_mut().filter(|_| !voice.flushed) {
                    resampler.flush();
                    voice.flushed = true;
                    return;
                }
            }
        }
        let Some(mut old) = self.current.take() else {
            return;
        };
        old.fade = Fade::Dead;
        if let Some(next) = self.next.take() {
            self.note_advanced(&next);
            self.current = Some(next);
        } else {
            self.ended = true;
            let _ = self.notes.push(Note::Ended {
                voice: old.shared.id,
                epoch: self.epoch,
            });
        }
        self.put_leaving(old);
    }

    fn finish(&mut self, out: &mut [f32], open: bool, heard: u64, length: u64) {
        let gate = if open { 1.0 } else { 0.0 };
        if self.gate != gate {
            let step = if open { 1.0 } else { -1.0 } / self.quick as f32;
            for frame in out.as_chunks_mut::<2>().0 {
                self.gate = (self.gate + step).clamp(0.0, 1.0);
                if self.gate < 1e-4 {
                    self.gate = 0.0;
                }
                frame[0] *= self.gate;
                frame[1] *= self.gate;
            }
        }
        self.eq.process(out, &self.params);

        let from = self.tapped;
        let mut silent = true;
        for frame in out.as_chunks::<2>().0 {
            let sample = (frame[0] + frame[1]) / 2.0;
            silent &= sample == 0.0;
            store(&self.params.tap[self.tapped as usize % TAP], sample);
            self.tapped += 1;
        }
        self.params.silent.store(silent, Relaxed);
        self.params.tap_anchor.set(heard, length, from, self.tapped);

        let target = load(&self.params.volume);
        if self.volume == target {
            if target != 1.0 {
                out.iter_mut().for_each(|x| *x *= target);
            }
            return;
        }
        let step = 33.0 / self.rate as f32;
        for frame in out.as_chunks_mut::<2>().0 {
            self.volume += (target - self.volume).clamp(-step, step);
            frame[0] *= self.volume;
            frame[1] *= self.volume;
        }
    }

    /// Whether `frames` more can be rendered without waiting for a decoder.
    #[cfg(test)]
    pub fn can_render(&self, frames: usize) -> bool {
        let enough = |voice: &Voice| {
            voice.shared.done.load(Acquire)
                || (voice.running || voice.ready())
                    && (voice.buffered() as f64 * voice.ratio()) as usize
                        > frames + 4 * self.quick as usize
        };
        self.commands.slots() == 0
            && self.current.iter().all(enough)
            && self.next.iter().all(Voice::ready)
            && self
                .leaving
                .iter()
                .flatten()
                .filter(|v| v.fade != Fade::Dead)
                .all(enough)
    }

    #[cfg(test)]
    pub fn has_current(&self) -> bool {
        self.current.is_some()
    }

    #[cfg(test)]
    pub fn has_next(&self) -> bool {
        self.next.is_some()
    }
}
