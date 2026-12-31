# Speech: read aloud and dictation

Read aloud ([below](#built)) and dictation ([below](#dictation-built)) built
2026-12-29. Investigated 2026-12-27; order in [roadmap.md](roadmap.md),
step 10. Both optional, local only (no text or sound leaves the machine),
and free when unused: no model in our memory, nothing at startup.

## Choice: engines are separate programs

A speech model takes 100s of MB. In a child process that memory goes back
when it ends, a crash leaves the editor alive, our binary stays small, and
the user's installed programs are reused.

- Crate `crates/speech` (`mdi_speech`, no GPUI): finds engines, runs them,
  plays and records sound. Cargo feature `speech` of `app`.
- `main_area` depends on no engine: `app` passes it text to insert, and
  takes from it the text to read (as `panel_search` gets the open texts).
- Sound: `cpal` (Apache-2.0) for speakers and microphone, on Linux and
  Windows; on Linux it needs ALSA's headers to build.
- Settings, in `"speech"`: `tts` is `"auto"` or a command (text on stdin ->
  WAV on stdout), `stt` a command (the reverse); `language`, `corrections`.

### Changing engine later

A better engine must not change the rest of the app. `mdi_speech` keeps one
small boundary: start, send sound (or text), receive text (or sound), stop.

- **By the user:** `tts`/`stt` take any command; a wrapper script adapts one
  that works differently. A new model for the same engine: only its file.
- **By us** (reading aloud): one more engine in `mdi_speech`, and what
  `"auto"` picks.
- **Word by word** (dictation): text received is marked final or may still
  change. Whisper and Parakeet only send final text; an engine that corrects itself
  needs the other, and it is the one thing that would change the design.
- **Only a library:** in a small helper program of ours, never linked into
  `mdi` (memory, crashes, size).

No plugin system, and one engine at first besides the user's command.

## Read aloud (text to speech)

### Built

`cargo run -F speech` (not a default feature: ALSA's headers); in the Linux
package, not the Windows one.
`Ctrl+Alt+R` reads, pauses, goes on; `Ctrl+Alt+Shift+R` stops;
`Ctrl+Alt+N` / `P`: next, previous paragraph (`Queue::go_to`).

- `mdi_markdown`'s `spoken.rs`: what is said of a parse, one text per block,
  and the front matter's `lang`.
- `main_area/src/spoken.rs`: from the selection, the cursor or the top; then
  where the block read is, which follows the edits. Both modes mark it
  (`MarkupColors::spoken`) and scroll to it, unless the user has scrolled
  away from the one before (`MarkdownView::follow_spoken`).
- `mdi_speech`: `engine.rs` finds and runs the engines (Calibre's Piper
  stays running, one text per line, through `calibre.py`; the others are run
  for each text), `reader.rs` is the thread that makes sound 10 s ahead,
  `queue.rs` what the sound card takes from it, `output.rs` the card.
- `app/src/speech.rs`: the keys, the status bar's buttons, the messages.

An engine that fails (an exit status other than 0 for one run per text, or no
sound at all at first): the next one goes on from the same text (told only on
stderr); after the last one, what is made is heard, then a message says why.
Its process, with all it started, ends when all is made, on stop, or after 30 s without
use. Checks with the real engines and sound card, not heard:
`cargo test -p mdi_speech -- --ignored --nocapture` (first sound: Calibre
0.41 s, eSpeak 0.02 s).

Not yet: the mark is on the block, not the sentence; no speed setting of ours (Calibre's is followed);
`piper` alone is not looked for (its options to check; a command does it);
a very long paragraph is made whole before it is heard; only Markdown files;
not tried on Windows.

### Engines

Engines, the first one found:

| Engine | Found by | State on the user's machine |
|---|---|---|
| Piper (GPL-3.0) | not looked for yet | not installed |
| Calibre's own Piper | `calibre-debug` + a voice in `~/.cache/calibre/piper-voices/` | works, tested; one voice, **English** (`en_US-hfc_female-medium`, 61 MB) |
| `espeak-ng` | `PATH` | installed, French and English; robotic, instant |

The Obsidian plugin `read-aloud` works this way too (Piper through
`calibre-debug`; seen 2026-12-29): same voices, nothing more to find. A path
given in the settings comes before all of these.

Calibre has no command for this, but `calibre-debug script.py` runs a
script with its modules. Tested, 8 s of speech: 0.33 s to load, 0.32 s to
make it all, 372 MB in that process:

```python
import glob, os, sys
from calibre.utils.tts.piper import espeak_data_dir, piper, set_voice
piper.initialize(espeak_data_dir())
voice = glob.glob(os.path.expanduser("~/.cache/calibre/piper-voices/*.onnx"))[0]
set_voice(voice + ".json", voice, 0, 0.2)  # speed -1..1, pause between sentences
piper.start(sys.stdin.read())
while True:
    pcm, samples, rate, last = piper.next(True)  # 16-bit mono
    sys.stdout.buffer.write(pcm)
    if last:
        break
```

These are Calibre's internals, not a public API: an update may break them,
so on any failure say so and use the next engine. The voice chosen in
Calibre is in `~/.config/calibre/tts.json`. French voices (`fr_FR-siwis`,
`fr_FR-upmc`, `fr_FR-tom`...) are downloaded from Calibre's Read aloud
settings, or by hand from Piper's list.

The plan for the app (done, but for 3's sentences):

1. Text from the parsed blocks, not the source: no markup, link text
   without the URL, headings with a pause; code blocks, front matter and
   HTML skipped.
2. From the selection, else the cursor (Source) or the first block on
   screen (Visual). One block at a time, the next made ahead, so it stops
   at once and long files start fast.
3. The block being read is highlighted and kept in view (reuses "scroll to
   block"); per sentence later.
4. Voice by language: front matter `lang:`, else the setting. No detection
   at first.
5. Play/pause and stop: keys, and a status bar button shown while reading.
   The process ends after ~30 s without use.

## Dictation (speech to text)

### Dictation: built

`Ctrl+Alt+D` turns the microphone on or off (a red button in the status bar
while it is on). At each silence the phrase goes to the command of the
settings, and its text to the cursor, as one undo step; in Visual as what is
typed there (`visual_paste`: an empty line gets a paragraph of its own).
Started with the keyboard in a terminal, it writes there: on one line, no
control character, so nothing runs before `Enter`. Another file or terminal
shown, or this one locked, closed or hidden, turns it off; what was said is
still written in its place.

To set up (Arch; the packaged `parakeet-cli` crashes for now, see
[Engines](#engines-for-dictation)):

1. `sudo pacman -S whisper-cpp ggml-vulkan` (the second for the graphics card).
2. A model, one file, in `~/.local/share/speech-models`: Parakeet from
   <https://huggingface.co/ggml-org/parakeet-GGUF>, Whisper from
   <https://huggingface.co/ggerganov/whisper.cpp>.
3. In `~/.config/md-interface/settings.json`:

```json
"speech": {
  "stt": "parakeet-cli-official -np -m ~/.local/share/speech-models/ggml-parakeet-tdt-0.6b-v3-q8_0.bin -f - 2>/dev/null",
  "corrections": { "cloud code": "Claude Code" }
}
```

`stt`: a command run by the shell for each phrase, WAV on its input (16 kHz,
one channel), text on its output. No default: none is installed with a
model. `corrections`: whole words, in any case. With Whisper instead:
`whisper-cli -np -nt -dev 1 -l fr -m .../ggml-small.bin -f -` (`-dev`: the
graphics card, 0 is the Intel one here).

- `crates/speech`: `microphone.rs` (`cpal`), `phrases.rs` cuts at silences of
  0.8 s (speech is 8 dB over the softest moment of the last 3 s; at most
  25 s), `listener.rs` one thread that hears, one that has phrases written,
  `process.rs` the running program, shared with reading aloud.
- `main_area/src/dictated.rs`: where the text goes, the spaces around it.
- `panel_terminal`: `TerminalPanel::put_phrase`.
- `app/src/dictation.rs`: the button, the messages; `workspace.rs` gives it
  the place to write in (`dictation_target`).

The sound is never written to disk. Checks with a real engine or the
microphone: `a_real_one` (`MDI_STT`, `MDI_WAV`) and `the_microphone`, with
`cargo test -p mdi_speech -- --ignored --nocapture`.

Not yet: of the files, only Markdown ones, no choice of microphone, two windows can both listen, reading aloud
is heard if it goes on; a phrase that arrives once another file is shown can
join the paragraph below; not tried on Windows.

### Engines for dictation

Measured 2026-12-29 (i5-11400H, RTX 3050), whisper.cpp 1.9.5, program start
and model load included, but for the last two rows:

| Engine | 4 s phrase | 20 s | Memory |
|---|---|---|---|
| **Parakeet v3** q8 (669 MB), CPU | 0.6 s | 1.9 s | 787 MB, for the phrase |
| Whisper `large-v3-turbo` q5 (574 MB), NVIDIA | 1.1 s | 1.5-1.8 s | ~240 MB + 900 on the card |
| Whisper `small` (488 MB), NVIDIA | 0.9 s | 1.1-1.5 s | ~230 MB + 840 on the card |
| Whisper `large-v3-turbo` q5, CPU | - | 12.6 s | 910 MB |
| `whisper-server`, turbo, NVIDIA | 0.6 s | 0.6 s | 332 MB + 900, kept |
| `whisper-server`, `small`, NVIDIA | 0.2 s | 0.3 s | 294 MB + 800, kept |

Choice: Parakeet. On two French recordings it was as good as turbo and better
than `small`; it wrote nothing for a recording of noise, where Whisper made
up sentences; no graphics card, nothing kept between phrases. Names are its
weak point (it takes no hint, Whisper has `--prompt`): `corrections`.

The packaged `parakeet-cli` (whisper-cpp 1.9.5-2.1 with ggml 1.3.0) crashes
on every file; one built from the v1.9.5 source, with its own ggml, works:
`~/.local/bin/parakeet-cli-official`. To try again after updates.

`whisper-server` has no Parakeet; not needed while a run per phrase is fast.
Word by word (Moonshine, `sherpa-onnx`) would need text that still changes.

## To check when building

- Exact options of `piper` (`--help`): not in its docs.
- Can `sherpa-onnx` read Piper voices as they are? If so one helper could
  replace both engines, for users with nothing installed.

Sources: [Piper](https://github.com/OHF-Voice/piper1-gpl),
[whisper.cpp](https://github.com/ggml-org/whisper.cpp),
[sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx),
[cpal](https://docs.rs/crate/cpal/latest).
