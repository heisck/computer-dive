#!/usr/bin/env python3
"""Speaks tests/talk.json for `tests/noise.py --audio`: the user close to the microphone, everyone else in other voices and 8 dB quieter.
    /tmp/tts/bin/python voice/tests/make_talk.py ROOM.wav     (the same Python as make_clips.py)
ROOM.wav is a recording of a room without clear words, e.g. PCAFETER from DEMAND (zenodo.org/records/1227121, CC BY 4.0). Written to ~/.cache/computer-dive/talk/."""
import json
import sys
import wave
from pathlib import Path

import numpy as np
from make_clips import SR, VOICE, speak
from piper import PiperVoice

OUT = Path.home() / ".cache/computer-dive/talk"
USER, OTHERS = 3, [14, 92, 200, 411, 650]
LEVEL = {"user": 0.08, "others": 0.032, "room": 0.008}  # loudness (RMS)


def save(name, audio, level):
    audio = np.clip(audio * level / np.sqrt(np.mean(audio**2)), -1, 1)
    with wave.open(str(OUT / f"{name}.wav"), "wb") as w:
        w.setparams((1, 2, SR, 0, "NONE", ""))
        w.writeframes((audio * 32767).astype(np.int16).tobytes())


OUT.mkdir(parents=True, exist_ok=True)
with wave.open(sys.argv[1]) as w:
    rate, channels = w.getframerate(), w.getnchannels()
    room = np.frombuffer(w.readframes(rate * 60), np.int16).reshape(-1, channels)[:, 0].astype(np.float32)
assert rate == SR, f"{sys.argv[1]} is at {rate} Hz; it must be {SR}"
save("noise", room, LEVEL["room"])
voice = PiperVoice.load(str(VOICE))
for kind, lines in json.loads((Path(__file__).resolve().parents[2] / "tests/talk.json").read_text()).items():
    for i, (name, text) in enumerate(lines.items() if kind == "user" else enumerate(lines)):
        mine = kind == "user"
        save(name if mine else f"{kind}-{name}", speak(voice, USER if mine else OTHERS[i % len(OTHERS)], text + "."), LEVEL["user" if mine else "others"])
print(len(list(OUT.glob("*.wav"))), "clips in", OUT)
