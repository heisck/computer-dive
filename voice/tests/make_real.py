#!/usr/bin/env python3
"""Speaks what tests/real.py says to it, into ~/.cache/computer-dive/real/: the user at a normal distance, in a quiet room.
    /tmp/tts/bin/python voice/tests/make_real.py     (the same Python as make_clips.py)"""
import wave
from pathlib import Path

import numpy as np
from make_clips import SR, VOICE, speak
from piper import PiperVoice

OUT = Path.home() / ".cache/computer-dive/real"
SAY = {
    "board": "Draw a small chess board in the paint tab, with the pieces on it.",
    "alive": "See K, make the pieces look more alive.",
    "rule": "From now on, only listen to me when you hear your name, See K, because other people are talking here.",
    "bare": "Open the Wikipedia page about Kumasi.",
    "first": "See K, open the Wikipedia page about Kumasi.",
    "middle": "Now open, See K, the Wikipedia page about Tamale in Ghana.",
    "last": "Open the Wikipedia page about Takoradi, See K.",
    "everything": "See K, listen to everything again.",
    "quiet1": "Open the Wikipedia page about Lake Volta.",
    "quiet2": "Open the Wikipedia page about Cocoa bean.",
    "quiet3": "Open the Wikipedia page about the Gold Coast.",
}
OUT.mkdir(parents=True, exist_ok=True)
voice = PiperVoice.load(str(VOICE))
for name, text in SAY.items():
    audio = speak(voice, 3, text)
    audio = np.concatenate([np.zeros(SR // 5), np.clip(audio * 0.08 / np.sqrt(np.mean(audio**2)), -1, 1), np.zeros(SR // 5)])
    with wave.open(str(OUT / f"{name}.wav"), "wb") as w:
        w.setparams((1, 2, SR, 0, "NONE", ""))
        w.writeframes((audio * 32767).astype(np.int16).tobytes())
print(len(SAY), "clips in", OUT)
