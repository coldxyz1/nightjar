//! One thread per open song: reads, decodes and fills the ring that the mixer plays from.

use crate::Media;
use crate::decode::{self, Decoder, SeekResult};
use crate::shared::VoiceShared;
use rtrb::Producer;
use std::sync::atomic::{
    AtomicBool,
    Ordering::{Acquire, Relaxed, Release},
};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

const STACK: usize = 512 * 1024;
const LIVE_RETRIES: u32 = 6;
/// After this much good sound a station gets all its retries back.
const LIVE_GOOD: Duration = Duration::from_secs(20);

pub struct Job {
    pub ring: Producer<f32>,
    pub shared: Arc<VoiceShared>,
    /// `None` goes on from where the decoder is.
    pub start_ms: Option<u64>,
}

pub enum Report {
    /// The song can be played. Comes again when a station changes its sample rate.
    Opened {
        rate: u32,
        total: u64,
    },
    /// It can't be played at all.
    Failed(String),
    /// It stopped before its end. What's in the ring still plays.
    Broken(String),
    Title(String),
}

struct Link {
    cancel: Arc<AtomicBool>,
    has_job: AtomicBool,
    job: Mutex<Option<Job>>,
}

/// Dropping it stops the thread.
pub struct Deck {
    link: Arc<Link>,
    thread: Option<Thread>,
}

pub type Reporter = Arc<dyn Fn(Report) + Send + Sync>;

impl Deck {
    pub fn start(media: Media, retry: Duration, report: Reporter) -> Self {
        let link = Arc::new(Link {
            cancel: Arc::default(),
            has_job: AtomicBool::new(false),
            job: Mutex::new(None),
        });
        let theirs = link.clone();
        let on_error = report.clone();
        let spawned = thread::Builder::new()
            .name("nj-deck".into())
            .stack_size(STACK)
            .spawn(move || {
                let worker = Worker {
                    media,
                    link: theirs,
                    report,
                    retry,
                };
                if let Err(Stop::Failed(message)) = worker.run() {
                    (worker.report)(Report::Failed(message));
                }
            });
        let thread = match spawned {
            Ok(handle) => Some(handle.thread().clone()),
            Err(error) => {
                on_error(Report::Failed(format!("Can't start decoding: {error}")));
                None
            }
        };
        Self { link, thread }
    }

    pub fn give(&self, job: Job) {
        *self.link.job.lock().unwrap_or_else(PoisonError::into_inner) = Some(job);
        self.link.has_job.store(true, Release);
        self.wake();
    }

    pub fn wake(&self) {
        if let Some(thread) = &self.thread {
            thread.unpark();
        }
    }
}

impl Drop for Deck {
    fn drop(&mut self) {
        self.link.cancel.store(true, Relaxed);
        self.wake();
    }
}

enum Stop {
    Cancelled,
    Failed(String),
}

/// Why filling the ring ended.
enum End {
    /// There's a new job.
    Replaced,
    /// The ring is for another sample rate.
    NewRate,
    Finished,
    Broken(String),
}

struct Worker {
    media: Media,
    link: Arc<Link>,
    report: Reporter,
    retry: Duration,
}

impl Worker {
    fn run(&self) -> Result<(), Stop> {
        let mut decoder = self.open()?;
        self.announce(&decoder);
        let mut job = self.wait_for_job()?;
        let mut played = false;
        loop {
            let end = match self.fill(&mut decoder, &mut job, &mut played)? {
                End::Broken(message) if !played => return Err(Stop::Failed(message)),
                End::Broken(message) => {
                    (self.report)(Report::Broken(message));
                    End::Finished
                }
                End::Finished if !played && job.start_ms.unwrap_or(0) == 0 => {
                    return Err(Stop::Failed("There's no sound in this file.".into()));
                }
                end => end,
            };
            if let End::Finished = end {
                job.shared.done.store(true, Release);
            } else if let End::NewRate = end {
                self.announce(&decoder);
            }
            job = self.wait_for_job()?;
        }
    }

    fn open(&self) -> Result<Decoder, Stop> {
        if self.link.cancel.load(Relaxed) {
            return Err(Stop::Cancelled);
        }
        let report = self.report.clone();
        let result = decode::open(
            &self.media,
            &self.link.cancel,
            Arc::new(move |title| report(Report::Title(title))),
        );
        if self.link.cancel.load(Relaxed) {
            return Err(Stop::Cancelled);
        }
        result.map_err(Stop::Failed)
    }

    fn announce(&self, decoder: &Decoder) {
        let total = if self.is_live() { 0 } else { decoder.total };
        (self.report)(Report::Opened {
            rate: decoder.rate,
            total,
        });
    }

    fn is_live(&self) -> bool {
        matches!(self.media, Media::Stream { live: true, .. })
    }

    fn wait_for_job(&self) -> Result<Job, Stop> {
        loop {
            if self.link.cancel.load(Relaxed) {
                return Err(Stop::Cancelled);
            }
            if self.link.has_job.swap(false, Acquire)
                && let Some(job) = self
                    .link
                    .job
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .take()
            {
                return Ok(job);
            }
            thread::park();
        }
    }

    fn fill(&self, decoder: &mut Decoder, job: &mut Job, played: &mut bool) -> Result<End, Stop> {
        if let Some(ms) = job.start_ms.filter(|_| !self.is_live()) {
            match decoder.seek(ms) {
                Ok(SeekResult::Done) => {}
                Ok(SeekResult::End) => return Ok(End::Finished),
                Ok(SeekResult::StartOver) => {
                    *decoder = self.open()?;
                    decoder.skip_to(ms);
                }
                Err(message) => return Ok(End::Broken(message)),
            }
        }
        let mut tries = 0;
        let mut good_since = Instant::now();
        let mut placed = false;
        loop {
            if self.link.cancel.load(Relaxed) {
                return Err(Stop::Cancelled);
            }
            if self.link.has_job.load(Acquire) {
                return Ok(End::Replaced);
            }
            let end = match decoder.next() {
                Ok(true) => None,
                Ok(false) => Some(None),
                Err(message) => Some(Some(message)),
            };
            if let Some(message) = end {
                if !self.is_live() {
                    return Ok(message.map_or(End::Finished, End::Broken));
                }
                if good_since.elapsed() > LIVE_GOOD {
                    tries = 0;
                }
                *decoder = self.reconnect(&mut tries, message)?;
                good_since = Instant::now();
                continue;
            }
            if decoder.rate != job.shared.rate {
                return Ok(End::NewRate);
            }
            if decoder.out.is_empty() {
                continue;
            }
            if !placed {
                placed = true;
                if !self.is_live() {
                    job.shared.base.store(decoder.out_at, Relaxed);
                }
            }
            *played = true;
            if !self.write(&decoder.out, job)? {
                return Ok(End::Replaced);
            }
        }
    }

    /// False when a new job makes the rest pointless.
    fn write(&self, mut samples: &[f32], job: &mut Job) -> Result<bool, Stop> {
        while !samples.is_empty() {
            let (_, rest) = job.ring.push_partial_slice(samples);
            if rest.len() < samples.len() {
                let frames = (samples.len() - rest.len()) as u64 / 2;
                job.shared.written.fetch_add(frames, Relaxed);
                samples = rest;
                continue;
            }
            thread::park();
            if self.link.cancel.load(Relaxed) {
                return Err(Stop::Cancelled);
            }
            if self.link.has_job.load(Acquire) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn reconnect(&self, tries: &mut u32, message: Option<String>) -> Result<Decoder, Stop> {
        let mut message = message.unwrap_or_else(|| "The station stopped sending.".into());
        while *tries < LIVE_RETRIES {
            let until = Instant::now() + self.retry * (1 << *tries);
            *tries += 1;
            while let Some(left) = until.checked_duration_since(Instant::now()) {
                if self.link.cancel.load(Relaxed) {
                    return Err(Stop::Cancelled);
                }
                thread::park_timeout(left);
            }
            match self.open() {
                Ok(decoder) => return Ok(decoder),
                Err(Stop::Failed(error)) => message = error,
                Err(stop) => return Err(stop),
            }
        }
        Err(Stop::Failed(message))
    }
}
