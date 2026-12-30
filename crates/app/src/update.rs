//! Looks for new versions of Nightjar and puts them in place while the music plays.

use crate::app::{App, Msg};
use crate::lang::t;
use nj_sources::{self as src, update::Release};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const EVERY: Duration = Duration::from_secs(4 * 60 * 60);

#[derive(Default)]
pub enum State {
    #[default]
    Idle,
    Looking,
    UpToDate,
    Found(Release),
    /// Bytes so far, and all of them.
    Getting(Release, u64),
    /// It's in place and runs from the next start.
    Ready(String),
    Failed(String),
}

#[derive(Default)]
pub struct Updates {
    pub state: State,
    next: Option<Instant>,
    /// The person pressed the button, so problems are worth telling about.
    asked: bool,
}

static PROGRAM: OnceLock<PathBuf> = OnceLock::new();
static RESTART: AtomicBool = AtomicBool::new(false);

/// Called first thing, because the running program is renamed during an update.
pub fn remember_program() {
    if let Ok(p) = std::env::current_exe() {
        let _ = PROGRAM.set(p);
    }
}

/// Only the programs from the releases replace themselves, not ones people build on their own.
pub fn supported() -> bool {
    option_env!("NIGHTJAR_RELEASE").is_some() && PROGRAM.get().is_some()
}

/// Called last. Starts the new version if that was asked for.
pub fn restart_if_asked() {
    if RESTART.load(Ordering::Relaxed)
        && let Some(p) = PROGRAM.get()
    {
        let _ = std::process::Command::new(p).spawn();
    }
}

/// `Nightjar --update`: updates without a window.
pub fn now() {
    let fail = |why: String| -> ! {
        println!("{why}");
        std::process::exit(1)
    };
    let Some(program) = PROGRAM.get().filter(|_| supported()) else { fail("This version doesn't update itself.".into()) };
    match src::update::check(VERSION) {
        Err(e) => fail(e.0),
        Ok(None) => println!("Nightjar {VERSION} is the newest version."),
        Ok(Some(r)) => match src::update::install(&r, program, &starts, &|_, _| ()) {
            Err(e) => fail(e.0),
            Ok(()) => println!("Nightjar was updated from {VERSION} to {}.", r.version),
        },
    }
}

impl App {
    /// The first start of a version, and the leftovers of the one before.
    pub fn greet_version(&mut self, first_ever: bool) {
        if !supported() {
            return;
        }
        if self.settings.version != VERSION {
            if !first_ever && !self.settings.version.is_empty() {
                self.say(t(format!("Nightjar was updated to {VERSION}."), format!("A Nightjar frissült: {VERSION}.")), false);
            }
            self.settings.version = VERSION.into();
            self.save();
        }
        self.updates.next = Some(Instant::now() + Duration::from_secs(5));
        self.jobs.run(|| {
            if let Some(p) = PROGRAM.get() {
                src::update::clean_up(p);
            }
        });
    }

    pub fn look_for_update(&mut self, asked: bool) {
        if !supported() || matches!(self.updates.state, State::Looking | State::Getting(..) | State::Ready(_)) {
            return;
        }
        self.updates.asked = asked;
        self.updates.next = Some(Instant::now() + EVERY);
        self.updates.state = State::Looking;
        self.work(|| Msg::Release(src::update::check(VERSION)));
    }

    /// Runs with every frame, and wakes the app for the next look.
    pub fn update_when_due(&mut self) {
        let Some(at) = self.updates.next else { return };
        let now = Instant::now();
        if at <= now {
            self.updates.next = Some(now + EVERY);
            self.look_for_update(false);
        } else {
            self.ctx.request_repaint_after(at - now);
        }
    }

    pub fn take_release(&mut self, r: src::Result<Option<Release>>) {
        self.updates.state = match r {
            Ok(None) => State::UpToDate,
            Ok(Some(r)) => {
                self.updates.state = State::Found(r);
                if self.settings.auto_update {
                    self.get_update();
                }
                return;
            }
            Err(e) if self.updates.asked => State::Failed(e.0),
            Err(_) => State::Idle,
        };
    }

    pub fn get_update_if_found(&mut self) {
        if matches!(self.updates.state, State::Found(_)) {
            self.get_update();
        }
    }

    pub fn get_update(&mut self) {
        let (State::Found(r), Some(program)) = (std::mem::take(&mut self.updates.state), PROGRAM.get()) else { return };
        self.updates.state = State::Getting(r.clone(), 0);
        let (tx, ctx) = (self.sender(), self.ctx.clone());
        self.work(move || {
            let last = std::cell::Cell::new(Instant::now());
            let result = src::update::install(&r, program, &starts, &|done, _| {
                if last.get().elapsed() > Duration::from_millis(200) {
                    last.set(Instant::now());
                    let _ = tx.send(Msg::UpdateBytes(done));
                    ctx.request_repaint();
                }
            });
            Msg::Updated(result.map(|()| r.version.to_string()))
        });
    }

    pub fn updated(&mut self, r: src::Result<String>) {
        self.updates.state = match r {
            Ok(v) => {
                self.say(t(format!("Nightjar {v} is ready. It starts the next time you open the app."), format!("A Nightjar {v} készen áll. A következő indításkor már az fut.")), false);
                State::Ready(v)
            }
            Err(e) => State::Failed(e.0),
        };
    }

    pub fn restart(&mut self) {
        RESTART.store(true, Ordering::Relaxed);
        self.ask(crate::shell::Ask::Quit);
    }
}

/// Whether a program runs here at all, so that a bad one never takes this one's place.
fn starts(program: &std::path::Path) -> bool {
    let mut c = std::process::Command::new(program);
    c.arg("--version").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    let Ok(mut child) = c.spawn() else { return false };
    // A virus scanner can take a while with a program it doesn't know.
    for _ in 0..600 {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}
