//! The sound card.

use std::sync::Arc;

use cpal::traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _};
use cpal::{Device, ErrorKind, FromSample, I24, SampleFormat, SizedSample, Stream, StreamConfig};

use crate::Event;
use crate::queue::Queue;
use crate::reader::Tell;

/// Plays `queue` on the default speakers, until dropped.
pub(crate) fn open(queue: &Arc<Queue>, tell: &Tell) -> Result<Stream, String> {
    let device = cpal::default_host()
        .default_output_device()
        .ok_or("no sound output")?;
    let config = device.default_output_config().map_err(|e| e.to_string())?;
    let open = match config.sample_format() {
        SampleFormat::F32 => play::<f32>,
        SampleFormat::I16 => play::<i16>,
        SampleFormat::I24 => play::<I24>,
        SampleFormat::I32 => play::<i32>,
        SampleFormat::U8 => play::<u8>,
        other => return Err(format!("sound output of an unknown format ({other})")),
    };
    open(&device, config.into(), queue.clone(), tell.clone()).map_err(|e| e.to_string())
}

fn play<T: SizedSample + FromSample<f32> + Send + 'static>(
    device: &Device,
    config: StreamConfig,
    queue: Arc<Queue>,
    tell: Tell,
) -> Result<Stream, cpal::Error> {
    let (channels, rate) = (usize::from(config.channels), config.sample_rate);
    let failed = tell.clone();
    let stream = device.build_output_stream(
        config,
        move |out: &mut [T], _: &_| queue.fill(out, channels, rate, T::from_sample_, &*tell),
        move |err: cpal::Error| match err.kind() {
            // It goes on.
            ErrorKind::DeviceChanged | ErrorKind::Xrun | ErrorKind::RealtimeDenied => {}
            _ => failed(Event::Failed(err.to_string())),
        },
        None,
    )?;
    stream.play()?;
    Ok(stream)
}
