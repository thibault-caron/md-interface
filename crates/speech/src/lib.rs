//! Reading aloud. The voices are programs already on the machine, run apart
//! from ours: their memory (hundreds of MB) goes back when they end, and a
//! crash is only theirs. No UI, no network. See `docs/speech.md`.
//!
//! [`engines`] finds them, [`Reader`] runs one and plays what it makes.

mod engine;
mod output;
mod queue;
mod reader;
mod wav;

pub use engine::{Engine, engines};
pub use reader::{Event, Reader};
