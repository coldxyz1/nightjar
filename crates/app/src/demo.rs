//! Made-up songs with drawn covers, for `--demo` and the pictures in the README.

use crate::color::Rgb;
use nj_core::*;

pub const SONGS: [(&str, &str, &str, u64); 14] = [
    ("Saltwater Radio", "Ines Marlow", "Low Tide Letters", 224),
    ("Paper Lanterns", "The Quiet Fourth", "Paper Lanterns", 198),
    ("Every Window Lit", "Odd Harbour", "Every Window Lit", 251),
    ("Slow Orchard", "Mira Fenn", "Orchard Tapes", 187),
    ("Tram 47", "Kettle & Crane", "City Without Clocks", 212),
    ("North of Sleep", "Ines Marlow", "Low Tide Letters", 243),
    ("Copper Weather", "Dovetail", "Copper Weather", 205),
    ("Halfway Constellation", "Juniper Vale", "Halfway Constellation", 268),
    ("Borrowed Coats", "Mira Fenn", "Orchard Tapes", 176),
    ("Glass Mountains", "Odd Harbour", "Every Window Lit", 229),
    ("Last Swim", "Paloma Reyes-Holt", "Last Swim", 191),
    ("Green Room", "Kettle & Crane", "City Without Clocks", 234),
    ("Thistle", "Dovetail", "Copper Weather", 163),
    ("Moth Season", "Juniper Vale", "Halfway Constellation", 217),
];

pub const PLAYLISTS: [(&str, u32); 10] = [
    ("Night bus", 48),
    ("Sunday, slowly", 31),
    ("Loud kitchen", 64),
    ("Rain on the skylight", 27),
    ("Songs for driving home", 82),
    ("New to me", 19),
    ("Study, no words", 113),
    ("Summer that wouldn't end", 57),
    ("Running, badly", 40),
    ("Before the coffee", 22),
];

pub const WORDS: &str = "[00:08.00]The harbour lights are blinking out of time
[00:13.20]You leave the kettle singing on the stove
[00:18.60]I count the boats and every one is mine
[00:24.10]And none of them are going where you go
[00:30.00]So tune me in, I'm somewhere in the static
[00:35.40]A little voice behind the evening news
[00:41.00]Saltwater radio, playing for the traffic
[00:46.80]Saltwater radio, playing it for you
[00:54.00]The tide has drawn a map along the wall
[00:59.50]I trace it with a finger in the dark
[01:05.20]You said you never heard the signal at all
[01:11.00]I said it only carries after dark
[01:17.20]So tune me in, I'm somewhere in the static";

fn art(n: usize) -> Option<Art> {
    Some(Art::Url(match n {
        0 => "asset:tide".into(),
        20 => "asset:bus".into(),
        _ => format!("demo:{n}"),
    }))
}

pub fn tracks(source: Source) -> Vec<Track> {
    SONGS
        .iter()
        .enumerate()
        .map(|(i, (title, artist, album, s))| Track {
            id: format!("demo:{i}"),
            source,
            title: title.to_string(),
            artist: artist.to_string(),
            album: album.to_string(),
            duration_ms: s * 1000,
            art: art(SONGS.iter().position(|x| x.2 == *album).unwrap()),
            media: String::new(),
            track_no: 0,
            explicit: false,
        })
        .collect()
}

pub fn playlists() -> Vec<Collection> {
    PLAYLISTS
        .iter()
        .enumerate()
        .map(|(i, (title, n))| Collection {
            id: format!("demo-list:{i}"),
            source: Source::Spotify,
            kind: CollectionKind::Playlist,
            title: title.to_string(),
            subtitle: String::new(),
            art: art(20 + i),
            count: Some(*n),
            listable: true,
        })
        .collect()
}

pub fn albums() -> Vec<Collection> {
    let mut seen: Vec<Collection> = Vec::new();
    for t in tracks(Source::Spotify) {
        if !seen.iter().any(|c| c.title == t.album) {
            seen.push(Collection {
                id: format!("demo-album:{}", t.album),
                source: Source::Spotify,
                kind: CollectionKind::Album,
                title: t.album,
                subtitle: t.artist,
                art: t.art,
                count: None,
                listable: true,
            });
        }
    }
    seen
}

/// Original sleeve illustrations. Sample straight into the requested image:
/// even for the largest jacket there is no separate oversize working canvas.
pub fn cover(n: usize, size: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(size * size * 4);
    let sample = if size < 200 { 2 } else { 1 };
    let scale = 1.0 / (size * sample) as f32;
    for y in 0..size {
        for x in 0..size {
            let mut c = Rgb(0.0, 0.0, 0.0);
            for j in 0..sample {
                for i in 0..sample {
                    let u = ((x * sample + i) as f32 + 0.5) * scale;
                    let v = ((y * sample + j) as f32 + 0.5) * scale;
                    let a = print(n, u, v);
                    c = c.mix(a, 1.0 / (j * sample + i + 1) as f32);
                }
            }
            let grain = (hash(x as u32, y as u32) - 0.5) * if size < 100 { 0.04 } else { 0.085 };
            out.extend([c.0, c.1, c.2].map(|k| ((k + grain).clamp(0.0, 1.0) * 255.0) as u8));
            out.push(255);
        }
    }
    out
}

fn hash(x: u32, y: u32) -> f32 {
    let v = x.wrapping_mul(374761393).wrapping_add(y.wrapping_mul(668265263));
    let v = (v ^ (v >> 13)).wrapping_mul(1274126177);
    (v ^ (v >> 16)) as f32 / u32::MAX as f32
}

fn ink(hex: u32) -> Rgb {
    Rgb((hex >> 16) as f32 / 255.0, (hex >> 8 & 255) as f32 / 255.0, (hex & 255) as f32 / 255.0)
}

fn stars(u: f32, v: f32) -> f32 {
    let (a, b) = (u * 16.0, v * 16.0);
    let (x, y) = (a as u32, b as u32);
    let seed = hash(x, y);
    let dx = a.fract() - 0.15 - seed * 0.7;
    let dy = b.fract() - 0.15 - hash(y, x) * 0.7;
    if seed > 0.92 && (dx.abs() * dy.abs() < 0.005 && dx.abs() + dy.abs() < 0.25) { 0.96 }
    else if dx * dx + dy * dy < 0.0025 { seed * 0.86 }
    else { 0.0 }
}

/// Low Tide Letters. A lighthouse in a cut-paper sea, with its beam and
/// concentric radio waves etched through a bank of violet light.
fn coast(u: f32, v: f32) -> Rgb {
    let night = ink(0x101239);
    let sea = ink(0x126194);
    let light = ink(0xffefb7);
    let rose = ink(0xff797f);
    let r = ((u - 0.66).powi(2) + (v - 0.34).powi(2)).sqrt();
    let mut sky = night.mix(ink(0x774bc5), (v * 1.8).min(1.0));
    sky = sky.mix(rose, (v * 1.57).powi(3).min(1.0));
    sky = sky.mix(light, stars(u, v));
    if r < 0.48 && r > 0.09 && (r * 15.0).fract() < 0.034 { sky = sky.mix(light, 0.34); }
    let beam = (v - 0.342 + (0.66 - u) * 0.14).abs();
    if u < 0.66 && beam < (0.66 - u) * 0.21 {
        sky = sky.mix(light, 0.19 + u * 0.78);
    }
    if r < 0.16 { sky = sky.mix(light, (1.0 - r / 0.16).powi(2) * 0.94); }
    if v > 0.575 + (u * 8.0).cos() * 0.036 + (u * 19.0).sin() * 0.013 { sky = ink(0x623565); }
    if v > 0.625 {
        let row = (v * 116.0).floor() as u32;
        let f = hash(row, 5);
        let x = u + (v * 114.0 + u * 9.0).sin() * 0.045 + f * 0.25;
        let delta = v - 0.625;
        sky = sea.mix(night, delta * 2.45).mix(ink(0x59d5de), 0.18 * f);
        if (x * 4.0).fract() < 0.34 { sky = sky.mix(ink(0x76e2ec), f * 0.36); }
        if (u - 0.56 + 0.5 * delta + f * 0.14).abs() < (0.022 + delta * 0.53) * f {
            sky = light.mix(rose, f * 0.8);
        }
    }
    let rock = 0.555 + 0.71 * (u - 0.695).abs() + 0.012 * (36.0 * u).sin() + 0.006 * (93.0 * u).cos();
    if v > rock && v < 0.689 + 0.03 * (18.0 * u).sin() { sky = ink(0x181639); }
    let x = (u - 0.66).abs();
    if (0.368..0.598).contains(&v) && x < 0.023 + (v - 0.36) * 0.105 {
        sky = if u > 0.669 { ink(0x492c56) } else if (v * 17.0).fract() < 0.40 { ink(0xf35066) } else { light };
    }
    if (0.313..0.381).contains(&v) && x < 0.035 { sky = night; }
    if (0.323..0.358).contains(&v) && x < 0.028 { sky = light; }
    if (0.275..0.317).contains(&v) && x < (v - 0.275) * 1.18 { sky = ink(0x281537); }
    if (0.366..0.378).contains(&v) && x < 0.049 { sky = night; }
    for i in 0..3 {
        let f = i as f32;
        let swell = 0.81 + f * 0.082 + (u * 7.0 + f * 1.8).sin() * 0.07 + (u * 14.0 - f).cos() * 0.023;
        if v > swell && (u - 0.54).abs() > 0.28 - 0.06 * f {
            sky = if v < swell + 0.007 { ink(0x71d4d8) } else { sea.mix(night, 0.48 + 0.25 * f) };
        }
    }
    sky
}

fn print(n: usize, u: f32, v: f32) -> Rgb {
    let (x, y) = (u - 0.5, v - 0.5);
    let d = (x * x + y * y).sqrt();
    let navy = ink(0x101333);
    let paper = ink(0xffe6bd);
    match n {
        0 => coast(u, v),
        1 | 25 => {
            // Folded paper lanterns in a red or sea-green screen print.
            let (a, b, c) = if n == 1 { (0x4c103e, 0xfb4c48, 0xffc246) } else { (0x142867, 0x00a5a1, 0xedfa91) };
            let (i, j) = ((u * 3.0).floor(), (v * 3.0).floor());
            let (du, dv) = ((u * 3.0).fract() - 0.5, (v * 3.0).fract() - 0.5);
            let f = hash(i as u32, j as u32);
            if du.abs() + dv.abs() * 0.58 < 0.49 && dv.abs() < 0.39 {
                let t = (du + 0.5 + dv * 0.16).clamp(0.0, 1.0);
                if (du * 16.0).sin() > 0.86 { ink(a).mix(ink(b), f) }
                else { ink(c).mix(ink(b), (t + f * 0.32).min(1.0)) }
            } else if du.abs() < 0.012 { paper } else { ink(a).mix(navy, v * 0.5) }
        }
        2 | 20 => {
            // Receding blocks of windows, a crescent, and the last lit bus.
            let pink = if n == 20 { ink(0xec538f) } else { ink(0x37b9ae) };
            let mut c = navy.mix(pink, v);
            let moon = (u - 0.32).powi(2) + (v - 0.26).powi(2);
            if moon < 0.016 && (u - 0.36).powi(2) + (v - 0.21).powi(2) > 0.012 { c = paper; }
            for i in 0..2 {
                let j = (u * 9.0 + i as f32 * 0.5).floor() as u32;
                let top = 0.27 + hash(j, 17 + i) * 0.30 + i as f32 * 0.18;
                if v > top {
                    c = if i == 0 { ink(0x393876) } else { navy };
                    if (u * 27.0).fract() < 0.42 && ((v - top) * 27.0).fract() > 0.45
                        && hash((u * 27.0) as u32, (v * 27.0) as u32) > 0.59 { c = paper.mix(pink, 0.38); }
                }
            }
            if v > 0.77 { c = ink(0x100e25); }
            if (0.15..0.80).contains(&u) && (0.665..0.835).contains(&v) {
                c = if v > 0.709 && v < 0.774 && (u * 13.0).fract() > 0.13 { paper } else { pink };
            }
            if ((u - 0.274).abs() - 0.001).powi(2) + (v - 0.827).powi(2) < 0.0014
                || (u - 0.68).powi(2) + (v - 0.827).powi(2) < 0.0014 { c = navy; }
            if v > 0.86 { c = c.mix(pink, (v * 94.0).sin().abs() * 0.38 * (1.0 - u)); }
            c
        }
        3 | 21 => {
            let (leaf, fruit, bg) = if n == 3 { (0x164844, 0xff6557, 0xffb8ca) } else { (0x403279, 0xffad39, 0xffeed2) };
            let mut c = ink(bg);
            for (a, b, rad) in [(0.23, 0.28, 0.23), (0.74, 0.54, 0.28), (0.26, 0.90, 0.29)] {
                let (dx, dy) = (u - a, v - b);
                let dist = dx * dx + dy * dy;
                if dist < rad * rad { c = ink(fruit).mix(ink(0xbb174a), (0.35 + dx + dy).clamp(0.0, 0.8)); }
                if dist < rad * rad && (dx + 0.04).powi(2) + (dy + 0.02).powi(2) < rad * rad * 0.25 { c = paper; }
                let (l, k) = (dx - 0.13, dy + rad);
                if (l + k).powi(2) * 22.0 + (l - k).powi(2) * 76.0 < 1.0 { c = ink(leaf); }
            }
            c
        }
        4 | 26 => {
            let a = if n == 4 { ink(0x6458f7) } else { ink(0x226a75) };
            let b = if n == 4 { ink(0xff80cb) } else { ink(0xbafaca) };
            let mut c = navy.mix(a, u * 0.38);
            for i in 0..7 {
                let j = i as f32;
                let r = ((x + 0.30 - 0.10 * j).powi(2) + (y - 0.24 + j * 0.08).powi(2)).sqrt();
                if r < 0.24 {
                    c = if r > 0.231 { paper } else { a.mix(b, (r * 3.8 + y * 0.35).clamp(0.0, 1.0)) };
                }
            }
            c
        }
        6 | 23 => {
            // Raindrops in a window, over bands of distant coloured light.
            let warm = if n == 6 { ink(0xff853c) } else { ink(0xfd6094) };
            let cool = if n == 6 { ink(0x206675) } else { ink(0x575ec5) };
            let mut c = navy.mix(cool, 0.3 + v * 0.5);
            let z = ((u + v * 0.24) * 13.0).sin() * 0.5 + 0.5;
            c = c.mix(warm, (z * z * (1.0 - (v - 0.60).abs() * 1.9)).clamp(0.0, 1.0));
            let (a, b) = ((u + v * 0.19) * 12.0, v * 8.0);
            let f = hash(a as u32, b as u32);
            let (dx, dy) = (a.fract() - 0.5, b.fract() - 0.5);
            if dx * dx + dy * dy < 0.09 * f {
                c = if dy > 0.14 || dx < -0.16 { paper } else { c.mix(navy, 0.67) };
            }
            if (u - 0.3).abs() < 0.012 || (v - 0.71).abs() < 0.018 { c = navy; }
            c
        }
        7 | 28 => {
            let a = if n == 7 { ink(0x543382) } else { ink(0xc02352) };
            let mut c = navy.mix(a, 1.0 - d);
            let angle = y.atan2(x);
            let r = d + (angle * 8.0).cos() * 0.046;
            if d < 0.43 && (r * 22.0).fract() < 0.14 { c = ink(0xefa3ff); }
            if d < 0.19 && x.abs() * y.abs() < 0.003 { c = paper; }
            c.mix(paper, stars(u, v))
        }
        10 | 27 => {
            let mut c = ink(0x095b78).mix(ink(0x50e1ce), v);
            for i in 0..5 {
                let y = 0.16 + i as f32 * 0.18;
                if (v - y - (u * 11.0 + y * 6.0).sin() * 0.06).abs() < 0.033 { c = ink(0xc4f6db); }
            }
            if (x + y * 0.5).powi(2) * 20.0 + (y - x * 0.3).powi(2) * 4.8 < 1.0 {
                c = if (x + y * 0.5) * 1.5 > 0.0 { ink(0xfa6654) } else { ink(0xffc354) };
            }
            c
        }
        22 => {
            let angle = (y.atan2(x) + std::f32::consts::PI) * 3.82;
            if d < 0.16 { navy } else if d < 0.25 { ink(0xffca4e) }
            else if (angle + 2.0 * d).fract() < 0.48 { ink(0xe83e35) } else { paper }
        }
        24 => {
            let mut c = ink(0x46236a).mix(ink(0xfd8559), v);
            for i in 0..4 {
                let f = i as f32;
                if v > 0.36 + f * 0.1 + (u * 5.0 + f * 0.8).cos() * 0.10 { c = ink(0xb45578).mix(navy, f * 0.26); }
            }
            if v > 0.55 {
                let w = (v - 0.55) * 0.72;
                let road = (u - 0.52 - (v * 13.0).sin() * (v - 0.55) * 0.58).abs();
                if road < w { c = if road > w * 0.94 || (road < 0.012 && (v * 14.0).fract() < 0.58) { paper } else { navy }; }
            }
            c
        }
        _ => {
            let phase = (u * 11.0 + (v * 7.0).cos() + n as f32).sin();
            if phase > 0.4 { ink(0xf6c694) } else if phase > -0.1 { ink(0xab684c) } else { ink(0x412031) }
        }
    }
}
