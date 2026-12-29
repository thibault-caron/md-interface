//! The microphone.

use std::sync::mpsc::{Receiver, Sender, channel};

use cpal::traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _};
use cpal::{Device, ErrorKind, FromSample, I24, SampleFormat, SizedSample, Stream, StreamConfig};

/// Some sound, one channel; or why there is no more.
pub(crate) type Heard = Result<Vec<f32>, String>;

/// The default one, on until the stream is dropped; its rate, what it hears.
pub(crate) fn open() -> Result<(Stream, u32, Receiver<Heard>), String> {
    let device = cpal::default_host()
        .default_input_device()
        .ok_or("no microphone")?;
    let config = device.default_input_config().map_err(|e| e.to_string())?;
    let open = match config.sample_format() {
        SampleFormat::F32 => record::<f32>,
        SampleFormat::I16 => record::<i16>,
        SampleFormat::I24 => record::<I24>,
        SampleFormat::I32 => record::<i32>,
        SampleFormat::U8 => record::<u8>,
        other => return Err(format!("microphone of an unknown format ({other})")),
    };
    let (tell, heard) = channel();
    let rate = config.sample_rate();
    let stream = open(&device, config.into(), tell).map_err(|e| e.to_string())?;
    Ok((stream, rate, heard))
}

fn record<T: SizedSample + Send + 'static>(
    device: &Device,
    config: StreamConfig,
    tell: Sender<Heard>,
) -> Result<Stream, cpal::Error>
where
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels).max(1);
    let failed = tell.clone();
    let stream = device.build_input_stream(
        config,
        move |sound: &[T], _: &_| {
            let one = |frame: &[T]| {
                let sum: f32 = frame.iter().map(|v| f32::from_sample_(*v)).sum();
                sum / channels as f32
            };
            tell.send(Ok(sound.chunks(channels).map(one).collect()))
                .ok();
        },
        move |err: cpal::Error| match err.kind() {
            // It goes on.
            ErrorKind::DeviceChanged | ErrorKind::Xrun | ErrorKind::RealtimeDenied => {}
            _ => _ = failed.send(Err(err.to_string())),
        },
        None,
    )?;
    stream.play()?;
    Ok(stream)
}
