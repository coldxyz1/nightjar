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
    Some(Art::Url(format!("demo:{n}")))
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

/// A small abstract cover: one of six compositions in one of eight palettes.
pub fn cover(n: usize, size: usize) -> Vec<u8> {
    let big = rough_cover(n, size * 2);
    let at = |x: usize, y: usize, k: usize| big[(y * size * 2 + x) * 4 + k] as u32;
    let mut out = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            for k in 0..4 {
                out.push(((at(x * 2, y * 2, k) + at(x * 2 + 1, y * 2, k) + at(x * 2, y * 2 + 1, k) + at(x * 2 + 1, y * 2 + 1, k)) / 4) as u8);
            }
        }
    }
    out
}

fn rough_cover(n: usize, size: usize) -> Vec<u8> {
    const P: [[Rgb; 4]; 8] = [
        [Rgb(0.09, 0.14, 0.30), Rgb(0.96, 0.55, 0.42), Rgb(0.99, 0.83, 0.62), Rgb(0.27, 0.36, 0.62)],
        [Rgb(0.16, 0.08, 0.20), Rgb(0.90, 0.32, 0.45), Rgb(0.98, 0.72, 0.42), Rgb(0.45, 0.20, 0.48)],
        [Rgb(0.05, 0.20, 0.24), Rgb(0.30, 0.68, 0.62), Rgb(0.95, 0.88, 0.70), Rgb(0.12, 0.38, 0.44)],
        [Rgb(0.20, 0.24, 0.12), Rgb(0.72, 0.74, 0.32), Rgb(0.96, 0.90, 0.72), Rgb(0.42, 0.48, 0.22)],
        [Rgb(0.10, 0.10, 0.16), Rgb(0.42, 0.45, 0.92), Rgb(0.85, 0.80, 0.98), Rgb(0.24, 0.22, 0.52)],
        [Rgb(0.30, 0.12, 0.08), Rgb(0.88, 0.45, 0.20), Rgb(0.98, 0.85, 0.66), Rgb(0.60, 0.24, 0.14)],
        [Rgb(0.08, 0.12, 0.20), Rgb(0.36, 0.60, 0.88), Rgb(0.90, 0.95, 0.98), Rgb(0.18, 0.32, 0.56)],
        [Rgb(0.22, 0.10, 0.22), Rgb(0.86, 0.50, 0.72), Rgb(0.98, 0.86, 0.88), Rgb(0.48, 0.24, 0.50)],
    ];
    let p = P[(n * 5 + n / 8) % 8];
    let mut out = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let (u, v) = (x as f32 / size as f32, y as f32 / size as f32);
            let c = match n % 6 {
                0 => {
                    let sun = ((u - 0.5).powi(2) + (v - 0.46).powi(2)).sqrt();
                    let sea = v > 0.62;
                    if sea && ((v * 38.0).sin() + (u * 9.0 + v * 60.0).sin() * 0.4) > 0.55 - (v - 0.62) && (u - 0.5).abs() < 0.3 { p[2] }
                    else if sea { p[3].mix(p[0], (v - 0.62) * 2.2) }
                    else if sun < 0.23 { p[2].mix(p[1], ((v - 0.2) * 2.0).clamp(0.0, 1.0)) }
                    else { p[0].mix(p[1], v * 0.75) }
                }
                1 => {
                    let k = ((u * 5.0).floor() as usize + (v * 5.0).floor() as usize * 3 + n) % 7;
                    let (fu, fv) = ((u * 5.0).fract() - 0.5, (v * 5.0).fract() - 0.5);
                    if fu * fu + fv * fv < 0.16 { p[k % 3 + 1] } else { p[0] }
                }
                2 => {
                    let w = ((u - 0.2) * 7.0 + (v * 6.0).sin() * 0.9 + n as f32).sin();
                    if w > 0.45 { p[2] } else if w > -0.1 { p[1] } else if w > -0.6 { p[3] } else { p[0] }
                }
                3 => {
                    let h = |a: f32, b: f32, c: f32| 0.55 + a * (u * b + c).sin();
                    if v > h(0.08, 7.0, 0.0) + 0.24 { p[0] } else if v > h(0.1, 5.0, 2.0) + 0.1 { p[3] } else if v > h(0.12, 4.0, 4.0) { p[1] } else { p[2].mix(p[1], v * 0.5) }
                }
                4 => {
                    let d = ((u - 0.5).powi(2) + (v - 0.5).powi(2)).sqrt();
                    if d < 0.06 { p[2] } else if ((d * 26.0) as i32) % 2 == 0 && d < 0.44 { p[1].mix(p[3], d * 2.0) } else { p[0] }
                }
                _ => {
                    if u + v < 0.7 { p[1] } else if u - v > 0.25 { p[2] } else if u + v > 1.45 { p[3] } else { p[0] }
                }
            };
            out.extend([c.0, c.1, c.2].map(|k| (k * 255.0) as u8));
            out.push(255);
        }
    }
    out
}
