//! One dictation: a thread cuts what the microphone hears into phrases,
//! another has an engine write each one.

use std::io::{Read as _, Write as _};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::engine::Engine;
use crate::microphone::{self, Heard};
use crate::phrases::Phrases;
use crate::process::Process;
use crate::wav::{self, Sound};

/// What happens in a dictation. Told from other threads.
#[derive(Clone, Debug, PartialEq)]
pub enum Dictated {
    /// The microphone is on.
    Listening,
    /// What a phrase says.
    Text(String),
    /// All was written, after [`Listener::finish`].
    Done,
    /// It ends here: no microphone, or the engine failed.
    Failed(String),
}

#[derive(Default)]
struct Shared {
    finished: AtomicBool,
    /// Why the microphone stopped.
    failed: Mutex<Option<String>>,
    process: Process,
}

/// The microphone, on until [`Self::finish`]. Dropped, all stops at once.
pub struct Listener(Arc<Shared>);

impl Listener {
    /// `engine`: reads a WAV on its input, writes what it says on its output.
    /// Run for each phrase.
    pub fn start(engine: Engine, tell: impl Fn(Dictated) + Send + Sync + 'static) -> Self {
        Self::start_on(microphone::open, engine, tell)
    }

    fn start_on<S>(
        open: impl FnOnce() -> Result<(S, u32, Receiver<Heard>), String> + Send + 'static,
        engine: Engine,
        tell: impl Fn(Dictated) + Send + Sync + 'static,
    ) -> Self {
        let shared = Arc::new(Shared::default());
        let listener = Self(shared.clone());
        let tell = Arc::new(tell);
        let (say, said) = channel();
        let (heard, hears) = (tell.clone(), shared.clone());
        std::thread::spawn(move || {
            // Told once what was said before is written: `say` is dropped
            // after this.
            if let Err(why) = listen(open, &hears, &say, &*heard) {
                *hears.failed.lock().unwrap() = Some(why);
            }
            drop(say);
        });
        std::thread::spawn(move || {
            for phrase in said {
                let text = write(&engine, &phrase, &shared.process);
                if shared.process.is_stopped() {
                    return;
                }
                match text {
                    Ok(text) if text.is_empty() => {}
                    Ok(text) => tell(Dictated::Text(text)),
                    Err(err) => {
                        shared.finished.store(true, Ordering::Relaxed);
                        return tell(Dictated::Failed(err.to_string()));
                    }
                }
            }
            if !shared.process.is_stopped() {
                let failed = shared.failed.lock().unwrap().take();
                tell(failed.map_or(Dictated::Done, Dictated::Failed));
            }
        });
        listener
    }

    /// Hears nothing: for the tests of a host.
    pub fn deaf() -> Self {
        Self(Default::default())
    }

    /// Turns the microphone off; what was said is still written.
    pub fn finish(&self) {
        self.0.finished.store(true, Ordering::Relaxed);
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.finish();
        self.0.process.stop();
    }
}

fn listen<S>(
    open: impl FnOnce() -> Result<(S, u32, Receiver<Heard>), String>,
    shared: &Shared,
    say: &std::sync::mpsc::Sender<Sound>,
    tell: &dyn Fn(Dictated),
) -> Result<(), String> {
    let (stream, rate, sound) = open()?;
    let mut phrases = Phrases::new(rate);
    tell(Dictated::Listening);
    let mut result = Ok(());
    while !shared.finished.load(Ordering::Relaxed) {
        match sound.recv_timeout(Duration::from_millis(50)) {
            Ok(Ok(part)) => phrases.push(&part).into_iter().for_each(|phrase| {
                say.send(phrase).ok();
            }),
            Ok(Err(why)) => {
                result = Err(why);
                break;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    drop(stream);
    let rest: Vec<f32> = sound.try_iter().flatten().flatten().collect();
    let last = phrases.push(&rest).into_iter().chain(phrases.end());
    last.for_each(|phrase| {
        say.send(phrase).ok();
    });
    result
}

/// What `phrase` says, on one line.
fn write(engine: &Engine, phrase: &Sound, process: &Process) -> std::io::Result<String> {
    let (mut input, mut output) = process.start(&mut engine.run())?;
    let sent = input.write_all(&wav::write(phrase.rate, 1, &phrase.samples));
    drop(input);
    let mut text = Vec::new();
    output.read_to_end(&mut text)?;
    // Why it failed, rather than that it took no more sound.
    process.wait()?;
    sent?;
    let text = String::from_utf8_lossy(&text);
    Ok(text.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// `text` with each of `corrections` made: whole words, in any case.
pub fn corrected(text: &str, corrections: &[(String, String)]) -> String {
    let mut out = String::new();
    let mut rest = text;
    let mut after_word = false;
    while let Some(first) = rest.chars().next() {
        let found = corrections.iter().filter(|_| !after_word);
        let found = found.filter_map(|(from, to)| Some((starts_with(rest, from)?, to)));
        // The longest one.
        let (len, to) = match found.max_by_key(|(len, _)| *len) {
            Some((len, to)) => (len, to.as_str()),
            None => (first.len_utf8(), &rest[..first.len_utf8()]),
        };
        out.push_str(to);
        after_word = rest[..len].ends_with(char::is_alphanumeric);
        rest = &rest[len..];
    }
    out
}

/// The length of `words` at the start of `text`, if they are there.
fn starts_with(text: &str, words: &str) -> Option<usize> {
    let mut chars = text.char_indices();
    for wanted in words.chars() {
        let (_, found) = chars.next()?;
        if !found.to_lowercase().eq(wanted.to_lowercase()) {
            return None;
        }
    }
    let len = chars.next().map_or(text.len(), |(at, _)| at);
    let ends = !text[len..].starts_with(char::is_alphanumeric);
    (len > 0 && ends).then_some(len)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corrects_whole_words() {
        let words = [
            ("cloud code", "Claude Code"),
            ("cloud", "nuage"),
            ("é", "e"),
        ];
        let words = words.map(|(a, b)| (a.to_string(), b.to_string()));
        let text = "Le Cloud Code, un cloud, des clouds, déclouds été É";
        let fixed = "Le Claude Code, un nuage, des clouds, déclouds été e";
        assert_eq!(corrected(text, &words), fixed);
        assert_eq!(corrected("a", &[(String::new(), "b".into())]), "a");
    }

    #[cfg(unix)]
    mod dictation {
        use super::super::*;
        use std::time::Instant;

        /// Says something `times`, with silences, then is quiet.
        fn start(times: usize, command: &str) -> (Listener, Receiver<Dictated>) {
            let open = move || {
                let (sound, heard) = channel();
                for _ in 0..times {
                    sound.send(Ok(vec![0.01; 16_000])).unwrap();
                    sound.send(Ok(vec![0.5; 16_000])).unwrap();
                }
                sound.send(Ok(vec![0.01; 16_000])).unwrap();
                Ok((sound, 16_000, heard))
            };
            let (tx, rx) = channel();
            let engine = Engine::command(command, &[]);
            let listener = Listener::start_on(open, engine, move |e| drop(tx.send(e)));
            (listener, rx)
        }

        fn next(events: &Receiver<Dictated>) -> Dictated {
            events.recv_timeout(Duration::from_secs(10)).unwrap()
        }

        #[test]
        fn writes_each_phrase() {
            let command = "test $(wc -c) -gt 32000 && printf ' two\\nwords '";
            let (listener, events) = start(2, command);
            assert_eq!(next(&events), Dictated::Listening);
            assert_eq!(next(&events), Dictated::Text("two words".into()));
            assert_eq!(next(&events), Dictated::Text("two words".into()));
            listener.finish();
            assert_eq!(next(&events), Dictated::Done);
        }

        #[test]
        fn says_why_it_failed() {
            let (_listener, events) = start(1, "exit 3");
            assert_eq!(next(&events), Dictated::Listening);
            assert!(matches!(next(&events), Dictated::Failed(why) if why.contains('3')));
            let none = || Err::<((), u32, Receiver<Heard>), _>("no microphone".to_string());
            let (tx, rx) = channel();
            let engine = Engine::command("cat", &[]);
            let _listener = Listener::start_on(none, engine, move |e| drop(tx.send(e)));
            assert_eq!(next(&rx), Dictated::Failed("no microphone".into()));
        }

        /// What was said before is written first.
        #[test]
        fn the_microphone_fails() {
            let open = || {
                let (sound, heard) = channel();
                sound.send(Ok(vec![0.01; 16_000])).unwrap();
                sound.send(Ok(vec![0.5; 16_000])).unwrap();
                sound.send(Err("unplugged".to_string())).unwrap();
                Ok(((), 16_000, heard))
            };
            let (tx, events) = channel();
            let engine = Engine::command("cat > /dev/null; echo said", &[]);
            let _listener = Listener::start_on(open, engine, move |e| drop(tx.send(e)));
            assert_eq!(next(&events), Dictated::Listening);
            assert_eq!(next(&events), Dictated::Text("said".into()));
            assert_eq!(next(&events), Dictated::Failed("unplugged".into()));
        }

        #[test]
        fn dropped_it_stops_at_once() {
            let (listener, events) = start(1, "cat > /dev/null; sleep 60; echo late");
            assert_eq!(next(&events), Dictated::Listening);
            std::thread::sleep(Duration::from_millis(200));
            let start = Instant::now();
            drop(listener);
            let ended = events.recv_timeout(Duration::from_secs(10));
            assert!(ended.is_err() && start.elapsed() < Duration::from_secs(5));
        }

        /// `MDI_STT` (a command) on `MDI_WAV` (16-bit), as if it was heard:
        /// `cargo test -p mdi_speech -- --ignored --nocapture a_real`.
        #[test]
        #[ignore = "needs an engine and a recording"]
        fn a_real_one() {
            let (Ok(command), Ok(file)) = (std::env::var("MDI_STT"), std::env::var("MDI_WAV"))
            else {
                return;
            };
            let mut file = std::fs::File::open(file).unwrap();
            let sound = wav::read(&mut file, false).unwrap();
            let open = move || {
                let (tx, heard) = channel();
                let part = sound.samples.iter().map(|v| f32::from(*v) / 32768.0);
                tx.send(Ok(part.collect())).unwrap();
                Ok(((), sound.rate, heard))
            };
            let (tx, rx) = channel();
            let engine = Engine::command(&command, &[]);
            let start = Instant::now();
            let _listener = Listener::start_on(open, engine, move |e| drop(tx.send(e)));
            loop {
                let event = rx.recv_timeout(Duration::from_secs(60)).unwrap();
                println!("{:.1} s: {event:?}", start.elapsed().as_secs_f32());
                if matches!(event, Dictated::Done | Dictated::Failed(_)) {
                    break;
                }
            }
        }

        /// Half a second of the microphone, not kept.
        #[test]
        #[ignore = "uses the microphone"]
        fn the_microphone() {
            let (_stream, rate, heard) = microphone::open().unwrap();
            let start = Instant::now();
            let mut count = 0;
            while start.elapsed() < Duration::from_millis(500) {
                count += heard
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap()
                    .unwrap()
                    .len();
            }
            println!("{count} samples at {rate}");
            assert!(count > 1000);
        }
    }
}
