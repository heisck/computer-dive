#!/usr/bin/env python3
"""Makes the interface sounds in ui/sounds/: soft drops of liquid and glass, all under half a second and quiet."""
import math, os, struct, wave

RATE = 48000
OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "ui", "sounds")


def drop(at, low, high, length, gain, glass=0.0):
    """A drop falling into water: a tone that slides up as the bubble closes; `glass` adds a small ring on top."""
    def sound(t):
        t -= at
        if t < 0 or t > length:
            return 0.0
        k = 26 / length * 0.25
        turns = high * t + (low - high) * (1 - math.exp(-k * t)) / k
        body = math.sin(2 * math.pi * turns) + 0.18 * math.sin(4 * math.pi * turns) * math.exp(-t * 40)
        ring = glass * math.sin(2 * math.pi * high * 2.76 * t) * math.exp(-t * 22)
        return gain * min(1.0, t / 0.004) * math.exp(-t * 5.5 / length) * (body + ring) * min(1.0, (length - t) / 0.01)
    return sound


SOUNDS = {
    "open": [drop(0, 330, 523, .26, .5), drop(.085, 494, 784, .36, .5, .25)],
    "close": [drop(0, 784, 523, .24, .45), drop(.08, 494, 311, .32, .45)],
    "take": [drop(0, 480, 880, .16, .42, .12)],
    "done": [drop(0, 587, 659, .20, .38, .15), drop(.075, 784, 988, .34, .38, .25)],
    "ask": [drop(0, 523, 587, .18, .42), drop(.13, 698, 880, .34, .42, .2)],
    "stop": [drop(0, 440, 262, .18, .5)],
    "on": [drop(0, 392, 587, .15, .4)],
    "off": [drop(0, 587, 370, .15, .4)],
}
os.makedirs(OUT, exist_ok=True)
for name, parts in SOUNDS.items():
    with wave.open(os.path.join(OUT, name + ".wav"), "wb") as f:
        f.setparams((1, 2, RATE, 0, "NONE", ""))
        f.writeframes(b"".join(struct.pack("<h", int(32767 * 0.32 * math.tanh(sum(p(i / RATE) for p in parts)))) for i in range(int(RATE * .47))))
