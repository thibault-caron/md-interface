# Run by calibre-debug: one text per line in, one WAV per line out. Calibre's
# internals, not a public API: an update may break this (then the next engine
# is used).
import os
import sys
import wave
from io import BytesIO

from calibre.utils.tts.piper import espeak_data_dir, piper, set_voice

voice = os.environ["MDI_VOICE"]
piper.initialize(espeak_data_dir())
set_voice(voice + ".json", voice, 0, 0.2)  # speed -1..1, pause between sentences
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
