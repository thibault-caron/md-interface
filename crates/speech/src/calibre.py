# Run by calibre-debug: one text per line in, one WAV per line out. Calibre's
# internals, not a public API: an update may break this (then the next engine
# is used).
import json
import os
import sys
import wave
from io import BytesIO

from calibre.constants import config_dir
from calibre.utils.tts.piper import espeak_data_dir, piper, set_voice

voice = os.environ["MDI_VOICE"]
piper.initialize(espeak_data_dir())
# As set in Calibre: the speed (-1..1), the pause between sentences in seconds.
try:
    with open(os.path.join(config_dir, "tts.json"), encoding="utf-8") as f:
        chosen = json.load(f)["engines"]["piper"]
except (OSError, ValueError, KeyError):
    chosen = {"sentence_delay": 0.2}
rate, delay = chosen.get("rate", 0), chosen.get("sentence_delay", 0)
set_voice(voice + ".json", voice, rate, delay)
for line in sys.stdin.buffer:
    piper.start(line.decode("utf-8"))
    sound = BytesIO()
    with wave.open(sound, "wb") as out:
        out.setnchannels(1)
        out.setsampwidth(2)
        last = False
        while not last:
            pcm, _, rate, last = piper.next(True)
            out.setframerate(rate)
            out.writeframesraw(pcm)
    sys.stdout.buffer.write(sound.getvalue())
    sys.stdout.buffer.flush()
