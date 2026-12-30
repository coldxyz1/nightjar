//! The types that the audio engine, the music sources and the window share.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Source {
    Local,
    Spotify,
    Audius,
    Radio,
}

impl Source {
    /// Music that other services stream, as opposed to Spotify's and the person's own files.
    pub fn is_other_service(self) -> bool {
        matches!(self, Self::Audius | Self::Radio)
    }
}

/// Where a cover picture comes from.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Art {
    /// A picture stored inside an audio file.
    Embedded(PathBuf),
    /// A picture file, such as `cover.jpg` next to the songs.
    File(PathBuf),
    Url(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track {
    /// Unique across sources: `file:<path>`, `spotify:track:<id>`, `audius:<id>` or `radio:<uuid>`.
    pub id: String,
    pub source: Source,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// 0 when unknown, and for live radio.
    pub duration_ms: u64,
    pub art: Option<Art>,
    /// What to play: a file path, a stream URL or a Spotify URI.
    pub media: String,
    #[serde(default)]
    pub track_no: u32,
    #[serde(default)]
    pub explicit: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CollectionKind {
    Playlist,
    Album,
    Artist,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Collection {
    /// A Spotify URI, or an id of our own such as `local-album:<artist>/<album>`.
    pub id: String,
    pub source: Source,
    pub kind: CollectionKind,
    pub title: String,
    pub subtitle: String,
    pub art: Option<Art>,
    pub count: Option<u32>,
    /// False for Spotify playlists whose songs Spotify doesn't list for other apps.
    /// They still play as a whole.
    pub listable: bool,
}

/// A word (or syllable) of a lyric line. `from..to` is a byte range of the line's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Word {
    pub start_ms: u64,
    pub end_ms: u64,
    pub from: usize,
    pub to: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LyricLine {
    pub start_ms: u64,
    pub end_ms: u64,
    /// Empty for an instrumental break.
    pub text: String,
    pub words: Vec<Word>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lyrics {
    pub lines: Vec<LyricLine>,
    /// False when there's only plain text without times.
    pub synced: bool,
    /// True when the word times come from the lyrics file. False when they're estimated.
    pub exact_words: bool,
}

impl Lyrics {
    /// The line being sung at `ms`, if the song has reached the first one.
    pub fn line_at(&self, ms: u64) -> Option<usize> {
        if !self.synced {
            return None;
        }
        self.lines.partition_point(|l| l.start_ms <= ms).checked_sub(1)
    }
}
