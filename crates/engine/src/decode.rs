//! Opens a file or stream and turns it into stereo samples at its own rate.

use crate::source::{Trim, Trimmed};
use crate::{Media, net};
use std::fs::File;
use std::io;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, OnceLock};
use symphonia::core::audio::{AudioSpec, Channels, Position};
use symphonia::core::codecs::audio::well_known::{CODEC_ID_MP2, CODEC_ID_MP3, CODEC_ID_OPUS};
use symphonia::core::codecs::audio::{AudioCodecId, AudioDecoder, AudioDecoderOptions};
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, Track, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::packet::Packet;
use symphonia::core::units::{TimeBase, Timestamp};

/// Damaged packets in a row after which a file counts as broken.
const MAX_BAD: u32 = 200;
const MAX_RATE: u32 = 768_000;

fn codecs() -> &'static CodecRegistry {
    static CODECS: OnceLock<CodecRegistry> = OnceLock::new();
    CODECS.get_or_init(|| {
        let mut registry = CodecRegistry::new();
        symphonia::default::register_enabled_codecs(&mut registry);
        registry.register_audio_decoder::<symphonia_opus::OpusDecoder>();
        registry
    })
}

pub struct Decoder {
    format: Box<dyn FormatReader>,
    codec: Box<dyn AudioDecoder>,
    track: u32,
    time_base: Option<TimeBase>,
    /// Finding the exact place would mean downloading everything before it.
    remote: bool,
    live: bool,
    pub rate: u32,
    /// Frames of the file before the song starts, and where it ends.
    skip: u64,
    end: Option<u64>,
    /// Length in frames, 0 when unknown.
    pub total: u64,
    at: u64,
    wanted: u64,
    /// The next packet's time stamp says where we are.
    lost: bool,
    primed: bool,
    bad: u32,
    mix: Downmix,
    raw: Vec<f32>,
    /// The last decoded stretch and where in the song it starts.
    pub out: Vec<f32>,
    pub out_at: u64,
}

pub enum SeekResult {
    Done,
    /// The place is past the end.
    End,
    /// It can only be reached by starting over.
    StartOver,
}

pub fn open(
    media: &Media,
    cancel: &Arc<AtomicBool>,
    on_title: net::OnTitle,
) -> Result<Decoder, String> {
    match media {
        Media::File(path) => open_file(path),
        Media::Stream { url, live } => {
            let source = net::open(url, *live, cancel, on_title)?;
            if *live {
                Decoder::new(source, None, None, true, true)
            } else {
                let source = Trimmed::new(source, false).map_err(|error| error.to_string())?;
                Decoder::new(Box::new(source), None, None, true, false)
            }
        }
    }
}

pub fn open_file(path: &Path) -> Result<Decoder, String> {
    let explain = |error: io::Error| match error.kind() {
        io::ErrorKind::NotFound => "The file isn't there any more.".to_string(),
        _ => format!("The file can't be opened: {error}"),
    };
    let file = File::open(path).map_err(explain)?;
    if !file.metadata().map_err(explain)?.is_file() {
        return Err("This isn't a file.".into());
    }
    let source = Trimmed::new(Box::new(file), true).map_err(explain)?;
    let trim = source.trim;
    let extension = path.extension().and_then(|extension| extension.to_str());
    Decoder::new(
        Box::new(source),
        extension,
        (trim.scale > 0).then_some(trim),
        false,
        false,
    )
}

impl Decoder {
    fn new(
        source: Box<dyn MediaSource>,
        extension: Option<&str>,
        trim: Option<Trim>,
        remote: bool,
        live: bool,
    ) -> Result<Self, String> {
        let stream = MediaSourceStream::new(source, Default::default());
        let mut hint = Hint::new();
        if let Some(extension) = extension {
            hint.with_extension(extension);
        }
        let format = symphonia::default::get_probe()
            .probe(
                &hint,
                stream,
                FormatOptions::default(),
                MetadataOptions::default(),
            )
            .map_err(|error| describe(&error))?;
        let track = format
            .default_track(TrackType::Audio)
            .ok_or("There's no sound in this file.")?;
        let codec = make_codec(track, live)?;
        let mut this = Self {
            track: track.id,
            time_base: track.time_base,
            codec,
            remote,
            live,
            rate: 0,
            skip: 0,
            end: None,
            total: 0,
            at: 0,
            wanted: 0,
            lost: true,
            primed: false,
            bad: 0,
            mix: Downmix::default(),
            raw: Vec::new(),
            out: Vec::new(),
            out_at: 0,
            format,
        };
        // The rate is only certain once something has been decoded.
        while this.rate == 0 {
            if !this.next()? {
                return Err("There's no sound in this file.".into());
            }
        }
        this.measure(trim);
        this.primed = !this.out.is_empty();
        Ok(this)
    }

    fn measure(&mut self, trim: Option<Trim>) {
        let rate = u64::from(self.rate);
        let track = self
            .format
            .tracks()
            .iter()
            .find(|track| track.id == self.track);
        let length = track.and_then(|track| {
            let ticks = track
                .duration
                .map(|duration| duration.get())
                .or(track.num_frames)?;
            Some(self.to_frames(ticks))
        });
        // The Opus decoder leaves cutting off the encoder's delay to us.
        let delay = track
            .filter(|track| !self.live && codec_of(track) == Some(CODEC_ID_OPUS))
            .and_then(|track| track.delay);
        let trim = trim.or(delay.map(|delay| Trim {
            scale: self.rate,
            skip: delay.into(),
            len: None,
        }));
        if let Some(trim) = trim {
            let scaled = |ticks: u64| ticks * rate / u64::from(trim.scale.max(1));
            self.skip = scaled(trim.skip);
            self.end = trim.len.map(|len| self.skip + scaled(len)).or(length);
            self.total = self.end.map_or(0, |end| end.saturating_sub(self.skip));
            let early = (self.skip.saturating_sub(self.out_at) as usize * 2).min(self.out.len());
            self.out.drain(..early);
            self.out_at = 0;
            self.wanted = self.skip;
        } else {
            self.total = length.unwrap_or(0);
        }
    }

    fn to_frames(&self, ticks: u64) -> u64 {
        let base = self.time_base.map_or((1, self.rate.max(1)), |base| {
            (base.numer.get(), base.denom.get())
        });
        (u128::from(ticks) * u128::from(base.0) * u128::from(self.rate) / u128::from(base.1)) as u64
    }

    fn to_ticks(&self, frames: u64) -> u64 {
        let base = self.time_base.map_or((1, self.rate.max(1)), |base| {
            (base.numer.get(), base.denom.get())
        });
        (u128::from(frames) * u128::from(base.1)
            / u128::from(base.0)
            / u128::from(self.rate.max(1))) as u64
    }

    /// Decodes some more into `out`, which can stay empty. False at the end.
    pub fn next(&mut self) -> Result<bool, String> {
        if std::mem::take(&mut self.primed) {
            return Ok(true);
        }
        self.out.clear();
        if self.end.is_some_and(|end| !self.lost && self.at >= end) {
            return Ok(false);
        }
        let packet = match self.format.next_packet() {
            Ok(Some(packet)) => packet,
            Ok(None) => return Ok(false),
            Err(Error::IoError(error)) if error.kind() == io::ErrorKind::UnexpectedEof => {
                return Ok(false);
            }
            Err(Error::IoError(error)) => return Err(error.to_string()),
            Err(Error::ResetRequired) => return self.restart().map(|()| true),
            Err(error) => return self.spoiled(&error),
        };
        if packet.track_id != self.track {
            return Ok(true);
        }
        let decoded = match self.codec.decode(&packet) {
            Ok(decoded) => decoded,
            Err(Error::ResetRequired) => {
                self.codec.reset();
                return Ok(true);
            }
            Err(error) => return self.spoiled(&error),
        };
        self.bad = 0;
        let spec = decoded.spec();
        if decoded.frames() == 0 || spec.rate() == 0 || spec.rate() > MAX_RATE {
            return Ok(true);
        }
        self.rate = spec.rate();
        self.mix.prepare(spec);
        decoded.copy_to_vec_interleaved(&mut self.raw);
        self.take(&packet);
        Ok(true)
    }

    /// Moves the part of `raw` that belongs to the song to `out`.
    fn take(&mut self, packet: &Packet) {
        let frames = (self.raw.len() / self.mix.gains.len().max(1)) as u64;
        let stamp = packet
            .pts
            .get()
            .saturating_add_unsigned(packet.trim_start.get());
        let stamp = self.to_frames(u64::try_from(stamp).unwrap_or(0));
        // Time stamps can be rounded, so small differences don't count.
        if self.lost || stamp.abs_diff(self.at) > u64::from(self.rate) / 20 {
            self.at = stamp;
            self.lost = false;
        }
        let from = self.wanted.saturating_sub(self.at).min(frames);
        let to = self
            .end
            .map_or(frames, |end| end.saturating_sub(self.at).min(frames));
        if from < to {
            self.out_at = (self.at + from).saturating_sub(self.skip);
            self.mix
                .apply(&self.raw, from as usize, to as usize, &mut self.out);
        }
        self.at += frames;
    }

    fn spoiled(&mut self, error: &Error) -> Result<bool, String> {
        self.bad += 1;
        if self.bad > MAX_BAD {
            Err(describe(error))
        } else {
            Ok(true)
        }
    }

    /// A radio station can start a new stream with other settings inside the old one.
    fn restart(&mut self) -> Result<(), String> {
        let track = self
            .format
            .default_track(TrackType::Audio)
            .ok_or("The sound stopped.")?;
        self.track = track.id;
        self.time_base = track.time_base;
        self.codec = make_codec(track, self.live)?;
        self.lost = true;
        self.wanted = 0;
        self.end = None;
        Ok(())
    }

    pub fn seek(&mut self, ms: u64) -> Result<SeekResult, String> {
        let target = self.skip + ms * u64::from(self.rate) / 1000;
        if self.primed && ms == 0 {
            return Ok(SeekResult::Done);
        }
        self.primed = false;
        self.out.clear();
        if self.end.is_some_and(|end| target >= end) {
            return Ok(SeekResult::End);
        }
        // Codecs need a little of what comes before to get going.
        let early = self.to_ticks(target.saturating_sub(u64::from(self.rate) / 10));
        let to = || SeekTo::Timestamp {
            ts: Timestamp::new(early as i64),
            track_id: self.track,
        };
        let mut result = self.format.seek(
            if self.remote {
                SeekMode::Coarse
            } else {
                SeekMode::Accurate
            },
            to(),
        );
        if self.remote
            && matches!(
                result,
                Err(Error::SeekError(
                    symphonia::core::errors::SeekErrorKind::Unseekable
                ))
            )
        {
            result = self.format.seek(SeekMode::Accurate, to());
        }
        match result {
            Ok(_) => {}
            Err(Error::SeekError(symphonia::core::errors::SeekErrorKind::OutOfRange)) => {
                return Ok(SeekResult::End);
            }
            Err(Error::IoError(error)) if error.kind() == io::ErrorKind::UnexpectedEof => {
                return Ok(SeekResult::End);
            }
            Err(Error::IoError(error)) => return Err(error.to_string()),
            Err(_) => return Ok(SeekResult::StartOver),
        }
        self.codec.reset();
        self.wanted = target;
        self.lost = true;
        self.bad = 0;
        Ok(SeekResult::Done)
    }

    /// Leaves out everything before `ms`, for a stream that can't jump.
    pub fn skip_to(&mut self, ms: u64) {
        self.wanted = self.skip + ms * u64::from(self.rate) / 1000;
        let early = ((self.wanted - self.skip).saturating_sub(self.out_at) as usize * 2)
            .min(self.out.len());
        self.out.drain(..early);
        self.out_at += early as u64 / 2;
    }
}

fn codec_of(track: &Track) -> Option<AudioCodecId> {
    Some(track.codec_params.as_ref()?.audio()?.codec)
}

fn make_codec(track: &Track, live: bool) -> Result<Box<dyn AudioDecoder>, String> {
    let params = track
        .codec_params
        .as_ref()
        .and_then(|params| params.audio())
        .ok_or("There's no sound in this file.")?;
    // Without an encoder's note, the length of an MP3 is an estimate that shouldn't cut anything off.
    // The first file in a radio stream can have a note that isn't about the rest.
    let guessed = matches!(params.codec, CODEC_ID_MP2 | CODEC_ID_MP3) && track.delay.is_none();
    let options = AudioDecoderOptions::default().gapless(!live && !guessed);
    codecs()
        .make_audio_decoder(params, &options)
        .map_err(|error| describe(&error))
}

fn describe(error: &Error) -> String {
    match error {
        Error::IoError(error) if error.kind() == io::ErrorKind::UnexpectedEof => {
            "The file is incomplete.".into()
        }
        Error::IoError(error) => error.to_string(),
        Error::Unsupported(_) => "This kind of file can't be played.".into(),
        _ => "The file is damaged.".into(),
    }
}

/// How much of each channel goes left and right.
#[derive(Default)]
struct Downmix {
    channels: Option<Channels>,
    gains: Vec<[f32; 2]>,
}

impl Downmix {
    fn prepare(&mut self, spec: &AudioSpec) {
        if self.channels.as_ref() == Some(spec.channels()) {
            return;
        }
        self.gains = downmix(spec.channels());
        self.channels = Some(spec.channels().clone());
    }

    fn apply(&self, raw: &[f32], from: usize, to: usize, out: &mut Vec<f32>) {
        let channels = self.gains.len();
        let raw = &raw[from * channels..to * channels];
        out.reserve((to - from) * 2);
        match channels {
            1 => out.extend(raw.iter().flat_map(|x| [*x, *x])),
            2 => out.extend_from_slice(raw),
            _ => out.extend(raw.chunks_exact(channels).flat_map(|frame| {
                frame
                    .iter()
                    .zip(&self.gains)
                    .fold([0.0; 2], |sum, (x, gain)| {
                        [sum[0] + x * gain[0], sum[1] + x * gain[1]]
                    })
            })),
        }
    }
}

fn downmix(channels: &Channels) -> Vec<[f32; 2]> {
    const SIDE: f32 = std::f32::consts::FRAC_1_SQRT_2;
    let count = channels.count();
    let left = Position::FRONT_LEFT | Position::FRONT_LEFT_CENTER;
    let right = Position::FRONT_RIGHT | Position::FRONT_RIGHT_CENTER;
    let around_left = Position::REAR_LEFT | Position::SIDE_LEFT;
    let around_right = Position::REAR_RIGHT | Position::SIDE_RIGHT;
    let mut gains: Vec<[f32; 2]> = match channels {
        _ if count <= 2 => return vec![[1.0, 0.0], [0.0, 1.0]][..count].to_vec(),
        Channels::Positioned(positions) => positions
            .iter()
            .map(|position| {
                if left.contains(position) {
                    [1.0, 0.0]
                } else if right.contains(position) {
                    [0.0, 1.0]
                } else if around_left.contains(position) {
                    [SIDE, 0.0]
                } else if around_right.contains(position) {
                    [0.0, SIDE]
                } else if position == Position::LFE1 {
                    [0.0; 2]
                } else {
                    [SIDE; 2]
                }
            })
            .collect(),
        _ => (0..count)
            .map(|i| if i % 2 == 0 { [1.0, 0.0] } else { [0.0, 1.0] })
            .collect(),
    };
    gains.resize(count, [0.0; 2]);
    let sum = |side: usize| gains.iter().map(|gain| gain[side]).sum::<f32>();
    let loudest = sum(0).max(sum(1)).max(1.0);
    gains.iter_mut().flatten().for_each(|gain| *gain /= loudest);
    gains
}

/// See `crate::waveform`.
pub fn waveform(path: &Path, slices: usize) -> Option<Vec<u8>> {
    const MAX_CELLS: usize = 16_384;
    if slices == 0 {
        return None;
    }
    let mut decoder = open_file(path).ok()?;
    // Sums of squares over `size` frames each. When there are too many, neighbours are joined.
    let mut cells: Vec<f64> = Vec::new();
    let mut size = 512;
    let (mut sum, mut frames) = (0.0, 0);
    while let Ok(true) = decoder.next() {
        for frame in decoder.out.as_chunks::<2>().0 {
            sum += f64::from(frame[0] * frame[0] + frame[1] * frame[1]);
            frames += 1;
            if frames == size {
                cells.push(sum);
                (sum, frames) = (0.0, 0);
                if cells.len() == MAX_CELLS {
                    cells = cells
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|pair| pair[0] + pair[1])
                        .collect();
                    size *= 2;
                }
            }
        }
    }
    if frames > 0 && cells.is_empty() {
        cells.push(sum * size as f64 / frames as f64);
    }
    if cells.is_empty() {
        return None;
    }
    let levels: Vec<f64> = (0..slices)
        .map(|i| {
            let from = i * cells.len() / slices;
            let to = ((i + 1) * cells.len()).div_ceil(slices).max(from + 1);
            (cells[from..to].iter().sum::<f64>() / (to - from) as f64).sqrt()
        })
        .collect();
    let loudest = levels.iter().copied().fold(0.0, f64::max);
    if loudest <= 0.0 {
        return Some(vec![0; slices]);
    }
    Some(
        levels
            .iter()
            .map(|level| (level / loudest * 255.0).round() as u8)
            .collect(),
    )
}
