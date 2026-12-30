//! Finds out whether an audio file holds a cover without reading the picture itself,
//! so that scanning thousands of songs stays light.

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

/// `None` when the file can't be read this way and needs a full look.
pub fn has_picture(path: &Path) -> Option<bool> {
    let mut file = BufReader::with_capacity(4096, File::open(path).ok()?);
    look(&mut file).ok()
}

fn look<R: Read + Seek>(file: &mut R) -> io::Result<bool> {
    let end = file.seek(SeekFrom::End(0))?;
    let mut start = 0;
    let mut head: [u8; 12] = bytes_at(file, 0)?;
    if &head[..3] == b"ID3" {
        if id3(file, 0)? {
            return Ok(true);
        }
        start = 10 + u64::from(synchsafe(&head[6..10]));
        match bytes_at(file, start) {
            Ok(next) => head = next,
            Err(_) => return Ok(false),
        }
    }
    match &head {
        [b'f', b'L', b'a', b'C', ..] => flac(file, start + 4),
        [b'O', b'g', b'g', b'S', ..] => ogg(file),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'A', b'V', b'E'] => riff(file, end),
        [_, _, _, _, b'f', b't', b'y', b'p', ..] => mp4(file, 0, end, &MP4_PATH),
        _ => Ok(false),
    }
}

fn bytes_at<const N: usize>(file: &mut (impl Read + Seek), at: u64) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    file.seek(SeekFrom::Start(at))?;
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn big_endian(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0, |n, b| n << 8 | u32::from(*b))
}

fn synchsafe(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0, |n, b| n << 7 | u32::from(b & 0x7f))
}

fn id3(file: &mut (impl Read + Seek), start: u64) -> io::Result<bool> {
    const UNSYNCHRONISED: u8 = 0x80;
    const EXTENDED: u8 = 0x40;
    let head: [u8; 10] = bytes_at(file, start)?;
    let version = head[3];
    if head[5] & UNSYNCHRONISED != 0 {
        return Err(io::ErrorKind::Unsupported.into());
    }
    let end = start + 10 + u64::from(synchsafe(&head[6..10]));
    let mut at = start + 10;
    if version > 2 && head[5] & EXTENDED != 0 {
        let size: [u8; 4] = bytes_at(file, at)?;
        at += if version == 3 {
            4 + u64::from(big_endian(&size))
        } else {
            synchsafe(&size).into()
        };
    }
    while at + 10 <= end {
        let frame: [u8; 10] = bytes_at(file, at)?;
        if frame[0] == 0 {
            break;
        }
        if &frame[..4] == b"APIC" || (version == 2 && &frame[..3] == b"PIC") {
            return Ok(true);
        }
        at += match version {
            2 => 6 + u64::from(big_endian(&frame[3..6])),
            3 => 10 + u64::from(big_endian(&frame[4..8])),
            _ => 10 + u64::from(synchsafe(&frame[4..8])),
        };
    }
    Ok(false)
}

fn flac(file: &mut (impl Read + Seek), mut at: u64) -> io::Result<bool> {
    const PICTURE: u8 = 6;
    const LAST: u8 = 0x80;
    loop {
        let head: [u8; 4] = bytes_at(file, at)?;
        if head[0] & !LAST == PICTURE {
            return Ok(true);
        }
        if head[0] & LAST != 0 {
            return Ok(false);
        }
        at += 4 + u64::from(big_endian(&head[1..]));
    }
}

fn ogg(file: &mut (impl Read + Seek)) -> io::Result<bool> {
    file.seek(SeekFrom::Start(0))?;
    let mut head = Vec::new();
    file.take(64 * 1024).read_to_end(&mut head)?;
    let holds = |field: &[u8]| {
        head.windows(field.len())
            .any(|w| w.eq_ignore_ascii_case(field))
    };
    Ok(holds(b"metadata_block_picture=") || holds(b"coverart="))
}

fn riff(file: &mut (impl Read + Seek), end: u64) -> io::Result<bool> {
    let mut at = 12;
    while at + 8 <= end {
        let head: [u8; 8] = bytes_at(file, at)?;
        if head[..4].eq_ignore_ascii_case(b"id3 ") {
            return id3(file, at + 8);
        }
        let size = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
        at += 8 + u64::from(size) + u64::from(size % 2);
    }
    Ok(false)
}

const MP4_PATH: [&[u8; 4]; 5] = [b"moov", b"udta", b"meta", b"ilst", b"covr"];

fn mp4(
    file: &mut (impl Read + Seek),
    mut at: u64,
    end: u64,
    path: &[&[u8; 4]],
) -> io::Result<bool> {
    let Some((wanted, deeper)) = path.split_first() else {
        return Ok(true);
    };
    while at + 8 <= end {
        let head: [u8; 8] = bytes_at(file, at)?;
        let (header, size) = match big_endian(&head[..4]) {
            0 => (8, end - at),
            1 => (16, u64::from_be_bytes(bytes_at(file, at + 8)?)),
            size => (8, u64::from(size)),
        };
        if size < header {
            return Ok(false);
        }
        let next = at.saturating_add(size).min(end);
        if &head[4..] == *wanted {
            let mut inside = at + header;
            if *wanted == b"meta" {
                let peek: [u8; 8] = bytes_at(file, inside)?;
                inside += if &peek[4..] == b"hdlr" { 0 } else { 4 };
            }
            if mp4(file, inside, next, deeper)? {
                return Ok(true);
            }
        }
        at = next;
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn broken_files_end_quietly() {
        for bytes in [
            &b""[..],
            b"ID3",
            b"ID3\x03\0\0\x7f\x7f\x7f\x7fTIT2\xff\xff\xff\xff\0\0",
            b"fLaC\x04\xff\xff\xff",
            b"\0\0\0\x01ftyp\0\0\0\0\0\0\0\x01",
            b"\0\0\0\x08ftyp\0\0\0\0moov\0\0\0\0",
            b"RIFF\0\0\0\0WAVEid3 \xff\xff\xff\xff",
        ] {
            assert_ne!(look(&mut Cursor::new(bytes)).ok(), Some(true));
        }
    }

    #[test]
    fn unsynchronised_tags_need_a_full_look() {
        assert!(look(&mut Cursor::new(b"ID3\x03\0\x80\0\0\0\x20 and more bytes")).is_err());
    }
}
