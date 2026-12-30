use super::rig::*;
use crate::{Event, Media, State};
use std::io::Write;
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn stream(url: &str, live: bool) -> Media {
    Media::Stream {
        url: url.into(),
        live,
    }
}

fn chirps(count: usize) -> Vec<u8> {
    std::fs::read(fixture("plain.mp3")).unwrap().repeat(count)
}

/// Sends `sound` with a block of metadata after every `every` bytes, over and over changing titles.
fn send_with_titles(to: &mut std::net::TcpStream, sound: &[u8], every: usize) {
    for (i, part) in sound.chunks(every).enumerate() {
        let mut data = part.to_vec();
        if part.len() == every {
            let title = match i {
                0 => "StreamTitle='First - It's on';StreamUrl='';".to_string(),
                1..4 => String::new(),
                4..8 => "StreamTitle='Second';".to_string(),
                _ => "StreamTitle='Second';StreamUrl='x';".to_string(),
            };
            let mut block = title.into_bytes();
            block.resize(block.len().next_multiple_of(16), 0);
            data.push((block.len() / 16) as u8);
            data.extend(block);
        }
        if to.write_all(&data).is_err() {
            return;
        }
    }
}

/// What the sound should be when it comes from a file.
fn from_file(data: &[u8], frames: usize) -> Vec<f32> {
    let copy = Temp::new("copy.mp3", data);
    let rig = Rig::new(44_100);
    rig.play_file(1, &copy.0, 0);
    rig.pull(frames)
}

#[test]
fn radio_with_titles_sounds_the_same_as_without() {
    let server = serve(|head, to| {
        assert!(head.contains("icy-metadata: 1"));
        let _ = to
            .write_all(b"HTTP/1.0 200 OK\r\nContent-Type: audio/mpeg\r\nicy-metaint: 1000\r\n\r\n");
        send_with_titles(to, &chirps(4), 1000);
        std::thread::sleep(Duration::from_secs(30));
    });
    let rig = Rig::new(44_100);
    rig.play(9, stream(&format!("{}/live", server.address), true), 0);
    let audio = rig.pull(100_000);
    let expected = from_file(&chirps(4), 100_000);
    assert!(audio == expected, "the sound is damaged");
    rig.until("the first title", || {
        rig.saw(|event| {
            *event
                == Event::StreamTitle {
                    token: 9,
                    title: "First - It's on".into(),
                }
        })
    });
    rig.until("the second title", || {
        rig.saw(|event| {
            *event
                == Event::StreamTitle {
                    token: 9,
                    title: "Second".into(),
                }
        })
    });
    assert_eq!(
        rig.events
            .lock()
            .unwrap()
            .iter()
            .filter(|event| matches!(event, Event::StreamTitle { .. }))
            .count(),
        2
    );
    assert_eq!(rig.engine.snapshot().duration_ms, 0);
    rig.engine.seek(5_000);
    rig.until("the seek", || rig.engine.is_settled());
    assert!(rig.engine.snapshot().position_ms < 3_000);
}

#[test]
fn radio_comes_back_after_it_drops_and_gives_up_in_the_end() {
    let visits = Arc::new(AtomicU32::new(0));
    let count = visits.clone();
    let server = serve(move |_, to| {
        if count.fetch_add(1, SeqCst) >= 3 {
            return send(to, "503 Service Unavailable", "", b"");
        }
        let _ = to.write_all(b"HTTP/1.0 200 OK\r\nContent-Type: audio/mpeg\r\n\r\n");
        let _ = to.write_all(&chirps(1));
    });
    let rig = Rig::new(44_100);
    rig.play(1, stream(&server.address, true), 0);
    let audio = rig.pull_until("the end", |rig| {
        rig.saw(|event| matches!(event, Event::Failed { token: 1, .. }))
    });
    let heard = audio
        .as_chunks::<2>()
        .0
        .iter()
        .filter(|frame| frame[0] != 0.0)
        .count();
    assert!(heard > 3 * 60_000, "{heard}");
    assert!(visits.load(SeqCst) > 5);
    rig.wait_for_state(State::Idle);
}

#[test]
fn a_paused_station_is_let_go_and_connected_again() {
    let server = serve(|_, to| {
        let _ = to.write_all(b"HTTP/1.0 200 OK\r\nContent-Type: audio/mpeg\r\n\r\n");
        let _ = to.write_all(&chirps(20));
    });
    let rig = Rig::new(44_100);
    rig.play(3, stream(&server.address, true), 0);
    rig.pull(44_100);
    rig.engine.pause();
    rig.pull_until("the device to rest", |rig| !rig.sink.running.load(SeqCst));
    rig.wait_for_state(State::Paused);
    assert_eq!(rig.engine.snapshot().token, 3);
    assert_eq!(server.requests.lock().unwrap().len(), 1);
    rig.engine.resume();
    rig.pull_until("sound", |rig| {
        rig.engine.snapshot().state == State::Playing
            && rig.engine.is_settled()
            && rig.engine.snapshot().position_ms > 50
    });
    assert_eq!(server.requests.lock().unwrap().len(), 2);
    assert_eq!(rig.engine.snapshot().token, 3);
}

#[test]
fn playlists_lead_to_their_first_stream() {
    let server = serve(|head, to| {
        if head.starts_with("get /a.pls") {
            send(
                to,
                "200 OK",
                "Content-Type: audio/x-scpls\r\n",
                b"[playlist]\r\nFile1=/b.m3u\r\nTitle1=x\r\n",
            );
        } else if head.starts_with("get /b.m3u") {
            send(
                to,
                "200 OK",
                "Content-Type: text/plain\r\n",
                b"#EXTM3U\n#EXTINF:-1,x\nmoved?x=1\n",
            );
        } else if head.starts_with("get /moved") {
            send(to, "302 Found", "Location: /sound\r\n", b"");
        } else if head.starts_with("get /hls") {
            send(
                to,
                "200 OK",
                "Content-Type: application/vnd.apple.mpegurl\r\n",
                b"#EXTM3U\n#EXT-X-TARGETDURATION:6\nx.ts\n",
            );
        } else if head.starts_with("get /loop") {
            send(
                to,
                "200 OK",
                "Content-Type: audio/x-mpegurl\r\n",
                b"/loop.m3u\n",
            );
        } else {
            send(to, "200 OK", "Content-Type: audio/mpeg\r\n", &chirps(3));
        }
    });
    let rig = Rig::new(44_100);
    rig.play(1, stream(&format!("{}/a.pls", server.address), true), 0);
    assert!(peak(&rig.pull(20_000)) > 0.2);
    for (token, path) in [(2, "hls.m3u8"), (3, "loop.m3u")] {
        rig.engine.play(
            token,
            stream(&format!("{}/{path}", server.address), true),
            0,
        );
        rig.wait_for_event(
            |event| matches!(event, Event::Failed { token: failed, .. } if *failed == token),
        );
    }
}

#[test]
fn old_shoutcast_servers_work() {
    let server = serve(|_, to| {
        let _ = to.write_all(
            b"ICY 200 OK\r\nicy-name:Old\r\ncontent-type:audio/mpeg\r\nicy-metaint:1000\r\n\r\n",
        );
        send_with_titles(to, &chirps(3), 1000);
    });
    let rig = Rig::new(44_100);
    rig.play(1, stream(&server.address, true), 0);
    assert!(peak(&rig.pull(20_000)) > 0.2);
    rig.until("the title", || {
        rig.saw(|event| matches!(event, Event::StreamTitle { .. }))
    });
}

#[test]
fn a_file_on_a_server_is_read_in_parts() {
    let data = chirps(20);
    let expected = from_file(&data, 30_000);
    let file = data.clone();
    let drops = Arc::new(Mutex::new(2));
    let server = serve(move |head, to| {
        let from = range(head).unwrap();
        let mut part = &file[from..];
        let headers = format!(
            "Content-Range: bytes {from}-{}/{}\r\nContent-Type: audio/mpeg\r\n",
            file.len() - 1,
            file.len()
        );
        let mut drops = drops.lock().unwrap();
        if *drops > 0 && part.len() > 100_000 {
            *drops -= 1;
            // Promises everything and hangs up early.
            let head = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\n{headers}\r\n",
                part.len()
            );
            part = &part[..100_000];
            let _ = to
                .write_all(head.as_bytes())
                .and_then(|()| to.write_all(part));
            return;
        }
        drop(drops);
        send(to, "206 Partial Content", &headers, part);
    });
    let rig = Rig::new(44_100);
    rig.play(1, stream(&format!("{}/song", server.address), false), 0);
    assert!(rig.pull(30_000) == expected);
    let duration = rig.engine.snapshot().duration_ms;
    assert!(duration.abs_diff(30_600) < 1_500, "{duration}");
    rig.engine.seek(25_000);
    rig.pull_until("the seek", |rig| {
        rig.engine.snapshot().state == State::Playing && rig.engine.is_settled()
    });
    let position = rig.engine.snapshot().position_ms;
    assert!(position.abs_diff(25_000) < 200, "{position}");
    let far = server
        .requests
        .lock()
        .unwrap()
        .iter()
        .filter_map(|head| range(head))
        .max()
        .unwrap();
    assert!(far > data.len() * 7 / 10, "{far}");
    rig.pull(44_100);
    rig.engine.seek(1_000);
    rig.pull_until("the seek back", |rig| {
        rig.engine.snapshot().state == State::Playing && rig.engine.is_settled()
    });
    assert!(rig.engine.snapshot().position_ms.abs_diff(1_000) < 200);
}

#[test]
fn seeking_works_without_help_from_the_server() {
    let song = wav_bytes(
        44_100,
        1,
        &(0..200_000)
            .map(|i| (i % 30_000) as i16)
            .collect::<Vec<_>>(),
    );
    let server = serve(move |_, to| send(to, "200 OK", "Content-Type: audio/wav\r\n", &song));
    let rig = Rig::new(44_100);
    rig.play(1, stream(&server.address, false), 0);
    rig.pull(80_000);
    for ms in [3_000u64, 500] {
        rig.engine.seek(ms);
        rig.pull_until("the seek", |rig| {
            rig.engine.snapshot().state == State::Playing && rig.engine.is_settled()
        });
        rig.pull(1_000);
        let audio = rig.pull(1);
        let place = (audio[0] * 32768.0).round() as i64;
        let past = (place - (ms as i64 * 441 / 10) % 30_000).rem_euclid(30_000);
        assert!((1_000..3_000).contains(&past), "{past}");
    }
}

#[test]
fn what_isnt_music_or_isnt_there_fails() {
    let server = serve(|head, to| {
        if head.starts_with("get /page") {
            send(
                to,
                "200 OK",
                "Content-Type: text/html\r\n",
                &b"<html>hello</html>".repeat(1000),
            );
        } else if head.starts_with("get /silent") {
            send(to, "200 OK", "Content-Type: audio/mpeg\r\n", b"");
        } else {
            send(to, "404 Not Found", "", b"no");
        }
    });
    let rig = Rig::new(48_000);
    let mut urls = vec![
        "file:///etc/passwd".to_string(),
        "http://127.0.0.1:1/x".into(),
        "nonsense".into(),
        String::new(),
    ];
    urls.extend(["page", "silent", "gone"].map(|path| format!("{}/{path}", server.address)));
    for (token, (url, live)) in urls
        .iter()
        .flat_map(|url| [(url, true), (url, false)])
        .enumerate()
    {
        let token = token as u64;
        rig.engine.play(token, stream(url, live), 0);
        rig.wait_for_event(
            |event| matches!(event, Event::Failed { token: failed, .. } if *failed == token),
        );
    }
}

#[test]
fn a_slow_server_doesnt_hold_anything_up() {
    let server = serve(|_, _| std::thread::sleep(Duration::from_secs(60)));
    let rig = Rig::new(48_000);
    let song = wav(48_000, 480_000, |_| 0.5);
    rig.engine.play(1, stream(&server.address, true), 0);
    rig.wait_for_state(State::Loading);
    rig.play_file(2, &song.0, 0);
    assert_eq!(rig.pull(1_000)[0], 0.5);
    rig.engine.play(3, stream(&server.address, false), 0);
    rig.wait_for_state(State::Loading);
    rig.engine.stop();
    rig.wait_for_state(State::Idle);
}
