//! A fake sound device that tests pull from, and a small web server.

use crate::control::Timing;
use crate::mixer::Mixer;
use crate::output::{OnLost, Output, Stream};
use crate::shared::now_ns;
use crate::{Engine, Event, Media, State};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Counts memory, and catches the audio callback using it.
struct Counting;

pub static USED: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static IN_CALLBACK: Cell<bool> = const { Cell::new(false) };
    static CAUGHT: Cell<u32> = const { Cell::new(0) };
}

fn catch() {
    if IN_CALLBACK.try_with(Cell::get).unwrap_or(false) {
        CAUGHT.with(|caught| caught.set(caught.get() + 1));
    }
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        catch();
        USED.fetch_add(layout.size(), SeqCst);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        catch();
        USED.fetch_sub(layout.size(), SeqCst);
        unsafe { System.dealloc(at, layout) }
    }
}

#[global_allocator]
static MEMORY: Counting = Counting;

#[derive(Default)]
pub struct Sink {
    mixer: Mutex<Option<Arc<Mutex<Mixer>>>>,
    on_lost: Mutex<Option<OnLost>>,
    pub rate: AtomicU32,
    pub running: AtomicBool,
    pub missing: AtomicBool,
    pub opens: AtomicU32,
    pub delay_ms: AtomicU64,
}

struct FakeOutput(Arc<Sink>);

struct FakeStream(Arc<Sink>);

impl Output for FakeOutput {
    fn open(
        &mut self,
        mixer: Arc<Mutex<Mixer>>,
        set_rate: &mut dyn FnMut(u32),
        on_lost: OnLost,
    ) -> Result<Box<dyn Stream>, String> {
        if self.0.missing.load(SeqCst) {
            return Err("There's no sound device.".into());
        }
        set_rate(self.0.rate.load(SeqCst));
        *self.0.mixer.lock().unwrap() = Some(mixer);
        *self.0.on_lost.lock().unwrap() = Some(on_lost);
        self.0.opens.fetch_add(1, SeqCst);
        Ok(Box::new(FakeStream(self.0.clone())))
    }
}

impl Stream for FakeStream {
    fn play(&self) -> Result<(), String> {
        self.0.running.store(true, SeqCst);
        Ok(())
    }

    fn pause(&self) -> Result<(), String> {
        self.0.running.store(false, SeqCst);
        Ok(())
    }
}

impl Drop for FakeStream {
    fn drop(&mut self) {
        self.0.running.store(false, SeqCst);
    }
}

pub struct Rig {
    pub engine: Engine,
    pub sink: Arc<Sink>,
    pub wakes: Arc<AtomicU32>,
    pub events: Mutex<Vec<Event>>,
}

pub const TIMING: Timing = Timing {
    tick: Duration::from_millis(2),
    rest: Duration::from_millis(150),
    stuck: Duration::from_secs(3600),
    search: Duration::from_millis(400),
    retry: Duration::from_millis(20),
};

impl Rig {
    pub fn new(rate: u32) -> Self {
        Self::with(rate, TIMING)
    }

    pub fn with(rate: u32, timing: Timing) -> Self {
        let sink = Arc::new(Sink::default());
        sink.rate.store(rate, SeqCst);
        let wakes = Arc::new(AtomicU32::new(0));
        let counter = wakes.clone();
        let wake = Arc::new(move || {
            counter.fetch_add(1, SeqCst);
        });
        let engine = Engine::with(Box::new(FakeOutput(sink.clone())), timing, wake);
        Self {
            engine,
            sink,
            wakes,
            events: Mutex::default(),
        }
    }

    pub fn until(&self, what: &str, mut done: impl FnMut() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(
                start.elapsed() < Duration::from_secs(8),
                "waited too long for: {what}; {:?}",
                self.engine.snapshot()
            );
            std::thread::sleep(Duration::from_micros(300));
        }
    }

    fn mixer(&self) -> Option<Arc<Mutex<Mixer>>> {
        self.sink.mixer.lock().unwrap().clone()
    }

    /// What the device would do, without waiting for anything.
    pub fn pull_now(&self, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0; frames * 2];
        if !self.sink.running.load(SeqCst) {
            return out;
        }
        if let Some(mixer) = self.mixer() {
            let mut mixer = mixer.lock().unwrap();
            let heard = now_ns() + self.sink.delay_ms.load(SeqCst) * 1_000_000;
            IN_CALLBACK.set(true);
            mixer.render(&mut out, heard);
            IN_CALLBACK.set(false);
            assert_eq!(CAUGHT.replace(0), 0, "the callback allocated or freed");
        }
        out
    }

    /// Like `pull_now`, but gives the decoders the time they'd have at normal speed.
    pub fn pull(&self, frames: usize) -> Vec<f32> {
        let mut out = Vec::with_capacity(frames * 2);
        while out.len() < frames * 2 {
            let n = (frames - out.len() / 2).min(128);
            self.until("sound", || {
                self.pull_now(0);
                self.mixer()
                    .is_none_or(|mixer| mixer.lock().unwrap().can_render(n))
            });
            out.extend(self.pull_now(n));
        }
        out
    }

    /// Pulls in real time until `done`, and returns everything heard.
    pub fn pull_until(&self, what: &str, mut done: impl FnMut(&Self) -> bool) -> Vec<f32> {
        let mut out = Vec::new();
        self.until(what, || {
            out.extend(self.pull_now(64));
            done(self)
        });
        out
    }

    pub fn play_file(&self, token: u64, path: &Path, start_ms: u64) {
        self.play(token, Media::File(path.into()), start_ms);
    }

    /// Plays and waits until the next frame pulled is the first of the song.
    pub fn play(&self, token: u64, media: Media, start_ms: u64) {
        self.engine.play(token, media, start_ms);
        self.until("the first sound", || {
            self.pull_now(0);
            self.mixer().is_some_and(|mixer| {
                let mixer = mixer.lock().unwrap();
                mixer.has_current() && mixer.can_render(1)
            })
        });
    }

    pub fn wait_for_next(&self) {
        self.until("the next song", || {
            self.pull_now(0);
            self.mixer()
                .is_some_and(|mixer| mixer.lock().unwrap().has_next())
        });
    }

    pub fn wait_for_state(&self, state: State) {
        self.until(&format!("{state:?}"), || {
            self.engine.snapshot().state == state && self.engine.is_settled()
        });
    }

    pub fn wait_for_event(&self, wanted: impl Fn(&Event) -> bool) {
        self.pull_until("an event", |rig| rig.saw(&wanted));
    }

    pub fn saw(&self, wanted: impl Fn(&Event) -> bool) -> bool {
        let mut events = self.events.lock().unwrap();
        events.extend(self.engine.events());
        events.iter().any(wanted)
    }

    pub fn lose_device(&self) {
        self.sink.running.store(false, SeqCst);
        self.sink.on_lost.lock().unwrap().as_ref().unwrap()();
    }
}

pub fn left(audio: &[f32]) -> Vec<f32> {
    audio
        .as_chunks::<2>()
        .0
        .iter()
        .map(|frame| frame[0])
        .collect()
}

pub fn biggest_jump(audio: &[f32]) -> f32 {
    left(audio)
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).abs())
        .fold(0.0, f32::max)
}

pub fn peak(audio: &[f32]) -> f32 {
    audio.iter().fold(0.0, |peak, x| peak.max(x.abs()))
}

pub fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join(name)
}

/// A file that's deleted at the end.
pub struct Temp(pub PathBuf);

impl Temp {
    pub fn new(name: &str, data: &[u8]) -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let count = COUNT.fetch_add(1, SeqCst);
        let path =
            std::env::temp_dir().join(format!("nj-engine-{}-{count}-{name}", std::process::id()));
        std::fs::write(&path, data).unwrap();
        Self(path)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub fn wav_bytes(rate: u32, channels: u16, samples: &[i16]) -> Vec<u8> {
    let size = samples.len() as u32 * 2;
    let mut data = Vec::new();
    data.extend(b"RIFF");
    data.extend((36 + size).to_le_bytes());
    data.extend(b"WAVEfmt ");
    data.extend(16u32.to_le_bytes());
    data.extend(1u16.to_le_bytes());
    data.extend(channels.to_le_bytes());
    data.extend(rate.to_le_bytes());
    data.extend((rate * u32::from(channels) * 2).to_le_bytes());
    data.extend((channels * 2).to_le_bytes());
    data.extend(16u16.to_le_bytes());
    data.extend(b"data");
    data.extend(size.to_le_bytes());
    data.extend(samples.iter().flat_map(|x| x.to_le_bytes()));
    data
}

/// A stereo WAV with the same sound on both sides.
pub fn wav(rate: u32, frames: usize, mut sample: impl FnMut(usize) -> f32) -> Temp {
    let samples: Vec<i16> = (0..frames)
        .flat_map(|i| [(sample(i) * 32768.0).round() as i16; 2])
        .collect();
    Temp::new("a.wav", &wav_bytes(rate, 2, &samples))
}

pub struct Server {
    pub address: String,
    pub requests: Arc<Mutex<Vec<String>>>,
}

/// Answers every request with `answer`, which gets the request's head in lower case.
pub fn serve(answer: impl Fn(&str, &mut TcpStream) + Send + Sync + 'static) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let requests = Arc::new(Mutex::new(Vec::new()));
    let log = requests.clone();
    let answer = Arc::new(answer);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let (answer, log) = (answer.clone(), log.clone());
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut head = String::new();
                while reader.read_line(&mut head).is_ok_and(|n| n > 2) {}
                let head = head.to_ascii_lowercase();
                log.lock().unwrap().push(head.clone());
                answer(&head, &mut stream);
            });
        }
    });
    Server { address, requests }
}

pub fn send(stream: &mut TcpStream, status: &str, headers: &str, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n{headers}\r\n",
        body.len()
    );
    let _ = stream
        .write_all(head.as_bytes())
        .and_then(|()| stream.write_all(body));
}

/// Where a `range: bytes=N-` header asks to start.
pub fn range(head: &str) -> Option<usize> {
    head.split("bytes=").nth(1)?.split('-').next()?.parse().ok()
}
