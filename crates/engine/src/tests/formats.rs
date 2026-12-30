use super::rig::*;
use crate::decode::{self, SeekResult};
use crate::{Event, Media};
use std::path::Path;
use std::sync::atomic::Ordering::SeqCst;

const FORMATS: [&str; 7] = [
    "chirp.mp3",
    "chirp.aac",
    "chirp.m4a",
    "chirp-alac.m4a",
    "chirp.flac",
    "chirp.ogg",
    "chirp.opus",
];

/// Decodes from `ms` on: the first frame's place and the left side.
fn decode_from(path: &Path, ms: u64) -> (u64, Vec<f32>) {
    let mut decoder = decode::open_file(path).unwrap();
    if ms > 0 {
        assert!(decoder.next().unwrap());
    }
    assert!(matches!(decoder.seek(ms).unwrap(), SeekResult::Done));
    let mut place = None;
    let mut audio = Vec::new();
    while decoder.next().unwrap() {
        if !decoder.out.is_empty() {
            place.get_or_insert(decoder.out_at);
            audio.extend(left(&decoder.out));
        }
    }
    (place.unwrap(), audio)
}

fn chirp(at: f64) -> f64 {
    0.4 * (2.0 * std::f64::consts::PI * (300.0 * at + 400.0 * at * at)).sin()
}

#[test]
fn every_format_plays_the_right_sound_at_the_right_place() {
    for name in FORMATS {
        let rate = if name.ends_with("opus") {
            48_000
        } else {
            44_100
        };
        let (start, audio) = decode_from(&fixture(name), 0);
        assert_eq!(start, 0);
        // Plain AAC says nothing about the encoder's delay.
        let late = if name == "chirp.aac" { 1024 } else { 0 };
        let length = rate as usize * 3 / 2;
        if late == 0 {
            assert_eq!(audio.len(), length, "{name}");
        }
        let error = (5_000..length - 5_000)
            .map(|i| (f64::from(audio[i + late]) - chirp(i as f64 / f64::from(rate))).abs())
            .sum::<f64>()
            / (length - 10_000) as f64;
        println!("{name}: mean error {error:.4}");
        assert!(error < 0.025, "{name}: {error}");
    }
}

#[test]
fn seeking_is_exact_in_every_format() {
    for name in FORMATS {
        let (_, whole) = decode_from(&fixture(name), 0);
        let rate = if name.ends_with("opus") {
            48_000
        } else {
            44_100
        };
        for ms in [700u64, 1_203, 50] {
            let (place, part) = decode_from(&fixture(name), ms);
            assert_eq!(place, ms * rate / 1000, "{name}");
            let same = &whole[place as usize..];
            assert_eq!(part.len(), same.len(), "{name} at {ms}");
            let worst = part
                .iter()
                .zip(same)
                .take(5_000)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0, f32::max);
            assert!(worst < 0.02, "{name} at {ms}: {worst}");
        }
    }
}

#[test]
fn songs_know_their_length() {
    for name in FORMATS {
        let decoder = decode::open_file(&fixture(name)).unwrap();
        let ms = decoder.total * 1000 / u64::from(decoder.rate);
        assert!(
            ms.abs_diff(1_500) <= if name == "chirp.aac" { 60 } else { 0 },
            "{name}: {ms}"
        );
    }
}

#[test]
fn gapless_joins_two_halves_of_an_mp3_encode() {
    let rig = Rig::new(44_100);
    rig.play_file(1, &fixture("chirp.mp3"), 0);
    rig.engine
        .prepare(Some((2, Media::File(fixture("chirp.m4a")))));
    rig.wait_for_next();
    let audio = left(&rig.pull(132_300));
    let second = decode_from(&fixture("chirp.m4a"), 0).1;
    assert!(audio[66_150..] == second[..]);
}

/// An ID3 tag and a FLAC picture block that hold `size` bytes.
fn with_picture(name: &str, size: usize) -> Vec<u8> {
    let data = std::fs::read(fixture(name)).unwrap();
    let mut out = Vec::new();
    if name.ends_with("flac") {
        out.extend(&data[..42]);
        let size = size.min((1 << 24) - 1);
        out.push(6);
        out.extend(&(size as u32).to_be_bytes()[1..]);
        out.resize(out.len() + size, 0x55);
        out.extend(&data[42..]);
    } else {
        out.extend(b"ID3\x04\0\0");
        out.extend([21, 14, 7, 0].map(|shift| (size >> shift & 0x7f) as u8));
        out.resize(out.len() + size, 0x55);
        out.extend(&data);
    }
    out
}

#[test]
fn pictures_are_skipped_not_read_into_memory() {
    for name in ["chirp.mp3", "chirp.flac"] {
        let file = Temp::new(name, &with_picture(name, 8_000_000));
        let (_, plain) = decode_from(&fixture(name), 0);
        let (_, audio) = decode_from(&file.0, 0);
        assert!(audio == plain, "{name}");
        let (place, part) = decode_from(&file.0, 900);
        assert!(
            (part[2_000] - plain[place as usize + 2_000]).abs() < 0.02,
            "{name}"
        );
    }
}

#[test]
fn mono_and_surround_become_stereo() {
    let mono = Temp::new("mono.wav", &wav_bytes(48_000, 1, &[8192; 4_800]));
    assert_eq!(decode::open_file(&mono.0).unwrap().out[..2], [0.25, 0.25]);
    // Left, right, center, bass, back left, back right.
    let loud = |channel: usize| {
        let samples: Vec<i16> = (0..4_800 * 6)
            .map(|i| if i % 6 == channel { 16_384 } else { 0 })
            .collect();
        let file = Temp::new("six.wav", &wav_bytes(48_000, 6, &samples));
        let out = decode::open_file(&file.0).unwrap().out;
        [out[0], out[1]]
    };
    let [l, r] = loud(0);
    assert!(l > 0.2 && r == 0.0);
    let [l, r] = loud(1);
    assert!(l == 0.0 && r > 0.2);
    let [l, r] = loud(2);
    assert!(l > 0.1 && l == r);
    assert_eq!(loud(3), [0.0, 0.0]);
    let [l, r] = loud(4);
    assert!(l > 0.1 && r == 0.0);
}

#[test]
fn damaged_files_never_hang_or_panic() {
    let mut dice = 99u32;
    let mut roll = move |below: usize| {
        dice = dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (dice >> 8) as usize % below
    };
    let wave = wav_bytes(44_100, 2, &[1000; 40_000]);
    let all = FORMATS
        .iter()
        .map(|name| (*name, std::fs::read(fixture(name)).unwrap()))
        .chain([("a.wav", wave)]);
    for (name, data) in all {
        for round in 0..60 {
            let mut data = data.clone();
            if round % 3 == 0 {
                data.truncate(roll(data.len()));
            }
            for _ in 0..if data.is_empty() {
                0
            } else {
                [0, 1, 20, 400][round % 4]
            } {
                let at = if round % 2 == 0 {
                    roll(data.len())
                } else {
                    roll(data.len().min(600))
                };
                data[at] = roll(256) as u8;
            }
            let file = Temp::new(name, &data);
            if let Ok(mut decoder) = decode::open_file(&file.0) {
                let mut packets = 0;
                while let Ok(true) = decoder.next() {
                    packets += 1;
                    assert!(packets < 100_000, "{name} round {round} doesn't end");
                }
                let _ = decoder.seek(500);
                let _ = decoder.next();
            }
            let _ = crate::waveform(&file.0, 50);
        }
    }
}

#[test]
fn half_a_file_ends_or_fails() {
    let rig = Rig::new(44_100);
    for (i, name) in FORMATS.iter().enumerate() {
        let data = std::fs::read(fixture(name)).unwrap();
        for (j, part) in [data.len() / 2, 300, 0].into_iter().enumerate() {
            let file = Temp::new(name, &data[..part]);
            let mine = (i * 10 + j) as u64;
            rig.engine.play(mine, Media::File(file.0.clone()), 0);
            rig.wait_for_event(|event| match event {
                Event::Ended { token } | Event::Failed { token, .. } => *token == mine,
                _ => false,
            });
        }
    }
}

#[test]
fn waveforms_follow_the_loudness() {
    let song = wav(44_100, 200_000, |i| {
        if i < 100_000 {
            0.0
        } else if i < 150_000 {
            0.5
        } else {
            0.25
        }
    });
    let shape = crate::waveform(&song.0, 100).unwrap();
    assert_eq!(shape.len(), 100);
    assert_eq!(shape[10], 0);
    assert_eq!(shape[60], 255);
    assert!(shape[90].abs_diff(128) <= 1);
    assert_eq!(
        crate::waveform(&fixture("chirp.mp3"), 33).unwrap().len(),
        33
    );
    let short = wav(44_100, 100, |_| 0.5);
    assert_eq!(crate::waveform(&short.0, 7).unwrap(), [255; 7]);
    let quiet = wav(44_100, 10_000, |_| 0.0);
    assert_eq!(crate::waveform(&quiet.0, 3).unwrap(), [0; 3]);
    assert_eq!(crate::waveform(&song.0, 0), None);
    assert_eq!(crate::waveform(Path::new("/nowhere"), 5), None);
}

/// Run alone, because it counts the whole process:
/// `cargo test -p nj-engine memory -- --ignored --nocapture --test-threads 1`
#[test]
#[ignore = "has to run alone"]
fn memory_stays_small() {
    let picture = Temp::new("a.flac", &with_picture("chirp.flac", 8_000_000));
    let before = USED.load(SeqCst);
    for name in FORMATS {
        let decoder = decode::open_file(&fixture(name)).unwrap();
        println!(
            "{name}: decoder alone {} KB, all so far {} KB",
            {
                let with = USED.load(SeqCst);
                drop(decoder);
                (with - USED.load(SeqCst)) / 1024
            },
            (USED.load(SeqCst) - before) / 1024
        );
    }
    let mut paths: Vec<_> = FORMATS.iter().map(|name| fixture(name)).collect();
    paths.push(picture.0.clone());
    let rig = Rig::new(48_000);
    rig.engine.set_crossfade(0.5);
    rig.engine.spectrum();
    let mut most = 0;
    for (i, path) in paths.iter().enumerate() {
        rig.play_file(i as u64, path, 0);
        rig.engine.prepare(Some((
            100,
            Media::File(paths[(i + 1) % paths.len()].clone()),
        )));
        rig.wait_for_next();
        rig.pull(9_600);
        let used = USED.load(SeqCst) - before;
        println!(
            "{:?}: {} KB with the next song open",
            path.file_name().unwrap(),
            used / 1024
        );
        most = most.max(used);
    }
    assert!(most < 5 << 20, "{most}");
    rig.engine.stop();
    rig.pull(48_000);
    std::thread::sleep(std::time::Duration::from_millis(300));
    println!("idle: {} KB", (USED.load(SeqCst) - before) / 1024);
}

#[test]
fn every_format_plays_and_seeks_from_a_server() {
    let server = serve(|head, to| {
        let name = head
            .split_whitespace()
            .nth(1)
            .unwrap()
            .trim_start_matches('/');
        let data = std::fs::read(fixture(name)).unwrap();
        let from = range(head).unwrap();
        let headers = format!(
            "Content-Range: bytes {from}-{}/{}\r\n",
            data.len() - 1,
            data.len()
        );
        send(to, "206 Partial Content", &headers, &data[from..]);
    });
    for name in FORMATS {
        let (_, whole) = decode_from(&fixture(name), 0);
        // The edit list of an MP4 is only read from local files.
        let extra = if name == "chirp.m4a" { 1024 } else { 0 };
        let media = Media::Stream {
            url: format!("{}/{name}", server.address),
            live: false,
        };
        let mut decoder = decode::open(
            &media,
            &std::sync::Arc::default(),
            std::sync::Arc::new(|_| {}),
        )
        .unwrap();
        for ms in [0u64, 800, 100] {
            assert!(matches!(decoder.seek(ms).unwrap(), SeekResult::Done));
            let mut audio = Vec::new();
            let mut place = 0;
            while audio.len() < 20_000 && decoder.next().unwrap() {
                if audio.is_empty() {
                    place = decoder.out_at as usize;
                }
                audio.extend(left(&decoder.out));
            }
            let wanted = ms as usize * decoder.rate as usize / 1000;
            // MP3 has no index, so the place is estimated.
            assert!(
                place.abs_diff(wanted) <= if name == "chirp.mp3" { 4_410 } else { 0 },
                "{name}: {place} for {wanted}"
            );
            if name == "chirp.mp3" && ms > 0 {
                continue;
            }
            let from = place.max(extra);
            let worst = audio[from - place..]
                .iter()
                .zip(&whole[from - extra..])
                .skip(1_000)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0, f32::max);
            assert!(worst < 0.02, "{name} at {ms}: {worst}");
        }
    }
}
