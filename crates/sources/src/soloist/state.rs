//! What Soloist last said, turned into what the window shows.

use super::{Event, Phase, Snapshot, is_control};
use crate::json::Json;
use nj_core::{Art, Source, Track};
use serde_json::Value;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Commands given before Soloist is ready are dropped after this, so that a song doesn't
/// start long after the person asked for it.
const KEEP: Duration = Duration::from_secs(60);
const MAX_WAITING: usize = 16;
const MAX_EVENTS: usize = 64;

#[derive(Clone, Copy, PartialEq)]
enum Status {
    Idle,
    Playing,
    Paused,
    Buffering,
}

/// The song was at `position_ms` at the time `at` and moves with `speed`.
#[derive(Clone, Copy)]
struct Anchor {
    position_ms: f64,
    speed: f64,
    at: Instant,
    /// As sent, to tell an old anchor that's repeated from a new one.
    sent: Option<(f64, f64, f64)>,
}

pub struct State {
    pub phase: Phase,
    pub active: bool,
    pub volume: u8,
    /// Soloist said that no account is signed in.
    pub signed_out: bool,
    status: Status,
    anchor: Anchor,
    uri: String,
    track: Option<Track>,
    quality: String,
    queued: bool,
    events: Vec<Event>,
    kept: Vec<(Instant, Value)>,
    /// Commands that Soloist hasn't answered yet, and whether to hide their errors.
    unanswered: VecDeque<(String, bool)>,
}

impl State {
    pub fn new() -> State {
        State {
            phase: Phase::Starting,
            active: false,
            volume: 50,
            signed_out: false,
            status: Status::Idle,
            anchor: Anchor {
                position_ms: 0.0,
                speed: 0.0,
                at: Instant::now(),
                sent: None,
            },
            uri: String::new(),
            track: None,
            quality: String::new(),
            queued: false,
            events: Vec::new(),
            kept: Vec::new(),
            unanswered: VecDeque::new(),
        }
    }

    pub fn snapshot(&self, now: Instant) -> Snapshot {
        Snapshot {
            phase: self.phase.clone(),
            playing: matches!(self.status, Status::Playing | Status::Buffering),
            buffering: self.status == Status::Buffering,
            position_ms: self.position(now) as u64,
            duration_ms: self.duration(),
            uri: self.uri.clone(),
            track: self.track.clone(),
            volume: self.volume,
            quality: self.quality.clone(),
            queued: self.queued,
        }
    }

    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    pub fn report(&mut self, message: String) {
        self.push(Event::Error(message));
    }

    fn push(&mut self, event: Event) {
        if self.events.len() == MAX_EVENTS {
            self.events.remove(0);
        }
        self.events.push(event);
    }

    pub fn keep(&mut self, command: Value, now: Instant) {
        if matches!(self.phase, Phase::Expired | Phase::Failed(_)) {
            return;
        }
        // Only the last wish for what to play counts.
        if command.text("/command") == "play" {
            self.kept.retain(|(_, old)| old.text("/command") != "play");
        }
        if self.kept.len() < MAX_WAITING {
            self.kept.push((now, command));
        }
    }

    pub fn take_kept(&mut self, now: Instant) -> Vec<Value> {
        let kept = std::mem::take(&mut self.kept).into_iter();
        kept.filter(|(at, _)| now.duration_since(*at) < KEEP)
            .map(|(_, c)| c)
            .collect()
    }

    /// Soloist answers control commands in order, with a result or an error without a name.
    pub fn expect_answer(&mut self, command: &Value, quiet: bool) {
        if !is_control(command) {
            return;
        }
        let name = command.text("/command");
        if name == "add_to_queue" {
            self.queued = true;
        }
        if self.unanswered.len() == 4 * MAX_WAITING {
            self.unanswered.pop_front();
        }
        self.unanswered.push_back((name.to_owned(), quiet));
    }

    pub fn connected(&mut self) {
        self.unanswered.clear();
        self.signed_out = false;
        if self.phase != Phase::NeedsPairing {
            self.phase = Phase::Starting;
        }
    }

    /// Soloist is gone. Returns whether it had been ready.
    pub fn ended(&mut self) -> bool {
        let now = Instant::now();
        let was_ready = self.phase == Phase::Ready;
        if matches!(self.status, Status::Playing | Status::Buffering) {
            self.report("Spotify's player stopped. Press play to go on.".into());
        }
        self.set_status(Status::Paused, now);
        self.active = false;
        self.queued = false;
        self.signed_out = false;
        self.unanswered.clear();
        was_ready
    }

    pub fn moved_to(&mut self, ms: u64, now: Instant) {
        self.anchor.position_ms = ms as f64;
        self.anchor.at = now;
        self.anchor.sent = None;
    }

    fn duration(&self) -> u64 {
        self.track.as_ref().map_or(0, |t| t.duration_ms)
    }

    fn position(&self, now: Instant) -> f64 {
        let passed = now.saturating_duration_since(self.anchor.at).as_secs_f64() * 1000.0;
        let position = (self.anchor.position_ms + passed * self.anchor.speed).max(0.0);
        match self.duration() {
            0 => position,
            duration => position.min(duration as f64),
        }
    }

    fn set_status(&mut self, status: Status, now: Instant) {
        let moving = |s| s == Status::Playing;
        if moving(status) != moving(self.status) {
            let speed = if moving(status) { 1.0 } else { 0.0 };
            self.anchor = Anchor {
                position_ms: self.position(now),
                speed,
                at: now,
                sent: self.anchor.sent,
            };
        }
        if status == Status::Idle && self.status != Status::Idle && self.active {
            self.push(Event::Stopped);
        }
        self.status = status;
    }

    fn set_anchor(&mut self, position: &Value, now: Instant) {
        let Some(position_ms) = position.number("/position_ms") else {
            return;
        };
        let playing = self.status == Status::Playing;
        let speed = position
            .number("/speed")
            .unwrap_or(if playing { 1.0 } else { 0.0 });
        let sent = Some((
            position_ms,
            position.number("/timestamp_ms").unwrap_or(0.0),
            speed,
        ));
        // Soloist repeats its anchor in every snapshot, and the time since then has to count.
        let repeated = self.anchor.sent == sent && self.anchor.speed == speed;
        if !repeated {
            self.anchor = Anchor {
                position_ms,
                speed,
                at: now,
                sent,
            };
        }
    }

    fn set_item(&mut self, item: Option<&Value>, now: Instant) {
        let Some(item) = item.filter(|i| i.is_object()) else {
            return;
        };
        let uri = item.text("/uri");
        if uri.is_empty() {
            return;
        }
        let track = track(item);
        if uri != self.uri {
            self.uri = uri.to_owned();
            self.track = None;
            self.anchor.position_ms = 0.0;
            self.anchor.at = now;
            self.anchor.sent = None;
            self.push(Event::TrackChanged {
                uri: uri.to_owned(),
            });
        }
        if track.is_some() {
            self.track = track;
        }
    }

    /// Takes in a message and returns whether the window should look again.
    pub fn apply(&mut self, message: &Value, now: Instant) -> bool {
        match message.text("/type") {
            "auth_state" => {
                self.set_active(message);
                match message.flag("/logged_in") {
                    Some(true) => {
                        self.signed_out = false;
                        self.phase = Phase::Ready;
                    }
                    Some(false) => {
                        self.signed_out = true;
                        // Someone who was signed in until now has to pair again right away.
                        if self.phase == Phase::Ready {
                            self.phase = Phase::NeedsPairing;
                            self.set_status(Status::Paused, now);
                        }
                    }
                    None => {}
                }
            }
            "playback_state" => {
                self.set_active(message);
                self.set_item(message.get("item"), now);
                self.set_volume(message);
                if let Some(quality) = message.get("audio_quality") {
                    self.quality = quality_name(quality);
                }
                self.set_status_from(message, now);
                if let Some(position) = message.get("position") {
                    self.set_anchor(position, now);
                }
            }
            "track_changed" => self.set_item(message.get("item"), now),
            "playback_changed" => self.set_status_from(message, now),
            "volume_changed" => self.set_volume(message),
            "device_changed" => self.set_active(message),
            "position_sync" => {
                if let Some(position) = message.get("position") {
                    self.set_anchor(position, now);
                }
            }
            "queue_changed" => {
                let upcoming = message.list("/upcoming");
                self.queued = upcoming
                    .iter()
                    .any(|entry| entry.text("/source") == "queue");
            }
            "command_result" => {
                let name = message.text("/command");
                if let Some(at) = self.unanswered.iter().position(|(n, _)| n == name) {
                    self.unanswered.drain(..=at);
                }
                return false;
            }
            "error" => {
                let (name, quiet) = self.unanswered.pop_front().unwrap_or_default();
                if name == "add_to_queue" {
                    self.queued = false;
                }
                if quiet {
                    return false;
                }
                self.report(plain_error(message.text("/message")));
            }
            _ => return false,
        }
        true
    }

    fn set_active(&mut self, message: &Value) {
        if let Some(active) = message.flag("/is_active") {
            self.active = active;
        }
    }

    fn set_volume(&mut self, message: &Value) {
        // Until Soloist is ready, the volume the person chose is still on its way.
        if let Some(volume) = message
            .number("/volume")
            .filter(|_| self.phase == Phase::Ready)
        {
            self.volume = volume.round().clamp(0.0, 100.0) as u8;
        }
    }

    fn set_status_from(&mut self, message: &Value, now: Instant) {
        let status = match message.text("/status") {
            "idle" => Status::Idle,
            "playing" => Status::Playing,
            "paused" => Status::Paused,
            "buffering" => Status::Buffering,
            _ => return,
        };
        self.set_status(status, now);
    }
}

fn plain_error(message: &str) -> String {
    let short: String = message.chars().take(160).collect();
    match short.trim_end_matches('.') {
        "" => "Spotify's player had a problem. Try again.".into(),
        "command requires authentication" => {
            "Pick Nightjar in the Spotify app's device list first.".into()
        }
        message => format!("Spotify's player says: {message}."),
    }
}

fn quality_name(quality: &Value) -> String {
    let name = match quality.text("/tier") {
        "low" => "Low",
        "normal" => "Normal",
        "high" => "High",
        "very_high" => "Very high",
        "lossless" => "Lossless",
        _ => return String::new(),
    };
    match quality.number("/source_bit_depth") {
        Some(bits) if bits > 0.0 => format!("{name} {bits}-bit"),
        _ => name.to_owned(),
    }
}

fn track(item: &Value) -> Option<Track> {
    let uri = item.text("/uri");
    let title = item.text("/decorations/identity/name");
    if uri.is_empty() || title.is_empty() {
        return None;
    }
    let artists: Vec<&str> = item
        .list("/decorations/creators")
        .iter()
        .map(|creator| creator.text("/entity/decorations/identity/name"))
        .filter(|name| !name.is_empty())
        .collect();
    let album = item.pointer("/decorations/parent/entity");
    let cover = cover(item).or_else(|| cover(album?));
    let ratings = item.list("/decorations/playback/content_ratings");
    Some(Track {
        id: uri.to_owned(),
        source: Source::Spotify,
        title: title.to_owned(),
        artist: artists.join(", "),
        album: album
            .map_or("", |a| a.text("/decorations/identity/name"))
            .to_owned(),
        duration_ms: item
            .number("/decorations/playback/duration_ms")
            .unwrap_or(0.0)
            .max(0.0) as u64,
        art: cover,
        media: uri.to_owned(),
        track_no: 0,
        explicit: ratings.iter().any(|r| r.as_str() == Some("explicit")),
    })
}

fn cover(entity: &Value) -> Option<Art> {
    let covers = entity.list("/decorations/visual_identity/cover");
    let rank = |c: &&Value| {
        ["small", "default", "large", "xlarge"]
            .iter()
            .position(|s| *s == c.text("/size"))
    };
    let usable = covers.iter().filter(|c| c.text("/url").starts_with("http"));
    Some(Art::Url(usable.max_by_key(rank)?.text("/url").to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn item(uri: &str) -> Value {
        json!({"uri": uri, "entity_type": "track", "decorations": {
            "identity": {"name": "Song"},
            "visual_identity": {"cover": [
                {"url": "https://i/s", "size": "small"}, {"url": "https://i/x", "size": "xlarge"},
                {"url": "https://i/l", "size": "large"}]},
            "parent": {"entity": {"uri": "spotify:album:a", "decorations": {"identity": {"name": "Album"}}}},
            "creators": [{"entity": {"decorations": {"identity": {"name": "Ada"}}}}, {}, {"entity": {
                "decorations": {"identity": {"name": "Bo"}}}}],
            "playback": {"duration_ms": 200_000, "content_ratings": ["explicit"]}}})
    }

    fn playing(position: f64, stamp: u64) -> Value {
        json!({"type": "playback_state", "status": "playing", "item": item("spotify:track:a"),
            "position": {"position_ms": position, "timestamp_ms": stamp, "speed": 1.0},
            "volume": 30, "is_active": true, "audio_quality": {"tier": "lossless", "source_bit_depth": 24}})
    }

    fn ready() -> State {
        let mut state = State::new();
        state.apply(
            &json!({"type": "auth_state", "logged_in": true, "is_active": true}),
            Instant::now(),
        );
        state
    }

    #[test]
    fn follows_a_song() {
        let mut state = ready();
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        // The sender's clock is far off, which must not matter.
        assert!(state.apply(&playing(1000.0, 5), start));
        let shot = state.snapshot(after(500));
        assert_eq!(
            (shot.position_ms, shot.duration_ms, shot.volume),
            (1500, 200_000, 30)
        );
        assert!(shot.playing && !shot.buffering);
        assert_eq!(shot.quality, "Lossless 24-bit");
        let track = shot.track.unwrap();
        assert_eq!(
            (track.artist.as_str(), track.album.as_str()),
            ("Ada, Bo", "Album")
        );
        assert_eq!(track.art, Some(Art::Url("https://i/x".into())));
        assert!(track.explicit);

        // The same anchor again doesn't move the song back.
        state.apply(&playing(1000.0, 5), after(2000));
        assert_eq!(state.snapshot(after(2000)).position_ms, 3000);
        state.apply(
            &json!({"type": "playback_changed", "status": "buffering"}),
            after(3000),
        );
        assert_eq!(state.snapshot(after(9000)).position_ms, 4000);
        assert!(state.snapshot(after(9000)).buffering);
        state.apply(
            &json!({"type": "playback_changed", "status": "playing"}),
            after(9000),
        );
        assert_eq!(state.snapshot(after(9500)).position_ms, 4500);
        state.moved_to(100_000, after(9500));
        assert_eq!(state.snapshot(after(9600)).position_ms, 100_100);
        let sync =
            json!({"type": "position_sync", "position": {"position_ms": 199_000, "speed": 1.0}});
        state.apply(&sync, after(10_000));
        assert_eq!(state.snapshot(after(60_000)).position_ms, 200_000);

        state.apply(
            &json!({"type": "track_changed", "item": {"uri": "spotify:track:b"}}),
            after(11_000),
        );
        let shot = state.snapshot(after(11_000));
        assert_eq!(
            (shot.uri.as_str(), shot.track, shot.position_ms),
            ("spotify:track:b", None, 0)
        );
        state.apply(
            &json!({"type": "playback_changed", "status": "idle"}),
            after(12_000),
        );
        assert_eq!(
            state.take_events(),
            [
                Event::TrackChanged {
                    uri: "spotify:track:a".into()
                },
                Event::TrackChanged {
                    uri: "spotify:track:b".into()
                },
                Event::Stopped
            ]
        );
    }

    #[test]
    fn missing_fields_change_nothing() {
        let mut state = ready();
        state.apply(&playing(1000.0, 5), Instant::now());
        state.take_events();
        let before = state.snapshot(state.anchor.at);
        for message in [
            json!({"type": "playback_state"}),
            json!({"type": "playback_state", "item": null, "position": {}, "status": 5, "volume": "x"}),
            json!({"type": "track_changed"}),
            json!({"type": "track_changed", "item": {"uri": ""}}),
            json!({"type": "queue_changed"}),
            json!({"type": "news"}),
            json!([]),
            json!(null),
        ] {
            state.apply(&message, Instant::now());
        }
        assert_eq!(state.snapshot(state.anchor.at), before);
        assert_eq!(state.take_events(), []);
    }

    #[test]
    fn playing_elsewhere_is_not_an_end() {
        let mut state = ready();
        state.apply(&playing(0.0, 5), Instant::now());
        state.take_events();
        state.apply(
            &json!({"type": "device_changed", "is_active": false}),
            Instant::now(),
        );
        state.apply(
            &json!({"type": "playback_changed", "status": "idle"}),
            Instant::now(),
        );
        assert_eq!(state.take_events(), []);
    }

    #[test]
    fn hides_errors_of_its_own_setup() {
        let mut state = ready();
        let send = |state: &mut State, name: &str, quiet| {
            state.expect_answer(&json!({"command": name}), quiet);
        };
        let result = |name: &str| json!({"type": "command_result", "command": name});
        let error = json!({"type": "error", "message": "no such song."});
        send(&mut state, "set_shuffle", true);
        send(&mut state, "get_state", true);
        send(&mut state, "set_repeat_track", true);
        send(&mut state, "add_to_queue", false);
        assert!(state.snapshot(Instant::now()).queued);
        state.apply(&result("set_shuffle"), Instant::now());
        state.apply(&error, Instant::now());
        assert_eq!(state.take_events(), []);
        state.apply(&error, Instant::now());
        let said = Event::Error("Spotify's player says: no such song.".into());
        assert_eq!(state.take_events(), [said]);
        assert!(!state.snapshot(Instant::now()).queued);
        let queue = json!({"type": "queue_changed", "upcoming": [{"source": "autoplay"}, {"source": "queue"}]});
        state.apply(&queue, Instant::now());
        assert!(state.snapshot(Instant::now()).queued);
    }

    #[test]
    fn early_wishes_are_kept_for_a_minute() {
        let mut state = State::new();
        let start = Instant::now();
        state.keep(json!({"command": "play", "uri": "a"}), start);
        state.keep(json!({"command": "play", "uri": "b"}), start);
        assert_eq!(
            state.take_kept(start + KEEP / 2),
            [json!({"command": "play", "uri": "b"})]
        );
        state.keep(json!({"command": "pause"}), start);
        assert!(state.take_kept(start + KEEP).is_empty());
    }
}
