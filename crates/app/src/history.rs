//! What was listened to, summed up by month. It stays on this computer.

use nj_core::{Art, Source, Track};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// A song counts as played after half a minute, or half of it if it's shorter.
const PLAYED_MS: u64 = 30_000;
/// The songs kept for a month. The rest only count towards the time.
const KEPT: usize = 400;

#[derive(Clone, Serialize, Deserialize)]
struct Heard {
    title: String,
    artist: String,
    source: Source,
    art: Option<Art>,
    plays: u32,
    ms: u64,
}

#[derive(Default, Serialize, Deserialize)]
struct Month {
    ms: u64,
    plays: u32,
    /// By hour of the day.
    hours: [u64; 24],
    songs: HashMap<String, Heard>,
}

pub struct History {
    path: Option<PathBuf>,
    /// By "2026-12".
    months: BTreeMap<String, Month>,
    now: Option<(Track, u64, bool)>,
    changed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TopSong {
    pub title: String,
    pub artist: String,
    pub art: Option<Art>,
    pub plays: u32,
    pub minutes: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    pub year: u16,
    pub minutes: u32,
    pub plays: u32,
    /// How many different songs and artists.
    pub songs: u32,
    pub artists: u32,
    pub top_songs: Vec<TopSong>,
    /// Name, minutes, and a cover of theirs.
    pub top_artists: Vec<(String, u32, Option<Art>)>,
    /// Minutes, January to December.
    pub by_month: [u32; 12],
    /// Minutes, midnight to eleven at night.
    pub by_hour: [u32; 24],
}

impl History {
    pub fn load(path: PathBuf) -> Self {
        let months = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self { path: Some(path), months, now: None, changed: false }
    }

    /// Made-up numbers for the demo.
    pub fn demo(songs: &[Track], year: u16) -> Self {
        let mut h = Self { path: None, months: BTreeMap::new(), now: None, changed: false };
        for month in 1..=12u32 {
            for (i, t) in songs.iter().enumerate() {
                let plays = (songs.len() - i) as u32 * (2 + (month * 7 + i as u32 * 3) % 5) / 3;
                for p in 0..plays {
                    let hour = [7, 8, 12, 16, 17, 18, 20, 21, 21, 22, 22, 23][((p * 5 + i as u32 + month) % 12) as usize];
                    h.listen(t, t.duration_ms, (year, month as u8, hour));
                }
            }
        }
        h
    }

    /// Adds listening time. `when` is the year, the month from 1, and the hour, in local time.
    pub fn listen(&mut self, t: &Track, ms: u64, when: (u16, u8, u8)) {
        let (_, so_far, counted) = match &mut self.now {
            Some(n) if n.0.id == t.id => n,
            n => n.insert((t.clone(), 0, false)),
        };
        *so_far += ms;
        let goal = if t.duration_ms > 0 { PLAYED_MS.min(t.duration_ms / 2) } else { PLAYED_MS };
        let play = !*counted && *so_far >= goal;
        *counted |= play;
        let whole = if play { *so_far } else { ms };
        let m = self.months.entry(format!("{:04}-{:02}", when.0, when.1)).or_default();
        m.ms += ms;
        m.hours[when.2 as usize % 24] += ms;
        m.plays += play as u32;
        // A song that was only skipped through doesn't get a line of its own.
        if *counted {
            let s = m.songs.entry(t.id.clone()).or_insert_with(|| Heard { title: t.title.clone(), artist: t.artist.clone(), source: t.source, art: t.art.clone(), plays: 0, ms: 0 });
            s.plays += play as u32;
            s.ms += whole;
        }
        self.changed = true;
    }

    /// The song started over, or another one did: the next listen counts as a new play.
    pub fn restart(&mut self) {
        self.now = None;
    }

    pub fn save(&mut self) {
        let Some(path) = self.path.as_ref().filter(|_| self.changed) else { return };
        for m in self.months.values_mut().filter(|m| m.songs.len() > KEPT * 5 / 4) {
            let mut l: Vec<u64> = m.songs.values().map(|s| s.ms).collect();
            l.sort_unstable_by(|a, b| b.cmp(a));
            let least = l[KEPT - 1];
            m.songs.retain(|_, s| s.ms >= least);
        }
        self.changed = !write(path, &self.months);
    }

    /// For the yearly page's arrows.
    #[allow(dead_code)]
    pub fn years(&self) -> Vec<u16> {
        let mut l: Vec<u16> = self.months.keys().filter_map(|k| k.get(..4)?.parse().ok()).collect();
        l.dedup();
        l
    }

    pub fn summary(&self, year: u16) -> Summary {
        let mut s = Summary { year, ..Default::default() };
        let mut songs: HashMap<&str, TopSong> = HashMap::new();
        let mut time: HashMap<&str, u64> = HashMap::new();
        let mut artists: HashMap<&str, (u64, u64, Option<Art>)> = HashMap::new();
        let (mut total, mut hours) = (0u64, [0u64; 24]);
        for (key, m) in self.months.range(format!("{year:04}-01")..=format!("{year:04}-12")) {
            let i = key[5..].parse::<usize>().unwrap_or(1).clamp(1, 12) - 1;
            s.by_month[i] = (m.ms / 60_000) as u32;
            total += m.ms;
            s.plays += m.plays;
            for (a, b) in hours.iter_mut().zip(m.hours) {
                *a += b;
            }
            for (id, h) in &m.songs {
                let e = songs.entry(id).or_insert_with(|| TopSong { title: h.title.clone(), artist: h.artist.clone(), art: h.art.clone(), plays: 0, minutes: 0 });
                e.plays += h.plays;
                *time.entry(id).or_default() += h.ms;
                if h.source != Source::Radio && !h.artist.is_empty() {
                    let a = artists.entry(&h.artist).or_default();
                    a.0 += h.ms;
                    // The cover of the song they were heard with the longest.
                    if h.ms > a.1 {
                        (a.1, a.2) = (h.ms, h.art.clone());
                    }
                }
            }
        }
        s.minutes = (total / 60_000) as u32;
        s.by_hour = hours.map(|h| (h / 60_000) as u32);
        s.songs = songs.len() as u32;
        s.artists = artists.len() as u32;
        for (id, t) in &mut songs {
            t.minutes = (time[id] / 60_000) as u32;
        }
        s.top_songs = songs.into_values().collect();
        s.top_songs.sort_by(|a, b| (b.plays, b.minutes, &a.title).cmp(&(a.plays, a.minutes, &b.title)));
        s.top_songs.truncate(20);
        s.top_artists = artists.into_iter().map(|(n, a)| (n.to_owned(), (a.0 / 60_000) as u32, a.2)).collect();
        s.top_artists.sort_by(|a, b| (b.1, &a.0).cmp(&(a.1, &b.0)));
        s.top_artists.truncate(10);
        s
    }
}

fn write(path: &Path, months: &BTreeMap<String, Month>) -> bool {
    let tmp = path.with_extension("tmp");
    serde_json::to_vec(months).is_ok_and(|b| std::fs::write(&tmp, b).is_ok()) && std::fs::rename(&tmp, path).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str, artist: &str) -> Track {
        Track { id: id.into(), source: Source::Local, title: id.into(), artist: artist.into(), album: String::new(), duration_ms: 200_000, art: None, media: String::new(), track_no: 0, explicit: false }
    }

    #[test]
    fn plays_and_time_add_up() {
        let mut h = History { path: None, months: BTreeMap::new(), now: None, changed: false };
        let (a, b) = (song("a", "X"), song("b", "Y"));
        for _ in 0..200 {
            h.listen(&a, 1000, (2026, 12, 21));
        }
        h.restart();
        for _ in 0..100 {
            h.listen(&a, 1000, (2027, 1, 0));
        }
        // Skipped after ten seconds: its time counts, but it isn't a play.
        for _ in 0..10 {
            h.listen(&b, 1000, (2026, 12, 21));
        }
        let s = h.summary(2026);
        assert_eq!((s.plays, s.songs, s.artists, s.minutes), (1, 1, 1, 3));
        assert_eq!((s.top_songs[0].plays, s.top_songs[0].minutes), (1, 3));
        assert_eq!((s.by_month[11], s.by_hour[21]), (3, 3));
        assert_eq!(h.summary(2027).plays, 1);
        assert_eq!(h.years(), [2026, 2027]);
        assert_eq!(h.summary(2020), Summary { year: 2020, ..Default::default() });
    }

    #[test]
    fn it_survives_a_restart() {
        let path = std::env::temp_dir().join(format!("nightjar-history-{}.json", std::process::id()));
        let mut h = History::load(path.clone());
        h.listen(&song("a", "X"), 60_000, (2026, 5, 8));
        h.save();
        assert_eq!(History::load(path.clone()).summary(2026), h.summary(2026));
        let _ = std::fs::remove_file(path);
    }
}
