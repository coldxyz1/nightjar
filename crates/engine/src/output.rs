//! The sound device.

use crate::mixer::Mixer;
use crate::shared::now_ns;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{
    BufferSize, ErrorKind, FromSample, OutputCallbackInfo, SampleFormat, SizedSample, StreamConfig,
};
use std::sync::{Arc, Mutex, TryLockError};
use std::time::Duration;

/// Called when the device is gone or isn't the default one any more.
pub type OnLost = Box<dyn Fn() + Send + Sync>;

pub trait Output: Send {
    /// Opens the default device, stopped, and tells `mixer` its rate through `set_rate`.
    fn open(
        &mut self,
        mixer: Arc<Mutex<Mixer>>,
        set_rate: &mut dyn FnMut(u32),
        on_lost: OnLost,
    ) -> Result<Box<dyn Stream>, String>;
}

pub trait Stream {
    fn play(&self) -> Result<(), String>;
    fn pause(&self) -> Result<(), String>;
}

pub struct Speakers;

impl Output for Speakers {
    fn open(
        &mut self,
        mixer: Arc<Mutex<Mixer>>,
        set_rate: &mut dyn FnMut(u32),
        on_lost: OnLost,
    ) -> Result<Box<dyn Stream>, String> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or("There's no sound device.")?;
        let explain = |error: cpal::Error| format!("The sound device can't be used: {error}");
        let default = device.default_output_config().map_err(explain)?;
        let format = if cfg!(windows) {
            SampleFormat::F32
        } else {
            default.sample_format()
        };
        let mut config = default.config();
        set_rate(config.sample_rate);
        // The system still asks every 10 ms or so; the rest is room for when it's busy.
        config.buffer_size = BufferSize::Fixed(config.sample_rate / 25);
        let on_lost = Arc::new(on_lost);
        let stream = build(&device, config, format, &mixer, &on_lost).or_else(|_| {
            config.buffer_size = BufferSize::Default;
            build(&device, config, format, &mixer, &on_lost)
        });
        Ok(Box::new(Playing(stream.map_err(explain)?)))
    }
}

struct Playing(cpal::Stream);

impl Stream for Playing {
    fn play(&self) -> Result<(), String> {
        self.0.play().map_err(|error| error.to_string())
    }

    fn pause(&self) -> Result<(), String> {
        self.0.pause().map_err(|error| error.to_string())
    }
}

fn build(
    device: &cpal::Device,
    config: StreamConfig,
    format: SampleFormat,
    mixer: &Arc<Mutex<Mixer>>,
    on_lost: &Arc<OnLost>,
) -> Result<cpal::Stream, cpal::Error> {
    match format {
        SampleFormat::F32 => build_as::<f32>(device, config, mixer, on_lost),
        SampleFormat::F64 => build_as::<f64>(device, config, mixer, on_lost),
        SampleFormat::I8 => build_as::<i8>(device, config, mixer, on_lost),
        SampleFormat::I16 => build_as::<i16>(device, config, mixer, on_lost),
        SampleFormat::I24 => build_as::<cpal::I24>(device, config, mixer, on_lost),
        SampleFormat::I32 => build_as::<i32>(device, config, mixer, on_lost),
        SampleFormat::U8 => build_as::<u8>(device, config, mixer, on_lost),
        SampleFormat::U16 => build_as::<u16>(device, config, mixer, on_lost),
        SampleFormat::U32 => build_as::<u32>(device, config, mixer, on_lost),
        _ => Err(ErrorKind::UnsupportedConfig.into()),
    }
}

fn build_as<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: StreamConfig,
    mixer: &Arc<Mutex<Mixer>>,
    on_lost: &Arc<OnLost>,
) -> Result<cpal::Stream, cpal::Error> {
    let channels = usize::from(config.channels.max(1));
    let rate = u64::from(config.sample_rate.max(1));
    let mixer = mixer.clone();
    let on_lost = on_lost.clone();
    let render = move |data: &mut [T], info: &OutputCallbackInfo| {
        let stamp = info.timestamp();
        let delay = stamp
            .playback
            .duration_since(stamp.callback)
            .min(Duration::from_secs(2));
        let mut heard = now_ns() + delay.as_nanos() as u64;
        let mut mixer = match mixer.try_lock() {
            Ok(mixer) => mixer,
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => return,
        };
        let mut stereo = [0f32; 512];
        for part in data.chunks_mut(256 * channels) {
            let frames = part.len() / channels;
            let stereo = &mut stereo[..frames * 2];
            mixer.render(stereo, heard);
            heard += frames as u64 * 1_000_000_000 / rate;
            spread(stereo, part, channels);
        }
    };
    let on_error = move |error: cpal::Error| {
        if !matches!(
            error.kind(),
            ErrorKind::Xrun | ErrorKind::RealtimeDenied | ErrorKind::DeviceChanged
        ) {
            on_lost();
        }
    };
    device.build_output_stream(config, render, on_error, Some(Duration::from_secs(5)))
}

/// Puts stereo on the device's channels: averaged for one, front left and right for more.
fn spread<T: SizedSample + FromSample<f32>>(stereo: &[f32], out: &mut [T], channels: usize) {
    for (frame, out) in stereo
        .as_chunks::<2>()
        .0
        .iter()
        .zip(out.chunks_exact_mut(channels))
    {
        if let [mono] = out {
            *mono = T::from_sample(((frame[0] + frame[1]) / 2.0).clamp(-1.0, 1.0));
        } else {
            out[0] = T::from_sample(frame[0].clamp(-1.0, 1.0));
            out[1] = T::from_sample(frame[1].clamp(-1.0, 1.0));
            out[2..].fill(T::from_sample(0.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_channels() {
        let stereo = [0.5f32, -0.25, 2.0, 0.0];
        let mut mono = [9f32; 2];
        spread(&stereo, &mut mono, 1);
        assert_eq!(mono, [0.125, 1.0]);
        let mut four = [9f32; 8];
        spread(&stereo, &mut four, 4);
        assert_eq!(four, [0.5, -0.25, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0]);
        let mut whole = [9i16; 4];
        spread(&stereo, &mut whole, 2);
        assert_eq!(whole, [16384, -8192, 32767, 0]);
    }
}
