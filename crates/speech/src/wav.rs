//! What the engines give: 16-bit WAV, as what the others take.

use std::io::{Error, ErrorKind, Read, Result};

/// One channel of sound.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Sound {
    pub(crate) rate: u32,
    pub(crate) samples: Vec<i16>,
}

impl Sound {
    pub(crate) fn seconds(&self) -> f64 {
        self.samples.len() as f64 / f64::from(self.rate.max(1))
    }
}

/// Reads one WAV. `exact`: more may follow it, so its length must be right;
/// else it goes to the end (espeak-ng writes before it knows the length).
pub(crate) fn read(from: &mut impl Read, exact: bool) -> Result<Sound> {
    let bad = |what| Error::new(ErrorKind::InvalidData, what);
    let mut riff = [0; 12];
    from.read_exact(&mut riff)?;
    if &riff[..4] != b"RIFF" || &riff[8..] != b"WAVE" {
        return Err(bad("not a WAV"));
    }
    let mut format = None;
    loop {
        let mut head = [0; 8];
        from.read_exact(&mut head)?;
        let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
        // Chunks start at even places.
        let padded = u64::from(len) + u64::from(len % 2);
        let mut bytes = Vec::new();
        if &head[..4] != b"data" {
            from.take(padded).read_to_end(&mut bytes)?;
            if &head[..4] == b"fmt " && bytes.len() >= 16 {
                let short = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
                let rate = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
                format = Some((usize::from(short(2)), rate, short(14)));
            }
            continue;
        }
        let Some((channels @ 1.., rate @ 1.., 16)) = format else {
            return Err(bad("not a 16-bit WAV"));
        };
        from.take(padded).read_to_end(&mut bytes)?;
        if exact && (bytes.len() as u64) < padded {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        // The first channel is enough for a voice.
        let frames = bytes.chunks_exact(2 * channels);
        let samples = frames.map(|f| i16::from_le_bytes([f[0], f[1]])).collect();
        return Ok(Sound { rate, samples });
    }
}

/// The WAV of some sound; `samples`: of all channels, in turn.
pub(crate) fn write(rate: u32, channels: u16, samples: &[i16]) -> Vec<u8> {
    let data = samples.len() as u32 * 2;
    let mut out = b"RIFF".to_vec();
    out.extend((36 + data).to_le_bytes());
    out.extend(b"WAVEfmt \x10\0\0\0\x01\0");
    out.extend(channels.to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend((rate * 2 * u32::from(channels)).to_le_bytes());
    out.extend((2 * channels).to_le_bytes());
    out.extend(b"\x10\0data");
    out.extend(data.to_le_bytes());
    out.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn several_in_a_row() {
        let mut bytes = write(100, 1, &[1, -2, 3]);
        bytes.extend(write(200, 2, &[4, 0, 5, 0]));
        let mut from = &bytes[..];
        let samples = vec![1, -2, 3];
        assert_eq!(read(&mut from, true).unwrap(), Sound { rate: 100, samples });
        let samples = vec![4, 5];
        assert_eq!(read(&mut from, true).unwrap(), Sound { rate: 200, samples });
        assert!(read(&mut from, true).is_err(), "nothing left");
    }

    #[test]
    fn a_length_not_known() {
        let mut bytes = write(100, 1, &[1, 2]);
        bytes[40..44].copy_from_slice(&0x7fff_f000_u32.to_le_bytes());
        assert_eq!(read(&mut &bytes[..], false).unwrap().samples, [1, 2]);
        assert!(read(&mut &bytes[..], true).is_err());
        assert!(read(&mut &b"usage: say [text]"[..], false).is_err());
    }
}
