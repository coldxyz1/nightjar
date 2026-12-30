//! Stands in for Spotify's Soloist in tests, and for trying Nightjar without an account.
//!
//! A file named `scenario` in the data folder picks what happens: `ready` (the default),
//! `pair`, `restore`, `expired`, `fail`, `crash` (ends on every play) or `drop` (closes the
//! first connection). Songs last one second.

use serde_json::{Value, json};
use std::fs::{self, OpenOptions};
use std::io::{BufRead, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::exit;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tungstenite::{Message, WebSocket};

const SONG: Duration = Duration::from_millis(1000);

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let after = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
    };
    let Some(data) = after("-D").map(PathBuf::from) else {
        exit(1)
    };
    note(&data, "args.log", &args.join(" "));
    let scenario = fs::read_to_string(data.join("scenario")).unwrap_or_default();
    match scenario.trim() {
        "expired" => exit(10),
        "fail" => exit(1),
        _ => {}
    }
    if args[0] == "setup-api-key" {
        let mut key = String::new();
        std::io::stdin().lock().read_line(&mut key).unwrap();
        fs::write(data.join("key"), key.trim_end()).unwrap();
        return;
    }
    if after("-n").map(String::as_str) != Some("Nightjar") || after("-w").is_none() {
        exit(1);
    }

    let listener = TcpListener::bind(after("-w").unwrap()).unwrap();
    let port = listener.local_addr().unwrap().port();
    fs::write(data.join("ws.addr"), "127.0.0.1").unwrap();
    fs::write(data.join("ws.port"), port.to_string()).unwrap();
    let mut first = true;
    for stream in listener.incoming().flatten() {
        Player {
            data: data.clone(),
            scenario: scenario.trim().into(),
            song: None,
            first,
        }
        .serve(stream);
        first = false;
    }
}

fn note(data: &Path, file: &str, line: &str) {
    let mut log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(data.join(file))
        .unwrap();
    writeln!(log, "{line}").unwrap();
}

struct Player {
    data: PathBuf,
    scenario: String,
    song: Option<(String, Instant)>,
    first: bool,
}

type Socket = WebSocket<TcpStream>;

fn send(socket: &mut Socket, message: Value) {
    let _ = socket.send(Message::text(message.to_string()));
}

impl Player {
    fn serve(mut self, stream: TcpStream) {
        let Ok(mut socket) = tungstenite::accept(stream) else {
            return;
        };
        let auth = |on| json!({"type": "auth_state", "logged_in": on, "is_active": false, "device_name": "Nightjar"});
        let wait = match self.scenario.as_str() {
            "pair" => 600,
            "restore" => 100,
            _ => 0,
        };
        if wait > 0 && self.first {
            send(&mut socket, auth(false));
            std::thread::sleep(Duration::from_millis(wait));
        }
        send(&mut socket, auth(true));
        if self.scenario == "drop" && self.first {
            return;
        }
        socket
            .get_ref()
            .set_read_timeout(Some(Duration::from_millis(20)))
            .unwrap();
        loop {
            match socket.read() {
                Ok(Message::Text(text)) => {
                    note(&self.data, "commands.log", &text);
                    let command: Value = serde_json::from_str(&text).unwrap();
                    self.obey(&mut socket, &command);
                }
                Ok(_) => {}
                Err(tungstenite::Error::Io(e))
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) => {}
                Err(_) => return,
            }
            if self
                .song
                .as_ref()
                .is_some_and(|(_, start)| start.elapsed() > SONG)
            {
                self.song = None;
                send(
                    &mut socket,
                    json!({"type": "playback_changed", "status": "idle"}),
                );
            }
        }
    }

    fn obey(&mut self, socket: &mut Socket, command: &Value) {
        let name = command["command"].as_str().unwrap_or_default();
        if !name.starts_with("get_") && name != "set_repeat_track" {
            send(socket, json!({"type": "command_result", "command": name}));
        }
        match name {
            "play" => {
                if self.scenario == "crash" {
                    exit(3);
                }
                let uri = command["uri"]
                    .as_str()
                    .unwrap_or("spotify:track:resumed")
                    .to_owned();
                self.song = Some((uri, Instant::now()));
                self.tell_state(socket);
            }
            "activate" => {
                send(
                    socket,
                    json!({"type": "device_changed", "is_active": true, "device_name": "Nightjar"}),
                );
            }
            "set_volume" => send(
                socket,
                json!({"type": "volume_changed", "volume": command["volume"]}),
            ),
            // Lets tests see that errors of Nightjar's own setup stay hidden.
            "set_repeat_track" => send(
                socket,
                json!({"type": "error", "message": "nothing is playing"}),
            ),
            "add_to_queue" => send(
                socket,
                json!({"type": "queue_changed", "previous": [],
                    "upcoming": [{"uid": "1", "source": "queue", "item": {"uri": command["uri"]}}]}),
            ),
            "get_state" => self.tell_state(socket),
            _ => {}
        }
    }

    fn tell_state(&self, socket: &mut Socket) {
        let Some((uri, start)) = &self.song else {
            send(
                socket,
                json!({"type": "playback_state", "status": "idle", "item": {"uri": "", "entity_type": ""}}),
            );
            return;
        };
        let clock = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        send(
            socket,
            json!({"type": "playback_state", "status": "playing", "is_active": true,
                "audio_quality": {"tier": "very_high", "source_bit_depth": null},
                "options": {"shuffle": false, "repeat": "off"},
                "position": {"position_ms": start.elapsed().as_millis() as u64, "timestamp_ms": clock, "speed": 1.0},
                "item": {"uri": uri, "entity_type": "track", "decorations": {
                    "identity": {"name": "Test song"},
                    "creators": [{"entity": {"decorations": {"identity": {"name": "Test artist"}}}}],
                    "parent": {"entity": {"decorations": {"identity": {"name": "Test album"}}}},
                    "playback": {"duration_ms": SONG.as_millis() as u64}}}}),
        );
    }
}
