use super::rig::*;
use crate::{BARS, Eq, Event, Media, State};
use std::f64::consts::{FRAC_PI_2, PI};
use std::path::Path;
use std::sync::atomic::Ordering::SeqCst;
use std::time::{Duration, Instant};

fn noise(seed: u32) -> impl FnMut(usize) -> f32 {
    let mut state = seed;
    move |_| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 17) as f32 / 65536.0 - 0.25
    }
}

fn samples(frames: usize, seed: u32) -> Vec<f32> {
    (0..frames)
        .map(noise(seed))
        .map(|x| (x * 32768.0).round() / 32768.0)
        .collect()
}

fn file(path: &Path) -> Media {
    Media::File(path.into())
}

#[test]
fn a_song_plays_bit_exact_and_ends() {
    let rig = Rig::new(48_000);
    let song = wav(48_000, 60_000, noise(1));
    rig.play_file(7, &song.0, 0);
    let audio = rig.pull(61_000);
    assert!(left(&audio)[..60_000] == samples(60_000, 1)[..]);
    assert_eq!(peak(&audio[120_000..]), 0.0);
    rig.wait_for_event(|event| *event == Event::Ended { token: 7 });
    rig.wait_for_state(State::Idle);
    assert_eq!(rig.engine.snapshot().position_ms, 0);
}

#[test]
fn gapless_is_exact_at_the_join() {
    let rig = Rig::new(44_100);
    let first = wav(44_100, 50_001, noise(1));
    let second = wav(44_100, 40_003, noise(2));
    let third = wav(44_100, 10_000, noise(3));
    rig.play_file(1, &first.0, 0);
    rig.engine.prepare(Some((2, file(&second.0))));
    rig.wait_for_next();
    let mut audio = rig.pull(60_000);
    rig.until("the event", || {
        rig.saw(|event| *event == Event::Advanced { token: 2 })
    });
    assert_eq!(rig.engine.snapshot().token, 2);
    rig.engine.prepare(Some((3, file(&third.0))));
    rig.wait_for_next();
    audio.extend(rig.pull(100_004 - 60_000));
    let mut expected = samples(50_001, 1);
    expected.extend(samples(40_003, 2));
    expected.extend(samples(10_000, 3));
    let got = left(&audio);
    let wrong = got.iter().zip(&expected).position(|(a, b)| a != b);
    assert_eq!(wrong, None);
    rig.wait_for_event(|event| *event == Event::Ended { token: 3 });
}

#[test]
fn gapless_stays_smooth_when_the_rate_is_converted() {
    let rig = Rig::new(48_000);
    let tone = |i: usize| (2.0 * PI * 440.0 * i as f64 / 44_100.0).sin() as f32 * 0.5;
    let first = wav(44_100, 40_017, tone);
    let second = wav(44_100, 40_000, |i| tone(i + 40_017));
    rig.play_file(1, &first.0, 0);
    rig.engine.prepare(Some((2, file(&second.0))));
    rig.wait_for_next();
    let audio = left(&rig.pull(80_000));
    for (i, got) in audio.iter().enumerate().skip(100) {
        let ideal = (2.0 * PI * 440.0 * i as f64 / 48_000.0).sin() * 0.5;
        assert!(
            (f64::from(*got) - ideal).abs() < 3e-4,
            "frame {i}: {got} instead of {ideal}"
        );
    }
}

#[test]
fn songs_of_different_rates_follow_each_other() {
    let rig = Rig::new(48_000);
    let first = wav(44_100, 44_100, |_| 0.25);
    let second = wav(48_000, 48_000, |_| 0.25);
    rig.play_file(1, &first.0, 0);
    rig.engine.prepare(Some((2, file(&second.0))));
    rig.wait_for_next();
    let audio = left(&rig.pull(96_100));
    assert!(audio[100..47_900].iter().all(|x| (x - 0.25).abs() < 1e-3));
    assert!(
        audio[48_000..95_990]
            .iter()
            .all(|x| (x - 0.25).abs() < 1e-3)
    );
    assert_eq!(audio[96_001], 0.0);
}

#[test]
fn crossfade_at_the_end_has_the_right_place_length_and_level() {
    let rig = Rig::new(48_000);
    rig.engine.set_crossfade(0.5);
    let first = wav(48_000, 96_000, |_| 0.5);
    let second = wav(48_000, 96_000, |_| 0.25);
    rig.play_file(1, &first.0, 0);
    rig.engine.prepare(Some((2, file(&second.0))));
    rig.wait_for_next();
    let audio = left(&rig.pull(100_000));
    for (i, got) in audio.iter().enumerate() {
        let through = (i as f64 - 72_000.0).clamp(0.0, 24_000.0) / 24_000.0 * FRAC_PI_2;
        let ideal = through.cos() * 0.5 + through.sin() * 0.25;
        assert!(
            (f64::from(*got) - ideal).abs() < 1e-3,
            "frame {i}: {got} instead of {ideal}"
        );
    }
    rig.until("the event", || {
        rig.saw(|event| *event == Event::Advanced { token: 2 })
    });
}

#[test]
fn crossfade_to_a_song_that_is_played() {
    let rig = Rig::new(48_000);
    rig.engine.set_crossfade(1.0);
    let first = wav(48_000, 480_000, |_| 0.5);
    let second = wav(48_000, 480_000, |_| 0.25);
    rig.play_file(1, &first.0, 0);
    rig.pull(4_800);
    rig.wait_for_state(State::Playing);
    rig.engine.play(2, file(&second.0), 0);
    assert_eq!(rig.engine.snapshot().token, 2);
    let mut audio = rig.pull_until("the second song", |rig| {
        rig.engine.snapshot().state == State::Playing && rig.engine.is_settled()
    });
    audio.extend(rig.pull(48_000));
    let audio = left(&audio);
    let start = audio.iter().position(|x| (x - 0.5).abs() > 1e-5).unwrap();
    for (i, got) in audio[start..].iter().enumerate().take(48_000) {
        let through = (i + 1) as f64 / 48_000.0 * FRAC_PI_2;
        let ideal = through.cos() * 0.5 + through.sin() * 0.25;
        assert!(
            (f64::from(*got) - ideal).abs() < 2e-3,
            "frame {i}: {got} instead of {ideal}"
        );
    }
    assert!((audio.last().unwrap() - 0.25).abs() < 1e-6);
}

#[test]
fn playing_another_song_without_crossfade_is_quick_and_clean() {
    let rig = Rig::new(48_000);
    let first = wav(48_000, 480_000, |_| 0.5);
    let sound = |i: usize| if i < 1_000 { 0.0 } else { i as f32 / 32768.0 };
    let second = wav(48_000, 30_000, sound);
    rig.play_file(1, &first.0, 0);
    rig.pull(4_800);
    rig.engine.play(2, file(&second.0), 0);
    let mut audio = rig.pull_until("the second song", |rig| {
        rig.engine.snapshot().state == State::Playing && rig.engine.is_settled()
    });
    audio.extend(rig.pull(2_000));
    let audio = left(&audio);
    let fade = audio.iter().position(|x| *x != 0.5).unwrap();
    assert!(
        audio[fade..fade + 470]
            .windows(2)
            .all(|pair| pair[1] < pair[0] && pair[0] - pair[1] < 0.003)
    );
    let start = audio[fade + 480..].iter().position(|x| *x != 0.0).unwrap() + fade + 480;
    assert!(
        audio[start..]
            .iter()
            .enumerate()
            .all(|(i, x)| *x == sound(i + 1_000))
    );
}

#[test]
fn seeking_lands_on_the_right_frame() {
    let rig = Rig::new(48_000);
    // Every frame says where it is.
    let place = |i: usize| (i % 30_000) as f32 / 32768.0;
    let song = wav(48_000, 480_000, place);
    rig.play_file(1, &song.0, 0);
    rig.pull(10_000);
    for ms in [5_000u64, 1_234, 9_000, 0, 7_777] {
        rig.engine.seek(ms);
        let shown = rig.engine.snapshot().position_ms;
        assert_eq!(shown, ms);
        rig.until("the seek", || rig.engine.is_settled());
        // The old place fades out while the new one gets ready.
        rig.pull(2_000);
        let audio = left(&rig.pull(100));
        let start = (audio[0] * 32768.0).round() as i64;
        let target = ms as i64 * 48 % 30_000;
        let past = (start - target).rem_euclid(30_000);
        assert!(
            (1_000..=2_000).contains(&past),
            "{ms} ms: {past} frames past"
        );
        for (i, x) in audio.iter().enumerate() {
            assert_eq!((x * 32768.0).round() as i64, (start + i as i64) % 30_000);
        }
        std::thread::sleep(Duration::from_millis(5));
        let position = rig.engine.snapshot().position_ms;
        assert!(
            position.abs_diff(ms + (past as u64 + 100) / 48) <= 1,
            "{ms}: {position}"
        );
    }
}

#[test]
fn seeks_and_starts_in_the_middle_dont_click() {
    let rig = Rig::new(48_000);
    let song = wav(48_000, 480_000, |_| 0.5);
    rig.play_file(1, &song.0, 3_000);
    let mut audio = rig.pull(4_800);
    rig.engine.seek(6_000);
    audio.extend(rig.pull_until("the seek", |rig| {
        rig.engine.is_settled() && rig.engine.snapshot().state == State::Playing
    }));
    audio.extend(rig.pull(4_800));
    rig.engine.stop();
    audio.extend(rig.pull_until("the stop", |rig| rig.engine.is_settled()));
    audio.extend(rig.pull(1_000));
    assert!(biggest_jump(&audio) < 0.003, "{}", biggest_jump(&audio));
    assert_eq!(audio.last(), Some(&0.0));
    // The old and the new place overlap for a moment.
    assert!(peak(&audio) < 0.72);
}

#[test]
fn seeking_past_the_end_ends_the_song() {
    let rig = Rig::new(48_000);
    let song = wav(48_000, 48_000, noise(1));
    rig.play_file(1, &song.0, 0);
    rig.pull(100);
    rig.engine.seek(99_000);
    rig.wait_for_event(|event| *event == Event::Ended { token: 1 });
}

#[test]
fn pause_and_resume_lose_nothing_and_rest_the_device() {
    let rig = Rig::new(48_000);
    let place = |i: usize| i as f32 / 200_000.0;
    let song = wav(48_000, 190_000, place);
    rig.play_file(1, &song.0, 0);
    let mut audio = rig.pull(10_000);
    rig.engine.pause();
    assert_eq!(rig.engine.snapshot().state, State::Paused);
    rig.wait_for_state(State::Paused);
    audio.extend(rig.pull(2_000));
    assert_eq!(audio.last(), Some(&0.0));
    let paused_at = rig.engine.snapshot().position_ms;
    assert!(paused_at.abs_diff(10_480 / 48) <= 1, "{paused_at}");
    rig.until("the device to rest", || !rig.sink.running.load(SeqCst));
    let wakes = rig.wakes.load(SeqCst);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(rig.wakes.load(SeqCst), wakes);
    assert_eq!(rig.engine.snapshot().position_ms, paused_at);

    rig.engine.resume();
    rig.until("the device", || rig.sink.running.load(SeqCst));
    rig.wait_for_state(State::Playing);
    let after = left(&rig.pull(1_000));
    assert_eq!(rig.sink.opens.load(SeqCst), 1);
    assert!(
        (after[999] - place(10_480 + 1_000)).abs() < 1e-4,
        "{} {}",
        after[999],
        place(11_480)
    );
    audio.extend(after.iter().flat_map(|x| [*x; 2]));
    assert!(biggest_jump(&audio) < 0.003);
}

#[test]
fn seeking_while_paused_stays_paused() {
    let rig = Rig::new(48_000);
    let song = wav(48_000, 480_000, |i| i as f32 / 500_000.0);
    rig.play_file(1, &song.0, 0);
    rig.pull(1_000);
    rig.engine.pause();
    rig.wait_for_state(State::Paused);
    rig.pull(1_000);
    rig.until("the device to rest", || !rig.sink.running.load(SeqCst));
    for ms in (0..50).map(|i| i * 100) {
        rig.engine.seek(ms);
    }
    rig.engine.seek(5_000);
    rig.wait_for_state(State::Paused);
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(rig.engine.snapshot().position_ms, 5_000);
    rig.engine.resume();
    let audio = rig.pull_until("sound", |rig| rig.engine.snapshot().position_ms > 5_050);
    let first = left(&audio).into_iter().find(|x| *x > 0.1);
    assert!(first.is_some_and(|x| x < 0.49));
    assert!((left(&audio).last().unwrap() - 0.485).abs() < 0.01);
}

#[test]
fn the_position_is_what_is_heard() {
    let rig = Rig::new(48_000);
    rig.sink.delay_ms.store(200, SeqCst);
    let song = wav(44_100, 441_000, |_| 0.1);
    rig.play_file(1, &song.0, 2_000);
    assert_eq!(rig.engine.snapshot().position_ms, 2_000);
    rig.wait_for_state(State::Loading);
    rig.pull_now(4_800);
    let pulled = Instant::now();
    rig.wait_for_state(State::Playing);
    assert_eq!(rig.engine.snapshot().duration_ms, 10_000);
    let mut last = 0;
    while pulled.elapsed() < Duration::from_millis(400) {
        let position = rig.engine.snapshot().position_ms;
        let since = pulled.elapsed().as_millis() as u64;
        let ideal = 2_000 + since.saturating_sub(200).min(100);
        assert!(
            position.abs_diff(ideal) <= 4,
            "{since} ms: {position} instead of {ideal}"
        );
        assert!(position >= last);
        last = position;
        std::thread::sleep(Duration::from_millis(3));
    }
    assert!(last.abs_diff(2_100) <= 1);
}

#[test]
fn volume_is_perceptual_smooth_and_zero_is_silence() {
    let rig = Rig::new(48_000);
    let song = wav(48_000, 480_000, |_| 0.5);
    rig.engine.set_volume(0.5);
    rig.play_file(1, &song.0, 0);
    let audio = rig.pull(1_000);
    assert_eq!(audio[0], 0.0625);
    assert_eq!(audio[1_999], 0.0625);
    rig.engine.set_volume(0.0);
    let audio = rig.pull(4_800);
    assert!(biggest_jump(&audio) < 0.001);
    assert_eq!(audio[9_599], 0.0);
    rig.engine.set_volume(1.0);
    let audio = rig.pull(4_800);
    assert!(biggest_jump(&audio) < 0.001);
    assert_eq!(audio[9_599], 0.5);
}

#[test]
fn the_equalizer_reaches_the_sound() {
    let rig = Rig::new(48_000);
    let song = wav(48_000, 480_000, |i| {
        (2.0 * PI * 1000.0 * i as f64 / 48_000.0).sin() as f32 * 0.5
    });
    rig.play_file(1, &song.0, 0);
    let before = peak(&rig.pull(4_800));
    let mut eq = Eq {
        on: true,
        gains: [0.0; 10],
    };
    eq.gains[5] = -12.0;
    rig.engine.set_eq(eq);
    let audio = rig.pull(48_000);
    assert!(biggest_jump(&audio) < 0.07);
    let after = peak(&audio[80_000..]);
    assert!((20.0 * (after / before).log10() + 12.0).abs() < 0.2);
    rig.engine.set_eq(Eq { on: false, ..eq });
    let audio = rig.pull(48_000);
    assert!((peak(&audio[80_000..]) - before).abs() < 1e-3);
}

#[test]
fn the_spectrum_shows_what_is_heard() {
    let rig = Rig::new(48_000);
    assert_eq!(rig.engine.spectrum(), [0.0; BARS]);
    let song = wav(48_000, 480_000, |i| {
        (2.0 * PI * 1000.0 * i as f64 / 48_000.0).sin() as f32 * 0.5
    });
    rig.engine.set_volume(0.0);
    rig.play_file(1, &song.0, 0);
    rig.pull(9_600);
    rig.pull_until("the tone", |rig| rig.engine.spectrum().iter().any(|bar| *bar > 0.8));
    let bars = rig.engine.spectrum();
    let top = (0..BARS)
        .max_by(|a, b| bars[*a].total_cmp(&bars[*b]))
        .unwrap();
    assert!(top.abs_diff(25) <= 1, "{bars:?}");
    rig.engine.pause();
    rig.pull_until("silence", |rig| rig.engine.spectrum() == [0.0; BARS]);
}

#[test]
fn a_lost_device_is_replaced_and_the_song_goes_on() {
    let rig = Rig::new(48_000);
    let song = wav(48_000, 480_000, |i| {
        (2.0 * PI * 100.0 * i as f64 / 48_000.0).sin() as f32 * 0.5
    });
    rig.play_file(1, &song.0, 0);
    rig.pull(48_000);
    rig.sink.rate.store(96_000, SeqCst);
    rig.lose_device();
    rig.until("a new device", || {
        rig.sink.opens.load(SeqCst) == 2 && rig.sink.running.load(SeqCst)
    });
    let audio = left(&rig.pull(96_000));
    for (i, x) in audio.iter().enumerate().skip(1_000) {
        let ideal = (2.0 * PI * 100.0 * i as f64 / 96_000.0).sin() * 0.5;
        assert!((f64::from(*x) - ideal).abs() < 0.01, "{i}: {x} {ideal}");
    }
    std::thread::sleep(Duration::from_millis(5));
    assert!(rig.engine.snapshot().position_ms.abs_diff(2_000) <= 2);
    assert_eq!(rig.engine.snapshot().state, State::Playing);

    rig.sink.missing.store(true, SeqCst);
    rig.lose_device();
    rig.wait_for_state(State::Paused);
    let position = rig.engine.snapshot().position_ms;
    rig.sink.missing.store(false, SeqCst);
    rig.engine.resume();
    rig.pull_until("sound", |rig| {
        rig.engine.snapshot().position_ms > position + 20
    });
}

#[test]
fn a_device_that_hangs_is_replaced() {
    let rig = Rig::with(
        48_000,
        crate::control::Timing {
            stuck: Duration::from_millis(100),
            ..TIMING
        },
    );
    let song = wav(48_000, 480_000, noise(1));
    rig.play_file(1, &song.0, 0);
    rig.until("a new device", || rig.sink.opens.load(SeqCst) >= 2);
}

#[test]
fn without_a_device_playing_fails() {
    let rig = Rig::new(48_000);
    rig.sink.missing.store(true, SeqCst);
    let song = wav(48_000, 48_000, noise(1));
    rig.engine.play(4, file(&song.0), 0);
    rig.until("the event", || {
        rig.saw(|event| matches!(event, Event::NoDevice { token: 4, .. }))
    });
    rig.wait_for_state(State::Idle);
}

#[test]
fn a_song_that_cant_be_opened_fails() {
    let rig = Rig::new(48_000);
    rig.engine
        .play(1, file(Path::new("/nowhere/at/all.mp3")), 0);
    rig.wait_for_event(|event| matches!(event, Event::Failed { token: 1, .. }));
    rig.engine.play(2, file(&std::env::temp_dir()), 0);
    rig.wait_for_event(|event| matches!(event, Event::Failed { token: 2, .. }));

    let song = wav(48_000, 30_000, noise(1));
    rig.play_file(3, &song.0, 0);
    rig.engine
        .prepare(Some((4, file(Path::new("/nowhere.flac")))));
    rig.pull(20_000);
    assert!(!rig.saw(|event| matches!(event, Event::Failed { token: 4, .. })));
    rig.wait_for_event(|event| matches!(event, Event::Failed { token: 4, .. }));
    let events = rig.events.lock().unwrap();
    assert_eq!(events[events.len() - 2], Event::Advanced { token: 4 });
}

#[test]
fn the_prepared_song_can_be_changed() {
    let rig = Rig::new(48_000);
    let first = wav(48_000, 48_000, noise(1));
    let second = wav(48_000, 48_000, |_| 0.5);
    let third = wav(48_000, 48_000, |_| 0.25);
    rig.play_file(1, &first.0, 0);
    rig.engine.prepare(Some((2, file(&second.0))));
    rig.wait_for_next();
    rig.engine.prepare(Some((3, file(&third.0))));
    rig.until("the change", || rig.engine.is_settled());
    rig.pull(1_000);
    rig.wait_for_next();
    let audio = rig.pull(50_000 - 1_000);
    assert_eq!(audio[96_000], 0.25);
    rig.engine.prepare(Some((4, file(&second.0))));
    rig.engine.prepare(None);
    rig.wait_for_event(|event| *event == Event::Ended { token: 3 });
}

#[test]
fn a_song_prepared_at_the_last_moment_still_follows() {
    for early in [0usize, 200, 2_000] {
        let rig = Rig::new(48_000);
        let first = wav(48_000, 20_000, noise(1));
        let second = wav(48_000, 20_000, |_| 0.5);
        rig.play_file(1, &first.0, 0);
        rig.pull(20_000 - early);
        rig.engine.prepare(Some((2, file(&second.0))));
        rig.wait_for_event(|event| *event == Event::Advanced { token: 2 });
        rig.wait_for_event(|event| *event == Event::Ended { token: 2 });
        assert!(!rig.saw(|event| *event == Event::Ended { token: 1 }));
    }
}

#[test]
fn hammering_the_buttons_ends_in_a_sane_state() {
    let rig = Rig::new(48_000);
    let songs = [
        wav(44_100, 90_000, noise(1)),
        wav(48_000, 90_000, noise(2)),
        wav(22_050, 40_000, noise(3)),
    ];
    let mut dice = 12_345u32;
    for token in 1..400u64 {
        dice = dice.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        let song = file(&songs[(dice >> 8) as usize % 3].0);
        let ms = u64::from(dice >> 20) % 2_500;
        match (dice >> 16) % 9 {
            0 | 1 => rig.engine.play(token, song, ms),
            2 | 3 => rig.engine.prepare(Some((token, song))),
            4 => rig.engine.seek(ms),
            5 => rig.engine.pause(),
            6 => rig.engine.resume(),
            7 => rig.engine.set_crossfade((ms % 3) as f32 / 10.0),
            _ => rig.engine.stop(),
        }
        for _ in 0..(dice >> 24) % 12 {
            assert!(
                rig.pull_now(300)
                    .iter()
                    .all(|x| x.is_finite() && x.abs() <= 1.001)
            );
        }
    }
    rig.engine.set_crossfade(0.0);
    rig.engine.play(1_000, file(&songs[1].0), 0);
    rig.wait_for_event(|event| *event == Event::Ended { token: 1_000 });
    rig.wait_for_state(State::Idle);
}

#[test]
fn it_only_wakes_the_window_when_something_happens() {
    let rig = Rig::new(48_000);
    let song = wav(48_000, 480_000, noise(1));
    rig.play_file(1, &song.0, 0);
    rig.pull(1_000);
    rig.wait_for_state(State::Playing);
    let wakes = rig.wakes.load(SeqCst);
    assert!((1..=4).contains(&wakes), "{wakes}");
    rig.pull(100_000);
    assert_eq!(rig.wakes.load(SeqCst), wakes);
}

/// Needs a sound device: `cargo test -p nj-engine real_device -- --ignored`
#[test]
#[ignore = "needs a sound device"]
fn a_real_device_plays_at_normal_speed() {
    let engine = crate::Engine::new(std::sync::Arc::new(|| {}));
    engine.set_volume(0.3);
    let song = wav(44_100, 441_000, |i| {
        (2.0 * PI * 440.0 * i as f64 / 44_100.0).sin() as f32 * 0.3
    });
    engine.play(1, file(&song.0), 0);
    let start = Instant::now();
    while engine.snapshot().position_ms < 200 {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "{:?} {:?}",
            engine.snapshot(),
            engine.events()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let start = Instant::now();
    std::thread::sleep(Duration::from_secs(2));
    let position = engine.snapshot().position_ms;
    assert!(
        position.abs_diff(200 + start.elapsed().as_millis() as u64) < 60,
        "{position}"
    );
    assert!(engine.spectrum().iter().any(|bar| *bar > 0.3));
    engine.pause();
    std::thread::sleep(Duration::from_secs(4));
    let paused = engine.snapshot();
    assert_eq!(paused.state, State::Paused);
    engine.resume();
    std::thread::sleep(Duration::from_millis(500));
    assert!(engine.snapshot().position_ms > paused.position_ms + 200);
}
