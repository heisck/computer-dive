"""Keeps what was said, as recordings on this computer, for a user who asks for it: `"keep_audio": true` in settings.json.

Off unless asked for. Nothing here sends anything anywhere. Each utterance becomes a .wav and a .txt with what was heard, readable
only by the user, and the oldest go once they take more than `CAP` together.
"""
from __future__ import annotations

import json
import os
import sys
import threading
import time
import wave
from pathlib import Path

import numpy as np

SR = 16000
CAP = 500_000_000                # bytes: about 4 hours of speech


def _base(var: str, usual: str) -> Path:
    return Path(os.environ.get(var) or Path.home() / usual) / "computer-dive"


def wanted() -> bool:
    try:
        return json.loads((_base("XDG_CONFIG_HOME", ".config") / "settings.json").read_text()).get("keep_audio") is True
    except (OSError, ValueError, AttributeError):
        return False


class Keep:
    def __init__(self, folder: Path | None = None, cap: int = CAP):
        self.folder, self.cap = folder or _base("XDG_STATE_HOME", ".local/state") / "audio", cap
        self._one = threading.Lock()

    def __call__(self, audio: np.ndarray, text: str) -> None:
        """Returns at once: a slow disk must not hold up the microphone."""
        threading.Thread(target=self.save, args=(audio, text), daemon=True).start()

    def save(self, audio: np.ndarray, text: str) -> None:
        try:
            with self._one:
                self.folder.mkdir(parents=True, exist_ok=True)
                self.folder.chmod(0o700)
                now = time.time()
                name = time.strftime("%Y%m%d-%H%M%S", time.localtime(now)) + f"-{int(now * 1e6) % 1_000_000:06d}"
                with self._open(f"{name}.wav") as f, wave.open(f, "wb") as w:
                    w.setnchannels(1)
                    w.setsampwidth(2)
                    w.setframerate(SR)
                    w.writeframes((np.clip(audio, -1, 1) * 32767).astype("<i2").tobytes())
                with self._open(f"{name}.txt") as f:
                    f.write(text.encode())
                self._tidy()
        except Exception as exc:                         # noqa: BLE001  (a full disk is no reason to stop listening)
            print(f"dive-keep: not kept: {type(exc).__name__}: {exc}", file=sys.stderr, flush=True)

    def _open(self, name: str):
        return os.fdopen(os.open(self.folder / name, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600), "wb")

    def _tidy(self) -> None:
        files = sorted(f for f in self.folder.iterdir() if f.suffix in (".wav", ".txt"))
        total = sum(f.stat().st_size for f in files)
        for f in files:
            if total <= self.cap:
                return
            total -= f.stat().st_size
            f.unlink()
