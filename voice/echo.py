"""Takes what the computer itself is playing out of the microphone, so the user can talk over a video, or over Dive.

Every few moments the way from the speakers to the microphone is fitted to the last seconds of both recordings, all at
once, and exactly that sound is subtracted. So it is known half a second after the first word, and with headphones on,
where there is nothing to subtract, nothing is. It only ever subtracts: call-style echo cancellers also mute whatever is
left, which chops up a voice that speaks over the sound, and then the words are lost. Nor does it matter whose voice
it is: Dive may speak with the user's own.
"""
from __future__ import annotations

import time

import numpy as np

SR = 16000
STEP = 160                       # 10 ms
TAPS = 20 * STEP                 # 200 ms of room and buffering
LONG = 300                       # steps of sound that the fit goes by
SOON, LATER = 10, 100            # steps from one fit to the next, while the room is learnt and after that
NEVER = 128                      # samples: a sound that comes back sooner than this is about to come before it was played
SHORT = 80                       # steps by which it is seen that something has moved
TURNS = 16                       # of the solver; each fit goes on from the last one
KNOWN = 50                       # steps with sound in them until the room can be known
EDGES = np.array([200, 400, 600, 800, 1050, 1350, 1700, 2150, 2700, 3400, 4300, 5400, 7000]) * 2 * STEP // SR
NEAR = 2.0                       # dB over what the fit usually leaves of the sound, across the bands: somebody is there
BEST = 0.003                     # of the sound taken out is left at best: after someone spoke over it the fit is less good for a while
MOST = 1500                      # steps in a row that somebody may be there
HANG = 20                        # steps a voice is taken to go on for after it was last clearly there


class Echo:
    """`near` tells whether the last block held a sound of its own, None while that can't be told; `settled`, whether the
    speakers are known; `over`, by how many dB more was left than usual, None if nothing plays or it can't be told;
    `shift`, by how many samples what is played must come earlier, because no filter can tell it from what came before."""

    def __init__(self):
        self._h = np.zeros(TAPS, np.float32)
        self._win = np.hanning(2 * STEP).astype(np.float32)
        self.restart()

    def restart(self) -> None:
        """The two recordings line up differently from here on."""
        self._mic = np.zeros(LONG * STEP, np.float32)
        self._played = np.zeros(LONG * STEP + TAPS, np.float32)
        self._bands = np.zeros((2, LONG, len(EDGES) - 1))     # what was left and what was taken out while nobody spoke
        self._tail = np.zeros((2, STEP), np.float32)
        self._left = self._in = 0.0
        self._heard = self._due = self._hang = self._steps = self._talk = self._learnt = self._since = self._good = 0
        self._took, self._floor, self._usual = np.zeros(len(EDGES) - 1), np.zeros(len(EDGES) - 1), np.ones(len(EDGES) - 1)
        self._now, self.shift = 0.0, 0
        self.near, self.settled, self.over = True, False, None

    def clean(self, mic: np.ndarray, played: np.ndarray) -> np.ndarray:
        """Both must be the same whole number of steps long."""
        return np.concatenate([self._step(mic[i:i + STEP], played[i:i + STEP]) for i in range(0, len(mic), STEP)])

    def _step(self, mic: np.ndarray, played: np.ndarray) -> np.ndarray:
        loud = float(played @ played) > STEP * 1e-7
        if not loud and float(self._played[-TAPS:] @ self._played[-TAPS:]) < TAPS * 1e-8:     # nothing to learn from, nothing to take out
            self.near, self.over, self._hang, self._since, self._due = True, None, 0, 0, 0
            return mic
        # Only sound is kept, or the room would be forgotten in a pause. The silence at its end is as long as the room.
        for kept, new in ((self._mic, mic), (self._played, played)):
            kept[:-STEP] = kept[STEP:]
            kept[-STEP:] = new
        self._steps, self._heard, self._since = self._steps + 1, self._heard + loud, self._since + loud
        echo = np.fft.irfft(np.fft.rfft(self._played[-TAPS - STEP:], 2 * TAPS) * np.fft.rfft(self._h, 2 * TAPS), 2 * TAPS)[TAPS:TAPS + STEP].astype(np.float32)
        out = mic - echo
        self._left = 0.9 * self._left + 0.1 * float(out @ out)
        self._in = 0.9 * self._in + 0.1 * float(mic @ mic)
        if self._left > self._in:                    # the fit is wrong: it must never add anything
            out, echo = mic, np.zeros(STEP, np.float32)
        self._judge(mic, out, echo)
        self._due -= 1
        if self._due <= 0 and self._heard >= 10:
            began = time.perf_counter()
            if self._talk >= SHORT and self._since >= 100:
                self.shift = self._apart()
            if self._hang and self._since >= SHORT and self._moved():
                self._due = SOON
            else:
                long = STEP * min(LONG, max(50, self._steps))
                calm = self.settled and not self._hang and self._heard > 2 * KNOWN
                self._h = self._fit(self._mic[-long:], self._played[-long - TAPS:], self._h, turns=5 if calm else TURNS)
                self._due = LATER if calm else SOON
            # A busy computer has no time for more than a fifth of this: the sound must not wait.
            self._due = max(self._due, int(5 * (time.perf_counter() - began) * SR / STEP))
        return out

    def _judge(self, mic: np.ndarray, out: np.ndarray, echo: np.ndarray) -> None:
        """Whether more is left than the fit usually leaves."""
        now = np.stack([out, echo])
        spec = np.abs(np.fft.rfft(np.concatenate([self._tail, now], 1) * self._win)) ** 2
        self._tail = now
        b = np.add.reduceat(spec, EDGES, 1)[:, :-1]
        # What the fit misses rings on for longer than what it has.
        self._took = np.maximum(b[1], 0.8 * self._took)
        # The usual is learnt from while nobody speaks, or a long sentence would become it; for so long that must be the room.
        self._talk = self._talk + 1 if self._hang else 0
        if not self._talk or self._talk > MOST:
            self._bands[:, :-1] = self._bands[:, 1:]
            self._bands[:, -1] = b[0], self._took
            self._learnt = min(LONG, self._learnt + 1)
        if self._steps % 10 == 1 or self._heard < KNOWN:
            self._usual, self._floor = self._learn()
        now = float(np.clip(10 * np.log10((b[0] + 1e-9) / (3 * self._usual * self._took + 3 * self._floor)), -5, 15).mean())
        self._now = 0.7 * self._now + 0.3 * now
        # After a pause the recordings may line up differently: then it takes a moment again, else it is seen at once.
        self._good = self._good * (self._since > 1) + (self._left < 0.2 * self._in)
        # With headphones on there is nothing to line up. Should they come off, `_moved` sees it.
        bare = self.settled and (self._usual < 1).sum() < 3
        known = self._heard >= KNOWN and (self._since >= KNOWN + SHORT or self._good >= 10 or bare)
        if known and self._now > NEAR:
            if not self._hang:
                self._due = min(self._due, SOON)
            self._hang = HANG
        else:
            self._hang = max(0, self._hang - 1)
        self.near, self.over = self._hang > 0 if known else None, round(now, 1) if known else None
        heard = self._usual < 1                      # with headphones on, in no band
        self.settled = self.settled or bool(known and (heard.sum() < 3 or np.median(self._usual[heard]) < 0.2))

    def _learn(self) -> tuple[np.ndarray, np.ndarray]:
        """For each band: how much of the sound taken out is usually left, and how loud the room is without any."""
        left, took = self._bands[:, -max(1, self._learnt):]
        floor = np.percentile(left, 5, axis=0) + 1e-6
        there = took > 4 * floor
        n = there.sum(0)
        ratio = np.sort(np.where(there, left / (took + 1e-12), np.inf), 0)[np.minimum(n * 3 // 10, len(left) - 1), np.arange(left.shape[1])]
        return np.where(n >= 5, np.clip(ratio, BEST, 0.99), 1.0), floor

    def _apart(self) -> int:
        """Where in the last seconds of what was played the microphone's sound is found, if that is nowhere the filter reaches:
        a busy computer loses pieces of either recording, and one may be behind from the start."""
        n = STEP * min(200, self._steps)
        mic, played = np.fft.rfft(self._mic[-n:], 2 * n), np.fft.rfft(self._played[-n:], 2 * n)
        cross = mic * np.conj(played)
        found = np.abs(np.fft.irfft(cross / (np.abs(cross) + 1e-3 * np.abs(cross).mean() + 1e-12)))
        at = int(np.argmax(found))
        if found[at] < 12 * np.sqrt(np.mean(found ** 2)):
            return 0
        lag = at if at < n else at - 2 * n
        return 0 if NEVER <= lag <= TAPS // 2 else 3 * NEVER - lag

    def _moved(self) -> bool:
        """Whether another way, fitted to the moments before, tells the newest ones much better than the one known: then
        something has moved. A voice that isn't the computer's can't be told by any."""
        n, new = SHORT * STEP, 20 * STEP
        mic, played = self._mic[-n:].copy(), self._played[-n - TAPS:].copy()
        h = self._fit(mic[:-new], played[:-new], np.zeros(TAPS, np.float32), False)
        end = np.fft.rfft(played[-new - TAPS:], 2 * TAPS + new)
        left = [float(np.sum((mic[-new:] - np.fft.irfft(end * np.fft.rfft(k, 2 * TAPS + new))[TAPS:TAPS + new]) ** 2)) for k in (h, self._h)]
        if left[0] > 0.25 * left[1]:
            return False
        since = self._since
        self.restart()
        self._mic[-n:], self._played[-n - TAPS:], self._h = mic, played, h
        self._steps, self._heard, self._since = SHORT, SHORT, since
        return True

    def _fit(self, mic: np.ndarray, played: np.ndarray, h: np.ndarray, weigh: bool = True, turns: int = TURNS) -> np.ndarray:
        """Least squares by conjugate gradients, from what is known on. Steps in which something else is loud, the user, count
        for little."""
        long = len(mic)
        n = 1 << int(np.ceil(np.log2(long + TAPS)))
        spec = np.fft.rfft(played, n)

        def through(h):
            return np.fft.irfft(spec * np.fft.rfft(h, n), n)[TAPS:TAPS + long]

        def back(r):
            z = np.zeros(n, np.float32)
            z[TAPS:TAPS + long] = r
            return np.fft.irfft(np.conj(spec) * np.fft.rfft(z), n)[:TAPS]

        left = mic - through(h)
        power = (left * left).reshape(-1, STEP).mean(1)
        there = (played[TAPS:] ** 2).reshape(-1, STEP).mean(1) > 1e-7
        usual = np.percentile(power[there], 50) + 1e-9
        weight = np.repeat(np.maximum(usual / np.maximum(power, usual), 0.03 if weigh else 1) * there, STEP).astype(np.float32)
        loud = np.abs(spec) ** 2 * float(weight @ played[TAPS:] ** 2) / float(played[TAPS:] @ played[TAPS:])
        some, even = float(loud.mean()) * 1e-3, 1 / (loud + 0.1 * loud.mean())
        g = back(weight * left)
        z = np.fft.irfft(even * np.fft.rfft(g, n), n)[:TAPS]
        p, gz = z, float(g @ z)
        for _ in range(turns):
            q = back(weight * through(p)) + some * p
            a = gz / (float(p @ q) + 1e-20)
            h, g = h + a * p, g - a * q
            z = np.fft.irfft(even * np.fft.rfft(g, n), n)[:TAPS]
            gz, was = float(g @ z), gz
            p = z + gz / (was + 1e-20) * p
        return h.astype(np.float32)
