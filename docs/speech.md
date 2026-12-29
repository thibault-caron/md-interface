# Speech: read aloud and dictation

Read aloud: first stage built 2026-12-29 ([below](#built)). Dictation: a
plan. Investigated 2026-12-27; order in [roadmap.md](roadmap.md),
step 10. Both optional, local only (no text or sound leaves the machine),
and free when unused: no model in our memory, nothing at startup.

## Choice: engines are separate programs

A speech model takes 100s of MB. In a child process that memory goes back
when it ends, a crash leaves the editor alive, our binary stays small, and
the user's installed programs are reused.

- New crate `crates/speech` (`mdi_speech`, no GPUI): finds engines, runs
  them, plays and records sound. Cargo feature `speech` of `app`.
- `main_area` depends on no engine: `app` passes it text to insert, and
  takes from it the text to read (as `panel_search` gets the open texts).
- Sound: `cpal` (Apache-2.0) for speakers and microphone, on Linux and
  Windows. A new dependency; on Linux it needs ALSA's headers to build.
- Settings: `"speech": { "tts": "auto", "language": "fr" }`, later `stt`;
  `tts`/`stt` also take a command, for any other engine
  (text on stdin -> WAV on stdout, and the reverse).

### Changing engine later

A better engine must not change the rest of the app. `mdi_speech` keeps one
small boundary: start, send sound (or text), receive text (or sound), stop.

- **By the user:** `tts`/`stt` take any command; a wrapper script adapts one
  that works differently. A new model for the same engine: only its file.
- **By us:** one more engine in `mdi_speech`, and what `"auto"` picks.
- **Word by word** (dictation): text received is marked final or may still
  change. Whisper only sends final text; an engine that corrects itself
  needs the other, and it is the one thing that would change the design.
- **Only a library:** in a small helper program of ours, never linked into
  `mdi` (memory, crashes, size).

No plugin system, and one engine at first besides the user's command.

## Read aloud (text to speech)

### Built

`cargo run -F speech` (not a default feature: ALSA's headers).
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

| Engine | For | Against |
|---|---|---|
| **whisper.cpp** (MIT), a program: `whisper-cli` or `whisper-server` | French and English in one model, runs on the GPU with Vulkan, silence detection built in | not installed here; whole phrases, not word by word |
| `sherpa-onnx` crate (Apache-2.0, 2.0.4) | word by word, also does text to speech; links statically | a large library in our build, which downloads it: only in a helper program of ours |
| Moonshine (already here: `~/.local/share/obsidian-local-stt/models`, from an Obsidian plugin) | small, streaming | English only; model without its program, so needs a runtime |

Choice: whisper.cpp first. Models: `base` 142 MB on disk, ~390 MB in
memory; `small` 466 MB, ~850 MB (start with this one for French);
`large-v3-turbo` quantized ~550 MB (from a third-party guide), best in
French, to try on the GPU. Not timed here yet.

1. A key starts and stops recording (16 kHz mono, what Whisper takes);
   a clear red mark in the status bar while the microphone is on.
2. At each silence the phrase goes to `whisper-server`, on `127.0.0.1`
   only (`POST /inference`; language set at its start with `-l`). It is
   started on first use and stopped after a few minutes without use.
3. The text goes in at the cursor as one `Transaction` (one undo step per
   phrase), or to the terminal when it has the keyboard: dictating to an
   AI agent. Never presses Enter there.
4. Later: spoken commands ("new line", "heading two").

## To check when building

- Speed of `small` and `large-v3-turbo` on this machine (i5-11400H, RTX
  3050), CPU and Vulkan, before choosing the default.
- Exact options of `piper` and `whisper-cli` (`--help`): not in their docs.
- Can `sherpa-onnx` read Piper voices as they are? If so one helper could
  replace both engines, for users with nothing installed.

Sources: [Piper](https://github.com/OHF-Voice/piper1-gpl),
[whisper.cpp](https://github.com/ggml-org/whisper.cpp),
[sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx),
[cpal](https://docs.rs/crate/cpal/latest).
