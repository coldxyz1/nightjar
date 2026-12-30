//! Looks at the start of a file to leave out its pictures, which would otherwise be kept in
//! memory while it plays, and to find where the sound really starts and ends in MP4 files.

use std::io::{self, Read, Seek, SeekFrom};
use symphonia::core::io::MediaSource;

const MAX_SEEK_TABLE: usize = 256 * 1024;
const MAX_BOXES: usize = 4096;

/// The part of the decoded sound to play, in ticks of `scale` per second.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Trim {
    pub scale: u32,
    pub skip: u64,
    pub len: Option<u64>,
}

/// Shows `head` followed by the rest of `inner` from `skip` on.
pub struct Trimmed {
    inner: Box<dyn MediaSource>,
    inner_at: u64,
    head: Vec<u8>,
    skip: u64,
    at: u64,
    /// Places where four bytes read as `free`, which hides an MP4 box.
    hidden: Vec<u64>,
    pub trim: Trim,
}

impl Trimmed {
    pub fn new(inner: Box<dyn MediaSource>, local: bool) -> io::Result<Self> {
        let mut this = Self {
            inner,
            inner_at: 0,
            head: Vec::new(),
            skip: 0,
            at: 0,
            hidden: Vec::new(),
            trim: Trim::default(),
        };
        let mut start = [0; 12];
        let mut from = 0;
        let mut got = this.look(from, &mut start)?;
        while got >= 10 && start.starts_with(b"ID3") {
            let size = start[6..10]
                .iter()
                .fold(0, |size, byte| size << 7 | u64::from(byte & 0x7f));
            from += 10 + size + if start[5] & 0x10 != 0 { 10 } else { 0 };
            got = this.look(from, &mut start)?;
        }
        this.skip = this.inner_at;
        this.head = start[..got].to_vec();
        if got >= 4 && start.starts_with(b"fLaC") {
            this.read_flac(from)?;
        } else if local && got >= 8 && &start[4..8] == b"ftyp" {
            // A damaged file is the format reader's to report.
            let _ = this.read_mp4();
        }
        Ok(this)
    }

    /// Reads as much of `buf` as there is at `at` of the original.
    fn look(&mut self, at: u64, buf: &mut [u8]) -> io::Result<usize> {
        self.go_to(at)?;
        let mut got = 0;
        while got < buf.len() {
            match self.inner.read(&mut buf[got..]) {
                Ok(0) => break,
                Ok(n) => got += n,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        self.inner_at += got as u64;
        Ok(got)
    }

    fn go_to(&mut self, at: u64) -> io::Result<()> {
        if at == self.inner_at {
            return Ok(());
        }
        if self.inner.is_seekable() {
            self.inner_at = self.inner.seek(SeekFrom::Start(at))?;
            return Ok(());
        }
        let by = at
            .checked_sub(self.inner_at)
            .ok_or(io::ErrorKind::Unsupported)?;
        self.inner_at += io::copy(&mut self.inner.by_ref().take(by), &mut io::sink())?;
        Ok(())
    }

    /// Keeps only the blocks that are needed to play.
    fn read_flac(&mut self, start: u64) -> io::Result<()> {
        let mut head = b"fLaC".to_vec();
        let mut last_kept = None;
        let mut at = start + 4;
        loop {
            let mut block = [0; 4];
            if self.look(at, &mut block)? < 4 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            let kind = block[0] & 0x7f;
            let size =
                usize::from(block[1]) << 16 | usize::from(block[2]) << 8 | usize::from(block[3]);
            if kind == 0 || kind == 3 && size <= MAX_SEEK_TABLE {
                last_kept = Some(head.len());
                head.push(kind);
                head.extend_from_slice(&block[1..]);
                let from = head.len();
                head.resize(from + size, 0);
                if self.look(at + 4, &mut head[from..])? < size {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
            }
            at += 4 + size as u64;
            if block[0] & 0x80 != 0 {
                break;
            }
        }
        if let Some(kept) = last_kept {
            head[kept] |= 0x80;
        }
        self.head = head;
        self.skip = at;
        Ok(())
    }

    fn read_mp4(&mut self) -> io::Result<()> {
        let end = self.inner.byte_len().unwrap_or(0);
        let shift = self.skip - self.head.len() as u64;
        let mut itunes = None;
        for (kind, from, to) in self.boxes(shift, end)? {
            if &kind != b"moov" {
                continue;
            }
            for (kind, from, to) in self.boxes(from, to)? {
                match &kind {
                    b"udta" => {
                        self.hidden.push(from - 4);
                        for (kind, from, to) in self.boxes(from, to)? {
                            if &kind == b"meta" {
                                itunes = self.read_itunes(from + 4, to)?;
                            }
                        }
                    }
                    b"meta" => self.hidden.push(from - 4),
                    b"trak" if self.trim.scale == 0 => self.read_track(from, to)?,
                    _ => {}
                }
            }
        }
        if let Some((skip, len)) = itunes.filter(|_| self.trim.scale > 0) {
            self.trim.skip = skip;
            self.trim.len = Some(len);
        }
        Ok(())
    }

    fn read_track(&mut self, from: u64, to: u64) -> io::Result<()> {
        let (mut skip, mut scale, mut sound) = (0, 0, false);
        for (kind, from, to) in self.boxes(from, to)? {
            for (kind, from, _) in if matches!(&kind, b"edts" | b"mdia") {
                self.boxes(from, to)?
            } else {
                Vec::new()
            } {
                let mut data = [0; 28];
                let got = self.look(from, &mut data)?;
                let long = data[0] == 1;
                let int = |at: usize| {
                    u32::from_be_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]])
                };
                match &kind {
                    b"elst" if got >= 16 && int(4) > 0 => {
                        let start = if long {
                            u64::from(int(16)) << 32 | u64::from(int(20))
                        } else {
                            u64::from(int(12))
                        };
                        // -1 stands for an empty stretch.
                        skip = if start < 1 << 20 { start } else { 0 };
                    }
                    b"mdhd" if got >= 24 => scale = int(if long { 20 } else { 12 }),
                    b"hdlr" if got >= 12 => sound = &data[8..12] == b"soun",
                    _ => {}
                }
            }
        }
        if sound && scale > 0 {
            self.trim = Trim {
                scale,
                skip,
                len: None,
            };
        }
        Ok(())
    }

    /// iTunes writes ` 00000000 00000840 000001CA 00000000003F31F6`: the second to fourth are
    /// the frames to leave out at the start and the end, and the length.
    fn read_itunes(&mut self, from: u64, to: u64) -> io::Result<Option<(u64, u64)>> {
        for (kind, from, to) in self.boxes(from, to)? {
            for (kind, from, to) in if &kind == b"ilst" {
                self.boxes(from, to)?
            } else {
                Vec::new()
            } {
                if &kind != b"----" || to - from > 2048 {
                    continue;
                }
                let mut data = vec![0; (to - from) as usize];
                self.look(from, &mut data)?;
                let text = String::from_utf8_lossy(&data);
                let Some(value) = text
                    .split_once("iTunSMPB")
                    .and_then(|(_, rest)| rest.split_once("data"))
                else {
                    continue;
                };
                let numbers = value
                    .1
                    .split_whitespace()
                    .filter_map(|word| u64::from_str_radix(word.trim_matches('\0'), 16).ok());
                let numbers: Vec<u64> = numbers.take(4).collect();
                if let [_, skip, _, len] = numbers[..]
                    && skip < 1 << 20
                    && len > 0
                {
                    return Ok(Some((skip, len)));
                }
            }
        }
        Ok(None)
    }

    /// The boxes between two places: name, start and end of the contents.
    fn boxes(&mut self, mut at: u64, end: u64) -> io::Result<Vec<([u8; 4], u64, u64)>> {
        let mut found = Vec::new();
        while at + 8 <= end && found.len() < MAX_BOXES {
            let mut head = [0; 16];
            let got = self.look(at, &mut head)?;
            if got < 8 {
                break;
            }
            let word = |i: usize| {
                u64::from(u32::from_be_bytes([
                    head[i],
                    head[i + 1],
                    head[i + 2],
                    head[i + 3],
                ]))
            };
            let (start, size) = match word(0) {
                0 => (8, end - at),
                1 if got == 16 => (16, word(8) << 32 | word(12)),
                size => (8, size),
            };
            let Some(to) = at
                .checked_add(size)
                .filter(|to| size >= start && *to <= end)
            else {
                break;
            };
            found.push(([head[4], head[5], head[6], head[7]], at + start, to));
            at = to;
        }
        Ok(found)
    }
}

impl Read for Trimmed {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let head = self.head.len() as u64;
        if self.at < head {
            let n = (&self.head[self.at as usize..]).read(buf)?;
            self.at += n as u64;
            return Ok(n);
        }
        let from = self.at - head + self.skip;
        self.go_to(from)?;
        let n = self.inner.read(buf)?;
        self.inner_at += n as u64;
        self.at += n as u64;
        for place in &self.hidden {
            for (i, byte) in b"free".iter().enumerate() {
                if let Some(at) = (place + i as u64).checked_sub(from)
                    && let Some(slot) = buf[..n].get_mut(at as usize)
                {
                    *slot = *byte;
                }
            }
        }
        Ok(n)
    }
}

impl Seek for Trimmed {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
            SeekFrom::End(by) => self.byte_len().and_then(|len| len.checked_add_signed(by)),
        };
        self.at = at.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}

impl MediaSource for Trimmed {
    fn is_seekable(&self) -> bool {
        self.inner.is_seekable()
    }

    fn byte_len(&self) -> Option<u64> {
        Some((self.inner.byte_len()? + self.head.len() as u64).saturating_sub(self.skip))
    }
}
