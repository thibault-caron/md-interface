//! The programs that make a voice: which are installed, and running one.

use std::ffi::OsString;
use std::io::{BufReader, Error, Result, Write as _};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, ChildStdout, Command, Stdio};

use crate::queue::Queue;
use crate::wav::{self, Sound};

/// A program that reads text on its input and writes WAV on its output.
#[derive(Clone, Debug, PartialEq)]
pub struct Engine {
    name: String,
    program: OsString,
    args: Vec<OsString>,
    env: Option<(&'static str, PathBuf)>,
    /// Variables it does not get.
    without: &'static [&'static str],
    /// Goes on from one text to the next, one per line: its start is slow.
    /// Else it is run for each.
    stays: bool,
}

/// The engines to try, the best first. `tts`: `"auto"`, or a command of the
/// user's. `language`: that of the text (`fr`, `en-GB`...), if known.
/// `without`: the environment variables to take away from them.
pub fn engines(tts: &str, language: Option<&str>, without: &'static [&'static str]) -> Vec<Engine> {
    if tts != "auto" {
        return vec![Engine::command(tts, without)];
    }
    let language = language.map(|l| l.replace('-', "_"));
    let language = language.as_deref();
    let calibre = || {
        let program = in_path("calibre-debug")?;
        let voices = dirs::cache_dir()?.join("calibre").join("piper-voices");
        let chosen = dirs::config_dir()?.join("calibre").join("tts.json");
        let chosen = std::fs::read_to_string(chosen).unwrap_or_default();
        let voice = calibre_voice(&files(&voices), &chosen, language)?;
        Some(Engine {
            name: "Calibre".into(),
            program: program.into(),
            args: vec!["-c".into(), include_str!("calibre.py").into()],
            env: Some(("MDI_VOICE", voices.join(voice))),
            without,
            stays: true,
        })
    };
    let espeak = || {
        let mut args = vec!["--stdin".into(), "--stdout".into()];
        if let Some(language) = language {
            let primary = language.split('_').next().unwrap_or(language);
            args.extend(["-v".into(), primary.to_lowercase().into()]);
        }
        Some(Engine {
            name: "eSpeak NG".into(),
            program: in_path("espeak-ng")?.into(),
            args,
            env: None,
            without,
            stays: false,
        })
    };
    calibre().into_iter().chain(espeak()).collect()
}

impl Engine {
    /// A command line, run by the shell for each text.
    fn command(line: &str, without: &'static [&'static str]) -> Self {
        let (program, flag) = match cfg!(windows) {
            true => ("cmd", "/C"),
            false => ("sh", "-c"),
        };
        Self {
            name: line.into(),
            program: program.into(),
            args: vec![flag.into(), line.into()],
            env: None,
            without,
            stays: false,
        }
    }
}

fn in_path(program: &str) -> Option<PathBuf> {
    let name = format!("{program}{}", std::env::consts::EXE_SUFFIX);
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(&name))
        .find(|path| path.is_file())
}

fn files(dir: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let mut names: Vec<_> = entries
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    names.sort();
    names
}

/// The voice file (`fr_FR-siwis-medium.onnx`) for `language` (`fr`, `fr_FR`):
/// the one chosen in Calibre (`settings`, its `tts.json`) if it speaks it,
/// else the closest. `None`: no voice for it.
fn calibre_voice(files: &[String], settings: &str, language: Option<&str>) -> Option<String> {
    let settings: serde_json::Value = serde_json::from_str(settings).unwrap_or_default();
    // `en_US:hfc_female`
    let chosen = settings["engines"]["piper"]["voice"].as_str();
    let chosen = chosen.map(|voice| format!("{}-", voice.replace(':', "-")));
    let language = language.unwrap_or_default().to_lowercase();
    let primary = language.split('_').next().unwrap_or_default();
    let speaks = |file: &str| {
        let file = file.to_lowercase();
        primary.is_empty() || file.split('_').next() == Some(primary)
    };
    let score = |file: &str| {
        let region = file.to_lowercase().starts_with(&format!("{language}-"));
        let chosen = chosen.as_ref().is_some_and(|c| file.starts_with(c));
        (chosen, region)
    };
    files
        .iter()
        .filter(|f| f.ends_with(".onnx") && speaks(f))
        // The first of the best ones.
        .rev()
        .max_by_key(|f| score(f))
        .cloned()
}

/// An engine, with its process if one runs.
pub(crate) struct Voice {
    engine: Engine,
    pipes: Option<(ChildStdin, BufReader<ChildStdout>)>,
    /// It has made some sound.
    works: bool,
}

impl Voice {
    pub(crate) fn new(engine: Engine) -> Self {
        Self {
            engine,
            pipes: None,
            works: false,
        }
    }

    pub(crate) fn name(&self) -> &str {
        &self.engine.name
    }

    /// The sound of `text`. The process is given to `queue`, which ends it
    /// when the reading is stopped: this then fails.
    pub(crate) fn say(&mut self, text: &str, queue: &Queue) -> Result<Sound> {
        let said = self.try_say(text, queue).and_then(|sound| {
            // Later, only a text it can't say.
            self.works |= !sound.samples.is_empty();
            match self.works {
                true => Ok(sound),
                false => Err(Error::other("it made no sound")),
            }
        });
        if said.is_err() || !self.engine.stays {
            self.rest(queue);
        }
        said
    }

    fn try_say(&mut self, text: &str, queue: &Queue) -> Result<Sound> {
        if self.pipes.is_none() {
            self.pipes = Some(self.start(queue)?);
        }
        let Some((mut input, mut output)) = self.pipes.take() else {
            return Err(Error::other("not started"));
        };
        // One line: a line's end is a text's.
        let line = text.split_whitespace().collect::<Vec<_>>().join(" ") + "\n";
        input.write_all(line.as_bytes())?;
        input.flush()?;
        if self.engine.stays {
            let sound = wav::read(&mut output, true)?;
            self.pipes = Some((input, output));
            return Ok(sound);
        }
        drop(input);
        let sound = wav::read(&mut output, false)?;
        // To the end: it would fail if it could not write it all.
        std::io::copy(&mut output, &mut std::io::sink())?;
        match queue.wait_for_process()? {
            status if status.success() => Ok(sound),
            status => Err(Error::other(status.to_string())),
        }
    }

    fn start(&self, queue: &Queue) -> Result<(ChildStdin, BufReader<ChildStdout>)> {
        let mut command = Command::new(&self.engine.program);
        command
            .args(&self.engine.args)
            .envs(self.engine.env.clone())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        for var in self.engine.without {
            command.env_remove(var);
        }
        // To end it with all it starts: a shell's command may be several.
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        #[cfg(windows)]
        {
            // No console window.
            use std::os::windows::process::CommandExt as _;
            command.creation_flags(0x0800_0000);
        }
        let mut child = command.spawn()?;
        let pipes = child.stdin.take().zip(child.stdout.take());
        queue.set_process(Some(child));
        let (input, output) = pipes.ok_or_else(|| Error::other("no pipes"))?;
        Ok((input, BufReader::new(output)))
    }

    /// Ends the process; the next text starts another.
    pub(crate) fn rest(&mut self, queue: &Queue) {
        self.pipes = None;
        queue.set_process(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_a_voice() {
        let files = [
            "en_GB-alan-low.onnx",
            "en_US-amy-low.onnx",
            "en_US-hfc_female-medium.onnx",
            "en_US-hfc_female-medium.onnx.json",
            "fr_FR-siwis-medium.onnx",
        ]
        .map(String::from);
        let chosen = r#"{ "engines": { "piper": { "voice": "en_US:hfc_female" } } }"#;
        let pick = |settings: &str, language| calibre_voice(&files, settings, language);
        assert_eq!(pick(chosen, None).unwrap(), files[2]);
        assert_eq!(pick(chosen, Some("en")).unwrap(), files[2]);
        assert_eq!(pick(chosen, Some("fr")).unwrap(), files[4]);
        assert_eq!(pick("", Some("en_US")).unwrap(), files[1]);
        assert_eq!(pick("", None).unwrap(), files[0]);
        assert_eq!(pick(chosen, Some("de")), None);
    }

    #[test]
    fn a_command_of_the_user_is_the_only_one() {
        let engines = engines("say it", Some("fr"), &[]);
        assert_eq!(engines, [Engine::command("say it", &[])]);
    }
}
