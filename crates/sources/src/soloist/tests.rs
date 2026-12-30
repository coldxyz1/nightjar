//! Runs against `examples/fake_soloist.rs`, which `cargo test` builds along the way.

use super::*;
use crate::testing::TempDir;
use std::fs;
use std::sync::atomic::AtomicUsize;

fn fake() -> PathBuf {
    let name = format!("fake_soloist{}", std::env::consts::EXE_SUFFIX);
    let test = std::env::current_exe().unwrap();
    let mut places = test.ancestors().map(|dir| dir.join("examples").join(&name));
    places
        .find(|path| path.exists())
        .expect("run `cargo test -p nj-sources` to build the fake")
}

struct Setup {
    dir: TempDir,
    wakes: Arc<AtomicUsize>,
}

impl Setup {
    fn new(scenario: &str) -> Setup {
        let setup = Setup {
            dir: TempDir::new(),
            wakes: Arc::default(),
        };
        fs::create_dir_all(setup.data()).unwrap();
        fs::write(setup.data().join("scenario"), scenario).unwrap();
        // Left over from a crash, and must not be used.
        fs::write(setup.data().join("ws.port"), "1").unwrap();
        setup
    }

    fn data(&self) -> PathBuf {
        self.dir.path().join("data folder")
    }

    fn start(&self) -> Soloist {
        let wakes = self.wakes.clone();
        let wake = Arc::new(move || {
            wakes.fetch_add(1, Ordering::SeqCst);
        });
        Soloist::start(fake(), self.data(), self.dir.path().join("cache"), wake)
    }

    fn log(&self, name: &str) -> Vec<String> {
        let text = fs::read_to_string(self.data().join(name)).unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    }
}

#[track_caller]
fn until(what: &str, mut done: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < end, "timed out: {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn pairs_plays_and_ends() {
    let setup = Setup::new("pair");
    let soloist = setup.start();
    assert_eq!(soloist.snapshot().phase, Phase::Starting);
    soloist.set_volume(35);
    soloist.play("spotify:track:first");
    until("pairing", || {
        soloist.snapshot().phase == Phase::NeedsPairing
    });
    until("ready", || soloist.snapshot().phase == Phase::Ready);
    until("playing", || soloist.snapshot().playing);
    let early = soloist.snapshot();
    assert_eq!(early.uri, "spotify:track:first");
    assert_eq!(early.track.unwrap().artist, "Test artist");
    assert_eq!((early.volume, early.quality.as_str()), (35, "Very high"));
    thread::sleep(Duration::from_millis(200));
    let later = soloist.snapshot().position_ms;
    assert!(
        later >= early.position_ms + 150 && later < 1000,
        "{} {later}",
        early.position_ms
    );

    soloist.queue("spotify:track:second");
    until("queued", || soloist.snapshot().queued);
    let mut events = Vec::new();
    until("the end", || {
        events.extend(soloist.events());
        events.contains(&Event::Stopped)
    });
    assert_eq!(
        events,
        [
            Event::TrackChanged {
                uri: "spotify:track:first".into()
            },
            Event::Stopped
        ]
    );
    assert!(setup.wakes.load(Ordering::SeqCst) > 3);

    let args = &setup.log("args.log")[0];
    assert!(args.starts_with("-n Nightjar -D "), "{args}");
    assert!(
        args.contains("-z 200 -i ") && args.ends_with("--integrator-name nightjar -w 127.0.0.1:0")
    );
    let commands = setup.log("commands.log");
    let has = |text: &str| commands.iter().position(|c| c.contains(text));
    assert!(has("set_shuffle").unwrap() < has("spotify:track:first").unwrap());
    assert!(has("activate").unwrap() < has("spotify:track:first").unwrap());
    assert!(commands.iter().all(|c| c.contains(r#""type":"command""#)));
}

#[test]
fn a_known_account_does_not_ask_to_pair() {
    let setup = Setup::new("restore");
    fs::write(setup.data().join(PAIRED_MARK), "").unwrap();
    let soloist = setup.start();
    until("ready", || {
        let phase = soloist.snapshot().phase;
        assert_ne!(phase, Phase::NeedsPairing);
        phase == Phase::Ready
    });
}

#[test]
fn an_old_build_is_reported() {
    let setup = Setup::new("expired");
    let soloist = setup.start();
    until("expired", || soloist.snapshot().phase == Phase::Expired);
    soloist.play("spotify:track:x");
    assert_eq!(setup.log("args.log").len(), 1);
    let message = save_key(&fake(), &setup.data(), "key").unwrap_err().0;
    assert!(message.contains("too old"), "{message}");
}

#[test]
fn gives_up_after_three_restarts() {
    let setup = Setup::new("fail");
    let soloist = setup.start();
    until("failed", || {
        matches!(soloist.snapshot().phase, Phase::Failed(_))
    });
    assert_eq!(soloist.snapshot().phase, Phase::Failed(NO_START.into()));
    assert_eq!(setup.log("args.log").len(), 4);
}

#[test]
fn a_missing_program_is_reported() {
    let dir = TempDir::new();
    let folder = |name: &str| dir.path().join(name);
    let soloist = Soloist::start(
        folder("none"),
        folder("data"),
        folder("cache"),
        Arc::new(|| ()),
    );
    until(
        "failed",
        || matches!(soloist.snapshot().phase, Phase::Failed(m) if m.contains("isn't installed")),
    );
}

#[test]
fn a_crash_starts_it_again() {
    let setup = Setup::new("crash");
    let soloist = setup.start();
    until("ready", || soloist.snapshot().phase == Phase::Ready);
    soloist.play("spotify:track:x");
    until("a second start", || setup.log("args.log").len() == 2);
    fs::write(setup.data().join("scenario"), "ready").unwrap();
    until("ready again", || soloist.snapshot().phase == Phase::Ready);
}

#[test]
fn a_lost_connection_comes_back() {
    let setup = Setup::new("drop");
    let soloist = setup.start();
    until("commands", || {
        setup
            .log("commands.log")
            .iter()
            .any(|c| c.contains("set_shuffle"))
    });
    until("ready", || soloist.snapshot().phase == Phase::Ready);
    soloist.play("spotify:album:x");
    until("playing", || soloist.snapshot().playing);
    assert_eq!(setup.log("args.log").len(), 1);
}

#[test]
fn dropping_it_ends_the_program() {
    let setup = Setup::new("ready");
    let soloist = setup.start();
    until("ready", || soloist.snapshot().phase == Phase::Ready);
    let port: u16 = fs::read_to_string(setup.data().join("ws.port"))
        .unwrap()
        .parse()
        .unwrap();
    let start = Instant::now();
    drop(soloist);
    assert!(start.elapsed() < Duration::from_secs(2));
    assert!(TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_err());
    drop(setup.start());
}

#[test]
fn the_key_only_goes_through_stdin() {
    let setup = Setup::new("");
    save_key(&fake(), &setup.data(), " s3cret-key \n").unwrap();
    assert_eq!(
        fs::read_to_string(setup.data().join("key")).unwrap(),
        "s3cret-key"
    );
    assert!(!setup.log("args.log")[0].contains("s3cret"));
    let long = "x".repeat(4097);
    for bad in ["", "two words", "é", &long] {
        let message = save_key(&fake(), &setup.data(), bad).unwrap_err().0;
        assert!(bad.is_empty() || !message.contains(bad));
    }
    fs::write(setup.data().join("scenario"), "fail").unwrap();
    let message = save_key(&fake(), &setup.data(), "s3cret-key")
        .unwrap_err()
        .0;
    assert!(!message.contains("s3cret"));
    assert!(save_key(Path::new("/not/here"), &setup.data(), "k").is_err());
}
