//! Finds lyrics and works out when each word is sung.

use crate::files::{cache_path, read_capped, unix_now, write_atomic};
use crate::json::Json;
use crate::{Result, err, library, net};
use lofty::config::ParseOptions;
use lofty::file::TaggedFileExt;
use lofty::tag::ItemKey;
use nj_core::{LyricLine, Lyrics, Source, Track, Word};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

const BASE: &str = "https://lrclib.net";
const FILE_MAX: u64 = 1024 * 1024;
const DAY: u64 = 24 * 60 * 60;
/// How far another recording's length may be off for its lyrics to still fit.
const LENGTH_SLACK: f64 = 3.0;

/// Looks next to the song, then in its tags, then at lrclib.net.
pub fn find(track: &Track, cache_dir: &Path) -> Result<Option<Lyrics>> {
    find_at(BASE, track, cache_dir)
}

fn find_at(base: &str, track: &Track, cache_dir: &Path) -> Result<Option<Lyrics>> {
    if track.source == Source::Radio {
        return Ok(None);
    }
    let own = (track.source == Source::Local)
        .then(|| own_text(Path::new(&track.media)))
        .flatten();
    if let Some(lyrics) = own.map(|text| parse_lrc(&text, track.duration_ms))
        && has_words(&lyrics)
    {
        return Ok(Some(lyrics));
    }
    if track.title.is_empty() || track.artist.is_empty() {
        return Ok(None);
    }

    let seconds = (track.duration_ms as f64 / 1000.0).round();
    let length = seconds.to_string();
    let key = [track.artist.as_str(), &track.title, &track.album, &length];
    let path = cache_path(cache_dir, &key);
    let text = match read_cache(&path) {
        Some(text) => text,
        None => {
            let text = ask(base, track, seconds)?;
            let kept = Kept {
                at: unix_now(),
                text: text.clone(),
            };
            // Without a cache the next look is only slower.
            let _ = write_atomic(&path, |file| Ok(serde_json::to_writer(file, &kept)?));
            text
        }
    };
    Ok(text
        .map(|text| parse_lrc(&text, track.duration_ms))
        .filter(has_words))
}

fn has_words(lyrics: &Lyrics) -> bool {
    lyrics.lines.iter().any(|line| !line.text.is_empty())
}

#[derive(Serialize, Deserialize)]
struct Kept {
    at: u64,
    text: Option<String>,
}

fn read_cache(path: &Path) -> Option<Option<String>> {
    let kept: Kept = serde_json::from_slice(&read_capped(path, 2 * FILE_MAX)?).ok()?;
    let fresh = kept.text.is_some() || unix_now().saturating_sub(kept.at) < DAY;
    fresh.then_some(kept.text)
}

fn own_text(song: &Path) -> Option<String> {
    let beside = ["lrc", "LRC", "Lrc"]
        .iter()
        .find_map(|ext| read_capped(&song.with_extension(ext), FILE_MAX))
        .map(|bytes| to_text(&bytes))
        .filter(|text| !text.trim().is_empty());
    beside.or_else(|| {
        let options = ParseOptions::new()
            .read_properties(false)
            .read_cover_art(false);
        let file = library::read_tags(song, options)?;
        file.tags().iter().find_map(|tag| {
            [ItemKey::Lyrics, ItemKey::UnsyncLyrics]
                .into_iter()
                .filter_map(|key| tag.get_string(key))
                .find(|text| !text.trim().is_empty())
                .map(str::to_owned)
        })
    })
}

/// Lyric files are mostly UTF-8, but old ones can be UTF-16 or Latin-1.
fn to_text(bytes: &[u8]) -> String {
    let wide = |read: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes[2..]
            .as_chunks()
            .0
            .iter()
            .map(|pair| read(*pair))
            .collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xff, 0xfe, ..] => wide(u16::from_le_bytes),
        [0xfe, 0xff, ..] => wide(u16::from_be_bytes),
        _ => String::from_utf8(bytes.to_vec())
            .unwrap_or_else(|_| bytes.iter().map(|b| char::from(*b)).collect()),
    }
}

fn ask(base: &str, track: &Track, seconds: f64) -> Result<Option<String>> {
    let length = seconds.to_string();
    let mut query = vec![
        ("artist_name", track.artist.as_str()),
        ("track_name", &track.title),
    ];
    if !track.album.is_empty() {
        query.push(("album_name", &track.album));
    }
    if seconds > 0.0 {
        query.push(("duration", &length));
    }
    let exact = lrclib(&format!("{base}/api/get"), &query)?;
    let exact = exact.filter(|song| fits(song, seconds) || seconds == 0.0);
    let instrumental = |song: &Value| song.flag("/instrumental") == Some(true);
    if exact.as_ref().is_some_and(instrumental) {
        return Ok(None);
    }
    let synced = |song: &Value| kept_text(song, "/syncedLyrics");
    let plain = |song: &Value| kept_text(song, "/plainLyrics");
    if let Some(text) = exact.as_ref().and_then(synced) {
        return Ok(Some(text));
    }

    let mut others = Vec::new();
    if seconds > 0.0 {
        let title = short_title(&track.title);
        // Several artists are joined with commas, and the first one finds the song best.
        let artist = track.artist.split(", ").next().unwrap_or_default();
        let query = [("track_name", title), ("artist_name", artist)];
        if let Some(Value::Array(found)) = lrclib(&format!("{base}/api/search"), &query)? {
            others = found;
            others.retain(|song| fits(song, seconds) && !instrumental(song));
        }
    }
    Ok(others
        .iter()
        .find_map(synced)
        .or_else(|| exact.as_ref().and_then(plain))
        .or_else(|| others.iter().find_map(plain)))
}

fn kept_text(song: &Value, field: &str) -> Option<String> {
    Some(song.text(field))
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn fits(song: &Value, seconds: f64) -> bool {
    song.number("/duration")
        .is_some_and(|length| (length - seconds).abs() <= LENGTH_SLACK)
}

fn lrclib(url: &str, query: &[(&str, &str)]) -> Result<Option<Value>> {
    let host = net::host(url);
    let (status, body) = net::get(url, query, net::JSON_MAX)?;
    match status {
        200..=299 => net::parse_json(&body, &host).map(Some),
        404 | 400 => Ok(None),
        429 => err(format!("{host} is busy. Try again in a minute.")),
        _ => err(format!(
            "{host} has a problem (error {status}). Try again later."
        )),
    }
}

/// Drops endings such as " - 2011 Remaster" and " (feat. Someone)".
fn short_title(title: &str) -> &str {
    let lower = title.to_ascii_lowercase();
    let cut = [" (feat", " [feat", " (ft.", " feat. ", " (with "]
        .iter()
        .filter_map(|mark| lower.find(mark))
        .chain(lower.find(" - ").filter(|at| {
            ["remaster", "version", "edit", "mono", "stereo"]
                .iter()
                .any(|w| lower[*at..].contains(w))
        }))
        .min();
    match cut {
        Some(at) if at > 0 => title[..at].trim_end(),
        _ => title,
    }
}

/// A silence longer than this gets an empty line of its own.
const BREAK_MS: u64 = 8_000;
/// The slowest pace for estimated words, so a line doesn't stretch over the pause after it.
const SLOWEST_MS_PER_UNIT: u64 = 80;
const LINE_TAIL_MS: u64 = 200;

struct Timed {
    start: u64,
    text: String,
    marks: Vec<Mark>,
}

/// The text from byte `at` on is sung from `ms` on.
#[derive(Clone, Copy)]
struct Mark {
    at: usize,
    ms: u64,
}

/// Reads LRC text with line stamps, and word stamps when there are any.
/// Text without stamps becomes lyrics with `synced: false`.
pub fn parse_lrc(text: &str, duration_ms: u64) -> Lyrics {
    let mut offset = 0i64;
    let mut timed: Vec<Timed> = Vec::new();
    let mut plain: Vec<&str> = Vec::new();
    for line in text.trim_start_matches('\u{feff}').lines() {
        let mut rest = line.trim();
        let mut stamps = Vec::new();
        let mut info = false;
        while let Some((inside, after)) = bracketed(rest, '[', ']') {
            if let Some(ms) = stamp(inside) {
                stamps.push(ms);
                rest = after.trim_start();
            } else {
                if stamps.is_empty()
                    && let Some((name, value)) = info_tag(inside)
                {
                    info = after.trim().is_empty();
                    if name.eq_ignore_ascii_case("offset") {
                        offset = value.trim().trim_start_matches('+').parse().unwrap_or(0);
                    }
                }
                break;
            }
        }
        let Some(&first) = stamps.first() else {
            if !info {
                plain.push(rest);
            }
            continue;
        };
        let (text, marks) = word_stamps(rest);
        for &start in &stamps {
            let moved = |ms: u64| (ms + start).saturating_sub(first);
            let marks = marks
                .iter()
                .map(|m| Mark {
                    at: m.at,
                    ms: moved(m.ms),
                })
                .collect();
            timed.push(Timed {
                start,
                text: text.clone(),
                marks,
            });
        }
    }
    if timed.is_empty() {
        return plain_lyrics(&plain);
    }
    // A positive offset means that the lyrics come sooner.
    let shift = |ms: u64| ms.saturating_add_signed(offset.saturating_neg());
    for line in &mut timed {
        line.start = shift(line.start);
        for mark in &mut line.marks {
            mark.ms = shift(mark.ms);
        }
    }
    timed.sort_by_key(|line| line.start);
    synced_lyrics(&timed, duration_ms)
}

fn plain_lyrics(lines: &[&str]) -> Lyrics {
    let mut out: Vec<LyricLine> = Vec::new();
    for text in lines {
        let gap = out.last().is_none_or(|line| line.text.is_empty());
        if !text.is_empty() || !gap {
            out.push(LyricLine {
                start_ms: 0,
                end_ms: 0,
                text: (*text).to_owned(),
                words: Vec::new(),
            });
        }
    }
    if out.last().is_some_and(|line| line.text.is_empty()) {
        out.pop();
    }
    Lyrics {
        lines: out,
        synced: false,
        exact_words: false,
    }
}

fn synced_lyrics(timed: &[Timed], duration_ms: u64) -> Lyrics {
    let pause = |start_ms, end_ms| LyricLine {
        start_ms,
        end_ms,
        text: String::new(),
        words: Vec::new(),
    };
    let mut lines: Vec<LyricLine> = Vec::with_capacity(timed.len());
    let mut sung_until = 0;
    let mut marked = 0;
    let mut with_text = 0;
    for (index, line) in timed.iter().enumerate() {
        if line.text.is_empty() {
            continue;
        }
        if line.start > sung_until + BREAK_MS {
            lines.push(pause(sung_until, line.start));
        }
        let next = timed[index + 1..]
            .iter()
            .find(|other| other.start > line.start);
        let limit = next
            .map(|n| n.start)
            .or((duration_ms > line.start).then_some(duration_ms));
        let words = words(line, limit);
        let mut end = words.last().map_or(line.start, |word| word.end_ms);
        // An empty line in the file says how long the line before it lasts.
        if let Some(next) = next.filter(|n| n.text.is_empty()) {
            end = next.start;
        }
        with_text += 1;
        marked += usize::from(!line.marks.is_empty());
        sung_until = sung_until.max(end);
        lines.push(LyricLine {
            start_ms: line.start,
            end_ms: end,
            text: line.text.clone(),
            words,
        });
    }
    if !lines.is_empty() && duration_ms > sung_until + BREAK_MS {
        lines.push(pause(sung_until, duration_ms));
    }
    Lyrics {
        lines,
        synced: true,
        exact_words: marked > 0 && marked * 2 >= with_text,
    }
}

fn words(line: &Timed, limit: Option<u64>) -> Vec<Word> {
    if line.marks.is_empty() {
        return spread(
            &line.text,
            0,
            line.start,
            slowest_end(&line.text, line.start, limit),
        );
    }
    let mut marks = Vec::with_capacity(line.marks.len() + 1);
    if line.marks[0].at > 0 {
        marks.push(Mark {
            at: 0,
            ms: line.start,
        });
    }
    let mut latest = line.start;
    for mark in &line.marks {
        latest = latest.max(mark.ms);
        marks.push(Mark {
            at: mark.at,
            ms: latest,
        });
    }
    let mut out = Vec::new();
    for (index, mark) in marks.iter().enumerate() {
        let next = marks.get(index + 1);
        let text = &line.text[mark.at..next.map_or(line.text.len(), |n| n.at)];
        let end = next.map_or_else(|| slowest_end(text, mark.ms, limit), |n| n.ms);
        out.extend(spread(text, mark.at, mark.ms, end));
    }
    out
}

fn slowest_end(text: &str, start: u64, limit: Option<u64>) -> u64 {
    let units: u64 = tokens(text)
        .iter()
        .map(|(from, to)| weight(&text[*from..*to]))
        .sum();
    let slowest = start + units * SLOWEST_MS_PER_UNIT + LINE_TAIL_MS;
    limit.map_or(slowest, |limit| slowest.min(limit.max(start)))
}

/// Shares the time between the words by how long they take to say.
fn spread(text: &str, shift: usize, start: u64, end: u64) -> Vec<Word> {
    let tokens = tokens(text);
    let total: u64 = tokens
        .iter()
        .map(|(from, to)| weight(&text[*from..*to]))
        .sum();
    let mut done = 0;
    let time = |done: u64| start + (end - start) * done / total.max(1);
    tokens
        .into_iter()
        .map(|(from, to)| {
            let start_ms = time(done);
            done += weight(&text[from..to]);
            Word {
                start_ms,
                end_ms: time(done),
                from: from + shift,
                to: to + shift,
            }
        })
        .collect()
}

/// Byte ranges of the words. Chinese and Japanese have no spaces, so there each character counts.
fn tokens(text: &str) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    let mut open = false;
    for (at, c) in text.char_indices() {
        let end = at + c.len_utf8();
        if c.is_whitespace() {
            open = false;
            continue;
        }
        let alone = is_ideograph(c);
        match out.last_mut() {
            Some(last) if open && !alone => last.1 = end,
            _ => out.push((at, end)),
        }
        // Closing marks such as "。" stay with the character before them.
        open = true;
        if alone {
            let next = text[end..].chars().next();
            open = next.is_some_and(|n| !n.is_alphanumeric());
        }
    }
    out
}

fn is_ideograph(c: char) -> bool {
    matches!(c, '\u{3040}'..='\u{30fa}' | '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{3ffff}')
}

fn weight(word: &str) -> u64 {
    let mut letters = 0;
    let mut syllables = 0;
    let mut in_vowel = false;
    for c in word.chars().filter(|c| c.is_alphanumeric()) {
        letters += 1;
        if is_ideograph(c) || ('\u{ac00}'..='\u{d7a3}').contains(&c) || c.is_numeric() {
            syllables += 1;
            in_vowel = false;
            continue;
        }
        let vowel = is_vowel(c);
        syllables += u64::from(vowel && !in_vowel);
        in_vowel = vowel;
    }
    (letters + 3 * syllables.max(1)).max(1)
}

fn is_vowel(c: char) -> bool {
    "aeiouyáéíóöőúüűàèìòùâêîôûäëïãõåæøœаеёиоуыэюяіїєαεηιουωάέήίόύώ"
        .contains(c.to_lowercase().next().unwrap_or(c))
}

fn bracketed(text: &str, open: char, close: char) -> Option<(&str, &str)> {
    text.strip_prefix(open)?.split_once(close)
}

fn info_tag(inside: &str) -> Option<(&str, &str)> {
    let (name, value) = inside.split_once(':')?;
    let known = !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphabetic() || b == b'#');
    known.then_some((name, value))
}

/// Milliseconds of "mm:ss", "mm:ss.xx", "mm:ss:xx" or "hh:mm:ss.xx".
fn stamp(text: &str) -> Option<u64> {
    let number = |s: &str| {
        let digits = !s.is_empty() && s.len() <= 6 && s.bytes().all(|b| b.is_ascii_digit());
        digits.then(|| s.parse::<u64>().ok()).flatten()
    };
    let fraction = |s: &str| {
        let value = number(s)?;
        Some(match s.len() {
            1 => value * 100,
            2 => value * 10,
            3 => value,
            more => value / 10u64.pow(more as u32 - 3),
        })
    };
    let text = text.trim();
    let (clock, part) = match text.split_once(['.', ',']) {
        Some((clock, part)) => (clock, Some(part)),
        None => (text, None),
    };
    let fields: Vec<&str> = clock.split(':').collect();
    let (minutes, seconds, ms) = match (fields.as_slice(), part) {
        ([m, s], None) => (number(m)?, number(s)?, 0),
        ([m, s], Some(part)) => (number(m)?, number(s)?, fraction(part)?),
        ([m, s, part], None) => (number(m)?, number(s)?, fraction(part)?),
        ([h, m, s], Some(part)) => (number(h)? * 60 + number(m)?, number(s)?, fraction(part)?),
        _ => return None,
    };
    Some((minutes * 60 + seconds) * 1000 + ms)
}

/// Takes the `<mm:ss.xx>` stamps out of a line and tidies its spaces.
fn word_stamps(line: &str) -> (String, Vec<Mark>) {
    let mut text = String::with_capacity(line.len());
    let mut marks: Vec<Mark> = Vec::new();
    let mut space = false;
    let mut rest = line;
    while let Some(c) = rest.chars().next() {
        if let Some((inside, after)) = bracketed(rest, '<', '>')
            && let Some(ms) = stamp(inside)
        {
            marks.push(Mark { at: text.len(), ms });
            rest = after;
            continue;
        }
        rest = &rest[c.len_utf8()..];
        if c.is_whitespace() {
            space = !text.is_empty();
            continue;
        }
        if space {
            text.push(' ');
            space = false;
        }
        text.push(c);
    }
    // Notes alone mean that nobody sings.
    if text
        .chars()
        .all(|c| matches!(c, '♪' | '♫' | '♩' | '♬' | ' '))
    {
        return (String::new(), Vec::new());
    }
    (text, marks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Reply, Server, TempDir};
    use lofty::config::WriteOptions;
    use lofty::tag::{Tag, TagExt, TagType};
    use serde_json::json;
    use std::fs;
    use std::sync::atomic::{AtomicBool, Ordering};

    fn texts(lyrics: &Lyrics) -> Vec<(u64, &str)> {
        lyrics
            .lines
            .iter()
            .map(|l| (l.start_ms, l.text.as_str()))
            .collect()
    }

    fn check_ranges(lyrics: &Lyrics) {
        for line in &lyrics.lines {
            assert!(line.end_ms >= line.start_ms);
            let mut from = 0;
            let mut time = line.start_ms;
            for word in &line.words {
                assert!(word.from >= from && word.to > word.from, "{line:?}");
                assert!(!line.text[word.from..word.to].contains(char::is_whitespace));
                assert!(
                    word.start_ms >= time && word.end_ms >= word.start_ms,
                    "{line:?}"
                );
                (from, time) = (word.to, word.end_ms);
            }
        }
    }

    fn sung(line: &LyricLine) -> Vec<(&str, u64, u64)> {
        line.words
            .iter()
            .map(|w| (&line.text[w.from..w.to], w.start_ms, w.end_ms))
            .collect()
    }

    #[test]
    fn reads_the_usual_file() {
        let text = "\u{feff}[ar:Ada]\r\n[ti: Song]\r\n[00:04.50]Second line\r\n\
                    [00:01.2] First [live]\r\n[00:08:25]Third\r\n[0:12]Fourth\r\nno stamp\r\n";
        let lyrics = parse_lrc(text, 15_000);
        assert!(lyrics.synced && !lyrics.exact_words);
        assert_eq!(
            texts(&lyrics),
            [
                (1200, "First [live]"),
                (4500, "Second line"),
                (8250, "Third"),
                (12_000, "Fourth")
            ]
        );
        check_ranges(&lyrics);
        assert_eq!(lyrics.line_at(5000), Some(1));
    }

    #[test]
    fn several_stamps_and_offset() {
        let lyrics = parse_lrc(
            "[offset:+500]\n[00:10.00][00:02.000] Again\n[00:05.00]Once",
            0,
        );
        assert_eq!(
            texts(&lyrics),
            [(1500, "Again"), (4500, "Once"), (9500, "Again")]
        );
        let late = parse_lrc("[offset:-250]\n[00:01.00]Hi", 0);
        assert_eq!(late.lines[0].start_ms, 1250);
        let early = parse_lrc("[offset:9999]\n[00:01.00]Hi", 0);
        assert_eq!(early.lines[0].start_ms, 0);
        parse_lrc("[offset:9223372036854775807]\n[00:01.00]Hi", 0);
        parse_lrc("[offset:-9223372036854775808]\n[00:01.00]Hi", 0);
    }

    #[test]
    fn word_stamps_are_exact() {
        let text = "[00:10.00]<00:10.00> Néha  <00:10.50>al<00:10.80>ways <00:11.20>two words<00:12.00>\n\
                    [00:13.00]And <00:13.40>then";
        let lyrics = parse_lrc(text, 60_000);
        assert!(lyrics.exact_words);
        let line = &lyrics.lines[1];
        assert_eq!(line.text, "Néha always two words");
        let words = sung(line);
        assert_eq!(words[0], ("Néha", 10_000, 10_500));
        assert_eq!(words[1], ("al", 10_500, 10_800));
        assert_eq!(words[2], ("ways", 10_800, 11_200));
        assert_eq!((words[3].0, words[3].1), ("two", 11_200));
        assert_eq!((words[4].0, words[4].2), ("words", 12_000));
        assert_eq!(line.end_ms, 12_000);
        assert_eq!(sung(&lyrics.lines[2])[0], ("And", 13_000, 13_400));
        check_ranges(&lyrics);
    }

    #[test]
    fn repeated_lines_move_their_word_stamps() {
        let lyrics = parse_lrc("[00:01.00][00:05.00]<00:01.00>a <00:01.50>b<00:02.00>", 0);
        assert_eq!(
            sung(&lyrics.lines[1]),
            [("a", 5000, 5500), ("b", 5500, 6000)]
        );
        let backwards = parse_lrc("[00:05.00]<00:05.00>a <00:03.00>b <00:06.00>c", 0);
        check_ranges(&backwards);
    }

    #[test]
    fn estimates_do_not_stretch_over_a_pause() {
        let lyrics = parse_lrc(
            "[00:01.00]Oh yes\n[00:30.00]Beautiful a\n[00:31.00]x",
            32_000,
        );
        assert_eq!(texts(&lyrics)[1].1, "");
        let first = &lyrics.lines[0];
        assert!(first.end_ms < 3_000, "{first:?}");
        assert_eq!(
            (lyrics.lines[1].start_ms, lyrics.lines[1].end_ms),
            (first.end_ms, 30_000)
        );
        let line = sung(&lyrics.lines[2]);
        assert!(
            line[0].2 - line[0].1 > 2 * (line[1].2 - line[1].1),
            "{line:?}"
        );
        assert_eq!(line[1].2, 31_000);
        check_ranges(&lyrics);
    }

    #[test]
    fn breaks_at_the_start_the_end_and_where_the_file_says() {
        let text = "[00:12.00]One\n[00:20.00]\n[00:40.00]Two\n[00:42.00]♪\n[00:43.00]Three\n";
        let lyrics = parse_lrc(text, 60_000);
        let shape: Vec<_> = lyrics
            .lines
            .iter()
            .map(|l| (l.start_ms, l.end_ms, l.text.as_str()))
            .collect();
        assert_eq!(shape[0], (0, 12_000, ""));
        assert_eq!(shape[1], (12_000, 20_000, "One"));
        assert_eq!(shape[2], (20_000, 40_000, ""));
        assert_eq!(shape[3], (40_000, 42_000, "Two"));
        assert_eq!(shape[4].2, "Three");
        assert_eq!((shape[5].1, shape[5].2), (60_000, ""));
        assert_eq!(shape.len(), 6);
    }

    #[test]
    fn other_scripts() {
        let lyrics = parse_lrc(
            "[00:01.00]君の名は。 love\n[00:05.00]사랑해 너를\n[00:07.00]🎵 été!",
            9000,
        );
        let words: Vec<_> = sung(&lyrics.lines[0]).iter().map(|w| w.0).collect();
        assert_eq!(words, ["君", "の", "名", "は。", "love"]);
        assert_eq!(lyrics.lines[1].words.len(), 2);
        check_ranges(&lyrics);
    }

    #[test]
    fn text_without_stamps() {
        let lyrics = parse_lrc("[ti:x]\n\n[Chorus]\nHello\n\n\nWorld\n\n", 1000);
        assert!(!lyrics.synced);
        let lines: Vec<_> = lyrics.lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(lines, ["[Chorus]", "Hello", "", "World"]);
        assert_eq!(parse_lrc("", 0).lines, []);
        for odd in [
            "[",
            "[]",
            "[:]",
            "[1:2:3:4]",
            "[99999999:00]x",
            "<00:01>",
            "[00:01]<",
            "[00:0é]",
        ] {
            check_ranges(&parse_lrc(odd, 100));
        }
    }

    fn song(source: Source, media: &str) -> Track {
        Track {
            id: "x".into(),
            source,
            title: "Night Song - 2011 Remaster".into(),
            artist: "Ada, Bo".into(),
            album: "Nights".into(),
            duration_ms: 200_400,
            art: None,
            media: media.into(),
            track_no: 0,
            explicit: false,
        }
    }

    #[test]
    fn asks_lrclib_once_and_remembers() {
        let server = Server::start(|_| {
            Reply::json(json!({"id": 1, "duration": 200.0, "instrumental": false,
                "plainLyrics": "Hi", "syncedLyrics": "[00:01.00]Hi"}))
        });
        let dir = TempDir::new();
        let track = song(Source::Spotify, "spotify:track:x");
        for _ in 0..2 {
            let lyrics = find_at(&server.url(""), &track, dir.path())
                .unwrap()
                .unwrap();
            assert!(lyrics.synced);
        }
        let requests = server.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].path, "/api/get");
        assert_eq!(requests[0].param("artist_name").unwrap(), "Ada, Bo");
        assert_eq!(requests[0].param("duration").unwrap(), "200");
        assert_eq!(requests[0].param("album_name").unwrap(), "Nights");
    }

    #[test]
    fn searches_when_the_exact_song_is_missing() {
        let server = Server::start(|request| match request.path.as_str() {
            "/api/get" => Reply::new(404, r#"{"code":404,"name":"TrackNotFound"}"#),
            _ => Reply::json(json!([
                {"duration": 260.0, "syncedLyrics": "[00:01.00]Too long"},
                {"duration": 201.0, "syncedLyrics": null, "plainLyrics": "Plain"},
                {"duration": 203, "syncedLyrics": "[00:01.00]Fits"},
                {"syncedLyrics": "[00:01.00]No length"}
            ])),
        });
        let dir = TempDir::new();
        let track = song(Source::Audius, "https://x");
        let lyrics = find_at(&server.url(""), &track, dir.path())
            .unwrap()
            .unwrap();
        assert_eq!(lyrics.lines[0].text, "Fits");
        let search = &server.requests()[1];
        assert_eq!(search.param("track_name").unwrap(), "Night Song");
        assert_eq!(search.param("artist_name").unwrap(), "Ada");
    }

    #[test]
    fn misses_last_a_day_and_problems_are_not_kept() {
        static DOWN: AtomicBool = AtomicBool::new(true);
        let server = Server::start(|_| {
            Reply::new(
                if DOWN.load(Ordering::SeqCst) {
                    500
                } else {
                    404
                },
                "{}",
            )
        });
        let dir = TempDir::new();
        let track = song(Source::Spotify, "spotify:track:x");
        let look = || find_at(&server.url(""), &track, dir.path());
        assert!(look().unwrap_err().0.contains("500"));
        DOWN.store(false, Ordering::SeqCst);
        assert_eq!(look().unwrap(), None);
        let asked = server.requests().len();
        assert_eq!(look().unwrap(), None);
        assert_eq!(server.requests().len(), asked);

        let file = fs::read_dir(dir.path())
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let old = Kept {
            at: unix_now() - DAY - 1,
            text: None,
        };
        fs::write(&file, serde_json::to_string(&old).unwrap()).unwrap();
        look().unwrap();
        assert!(server.requests().len() > asked);
    }

    #[test]
    fn own_lyrics_come_first() {
        let dir = TempDir::new();
        let path = dir.path().join("song.mp3");
        fs::write(&path, b"\xff\xfb\x90\x64".repeat(300)).unwrap();
        let mut tag = Tag::new(TagType::Id3v2);
        tag.insert_text(ItemKey::UnsyncLyrics, "[00:02.00]From the tag".into());
        tag.save_to_path(&path, WriteOptions::default()).unwrap();
        let track = song(Source::Local, path.to_str().unwrap());
        let nowhere = "http://127.0.0.1:1";
        let look = || {
            find_at(nowhere, &track, dir.path()).unwrap().unwrap().lines[0]
                .text
                .clone()
        };
        assert_eq!(look(), "From the tag");
        let wide: Vec<u8> = "\u{feff}[00:01.00]Mellé"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        fs::write(dir.path().join("song.lrc"), wide).unwrap();
        assert_eq!(look(), "Mellé");
        fs::write(dir.path().join("song.lrc"), b"[00:01.00]Mell\xe9").unwrap();
        assert_eq!(look(), "Mellé");
        assert_eq!(
            find_at(nowhere, &song(Source::Radio, "http://x"), dir.path()).unwrap(),
            None
        );
    }

    #[test]
    #[ignore = "needs the internet"]
    fn live_lrclib() {
        let dir = TempDir::new();
        let mut track = song(Source::Spotify, "");
        track.title = "Never Gonna Give You Up".into();
        track.artist = "Rick Astley".into();
        track.album = "Whenever You Need Somebody".into();
        track.duration_ms = 213_000;
        assert!(find(&track, dir.path()).unwrap().unwrap().synced);
    }
}
