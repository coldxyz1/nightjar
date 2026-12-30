//! Plays Spotify through Soloist, Spotify's own headless player, over its local WebSocket.
//! It needs Premium and the person's own API key, and is always downloaded from Spotify.

mod install;
mod process;
mod state;

use crate::json::Json;
use crate::{Error, Result, err};
use nj_core::Track;
use process::Process;
use serde_json::{Value, json};
use state::State;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};
use tungstenite::protocol::{Role, WebSocketConfig};
use tungstenite::{Message, WebSocket};

const MAX_RESTARTS: u32 = 3;
/// A process that ran this long gets its restarts back.
const HEALTHY: Duration = Duration::from_secs(5 * 60);
const PORT_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a known account may take to sign in again before the person is asked to pair.
const SIGN_IN_GRACE: Duration = Duration::from_secs(4);
/// Written next to Soloist's own data once an account has been paired.
const PAIRED_MARK: &str = "nightjar-paired";
const NO_START: &str = "Spotify's player couldn't start. Check your API key in Settings, and that \
    Nightjar isn't already open.";

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Phase {
    #[default]
    Starting,
    /// The person has to pick "Nightjar" in the device list of the Spotify app.
    NeedsPairing,
    Ready,
    /// The download is over 90 days old. Install it again.
    Expired,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Snapshot {
    pub phase: Phase,
    pub playing: bool,
    pub buffering: bool,
    /// Moves on by itself while a song plays.
    pub position_ms: u64,
    pub duration_ms: u64,
    pub uri: String,
    pub track: Option<Track>,
    pub volume: u8,
    /// Such as "Lossless 24-bit", or empty when unknown.
    pub quality: String,
    /// A song added with `queue` waits to be played.
    pub queued: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    TrackChanged {
        uri: String,
    },
    /// Playback ended while Nightjar was the active device.
    Stopped,
    Error(String),
}

/// Downloads Soloist from Spotify into `dir` and returns the program's path. Also updates it.
/// `progress` gets the bytes so far and the total, when known.
pub fn install(dir: &Path, progress: &dyn Fn(u64, Option<u64>)) -> Result<PathBuf> {
    install::install(dir, progress)
}

/// The program that `install` put into `dir`, if there is one.
pub fn installed(dir: &Path) -> Option<PathBuf> {
    install::installed(dir)
}

/// Hands the API key to Soloist, which keeps it in `data_dir`.
pub fn save_key(exe: &Path, data_dir: &Path, key: &str) -> Result<()> {
    let key = key.trim();
    if key.is_empty() || key.len() > 4096 || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return err("That isn't a Soloist API key. Copy it again from developer.spotify.com.");
    }
    std::fs::create_dir_all(data_dir)
        .map_err(|_| Error("Nightjar couldn't write to its folder. Check your disk.".into()))?;
    match process::setup_key(exe, data_dir, key) {
        Ok(Some(0)) => Ok(()),
        Ok(Some(process::EXPIRED)) => {
            err("This version of Spotify's player is too old. Download it again in Settings.")
        }
        Ok(_) => err("Spotify's player didn't take the API key. Copy it again and retry."),
        Err(_) => err("Spotify's player couldn't start. Download it again in Settings."),
    }
}

/// A running Soloist. The methods never wait for it. Dropping this stops it.
pub struct Soloist {
    shared: Arc<Shared>,
    thread: Thread,
}

struct Shared {
    state: Mutex<State>,
    writer: Mutex<Option<Writer>>,
    process: Mutex<Option<Process>>,
    stop: AtomicBool,
    wake: Arc<dyn Fn() + Send + Sync>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Soloist {
    /// `wake` is called from another thread whenever the snapshot or the events change.
    pub fn start(
        exe: PathBuf,
        data_dir: PathBuf,
        cache_dir: PathBuf,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Soloist {
        let shared = Arc::new(Shared {
            state: Mutex::new(State::new()),
            writer: Mutex::new(None),
            process: Mutex::new(None),
            stop: AtomicBool::new(false),
            wake,
        });
        let keeper = Keeper {
            shared: shared.clone(),
            exe,
            data_dir,
            cache_dir,
        };
        let started = thread::Builder::new()
            .name("soloist".into())
            .stack_size(512 * 1024)
            .spawn(move || keeper.run());
        let thread = match started {
            Ok(handle) => handle.thread().clone(),
            Err(_) => {
                lock(&shared.state).phase = Phase::Failed(NO_START.into());
                thread::current()
            }
        };
        Soloist { shared, thread }
    }

    pub fn snapshot(&self) -> Snapshot {
        lock(&self.shared.state).snapshot(Instant::now())
    }

    /// What happened since the last call.
    pub fn events(&self) -> Vec<Event> {
        lock(&self.shared.state).take_events()
    }

    /// Plays a song, an album or a playlist from the start.
    pub fn play(&self, uri: &str) {
        if !uri.starts_with("spotify:") {
            lock(&self.shared.state).report("Spotify can't play this.".into());
            (self.shared.wake)();
            return;
        }
        self.shared
            .start_playing(json!({"command": "play", "uri": uri}));
    }

    pub fn resume(&self) {
        self.shared.start_playing(json!({"command": "play"}));
    }

    pub fn pause(&self) {
        self.shared.request(json!({"command": "pause"}));
    }

    pub fn next(&self) {
        self.shared.request(json!({"command": "skip_next"}));
    }

    pub fn previous(&self) {
        self.shared.request(json!({"command": "skip_prev"}));
    }

    pub fn seek(&self, ms: u64) {
        lock(&self.shared.state).moved_to(ms, Instant::now());
        self.shared
            .request(json!({"command": "seek", "position_ms": ms}));
    }

    pub fn set_volume(&self, volume: u8) {
        let volume = volume.min(100);
        let ready = {
            let mut state = lock(&self.shared.state);
            state.volume = volume;
            // Otherwise it's sent once Soloist is ready.
            state.phase == Phase::Ready
        };
        if ready {
            self.shared
                .request(json!({"command": "set_volume", "volume": volume}));
        }
    }

    /// Plays a song after the current one.
    pub fn queue(&self, uri: &str) {
        self.shared
            .request(json!({"command": "add_to_queue", "uri": uri}));
    }
}

impl Drop for Soloist {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        // `Keeper::spawn` checks `stop` under the same lock, so nothing starts after this.
        if let Some(process) = lock(&self.shared.process).take() {
            process.stop();
        }
        self.shared.disconnect();
        self.thread.unpark();
    }
}

impl Shared {
    fn start_playing(&self, command: Value) {
        if !lock(&self.state).active {
            self.request(json!({"command": "activate"}));
        }
        self.request(command);
    }

    /// Sends a command, or keeps it for a moment when Soloist isn't ready yet.
    fn request(&self, command: Value) {
        {
            let mut state = lock(&self.state);
            if state.phase != Phase::Ready {
                state.keep(command, Instant::now());
                return;
            }
            state.expect_answer(&command, false);
        }
        self.send(command);
    }

    fn send(&self, mut command: Value) {
        command["type"] = "command".into();
        let mut writer = lock(&self.writer);
        let sent = writer
            .as_mut()
            .map(|w| w.send(Message::text(command.to_string())));
        if let Some(Err(_)) = sent {
            drop(writer);
            // The reading side notices and connects again.
            self.disconnect();
        }
    }

    fn disconnect(&self) {
        if let Some(writer) = lock(&self.writer).take() {
            let _ = writer.get_ref().read.shutdown(Shutdown::Both);
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    fn set_phase(&self, phase: Phase) {
        lock(&self.state).phase = phase;
        (self.wake)();
    }
}

type Writer = WebSocket<Link>;

/// Two sockets share one connection: one reads, the other sends commands. Whole frames are
/// written under a lock, because the reading side also answers pings.
struct Link {
    read: TcpStream,
    write: Arc<Mutex<TcpStream>>,
}

impl Link {
    fn try_clone(&self) -> io::Result<Link> {
        Ok(Link {
            read: self.read.try_clone()?,
            write: self.write.clone(),
        })
    }
}

impl Read for Link {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.read.read(buffer)
    }
}

impl Write for Link {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        lock(&self.write).write_all(bytes)?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn limits() -> WebSocketConfig {
    WebSocketConfig::default()
        .read_buffer_size(16 * 1024)
        .write_buffer_size(0)
        .max_message_size(Some(4 * 1024 * 1024))
        .max_frame_size(Some(4 * 1024 * 1024))
}

/// Keeps Soloist running and reads what it says.
struct Keeper {
    shared: Arc<Shared>,
    exe: PathBuf,
    data_dir: PathBuf,
    cache_dir: PathBuf,
}

impl Keeper {
    fn run(self) {
        if !self.exe.exists() {
            let message = "Spotify's player isn't installed. Download it in Settings.";
            return self.shared.set_phase(Phase::Failed(message.into()));
        }
        let mut restarts = 0;
        loop {
            let started = Instant::now();
            let code = self.run_once(started);
            if self.shared.stopped() {
                return;
            }
            if code == Some(process::EXPIRED) {
                lock(&self.shared.state).ended();
                return self.shared.set_phase(Phase::Expired);
            }
            if started.elapsed() > HEALTHY {
                restarts = 0;
            }
            let was_ready = lock(&self.shared.state).ended();
            if restarts == MAX_RESTARTS {
                let message = if was_ready {
                    "Spotify's player keeps stopping. Restart Nightjar, or download the player \
                     again in Settings."
                } else {
                    NO_START
                };
                return self.shared.set_phase(Phase::Failed(message.into()));
            }
            self.shared.set_phase(Phase::Starting);
            self.pause(Duration::from_secs(1 << restarts));
            restarts += 1;
        }
    }

    /// Runs Soloist until it ends and returns its exit code.
    fn run_once(&self, started: Instant) -> Option<i32> {
        let port_file = self.data_dir.join("ws.port");
        let _ = std::fs::remove_file(&port_file);
        let _ = std::fs::remove_file(self.data_dir.join("ws.addr"));
        self.spawn().ok()?;
        while self.running() {
            let connected = self
                .find_port(&port_file, started)
                .and_then(|port| self.connect(port).ok())
                .map(|socket| self.listen(socket, started));
            self.shared.disconnect();
            if connected.is_none() && started.elapsed() > PORT_TIMEOUT {
                break;
            }
            // A process that is ending closes its socket a moment before.
            self.pause(Duration::from_millis(200));
        }
        lock(&self.shared.process).take().and_then(Process::stop)
    }

    fn spawn(&self) -> io::Result<()> {
        let volume = lock(&self.shared.state).volume;
        let mut slot = lock(&self.shared.process);
        if self.shared.stopped() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        std::fs::create_dir_all(&self.data_dir)?;
        std::fs::create_dir_all(&self.cache_dir)?;
        *slot = Some(process::start(
            &self.exe,
            &self.data_dir,
            &self.cache_dir,
            volume,
        )?);
        Ok(())
    }

    fn running(&self) -> bool {
        !self.shared.stopped()
            && lock(&self.shared.process)
                .as_mut()
                .is_some_and(Process::is_running)
    }

    /// Waits until Soloist has written its port.
    fn find_port(&self, file: &Path, started: Instant) -> Option<u16> {
        loop {
            let port = std::fs::read_to_string(file)
                .ok()
                .and_then(|text| text.trim().parse().ok());
            if port.is_some() || !self.running() || started.elapsed() > PORT_TIMEOUT {
                return port;
            }
            self.pause(Duration::from_millis(50));
        }
    }

    fn connect(&self, port: u16) -> io::Result<WebSocket<Link>> {
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        stream.set_write_timeout(Some(Duration::from_millis(500)))?;
        let link = Link {
            read: stream.try_clone()?,
            write: Arc::new(Mutex::new(stream)),
        };
        let writer = link.try_clone()?;
        let address = format!("ws://127.0.0.1:{port}/");
        let (socket, _) = tungstenite::client::client_with_config(address, link, Some(limits()))
            .map_err(|e| io::Error::other(e.to_string()))?;
        *lock(&self.shared.writer) = Some(WebSocket::from_raw_socket(
            writer,
            Role::Client,
            Some(limits()),
        ));
        if self.shared.stopped() {
            self.shared.disconnect();
        }
        Ok(socket)
    }

    /// Reads messages until the connection ends.
    fn listen(&self, mut socket: WebSocket<Link>, started: Instant) {
        let known = self.data_dir.join(PAIRED_MARK).exists();
        let ask_at = started + if known { SIGN_IN_GRACE } else { Duration::ZERO };
        lock(&self.shared.state).connected();
        loop {
            // Only waits with a limit while the phase may change by itself.
            let grace = lock(&self.shared.state).signed_out.then(|| {
                ask_at
                    .saturating_duration_since(Instant::now())
                    .max(Duration::from_millis(1))
            });
            let waiting = grace.filter(|_| lock(&self.shared.state).phase == Phase::Starting);
            if socket.get_ref().read.set_read_timeout(waiting).is_err() {
                return;
            }
            match socket.read() {
                Ok(Message::Text(text)) => {
                    if let Ok(message) = serde_json::from_str::<Value>(&text) {
                        self.handle(&message);
                    }
                }
                Ok(Message::Close(_)) => return,
                Ok(_) => {}
                Err(tungstenite::Error::Io(e))
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    if Instant::now() >= ask_at {
                        self.shared.set_phase(Phase::NeedsPairing);
                    }
                }
                Err(_) => return,
            }
            if self.shared.stopped() {
                return;
            }
        }
    }

    fn handle(&self, message: &Value) {
        let now = Instant::now();
        let mut state = lock(&self.shared.state);
        let was_ready = state.phase == Phase::Ready;
        let was_active = state.active;
        let changed = state.apply(message, now);
        let mut commands = Vec::new();
        if state.phase == Phase::Ready && !was_ready {
            // Only marks a pairing, so a failure only costs the grace period.
            let _ = std::fs::write(self.data_dir.join(PAIRED_MARK), "");
            commands.push((
                json!({"command": "set_volume", "volume": state.volume}),
                true,
            ));
        }
        // Nightjar keeps its own queue, so Spotify must not mix or repeat it.
        if state.phase == Phase::Ready && (!was_ready || (state.active && !was_active)) {
            for command in ["set_shuffle", "set_repeat_track", "set_repeat_context"] {
                commands.push((json!({"command": command, "enabled": false}), true));
            }
        }
        if state.phase == Phase::Ready && !was_ready {
            commands.extend(
                state
                    .take_kept(now)
                    .into_iter()
                    .map(|command| (command, false)),
            );
            commands.push((json!({"command": "get_state"}), true));
        }
        for (command, quiet) in &commands {
            state.expect_answer(command, *quiet);
        }
        drop(state);
        for (command, _) in commands {
            self.shared.send(command);
        }
        if changed {
            (self.shared.wake)();
        }
    }

    /// Sleeps, but wakes up at once when this ends.
    fn pause(&self, time: Duration) {
        let end = Instant::now() + time;
        while !self.shared.stopped() {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            thread::park_timeout(left);
        }
    }
}

fn is_control(command: &Value) -> bool {
    !command.text("/command").starts_with("get_")
}

#[cfg(test)]
mod tests;
