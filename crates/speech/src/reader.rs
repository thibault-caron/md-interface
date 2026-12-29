//! One reading: a thread makes the sounds a little ahead, the sound card
//! takes them.

use std::sync::Arc;

use crate::engine::{Engine, Voice};
use crate::output;
use crate::queue::Queue;

/// What happens in a reading. Told from other threads.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The text of this index starts.
    Reading(usize),
    /// All was read.
    Done,
    /// It ends here: no engine works, or no sound output.
    Failed(String),
}

pub(crate) type Tell = Arc<dyn Fn(Event) + Send + Sync>;

/// Texts being read aloud; dropped, it stops at once.
pub struct Reader(Arc<Queue>);

impl Reader {
    /// Reads `texts` one after the other from index `first` on, with the
    /// first of `engines` that works.
    pub fn start(
        engines: Vec<Engine>,
        texts: Vec<String>,
        first: usize,
        tell: impl Fn(Event) + Send + Sync + 'static,
    ) -> Self {
        Self::start_on(output::open, engines, texts, first, Arc::new(tell))
    }

    fn start_on<O: 'static>(
        open: fn(&Arc<Queue>, &Tell) -> Result<O, String>,
        engines: Vec<Engine>,
        texts: Vec<String>,
        first: usize,
        tell: Tell,
    ) -> Self {
        let queue = Arc::new(Queue::default());
        let reader = Self(queue.clone());
        std::thread::spawn(move || {
            if let Err(why) = read(open, engines, &texts, first, &queue, &tell)
                && !queue.is_stopped()
            {
                tell(Event::Failed(why));
            }
            // Its process, if one is left.
            queue.set_process(None);
        });
        reader
    }

    /// Goes to the text of index `ix`; still paused if it is.
    /// [`Event::Reading`] tells when it starts.
    pub fn go_to(&self, ix: usize) {
        self.0.go_to(ix);
    }

    pub fn pause(&self, paused: bool) {
        self.0.pause(paused);
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.0.stop();
    }
}

fn read<O>(
    open: fn(&Arc<Queue>, &Tell) -> Result<O, String>,
    engines: Vec<Engine>,
    texts: &[String],
    first: usize,
    queue: &Arc<Queue>,
    tell: &Tell,
) -> Result<(), String> {
    let mut voices = engines.into_iter().map(Voice::new);
    let mut voice = voices.next().ok_or("no voice found")?;
    // Opened with the first sound, held until the end.
    let mut output = None;
    let mut ix = first;
    'texts: loop {
        let ready = match ix < texts.len() {
            true => queue.wait_for_room(|| voice.rest(queue)),
            false => {
                voice.rest(queue);
                queue.wait_for_end()
            }
        };
        if !ready {
            return Ok(());
        }
        ix = queue.take_jump().unwrap_or(ix);
        let Some(text) = texts.get(ix) else {
            tell(Event::Done);
            return Ok(());
        };
        let sound = loop {
            match voice.say(text, queue) {
                Ok(sound) => break sound,
                Err(_) if queue.is_stopped() => return Ok(()),
                Err(err) => {
                    let why = format!("{}: {err}", voice.name());
                    eprintln!("reading aloud: {why}");
                    if let Some(next) = voices.next() {
                        voice = next;
                        continue;
                    }
                    // What is made already is heard first.
                    if !queue.wait_for_end() {
                        return Ok(());
                    }
                    ix = queue.take_jump().ok_or(why)?;
                    continue 'texts;
                }
            }
        };
        if output.is_none() {
            output = Some(open(queue, tell)?);
        }
        queue.push(ix, sound);
        ix += 1;
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::sync::mpsc::{Receiver, channel};
    use std::time::{Duration, Instant};

    /// A card that plays as fast as it can.
    fn fast(queue: &Arc<Queue>, tell: &Tell) -> Result<(), String> {
        let (queue, tell) = (queue.clone(), tell.clone());
        std::thread::spawn(move || {
            while !queue.is_stopped() {
                queue.fill(&mut [0.0; 512], 1, 100, |v| v, &*tell);
                std::thread::sleep(Duration::from_millis(1));
            }
        });
        Ok(())
    }

    fn start(commands: &[&str], texts: &[&str]) -> (Reader, Receiver<Event>) {
        let engines = commands.iter().flat_map(|c| crate::engines(c, None, &[]));
        let texts = texts.iter().map(|t| t.to_string()).collect();
        let (tx, rx) = channel();
        let tell = move |event| drop(tx.send(event));
        let reader = Reader::start_on(fast, engines.collect(), texts, 0, Arc::new(tell));
        (reader, rx)
    }

    fn next(events: &Receiver<Event>) -> Event {
        events.recv_timeout(Duration::from_secs(10)).unwrap()
    }

    /// A command that says the same sound for any text.
    fn wav_command(name: &str, samples: usize) -> (std::path::PathBuf, String) {
        let file = std::env::temp_dir().join(format!("mdi-{name}-{}.wav", std::process::id()));
        std::fs::write(&file, crate::wav::write(100, 1, &vec![1; samples])).unwrap();
        let command = format!("cat > /dev/null; cat '{}'", file.display());
        (file, command)
    }

    #[test]
    fn reads_each_text_with_the_engine_that_works() {
        let (file, command) = wav_command("reads", 50);
        let (_reader, events) = start(&["exit 1", &command], &["a", "b"]);
        assert_eq!(next(&events), Event::Reading(0));
        assert_eq!(next(&events), Event::Reading(1));
        assert_eq!(next(&events), Event::Done);
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn goes_back() {
        // Long enough to go back before the end: 0.1 s with this card.
        let (file, command) = wav_command("back", 60_000);
        let (reader, events) = start(&[&command], &["a", "b"]);
        assert_eq!(next(&events), Event::Reading(0));
        assert_eq!(next(&events), Event::Reading(1));
        // Its sound is played already.
        reader.go_to(0);
        assert_eq!(next(&events), Event::Reading(0));
        assert_eq!(next(&events), Event::Reading(1));
        assert_eq!(next(&events), Event::Done);
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn says_why_none_works() {
        let (_reader, events) = start(&["exit 1"], &["a"]);
        assert!(matches!(next(&events), Event::Failed(why) if why.starts_with("exit 1: ")));
        let (_reader, events) = start(&[], &["a"]);
        assert_eq!(next(&events), Event::Failed("no voice found".into()));
    }

    /// It breaks after the start of its sound, or makes none.
    #[test]
    fn a_broken_sound_is_a_failure() {
        let (file, command) = wav_command("broken", 50);
        let (none, no_sound) = wav_command("none", 0);
        for bad in [format!("{command}; exit 3"), no_sound] {
            let (_reader, events) = start(&[&bad, &command], &["a"]);
            assert_eq!(next(&events), Event::Reading(0), "{bad}");
            assert_eq!(next(&events), Event::Done, "the one after it: {bad}");
            let (_reader, events) = start(&[&bad], &["a"]);
            assert!(matches!(next(&events), Event::Failed(_)), "{bad}");
        }
        std::fs::remove_file(file).unwrap();
        std::fs::remove_file(none).unwrap();
    }

    #[test]
    fn what_is_made_is_heard_before_a_failure() {
        let (file, _) = wav_command("before", 50);
        // Only "a" and "b".
        let command = format!("grep -q '[ab]' && cat '{}'", file.display());
        let (_reader, events) = start(&[&command], &["a", "b", "c"]);
        assert_eq!(next(&events), Event::Reading(0));
        assert_eq!(next(&events), Event::Reading(1));
        assert!(matches!(next(&events), Event::Failed(_)));
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn does_not_get_the_variables_taken_away() {
        let (file, command) = wav_command("env", 50);
        let command = format!("test -z \"$HOME\" && {{ {command}; }}");
        assert!(std::env::var_os("HOME").is_some());
        let said = |without| {
            let mut voice = Voice::new(crate::engines(&command, None, without).remove(0));
            voice.say("a", &Queue::default()).is_ok()
        };
        assert!(said(&["HOME"]) && !said(&[]));
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn stops_an_engine_that_is_working() {
        for command in ["exec sleep 60", "cat | (sleep 60; echo) | cat"] {
            let (reader, events) = start(&[command], &["a"]);
            std::thread::sleep(Duration::from_millis(200));
            let start = Instant::now();
            drop(reader);
            // The thread ends, and `tell` with it.
            let ended = events.recv_timeout(Duration::from_secs(10));
            assert!(ended.is_err() && start.elapsed() < Duration::from_secs(5));
        }
    }

    /// Needs Calibre with a voice, or eSpeak NG: `cargo test -p mdi_speech
    /// -- --ignored --nocapture`. Not heard.
    #[test]
    #[ignore = "uses the programs of this machine"]
    fn the_engines_installed() {
        for engine in crate::engines("auto", None, &[]) {
            let name = Voice::new(engine.clone()).name().to_string();
            let texts = ["Hello.", "", "Two; it's \"é\".\nThree."].map(String::from);
            let (tx, rx) = channel();
            let tell: Tell = Arc::new(move |event| drop(tx.send(event)));
            let start = Instant::now();
            let _reader = Reader::start_on(fast, vec![engine], texts.into(), 0, tell);
            assert_eq!(next(&rx), Event::Reading(0), "{name}");
            println!("{name}: first sound after {:?}", start.elapsed());
            assert_eq!(next(&rx), Event::Reading(1), "{name}");
            assert_eq!(next(&rx), Event::Reading(2), "{name}");
            assert_eq!(next(&rx), Event::Done, "{name}");
        }
    }

    /// Half a second of silence.
    #[test]
    #[ignore = "uses the sound card"]
    fn the_sound_card() {
        let queue = Arc::new(Queue::default());
        let (tx, rx) = channel();
        let tell: Tell = Arc::new(move |event| drop(tx.send(event)));
        let _output = output::open(&queue, &tell).unwrap();
        let samples = vec![0; 2205];
        let rate = 22050;
        queue.push(0, crate::wav::Sound { rate, samples });
        let start = Instant::now();
        assert!(queue.wait_for_end());
        println!("played in {:?}", start.elapsed());
        assert_eq!(next(&rx), Event::Reading(0));
    }
}
