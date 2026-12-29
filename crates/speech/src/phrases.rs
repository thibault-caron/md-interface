//! Cuts the sound of a microphone into phrases, at the silences.

use std::collections::VecDeque;

use crate::wav::Sound;

/// What the engines take.
const RATE: u32 = 16_000;
/// In seconds: what is judged silent or not at once.
const FRAME: f32 = 0.03;
/// In frames: a silence this long ends a phrase (0.8 s).
const END: usize = 27;
/// Less speech than this is a noise (0.2 s).
const SHORTEST: usize = 6;
/// Cut there even with no silence (25 s).
const LONGEST: usize = 833;
/// Kept from before the first loud frame: a word starts softly (0.4 s).
const BEFORE: usize = 13;
/// The background is the softest frame of the last 3 s.
const WINDOW: usize = 100;

/// In decibels, 0 the loudest: speech is this much over the background,
const OVER: f32 = 8.0;
/// which is not louder than this (someone who speaks from the first moment),
const BACKGROUND: f32 = -30.0;
/// and a microphone that starts gives less than this.
const NOTHING: f32 = -80.0;

pub(crate) struct Phrases {
    rate: u32,
    /// Less than a frame.
    rest: Vec<f32>,
    levels: VecDeque<f32>,
    /// The phrase, or what may come before it.
    frames: VecDeque<Vec<f32>>,
    loud: usize,
    silent: usize,
}

impl Phrases {
    /// `rate`: of the microphone.
    pub(crate) fn new(rate: u32) -> Self {
        Self {
            rate: rate.max(1),
            rest: Vec::new(),
            levels: VecDeque::new(),
            frames: VecDeque::new(),
            loud: 0,
            silent: 0,
        }
    }

    /// Takes more sound, and gives the phrases that end in it.
    pub(crate) fn push(&mut self, sound: &[f32]) -> Vec<Sound> {
        self.rest.extend_from_slice(sound);
        let len = ((self.rate as f32 * FRAME) as usize).max(1);
        let whole = self.rest.len() / len * len;
        let frames: Vec<f32> = self.rest.drain(..whole).collect();
        let ended = frames
            .chunks(len)
            .filter_map(|f| self.push_frame(f.to_vec()));
        ended.collect()
    }

    fn push_frame(&mut self, frame: Vec<f32>) -> Option<Sound> {
        let power = frame.iter().map(|v| v * v).sum::<f32>() / frame.len() as f32;
        let level = 10.0 * power.max(1e-12).log10();
        if level > NOTHING {
            self.levels.push_back(level);
        }
        if self.levels.len() > WINDOW {
            self.levels.pop_front();
        }
        let background = self.levels.iter().copied().fold(BACKGROUND, f32::min);
        self.frames.push_back(frame);
        if level > NOTHING && level > background + OVER {
            self.loud += 1;
            self.silent = 0;
        } else if self.loud > 0 {
            self.silent += 1;
        } else if self.frames.len() > BEFORE {
            self.frames.pop_front();
        }
        match self.silent >= END || self.frames.len() >= LONGEST {
            true => self.end(),
            false => None,
        }
    }

    /// The phrase being said, if any, as it is.
    pub(crate) fn end(&mut self) -> Option<Sound> {
        let frames: Vec<f32> = std::mem::take(&mut self.frames)
            .into_iter()
            .flatten()
            .collect();
        self.silent = 0;
        (std::mem::take(&mut self.loud) >= SHORTEST).then(|| Sound {
            rate: RATE,
            samples: at_rate(&frames, self.rate),
        })
    }
}

/// At [`RATE`]: each sample is the average of those it stands for.
fn at_rate(sound: &[f32], rate: u32) -> Vec<i16> {
    let step = f64::from(rate) / f64::from(RATE);
    let count = (sound.len() as f64 / step) as usize;
    let sample = |ix: usize| {
        let start = ((ix as f64 * step) as usize).min(sound.len() - 1);
        let end = (((ix + 1) as f64 * step) as usize).clamp(start + 1, sound.len());
        let part = &sound[start..end];
        let average = part.iter().sum::<f32>() / part.len() as f32;
        (average * 32767.0) as i16
    };
    (0..count).map(sample).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tone, `level` its loudest value.
    fn tone(seconds: f32, level: f32) -> Vec<f32> {
        let count = (seconds * 48_000.0) as usize;
        (0..count)
            .map(|i| level * (i as f32 * 0.05).sin())
            .collect()
    }

    fn phrases(parts: &[(f32, f32)]) -> Vec<f64> {
        let sound: Vec<f32> = parts.iter().flat_map(|&(s, l)| tone(s, l)).collect();
        let mut phrases = Phrases::new(48_000);
        // As the card gives it, in parts of any length.
        let mut out: Vec<_> = sound.chunks(1000).flat_map(|c| phrases.push(c)).collect();
        out.extend(phrases.end());
        assert!(out.iter().all(|s| s.rate == RATE));
        out.iter().map(|s| s.seconds()).collect()
    }

    #[test]
    fn cuts_at_the_silences() {
        const NOISE: f32 = 0.02;
        let near = |found: Vec<f64>, wanted: &[f64]| {
            let near = |(a, b): (&f64, &f64)| (a - b).abs() < 0.1;
            let same = found.len() == wanted.len() && found.iter().zip(wanted).all(near);
            assert!(same, "{found:?} for {wanted:?}");
        };
        let two = [
            (1., NOISE),
            (2., 0.3),
            (1.5, NOISE),
            (1., 0.3),
            (0.2, NOISE),
        ];
        // With 0.4 s before, and up to 0.8 s after.
        near(phrases(&two), &[3.2, 1.6]);
        let short_silence = [(1., NOISE), (1., 0.3), (0.5, NOISE), (1., 0.3)];
        near(phrases(&short_silence), &[2.9]);
        near(phrases(&[(1., 0.3), (1., NOISE)]), &[1.8]);
        near(phrases(&[(1., 0.0), (5., NOISE)]), &[]);
        near(phrases(&[(1., NOISE), (0.1, 0.3), (2., NOISE)]), &[]);
        near(phrases(&[(1., NOISE), (30., 0.3)])[..1].to_vec(), &[25.]);
    }

    #[test]
    fn changes_the_rate() {
        assert_eq!(at_rate(&[0.5; 48], 48_000), [16383; 16]);
        assert_eq!(at_rate(&[0.5; 8], 8_000).len(), 16);
        assert!(at_rate(&[], 44_100).is_empty());
    }
}
