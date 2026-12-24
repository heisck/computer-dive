"""Takes what the computer itself is playing out of the microphone, so the user can talk over a video.

An adaptive filter (partitioned-block frequency-domain Kalman) learns how the speakers sound at the microphone and
subtracts exactly that. It only ever subtracts: call-style echo cancellers also mute whatever is left, which chops up a
voice that speaks over the sound, and then the words are lost.
"""
from __future__ import annotations

import numpy as np

SR = 16000
STEP = 160                       # 10 ms
PARTS = 20                       # 200 ms of room and buffering
KEEP = 0.9995                    # how steady the room is taken to be
LEFTOVER = 10 ** (-13 / 10)      # quieter than this against the echo taken out: only what the filter could not match
HANG = 20                        # steps a voice is taken to go on for after it was last clearly there


class Echo:
    """`near` tells whether the last block held a sound of its own; `settled`, whether the speakers are known yet."""

    def __init__(self):
        bins = STEP + 1
        self._h = np.zeros((PARTS, bins), complex)
        self._spread = np.full((PARTS, bins), 0.1)   # more, and the first second comes out louder than it went in
        self._x = np.zeros((PARTS, bins), complex)
        self._last = np.zeros(2 * STEP)
        self._noise = np.zeros(bins)
        self._out = self._echo = self._in = self._played = 0.0
        self._hang = 0
        self._good = 0
        self.near = True
        self.settled = False

    def restart(self) -> None:
        """The two recordings line up differently from here on. What is known of the room stays a good first guess."""
        self._spread[:] = np.maximum(self._spread, 1.0)
        self._good, self.settled = 0, False

    def clean(self, mic: np.ndarray, played: np.ndarray) -> np.ndarray:
        """Both must be the same whole number of steps long."""
        return np.concatenate([self._step(mic[i:i + STEP], played[i:i + STEP]) for i in range(0, len(mic), STEP)])

    def _step(self, mic: np.ndarray, played: np.ndarray) -> np.ndarray:
        self._last = np.concatenate([self._last[STEP:], played])
        self._x = np.roll(self._x, 1, 0)
        self._x[0] = np.fft.rfft(self._last)
        echo = np.fft.irfft((self._h * self._x).sum(0))[STEP:]
        out = mic - echo
        self._played = 0.9 * self._played + 0.1 * float(np.mean(played * played))
        if self._played < 1e-8:                      # nothing to learn from, nothing to take out
            self.near, self._hang = True, 0
            return out.astype(np.float32)

        spec = np.fft.rfft(np.concatenate([np.zeros(STEP), out]))
        self._noise = 0.8 * self._noise + 0.2 * np.abs(spec) ** 2
        power = np.abs(self._x) ** 2
        gain = self._spread / (0.5 * (self._spread * power).sum(0) + self._noise + 1e-6)
        self._spread = KEEP ** 2 * np.maximum(1 - 0.5 * gain * power, 0) * self._spread \
            + (1 - KEEP ** 2) * np.abs(self._h) ** 2 + 1e-9
        change = np.fft.irfft(gain * np.conj(self._x) * spec, axis=1)
        change[:, STEP:] = 0
        self._h += np.fft.rfft(change, axis=1)

        self._in = 0.8 * self._in + 0.2 * float(np.mean(mic * mic))
        self._out = 0.8 * self._out + 0.2 * float(np.mean(out * out))
        self._echo = 0.8 * self._echo + 0.2 * float(np.mean(echo * echo))
        if self._in > 1e-7 and self._out < 0.1 * self._in:
            self._good += 1
            self.settled = self.settled or self._good >= 30
        self._hang = HANG if self._out > LEFTOVER * self._echo else max(0, self._hang - 1)
        self.near = self._hang > 0
        return out.astype(np.float32)
