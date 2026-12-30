//! The thread that keeps the decoders, the mixer and the sound device going.

use crate::deck::{Deck, Job, Report};
use crate::mixer::{Command, Mixer, Note, Voice};
use crate::output::{Output, Stream};
use crate::resample::Table;
use crate::shared::{Params, VoiceShared};
use crate::{Event, Media, Snapshot, State};
use rtrb::{Consumer, Producer, PushError, RingBuffer};
use std::sync::atomic::Ordering::{Relaxed, Release};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

const MAX_EVENTS: usize = 256;

/// Times that tests shorten.
#[derive(Clone, Copy)]
pub struct Timing {
    pub tick: Duration,
    /// How long the device keeps running with nothing to play.
    pub rest: Duration,
    /// How long the device may go without asking for sound.
    pub stuck: Duration,
    /// How long to look for a device after losing one.
    pub search: Duration,
    /// First pause before a station is tried again.
    pub retry: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            tick: Duration::from_millis(40),
            rest: Duration::from_secs(3),
            stuck: Duration::from_secs(3),
            search: Duration::from_secs(10),
            retry: Duration::from_millis(500),
        }
    }
}

pub enum Ask {
    Play {
        token: u64,
        media: Media,
        start_ms: u64,
    },
    Prepare(Option<(u64, Media)>),
    Pause,
    Resume,
    Stop,
    Seek(u64),
}

pub enum Message {
    Ask(Ask),
    Deck(u64, Report),
    DeviceLost(u64),
    Quit,
}

#[derive(Clone, Default)]
pub enum Place {
    #[default]
    Start,
    At(u64),
    Playing(Arc<VoiceShared>),
}

impl Place {
    pub fn ms(&self) -> u64 {
        match self {
            Place::Start => 0,
            Place::At(ms) => *ms,
            Place::Playing(voice) => voice.position_ms(),
        }
    }
}

/// What the window sees. The locks are only ever held for a moment.
#[derive(Default)]
pub struct Front {
    inner: Mutex<Inner>,
}

#[derive(Default)]
pub struct Inner {
    /// Requests that the control thread hasn't handled. Until then the window's own idea of the
    /// state stands.
    pub waiting: u32,
    pub state: State,
    pub token: u64,
    pub duration_ms: u64,
    pub place: Place,
    pub live: bool,
    pub events: Vec<Event>,
}

impl Front {
    pub fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn snapshot(&self) -> Snapshot {
        let (state, token, duration_ms, place) = {
            let inner = self.lock();
            (
                inner.state,
                inner.token,
                inner.duration_ms,
                inner.place.clone(),
            )
        };
        let position_ms = if duration_ms > 0 {
            place.ms().min(duration_ms)
        } else {
            place.ms()
        };
        Snapshot {
            state,
            token,
            position_ms,
            duration_ms,
        }
    }
}

struct Song {
    id: u64,
    token: u64,
    live: bool,
    net: bool,
    deck: Deck,
    /// Sample rate and length in frames.
    opened: Option<(u32, u64)>,
    voice: Option<Arc<VoiceShared>>,
    start_ms: u64,
    broken: Option<String>,
    /// To connect to a station again.
    station: Option<Media>,
}

impl Song {
    fn voice_id(&self) -> Option<u64> {
        self.voice.as_ref().map(|voice| voice.id)
    }

    fn duration_ms(&self) -> u64 {
        self.opened
            .map_or(0, |(rate, total)| total * 1000 / u64::from(rate))
    }

    fn position_ms(&self) -> u64 {
        self.voice
            .as_ref()
            .map_or(self.start_ms, |voice| voice.position_ms())
    }
}

struct Next {
    token: u64,
    media: Media,
    song: Option<u64>,
    failed: Option<String>,
}

pub struct Control {
    pub inbox: Receiver<Message>,
    pub sender: Sender<Message>,
    pub output: Box<dyn Output>,
    pub timing: Timing,
    pub params: Arc<Params>,
    pub front: Arc<Front>,
    pub wake: Arc<dyn Fn() + Send + Sync>,
    mixer: Arc<Mutex<Mixer>>,
    commands: Producer<Command>,
    notes: Consumer<Note>,
    tables: Vec<(u32, u32, Arc<Table>)>,
    stream: Option<Box<dyn Stream>>,
    stream_id: u64,
    running: bool,
    songs: Vec<Song>,
    current: Option<u64>,
    next: Option<Next>,
    /// A paused station: it's connected again on resume.
    parked: Option<(u64, Media)>,
    paused: bool,
    epoch: u32,
    ids: u64,
    /// Crossfade that the opening song will make.
    enter: u32,
    seek: Option<u64>,
    idle_since: Option<Instant>,
    lost_since: Option<Instant>,
    look_again: Instant,
    beat: (u32, Instant),
    events: Vec<Event>,
    changed: bool,
}

impl Control {
    pub fn new(
        inbox: Receiver<Message>,
        sender: Sender<Message>,
        output: Box<dyn Output>,
        timing: Timing,
        params: Arc<Params>,
        front: Arc<Front>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        let (mixer, commands, notes) = Mixer::new(params.clone());
        Self {
            inbox,
            sender,
            output,
            timing,
            params,
            front,
            wake,
            mixer: Arc::new(Mutex::new(mixer)),
            commands,
            notes,
            tables: Vec::new(),
            stream: None,
            stream_id: 0,
            running: false,
            songs: Vec::new(),
            current: None,
            next: None,
            parked: None,
            paused: false,
            epoch: 0,
            ids: 0,
            enter: 0,
            seek: None,
            idle_since: None,
            lost_since: None,
            look_again: Instant::now(),
            beat: (0, Instant::now()),
            events: Vec::new(),
            changed: false,
        }
    }

    pub fn run(mut self) {
        loop {
            let first = if self.running || self.lost_since.is_some() {
                match self.inbox.recv_timeout(self.timing.tick) {
                    Ok(message) => Some(message),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            } else {
                match self.inbox.recv() {
                    Ok(message) => Some(message),
                    Err(_) => return,
                }
            };
            let mut asked = 0;
            let mut message = first;
            while let Some(now) = message {
                match now {
                    Message::Quit => return,
                    Message::Ask(ask) => {
                        asked += 1;
                        self.answer(ask);
                    }
                    Message::Deck(id, report) => self.on_report(id, report),
                    Message::DeviceLost(id) if id == self.stream_id => self.lose_device(),
                    Message::DeviceLost(_) => {}
                }
                self.read_notes();
                message = self.inbox.try_recv().ok();
            }
            if let Some(ms) = self.seek.take() {
                self.seek_to(ms);
            }
            self.tick();
            self.publish(asked);
        }
    }

    fn answer(&mut self, ask: Ask) {
        match ask {
            Ask::Play {
                token,
                media,
                start_ms,
            } => self.play(token, media, start_ms),
            Ask::Prepare(next) => self.prepare(next),
            Ask::Pause => {
                if self.current.is_some() {
                    self.paused = true;
                    self.params.open.store(false, Release);
                }
            }
            Ask::Resume => self.resume(),
            Ask::Stop => self.stop(),
            // Dragging the slider sends many of these; only the last one counts.
            Ask::Seek(ms) => self.seek = Some(ms),
        }
    }

    fn play(&mut self, token: u64, media: Media, start_ms: u64) {
        let audible =
            !self.paused && self.running && self.current().is_some_and(|song| song.voice.is_some());
        let crossfade = self.params.crossfade.load(Relaxed);
        self.seek = None;
        self.parked = None;
        self.next = None;
        self.epoch += 1;
        self.enter = 0;
        if audible && crossfade > 0 {
            self.enter = crossfade;
            self.send(Command::DropNext { epoch: self.epoch });
        } else {
            self.send(Command::Cut {
                drop_next: true,
                epoch: self.epoch,
            });
        }
        self.current = None;
        self.drop_unheard();
        self.unpause();
        self.current = Some(self.open(token, media, start_ms));
        self.start_device_or_fail();
    }

    fn unpause(&mut self) {
        self.paused = false;
        self.params.open.store(true, Release);
    }

    fn prepare(&mut self, next: Option<(u64, Media)>) {
        if self.next.take().is_some() {
            self.send(Command::DropNext { epoch: self.epoch });
            self.drop_unheard();
        }
        self.next = next.map(|(token, media)| Next {
            token,
            media,
            song: None,
            failed: None,
        });
    }

    fn resume(&mut self) {
        if !self.paused {
            return;
        }
        self.unpause();
        if let Some((token, media)) = self.parked.take() {
            self.current = Some(self.open(token, media, 0));
        }
        if self.current.is_some() {
            self.start_device_or_fail();
        }
    }

    fn stop(&mut self) {
        self.epoch += 1;
        self.send(Command::Cut {
            drop_next: true,
            epoch: self.epoch,
        });
        self.seek = None;
        self.parked = None;
        self.next = None;
        self.current = None;
        self.drop_unheard();
        self.unpause();
    }

    fn seek_to(&mut self, ms: u64) {
        let Some(song) = self.current().filter(|song| !song.live) else {
            return;
        };
        let (id, opened) = (song.id, song.opened.is_some());
        let length = song.duration_ms();
        let ms = if length > 0 { ms.min(length) } else { ms };
        self.epoch += 1;
        self.send(Command::Cut {
            drop_next: false,
            epoch: self.epoch,
        });
        self.enter = 0;
        if let Some(song) = self.song_mut(id) {
            song.start_ms = ms;
            song.broken = None;
        }
        if opened {
            self.start_voice(id, Some(ms));
        }
    }

    /// Starts reading a song and returns its number.
    fn open(&mut self, token: u64, media: Media, start_ms: u64) -> u64 {
        self.ids += 1;
        let id = self.ids;
        let sender = self.sender.clone();
        let (net, live) = match &media {
            Media::File(_) => (false, false),
            Media::Stream { live, .. } => (true, *live),
        };
        let start_ms = if live { 0 } else { start_ms };
        let station = live.then(|| media.clone());
        let deck = Deck::start(
            media,
            self.timing.retry,
            Arc::new(move |report| {
                let _ = sender.send(Message::Deck(id, report));
            }),
        );
        self.songs.push(Song {
            id,
            token,
            live,
            net,
            deck,
            opened: None,
            voice: None,
            start_ms,
            broken: None,
            station,
        });
        id
    }

    /// Gives a song a new ring and hands its other end to the mixer.
    fn start_voice(&mut self, id: u64, start_ms: Option<u64>) {
        let is_next = self.next.as_ref().is_some_and(|next| next.song == Some(id));
        if self.current != Some(id) && !is_next {
            return;
        }
        self.ids += 1;
        let voice_id = self.ids;
        let (enter, epoch) = (std::mem::take(&mut self.enter), self.epoch);
        let Some(song) = self.songs.iter_mut().find(|song| song.id == id) else {
            return;
        };
        let Some((rate, total)) = song.opened else {
            return;
        };
        let per_second = u64::from(rate);
        let (capacity, prebuffer) = match (song.net, song.live) {
            (false, _) => (per_second * 7 / 10, per_second / 20),
            (true, false) => (per_second, per_second / 4),
            (true, true) => (per_second, per_second / 2),
        };
        let base = start_ms.unwrap_or(song.start_ms) * per_second / 1000;
        let shared = Arc::new(VoiceShared::new(
            voice_id, rate, capacity, prebuffer, base, total,
        ));
        let (ring, reader) = RingBuffer::new(capacity as usize * 2);
        song.voice = Some(shared.clone());
        song.deck.give(Job {
            ring,
            shared: shared.clone(),
            start_ms,
        });
        let table = table(&mut self.tables, rate, self.params.rate.load(Relaxed));
        let voice = Voice::new(
            shared,
            reader,
            table,
            base > 0,
            if is_next {
                0
            } else {
                ms_to_frames(enter, self.params.rate.load(Relaxed))
            },
        );
        self.send(if is_next {
            Command::Next(voice)
        } else {
            Command::Play { voice, epoch }
        });
    }

    fn on_report(&mut self, id: u64, report: Report) {
        match report {
            Report::Opened { rate, total } => {
                let Some(song) = self.song_mut(id) else {
                    return;
                };
                let again = song.opened.is_some();
                song.opened = Some((rate, total));
                let start = if again { None } else { Some(song.start_ms) };
                self.start_voice(id, start);
            }
            Report::Title(title) => {
                let token = self
                    .current()
                    .filter(|song| song.id == id)
                    .map(|song| song.token);
                if let Some(token) = token {
                    self.emit(Event::StreamTitle { token, title });
                }
            }
            Report::Broken(message) => {
                if let Some(song) = self.song_mut(id) {
                    song.broken = Some(message);
                }
            }
            Report::Failed(message) => {
                if self.current == Some(id) {
                    self.fail(|token| Event::Failed { token, message });
                } else if let Some(next) = self.next.as_mut().filter(|next| next.song == Some(id)) {
                    next.failed = Some(message);
                    next.song = None;
                    self.send(Command::DropNext { epoch: self.epoch });
                }
                self.forget(id);
            }
        }
    }

    /// Reports the current song as failed and goes quiet.
    fn fail(&mut self, event: impl FnOnce(u64) -> Event) {
        let Some(token) = self.current().map(|song| song.token) else {
            return;
        };
        self.epoch += 1;
        self.send(Command::Cut {
            drop_next: true,
            epoch: self.epoch,
        });
        self.current = None;
        self.next = None;
        self.drop_unheard();
        self.emit(event(token));
    }

    fn read_notes(&mut self) {
        while let Ok(note) = self.notes.pop() {
            match note {
                Note::Advanced { voice, epoch } if epoch == self.epoch => {
                    let Some(song) = self
                        .songs
                        .iter()
                        .find(|song| song.voice_id() == Some(voice))
                    else {
                        continue;
                    };
                    let (id, token) = (song.id, song.token);
                    self.current = Some(id);
                    if self.next.as_ref().is_some_and(|next| next.song == Some(id)) {
                        self.next = None;
                    }
                    self.seek = None;
                    self.emit(Event::Advanced { token });
                }
                Note::Ended { voice, epoch } if epoch == self.epoch => self.on_ended(voice),
                Note::Advanced { .. } | Note::Ended { .. } => {}
                Note::Retired(voice) => {
                    let id = voice.shared.id;
                    drop(voice);
                    let Some(song) = self.songs.iter().find(|song| song.voice_id() == Some(id))
                    else {
                        continue;
                    };
                    let song_id = song.id;
                    if let Some(next) = self.next.as_mut().filter(|next| next.song == Some(song_id))
                    {
                        next.song = None;
                    }
                    if self.current != Some(song_id) {
                        self.forget(song_id);
                    }
                }
            }
        }
    }

    fn on_ended(&mut self, voice: u64) {
        let Some(song) = self.current().filter(|song| song.voice_id() == Some(voice)) else {
            return;
        };
        let (id, token) = (song.id, song.token);
        let broken = self.song_mut(id).and_then(|song| song.broken.take());
        let next_is_coming = |control: &Self| {
            let song = control.next.as_ref()?.song?;
            control
                .songs
                .iter()
                .find(|other| other.id == song)?
                .voice
                .as_ref()
                .map(|_| ())
        };
        if next_is_coming(self).is_some() {
            // It's on its way to the mixer, which takes it from there and reports that.
            return;
        }
        self.current = None;
        self.seek = None;
        match self.next.take() {
            Some(next) => {
                self.emit(Event::Advanced { token: next.token });
                if let Some(message) = next.failed {
                    self.emit(Event::Failed {
                        token: next.token,
                        message,
                    });
                    return;
                }
                self.enter = 0;
                let id = next
                    .song
                    .unwrap_or_else(|| self.open(next.token, next.media, 0));
                self.current = Some(id);
            }
            None => self.emit(match broken {
                Some(message) => Event::Failed { token, message },
                None => Event::Ended { token },
            }),
        }
        self.forget(id);
    }

    fn tick(&mut self) {
        self.read_notes();
        for song in &self.songs {
            if song.voice.as_ref().is_some_and(|voice| voice.is_low()) {
                song.deck.wake();
            }
        }
        self.open_next();
        if self.lost_since.is_some() {
            self.look_for_device();
        }
        self.watch_device();
        self.rest();
    }

    /// Opens the prepared song shortly before it's needed, to keep only one in memory.
    fn open_next(&mut self) {
        let Some(next) = self
            .next
            .as_ref()
            .filter(|next| next.song.is_none() && next.failed.is_none())
        else {
            return;
        };
        let Some(song) = self
            .current()
            .filter(|song| song.opened.is_some() && !song.live)
        else {
            return;
        };
        let lead = match next.media {
            Media::File(_) => 6_000,
            Media::Stream { .. } => 20_000,
        };
        let left = song.duration_ms().saturating_sub(song.position_ms());
        if song.duration_ms() > 0 && left > lead + u64::from(self.params.crossfade.load(Relaxed)) {
            return;
        }
        let (token, media) = (next.token, next.media.clone());
        let id = self.open(token, media, 0);
        if let Some(next) = &mut self.next {
            next.song = Some(id);
        }
    }

    fn rest(&mut self) {
        let next = self.next.as_ref().and_then(|next| next.song);
        let fading = |song: &Song| self.current != Some(song.id) && next != Some(song.id);
        let busy = self.current.is_some() && !self.paused || self.songs.iter().any(fading);
        if busy {
            self.idle_since = None;
            return;
        }
        let since = *self.idle_since.get_or_insert_with(Instant::now);
        if self.running && since.elapsed() >= self.timing.rest {
            self.running = false;
            if self
                .stream
                .as_ref()
                .is_some_and(|stream| stream.pause().is_err())
            {
                self.close_device();
            }
            self.park_station();
        }
    }

    /// A paused station would only fall behind, and use the network for it.
    fn park_station(&mut self) {
        let Some(song) = self.current().filter(|_| self.paused) else {
            return;
        };
        let (id, token) = (song.id, song.token);
        let Some(media) = song.station.clone() else {
            return;
        };
        self.epoch += 1;
        self.send(Command::Cut {
            drop_next: true,
            epoch: self.epoch,
        });
        self.current = None;
        self.read_notes();
        self.forget(id);
        self.parked = Some((token, media));
    }

    fn start_device_or_fail(&mut self) {
        self.lost_since = None;
        if let Err(message) = self.start_device() {
            self.fail(|token| Event::NoDevice { token, message });
        }
    }

    fn start_device(&mut self) -> Result<(), String> {
        self.idle_since = None;
        if self.running {
            return Ok(());
        }
        if let Some(stream) = &self.stream {
            if stream.play().is_ok() {
                self.set_running();
                return Ok(());
            }
            self.close_device();
        }
        self.stream_id += 1;
        let id = self.stream_id;
        let sender = Mutex::new(self.sender.clone());
        let on_lost = Box::new(move || {
            if let Ok(sender) = sender.lock() {
                let _ = sender.send(Message::DeviceLost(id));
            }
        });
        let (mixer, tables) = (self.mixer.clone(), &mut self.tables);
        let mut set_rate = |rate: u32| {
            let mut mixer = mixer.lock().unwrap_or_else(PoisonError::into_inner);
            mixer.set_rate(rate, |from| table(tables, from, rate));
        };
        let stream = self
            .output
            .open(self.mixer.clone(), &mut set_rate, on_lost)?;
        stream.play()?;
        self.stream = Some(stream);
        self.set_running();
        Ok(())
    }

    fn set_running(&mut self) {
        self.running = true;
        self.beat = (self.params.beats.load(Relaxed), Instant::now());
    }

    fn close_device(&mut self) {
        self.stream = None;
        self.running = false;
        // Whatever it still says is about the old device.
        self.stream_id += 1;
    }

    fn lose_device(&mut self) {
        let was_running = self.running;
        self.close_device();
        if was_running && self.current.is_some() && !self.paused {
            self.lost_since = Some(Instant::now());
        }
    }

    fn look_for_device(&mut self) {
        let Some(since) = self
            .lost_since
            .filter(|_| Instant::now() >= self.look_again)
        else {
            return;
        };
        if self.start_device().is_ok() {
            self.lost_since = None;
        } else if since.elapsed() > self.timing.search {
            self.lost_since = None;
            self.paused = true;
            self.params.open.store(false, Release);
        } else {
            self.look_again = Instant::now() + self.timing.tick * 12;
        }
    }

    fn watch_device(&mut self) {
        let beat = self.params.beats.load(Relaxed);
        if !self.running || beat != self.beat.0 {
            self.beat = (beat, Instant::now());
        } else if self.beat.1.elapsed() > self.timing.stuck {
            self.lose_device();
        }
    }

    fn send(&mut self, command: Command) {
        let mut command = command;
        if self.running {
            for _ in 0..50 {
                match self.commands.push(command) {
                    Ok(()) => return,
                    Err(PushError::Full(back)) => command = back,
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            self.close_device();
            self.lost_since = Some(Instant::now());
        }
        self.mixer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .apply_now(command);
    }

    fn current(&self) -> Option<&Song> {
        self.songs.iter().find(|song| Some(song.id) == self.current)
    }

    fn song_mut(&mut self, id: u64) -> Option<&mut Song> {
        self.songs.iter_mut().find(|song| song.id == id)
    }

    fn forget(&mut self, id: u64) {
        self.songs.retain(|song| song.id != id);
    }

    /// Drops the songs that the mixer has never seen. The others go when it returns them.
    fn drop_unheard(&mut self) {
        let next = self.next.as_ref().and_then(|next| next.song);
        let current = self.current;
        self.songs.retain(|song| {
            song.voice.is_some() || Some(song.id) == current || Some(song.id) == next
        });
    }

    /// The window gets it together with the state that goes with it.
    fn emit(&mut self, event: Event) {
        self.events.push(event);
        self.changed = true;
    }

    fn publish(&mut self, asked: u32) {
        let song = self.current();
        let voice = song.and_then(|song| song.voice.as_ref());
        let state = if self.paused && (song.is_some() || self.parked.is_some()) {
            State::Paused
        } else if song.is_none() {
            State::Idle
        } else if voice.is_some_and(|voice| !voice.waiting.load(Relaxed)) {
            State::Playing
        } else {
            State::Loading
        };
        let token = song
            .map(|song| song.token)
            .or(self.parked.as_ref().map(|(token, _)| *token))
            .unwrap_or(0);
        let duration_ms = song.map_or(0, Song::duration_ms);
        let live = song.is_some_and(|song| song.live) || self.parked.is_some();
        let place = match (song, voice) {
            (_, Some(voice)) => Place::Playing(voice.clone()),
            (Some(song), None) => Place::At(song.start_ms),
            (None, _) => Place::Start,
        };
        let mut front = self.front.lock();
        let room = MAX_EVENTS
            .saturating_sub(front.events.len())
            .min(self.events.len());
        front.events.extend(self.events.drain(..room));
        self.events.clear();
        front.waiting = front.waiting.saturating_sub(asked);
        if front.waiting == 0 {
            if (front.state, front.token, front.duration_ms) != (state, token, duration_ms) {
                self.changed = true;
            }
            front.state = state;
            front.token = token;
            front.duration_ms = duration_ms;
            front.live = live;
            if self.parked.is_none() {
                front.place = place;
            } else if let Place::Playing(voice) = &front.place {
                front.place = Place::At(voice.position_ms());
            }
        }
        drop(front);
        if std::mem::take(&mut self.changed) {
            (self.wake)();
        }
    }
}

fn ms_to_frames(ms: u32, rate: u32) -> u32 {
    (u64::from(ms) * u64::from(rate) / 1000) as u32
}

/// The filter between two rates, or none when they're the same. The last few are kept, because
/// songs share theirs.
fn table(tables: &mut Vec<(u32, u32, Arc<Table>)>, from: u32, to: u32) -> Option<Arc<Table>> {
    if from == to {
        return None;
    }
    if let Some((_, _, table)) = tables.iter().find(|(a, b, _)| (*a, *b) == (from, to)) {
        return Some(table.clone());
    }
    let table = Arc::new(Table::new(from, to));
    if tables.len() >= 2 {
        tables.remove(0);
    }
    tables.push((from, to, table.clone()));
    Some(table)
}
