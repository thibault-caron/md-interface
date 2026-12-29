//! The sounds made and not played yet, between the thread that makes them
//! and the one of the sound card.

use std::collections::VecDeque;
use std::io::{ErrorKind, Result};
use std::process::{Child, ExitStatus};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use crate::Event;
use crate::wav::Sound;

/// Sound made ahead: enough for a slow engine to start again.
const AHEAD: f64 = 10.0;
/// Between two texts, and after the last one, which the sound card has not
/// played yet when it takes it.
const PAUSE: f64 = 0.4;
/// An engine with nothing to do for this long is ended.
const IDLE: Duration = Duration::from_secs(30);

#[derive(Default)]
struct State {
    /// With the index of their text. The first one is playing.
    sounds: VecDeque<(usize, Sound)>,
    /// Where in the first one, in samples.
    at: f64,
    /// The text last told of.
    told: Option<usize>,
    /// The text to make next, not the one after the last made.
    jump: Option<usize>,
    paused: bool,
    stopped: bool,
}

#[derive(Default)]
pub(crate) struct Queue {
    state: Mutex<State>,
    changed: Condvar,
    process: Mutex<Option<Child>>,
}

/// What a thread that panicked left is still good to stop.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Ends an engine's process with all it started, without waiting.
fn kill(process: &mut Child) {
    // SAFETY: no memory involved. It leads its group, and its number is still
    // its own: it was not waited for.
    #[cfg(unix)]
    unsafe {
        libc::kill(-(process.id() as i32), libc::SIGKILL);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        let mut command = std::process::Command::new("taskkill");
        command.args(["/T", "/F", "/PID", &process.id().to_string()]);
        // No console window.
        if command.creation_flags(0x0800_0000).spawn().is_err() {
            process.kill().ok();
        }
    }
}

impl Queue {
    pub(crate) fn pause(&self, paused: bool) {
        lock(&self.state).paused = paused;
    }

    /// Goes to text `ix`: at once if its sound is made, else it is made next.
    pub(crate) fn go_to(&self, ix: usize) {
        let mut state = lock(&self.state);
        match state.sounds.iter().position(|(text, _)| *text == ix) {
            Some(before) => _ = state.sounds.drain(..before),
            None => {
                state.sounds.clear();
                state.jump = Some(ix);
            }
        }
        state.at = 0.0;
        // Even the same text is told of again.
        state.told = None;
        self.changed.notify_all();
    }

    /// The text to go to, if one was asked for.
    pub(crate) fn take_jump(&self) -> Option<usize> {
        lock(&self.state).jump.take()
    }

    /// Ends the reading and the engine's process.
    pub(crate) fn stop(&self) {
        lock(&self.state).stopped = true;
        self.changed.notify_all();
        if let Some(process) = &mut *lock(&self.process) {
            kill(process);
        }
    }

    pub(crate) fn is_stopped(&self) -> bool {
        lock(&self.state).stopped
    }

    /// The engine's process, in place of the one before, which is ended.
    pub(crate) fn set_process(&self, process: Option<Child>) {
        let mut current = lock(&self.process);
        if let Some(mut old) = std::mem::replace(&mut *current, process) {
            kill(&mut old);
            old.wait().ok();
        }
        // Stopped while it started.
        if let Some(new) = &mut *current
            && self.is_stopped()
        {
            kill(new);
        }
    }

    /// Waits for the engine's process to end by itself, or by [`Self::stop`].
    pub(crate) fn wait_for_process(&self) -> Result<ExitStatus> {
        loop {
            let mut process = lock(&self.process);
            let running = process.as_mut().ok_or(ErrorKind::NotFound)?;
            if let Some(status) = running.try_wait()? {
                // Its number may be another's from now on.
                *process = None;
                return Ok(status);
            }
            drop(process);
            // Not long: its output has ended.
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Waits until more sound is needed; calls `idle` if that is long.
    /// False: stopped.
    pub(crate) fn wait_for_room(&self, mut idle: impl FnMut()) -> bool {
        let full = |s: &mut State| {
            let made: f64 = s.sounds.iter().map(|(_, sound)| sound.seconds()).sum();
            let rate = s.sounds.front().map_or(1, |(_, sound)| sound.rate.max(1));
            !s.stopped && s.jump.is_none() && made - s.at / f64::from(rate) > AHEAD
        };
        let state = lock(&self.state);
        let waited = self.changed.wait_timeout_while(state, IDLE, full);
        let (mut state, waited) = waited.unwrap_or_else(PoisonError::into_inner);
        if waited.timed_out() {
            drop(state);
            idle();
            state = lock(&self.state);
        }
        let waited = self.changed.wait_while(state, full);
        !waited.unwrap_or_else(PoisonError::into_inner).stopped
    }

    /// Not if another text was asked for meanwhile.
    pub(crate) fn push(&self, text: usize, mut sound: Sound) {
        let pause = (PAUSE * f64::from(sound.rate)) as usize;
        sound.samples.resize(sound.samples.len() + pause, 0);
        let mut state = lock(&self.state);
        // Asked for while it was made.
        state.jump.take_if(|to| *to == text);
        if state.jump.is_none() {
            state.sounds.push_back((text, sound));
        }
    }

    /// Waits until all is played, or another text asked for. False: stopped.
    pub(crate) fn wait_for_end(&self) -> bool {
        let state = lock(&self.state);
        let playing = |s: &mut State| !s.stopped && s.jump.is_none() && !s.sounds.is_empty();
        let waited = self.changed.wait_while(state, playing);
        !waited.unwrap_or_else(PoisonError::into_inner).stopped
    }

    /// The next sound for the card: `out`, `channels` samples for each of
    /// `rate` moments per second. Tells which text it comes to.
    pub(crate) fn fill<T: Copy>(
        &self,
        out: &mut [T],
        channels: usize,
        rate: u32,
        convert: impl Fn(f32) -> T,
        tell: &dyn Fn(Event),
    ) {
        let mut state = lock(&self.state);
        let state = &mut *state;
        for frame in out.chunks_mut(channels.max(1)) {
            let mut value = 0.0;
            while !state.paused && !state.stopped {
                let Some((text, sound)) = state.sounds.front() else {
                    break;
                };
                if state.told != Some(*text) {
                    state.told = Some(*text);
                    tell(Event::Reading(*text));
                }
                let ix = state.at as usize;
                let Some(&here) = sound.samples.get(ix) else {
                    state.sounds.pop_front();
                    state.at = 0.0;
                    continue;
                };
                // On the line between two samples.
                let next = sound.samples.get(ix + 1).copied().unwrap_or(here);
                let (here, next) = (f32::from(here), f32::from(next));
                value = (here + (next - here) * state.at.fract() as f32) / 32768.0;
                state.at += f64::from(sound.rate) / f64::from(rate.max(1));
                break;
            }
            frame.fill(convert(value));
        }
        // For more sound, or the end.
        self.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn plays_at_the_rate_of_the_card() {
        let queue = Queue::default();
        let told = RefCell::new(Vec::new());
        let tell = |event| told.borrow_mut().push(event);
        let fill = |frames: usize| {
            let mut out = vec![9.0; frames * 2];
            queue.fill(&mut out, 2, 20, |v| v * 32768.0, &tell);
            out
        };
        assert_eq!(fill(1), [0.0, 0.0], "nothing made yet");
        let samples = vec![10, 20];
        queue.push(3, Sound { rate: 10, samples });
        assert_eq!(fill(3), [10.0, 10.0, 15.0, 15.0, 20.0, 20.0]);
        queue.pause(true);
        assert_eq!(fill(1), [0.0, 0.0]);
        queue.pause(false);
        assert_eq!(fill(1)[0], 10.0, "on to the silence after");
        assert_eq!(*told.borrow(), [Event::Reading(3)]);
        fill(100);
        assert!(queue.wait_for_end());
    }

    #[test]
    fn goes_to_a_text() {
        let queue = Queue::default();
        let sound = |value| Sound {
            rate: 10,
            samples: vec![value],
        };
        let next = || {
            let mut out = [0.0];
            queue.fill(&mut out, 1, 10, |v| v * 32768.0, &|_| ());
            out[0]
        };
        for ix in 0..3 {
            queue.push(ix, sound(ix as i16 + 1));
        }
        assert_eq!(next(), 1.0);
        queue.go_to(2);
        assert_eq!((next(), queue.take_jump()), (3.0, None), "made already");
        queue.go_to(0);
        // Was being made.
        queue.push(3, sound(4));
        assert_eq!(next(), 0.0);
        // Was being made too, but asked for: kept.
        queue.push(0, sound(1));
        assert_eq!((next(), queue.take_jump()), (1.0, None));
    }
}
