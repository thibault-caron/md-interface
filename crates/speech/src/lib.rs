//! Reading aloud, and dictation. The engines are programs already on the machine, run apart
//! from ours: their memory (hundreds of MB) goes back when they end, and a
//! crash is only theirs. No UI, no network. See `docs/speech.md`.
//!
//! [`engines`] finds them, [`Reader`] runs one and plays what it makes.
//! [`Listener`] has a command write what the microphone hears.

mod engine;
mod listener;
mod microphone;
mod output;
mod phrases;
mod process;
mod queue;
mod reader;
mod wav;

pub use engine::{Engine, engines};
pub use listener::{Dictated, Listener, corrected};
pub use reader::{Event, Reader};
