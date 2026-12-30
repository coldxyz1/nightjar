//! The person's own music files.

use crate::files::{read_capped, write_atomic};
use crate::pictures::has_picture;
use lofty::config::ParseOptions;
use lofty::file::{AudioFile, TaggedFile, TaggedFileExt};
use lofty::picture::PictureType;
use lofty::probe::Probe;
use lofty::tag::{Accessor, Tag};
use nj_core::{Art, Source, Track};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::{self, Metadata};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const VERSION: u32 = 1;
const CACHE_MAX: u64 = 512 * 1024 * 1024;
const SONGS: [&str; 8] = ["mp3", "flac", "m4a", "aac", "ogg", "opus", "wav", "oga"];
const COVER_NAMES: [&str; 3] = ["cover", "folder", "front"];
const COVER_TYPES: [&str; 3] = ["jpg", "jpeg", "png"];

#[derive(Deserialize)]
struct Cache {
    version: u32,
    songs: Vec<Entry>,
}

#[derive(Serialize)]
struct CacheRef<'a> {
    version: u32,
    songs: &'a [Entry],
}

#[derive(Serialize, Deserialize)]
struct Entry {
    modified: u64,
    size: u64,
    #[serde(default)]
    disc: u32,
    track: Track,
}

struct Found {
    path: String,
    modified: u64,
    size: u64,
    cover: Option<PathBuf>,
}

/// Reads all songs in the folders, sorted by artist, album and track number.
/// `progress` gets the number of songs done so far.
pub fn scan(folders: &[PathBuf], cache: &Path, progress: &dyn Fn(usize)) -> Vec<Track> {
    let mut known: HashMap<String, Entry> = read_cache(cache)
        .into_iter()
        .map(|entry| (entry.track.media.clone(), entry))
        .collect();
    let before = known.len();
    let found = find_songs(folders);

    let mut changed = found.len() != before;
    let mut songs = Vec::with_capacity(found.len());
    for (index, song) in found.into_iter().enumerate() {
        let cover = song.cover.map(Art::File);
        let same = |e: &Entry| e.modified == song.modified && e.size == song.size;
        let entry = match known.remove(&song.path).filter(same) {
            Some(mut entry) => {
                if !matches!(entry.track.art, Some(Art::Embedded(_))) && entry.track.art != cover {
                    entry.track.art = cover;
                    changed = true;
                }
                entry
            }
            None => {
                changed = true;
                let (track, disc) = read_song(&song.path, cover);
                Entry {
                    modified: song.modified,
                    size: song.size,
                    disc,
                    track,
                }
            }
        };
        songs.push(entry);
        progress(index + 1);
    }
    songs.sort_by_cached_key(|e| {
        let t = &e.track;
        (
            t.artist.to_lowercase(),
            t.album.to_lowercase(),
            e.disc,
            t.track_no,
            t.title.to_lowercase(),
            t.media.clone(),
        )
    });
    if changed {
        // Without a cache the next scan is only slower.
        let _ = write_atomic(cache, |file| {
            Ok(serde_json::to_writer(
                file,
                &CacheRef {
                    version: VERSION,
                    songs: &songs,
                },
            )?)
        });
    }
    songs.into_iter().map(|entry| entry.track).collect()
}

/// The songs of the last scan, without looking at the folders.
pub fn load_cached(cache: &Path) -> Vec<Track> {
    read_cache(cache)
        .into_iter()
        .map(|entry| entry.track)
        .collect()
}

/// The cover inside an audio file, as the bytes of a picture file.
pub fn embedded_art(path: &Path) -> Option<Vec<u8>> {
    let options = ParseOptions::new().read_properties(false);
    let mut file = read_tags(path, options)?;
    let mut pictures = Vec::new();
    for kind in file.tags().iter().map(Tag::tag_type).collect::<Vec<_>>() {
        let mut tag = file.remove(kind)?;
        while tag.picture_count() > 0 {
            pictures.push(tag.remove_picture(0));
        }
    }
    let front = pictures
        .iter()
        .position(|p| p.pic_type() == PictureType::CoverFront);
    let best = (!pictures.is_empty()).then(|| pictures.swap_remove(front.unwrap_or(0)))?;
    Some(best.into_data()).filter(|data| !data.is_empty())
}

fn read_cache(cache: &Path) -> Vec<Entry> {
    read_capped(cache, CACHE_MAX)
        .and_then(|bytes| serde_json::from_slice::<Cache>(&bytes).ok())
        .filter(|cache| cache.version == VERSION)
        .map_or_else(Vec::new, |cache| cache.songs)
}

fn find_songs(folders: &[PathBuf]) -> Vec<Found> {
    let mut songs = Vec::new();
    let mut visited = HashSet::new();
    let mut waiting: Vec<PathBuf> = folders.to_vec();
    while let Some(folder) = waiting.pop() {
        // The real path stops link loops and folders that were added twice.
        let new = fs::canonicalize(&folder).is_ok_and(|real| visited.insert(real));
        let Some(entries) = new.then(|| fs::read_dir(&folder).ok()).flatten() else {
            continue;
        };
        let first = songs.len();
        let mut cover: Option<(usize, PathBuf)> = None;
        for entry in entries.flatten() {
            let path = entry.path();
            if let Some(rank) = cover_rank(&path)
                && cover.as_ref().is_none_or(|(best, _)| rank < *best)
            {
                cover = Some((rank, path));
                continue;
            }
            // Follows links, so linked folders and songs count too.
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            if is_hidden(&path, &entry) {
                continue;
            }
            if meta.is_dir() {
                waiting.push(path);
            } else if meta.is_file()
                && extension(&path).is_some_and(|e| SONGS.contains(&e.as_str()))
                && let Some(text) = path.to_str()
            {
                songs.push(Found {
                    path: text.to_owned(),
                    modified: modified(&meta),
                    size: meta.len(),
                    cover: None,
                });
            }
        }
        if let Some((_, cover)) = cover {
            for song in &mut songs[first..] {
                song.cover = Some(cover.clone());
            }
        }
    }
    songs
}

fn extension(path: &Path) -> Option<String> {
    Some(path.extension()?.to_str()?.to_ascii_lowercase())
}

/// Lower is better. Windows Media Player hides its `Folder.jpg`, so hidden pictures count.
fn cover_rank(path: &Path) -> Option<usize> {
    let kind = extension(path)?;
    let kind = COVER_TYPES.iter().position(|t| *t == kind)?;
    let name = path.file_stem()?.to_str()?.to_ascii_lowercase();
    let name = COVER_NAMES.iter().position(|n| *n == name)?;
    Some(name * COVER_TYPES.len() + kind)
}

#[cfg(windows)]
fn is_hidden(path: &Path, entry: &fs::DirEntry) -> bool {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM};
    has_dot(path)
        || entry.metadata().is_ok_and(|m| {
            m.file_attributes() & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0
        })
}

#[cfg(not(windows))]
fn is_hidden(path: &Path, _: &fs::DirEntry) -> bool {
    has_dot(path)
}

fn has_dot(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.as_encoded_bytes().starts_with(b"."))
}

fn modified(meta: &Metadata) -> u64 {
    let time = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok());
    time.map_or(0, |d| d.as_millis() as u64)
}

pub(crate) fn read_tags(path: &Path, options: ParseOptions) -> Option<TaggedFile> {
    let probe = Probe::open(path).ok()?.options(options);
    probe.guess_file_type().ok()?.read().ok()
}

fn read_song(path_text: &str, cover: Option<Art>) -> (Track, u32) {
    let path = Path::new(path_text);
    let file = read_tags(path, ParseOptions::new().read_cover_art(false));
    let tags = file.as_ref().map_or(&[][..], TaggedFileExt::tags);
    let text = |read: fn(&Tag) -> Option<std::borrow::Cow<'_, str>>| {
        tags.iter()
            .filter_map(read)
            .map(|value| value.replace('\0', ", ").trim().to_owned())
            .find(|value| !value.is_empty())
    };
    let number = |read: fn(&Tag) -> Option<u32>| tags.iter().find_map(read).unwrap_or(0);

    let from_name = path
        .file_stem()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();
    let (named_artist, named_title) = split_name(&from_name);
    let title = text(|t| t.title());
    let artist = text(|t| t.artist());
    let embedded =
        has_picture(path).unwrap_or_else(|| file.is_some() && embedded_art(path).is_some());

    let track = Track {
        id: format!("file:{path_text}"),
        source: Source::Local,
        artist: artist
            .or(title.is_none().then_some(named_artist).flatten())
            .unwrap_or_default(),
        title: title.unwrap_or(named_title),
        album: text(|t| t.album()).unwrap_or_default(),
        duration_ms: file
            .as_ref()
            .map_or(0, |f| f.properties().duration().as_millis() as u64),
        art: if embedded {
            Some(Art::Embedded(path.to_owned()))
        } else {
            cover
        },
        media: path_text.to_owned(),
        track_no: number(|t| t.track()),
        explicit: false,
    };
    (track, number(|t| t.disk()))
}

/// The artist and title in a file name such as "03 - Artist - Title".
fn split_name(name: &str) -> (Option<String>, String) {
    let name = name.replace('_', " ");
    let mut parts: Vec<&str> = name
        .split(" - ")
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() > 1 && parts[0].len() <= 3 && parts[0].bytes().all(|b| b.is_ascii_digit()) {
        parts.remove(0);
    } else if let Some(first) = parts.first_mut() {
        *first = strip_number(first);
    }
    match parts.as_slice() {
        [] => (None, name.trim().to_owned()),
        [title] => (None, (*title).to_owned()),
        [artist, title @ ..] => (Some((*artist).to_owned()), title.join(" - ")),
    }
}

/// Drops "01 " and "1. ", but keeps names such as "99 Luftballons".
fn strip_number(name: &str) -> &str {
    let digits = name.bytes().take_while(u8::is_ascii_digit).count();
    let rest = &name[digits..];
    let numbered = (1..=3).contains(&digits)
        && (rest.starts_with(". ") || (name.starts_with('0') && rest.starts_with(' ')));
    let title = rest.trim_start_matches(['.', ' ']);
    if numbered && !title.is_empty() {
        title
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;
    use lofty::config::WriteOptions;
    use lofty::picture::{MimeType, Picture};
    use lofty::tag::{TagExt, TagType};
    use std::cell::RefCell;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nnot really a picture";

    /// One second of quiet mono sound.
    fn wav(path: &Path) {
        let samples = vec![0u8; 16_000];
        let mut bytes = b"RIFF".to_vec();
        bytes.extend((36 + samples.len() as u32).to_le_bytes());
        bytes.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        bytes.extend(8_000u32.to_le_bytes());
        bytes.extend(16_000u32.to_le_bytes());
        bytes.extend(b"\x02\0\x10\0data");
        bytes.extend((samples.len() as u32).to_le_bytes());
        bytes.extend(samples);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn tag(path: &Path, artist: &str, album: &str, title: &str, no: u32, picture: bool) {
        let mut tag = Tag::new(TagType::Id3v2);
        tag.set_artist(artist.into());
        tag.set_album(album.into());
        tag.set_title(title.into());
        tag.set_track(no);
        if picture {
            for (kind, extra) in [(PictureType::Artist, b'a'), (PictureType::CoverFront, b'f')] {
                let data = [PNG, &[extra]].concat();
                tag.push_picture(
                    Picture::unchecked(data)
                        .pic_type(kind)
                        .mime_type(MimeType::Png)
                        .build(),
                );
            }
        }
        tag.save_to_path(path, WriteOptions::default()).unwrap();
    }

    #[test]
    fn scans_sorts_and_uses_the_cache() {
        let dir = TempDir::new();
        let music = dir.path().join("music");
        let cache = dir.path().join("cache/library.json");
        let song = |name: &str| name.split('/').fold(music.clone(), |path, part| path.join(part));
        for name in [
            "b/2.wav",
            "b/1.wav",
            "a/Ada - Hello.wav",
            ".hidden/x.wav",
            "b/.y.wav",
            "b/notes.txt",
        ] {
            wav(&song(name));
        }
        tag(&song("b/2.wav"), "Zed", "Z", "Second", 2, false);
        tag(&song("b/1.wav"), "Zed", "Z", "First", 1, true);
        fs::write(song("b/front.png"), PNG).unwrap();
        fs::write(song("b/Cover.JPG"), PNG).unwrap();

        let steps = RefCell::new(Vec::new());
        let folders = [music.clone(), song("b")];
        let tracks = scan(&folders, &cache, &|n| steps.borrow_mut().push(n));
        let titles: Vec<_> = tracks.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, ["Hello", "First", "Second"]);
        assert_eq!(steps.into_inner(), [1, 2, 3]);
        assert_eq!((tracks[0].artist.as_str(), &tracks[0].art), ("Ada", &None));
        assert_eq!(tracks[0].duration_ms, 1000);
        assert_eq!(tracks[1].art, Some(Art::Embedded(song("b/1.wav"))));
        assert_eq!(tracks[2].art, Some(Art::File(song("b/Cover.JPG"))));
        assert_eq!(tracks[2].id, format!("file:{}", song("b/2.wav").display()));
        assert_eq!(embedded_art(&song("b/1.wav")).unwrap().last(), Some(&b'f'));
        assert_eq!(embedded_art(&song("b/2.wav")), None);
        assert_eq!(load_cached(&cache), tracks);

        // An edit inside the cache shows that unchanged files aren't read again.
        let edited = fs::read_to_string(&cache)
            .unwrap()
            .replace("Second", "Cached");
        fs::write(&cache, edited).unwrap();
        fs::remove_file(song("b/Cover.JPG")).unwrap();
        tag(
            &song("b/1.wav"),
            "Zed",
            "Z",
            "A new and longer title",
            1,
            true,
        );
        let tracks = scan(&folders, &cache, &|_| ());
        let titles: Vec<_> = tracks.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, ["Hello", "A new and longer title", "Cached"]);
        assert_eq!(tracks[2].art, Some(Art::File(song("b/front.png"))));

        fs::remove_dir_all(song("b")).unwrap();
        assert_eq!(scan(&folders, &cache, &|_| ()).len(), 1);
        assert_eq!(load_cached(&cache).len(), 1);
        fs::write(&cache, "broken").unwrap();
        assert_eq!(load_cached(&cache), []);
    }

    #[cfg(unix)]
    #[test]
    fn link_loops_end() {
        let dir = TempDir::new();
        wav(&dir.path().join("a/song.wav"));
        std::os::unix::fs::symlink(dir.path(), dir.path().join("a/loop")).unwrap();
        let tracks = scan(
            &[dir.path().to_owned()],
            &dir.path().join("c.json"),
            &|_| (),
        );
        assert_eq!(tracks.len(), 1);
    }

    #[test]
    fn unreadable_files_keep_their_name() {
        let dir = TempDir::new();
        fs::write(dir.path().join("Bo - Broken.mp3"), "nope").unwrap();
        let tracks = scan(
            &[dir.path().to_owned()],
            &dir.path().join("c.json"),
            &|_| (),
        );
        assert_eq!(
            (tracks[0].artist.as_str(), tracks[0].title.as_str()),
            ("Bo", "Broken")
        );
    }

    #[test]
    fn names_without_tags() {
        let check = |name, artist: Option<&str>, title: &str| {
            assert_eq!(
                split_name(name),
                (artist.map(str::to_owned), title.to_owned()),
                "{name}"
            );
        };
        check("Artist - Title", Some("Artist"), "Title");
        check("03 - Artist - Title - Live", Some("Artist"), "Title - Live");
        check("03 Artist - Title", Some("Artist"), "Title");
        check("03 - Title", None, "Title");
        check("1. Title", None, "Title");
        check("99 Luftballons", None, "99 Luftballons");
        check("1999", None, "1999");
        check("a_b", None, "a b");
        check(" - ", None, "-");
    }

    /// Checks the quick look against real files of every format, when ffmpeg is around.
    #[test]
    fn finds_covers_in_every_format() {
        let dir = TempDir::new();
        let run = |args: &[&str]| {
            std::process::Command::new("ffmpeg")
                .args(["-v", "error", "-y"])
                .args(args)
                .current_dir(dir.path())
                .stdin(std::process::Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        };
        if !run(&[
            "-f",
            "lavfi",
            "-i",
            "color=red:s=64x64",
            "-frames:v",
            "1",
            "c.png",
        ]) {
            eprintln!("ffmpeg isn't here, so this checked nothing");
            return;
        }
        let tone = ["-f", "lavfi", "-i", "sine=d=2"];
        let cover = [
            "-i",
            "c.png",
            "-map",
            "0",
            "-map",
            "1",
            "-disposition:v",
            "attached_pic",
        ];
        let title = ["-metadata", "title=Tone", "-metadata", "artist=Ada"];
        for (name, codec) in [
            ("x.mp3", "libmp3lame"),
            ("x.flac", "flac"),
            ("x.m4a", "aac"),
            ("x.wav", "pcm_s16le"),
        ] {
            let audio = ["-c:a", codec];
            assert!(run(&[
                &tone[..],
                &title,
                &audio,
                &[&format!("plain-{name}")]
            ]
            .concat()));
            if name != "x.wav" {
                assert!(run(&[
                    &tone[..],
                    &cover,
                    &title,
                    &audio,
                    &["-c:v", "png", &format!("cover-{name}")]
                ]
                .concat()));
            }
        }
        for (name, codec) in [
            ("x.opus", "libopus"),
            ("x.ogg", "libvorbis"),
            ("x.aac", "aac"),
        ] {
            let file = format!("plain-{name}");
            if !run(&[&tone[..], &title, &["-c:a", codec, &file]].concat()) || name == "x.aac" {
                continue;
            }
            let copy = dir.path().join(format!("cover-{name}"));
            fs::copy(dir.path().join(&file), &copy).unwrap();
            let mut tagged = read_tags(&copy, ParseOptions::new()).unwrap();
            let tag = tagged.primary_tag_mut().unwrap();
            let png = fs::read(dir.path().join("c.png")).unwrap();
            tag.push_picture(
                Picture::unchecked(png)
                    .pic_type(PictureType::CoverFront)
                    .mime_type(MimeType::Png)
                    .build(),
            );
            tagged.save_to_path(&copy, WriteOptions::default()).unwrap();
        }
        let tracks = scan(
            &[dir.path().to_owned()],
            &dir.path().join("c.json"),
            &|_| (),
        );
        assert!(tracks.len() >= 8, "{}", tracks.len());
        for track in tracks {
            let path = Path::new(&track.media);
            let named = path.file_name().unwrap().to_str().unwrap();
            let expected = named.starts_with("cover-");
            assert_eq!(has_picture(path), Some(expected), "{named}");
            assert_eq!(embedded_art(path).is_some(), expected, "{named}");
            assert!(
                (1900..2200).contains(&track.duration_ms),
                "{named} {}",
                track.duration_ms
            );
            if !named.ends_with(".aac") {
                assert_eq!(
                    (track.title.as_str(), track.artist.as_str()),
                    ("Tone", "Ada")
                );
            }
        }
    }
}
