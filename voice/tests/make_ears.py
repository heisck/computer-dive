#!/usr/bin/env python3
"""Makes the clips for tests/ears.py: public recordings of Ghanaian English and spoken commands. Nothing of it belongs into the repository.
    PYTHON voice/tests/make_ears.py DIR [RAW]        PYTHON with piper-tts and numpy (see make_clips.py), and ffmpeg
RAW holds raw.json and its .wav files where they were fetched before. Otherwise a few rows are fetched slowly from Hugging Face:
ghanaopenai/ghana-english-speech-600hrs (CC BY-NC 4.0: for tests only) and Kennethdot/Ghana_English-Twi_Code-switching_Speech (Apache-2.0)."""
import json
import random
import re
import subprocess
import sys
import time
import urllib.request
import wave
from pathlib import Path

import numpy as np
from make_clips import SR, VOICE, speak
from piper import PiperVoice

COMMANDS = [  # what is said, what it means; the name is said letter by letter
    ("C K, open Paint.", "CK open paint"),
    ("Open Spotify and play the next song, C K.", "open spotify and play the next song CK"),
    ("I was saying, C K, can you close the Chrome window?", "I was saying CK can you close the chrome window"),
    ("C K, stop.", "CK stop"),
    ("Go back to T three Code and type continue.", "go back to T3 Code and type continue"),
    ("Wait, don't click that.", "wait don't click that"),
    ("Tell Claude to fix the login page, and then open WhatsApp and message Kofi that I will be late.",
     "tell claude to fix the login page and then open whatsapp and message kofi that I will be late"),
    ("Okay so what I want you to do is, open Firefox, go to GitHub, and look for the computer dive project, and if there is a new issue, read it to me.",
     "okay so what I want you to do is open firefox go to github and look for the computer dive project and if there is a new issue read it to me"),
    ("Turn the volume down a little.", "turn the volume down a little"),
    ("Take a screenshot and send it to me on Telegram, C K, not on WhatsApp.", "take a screenshot and send it to me on telegram CK not on whatsapp"),
]
API = "https://datasets-server.huggingface.co/rows?dataset={}&config=default&split=train&offset={}&length={}"


def get(url):
    for wait in (15, 40, 80, 0):
        try:
            return urllib.request.urlopen(url, timeout=60).read()
        except OSError:
            if not wait:
                raise
            time.sleep(wait)


def fetch(raw, many=40):
    words = {w.split("/")[0].strip().lower() for w in open("/usr/share/hunspell/en_US.dic", encoding="utf-8", errors="ignore")}

    def english(t):
        """Every word but names is an English one: the first set mixes in Twi, the second has damaged transcripts."""
        t = re.sub(r"(?<=[a-z,] )[A-Z][a-z]+", "", t.replace("’", "'"))
        known = lambda w: w in words or any(w.endswith(e) and (w[:-len(e)] in words or w[:-len(e)] + "e" in words) for e in ("s", "es", "ed", "d", "ing", "ly", "er", "'s", "n't", "'re", "'ll", "'ve", "'m"))
        return not re.search(r"[^\x00-\x7f“”]", t) and all(map(known, re.findall(r"[a-z']+", t.lower())))
    random.seed(11)
    items = []
    for name, rows, col, dur, part in (("Kennethdot%2FGhana_English-Twi_Code-switching_Speech", 50000, "transcript", "duration", many // 4),
                                       ("ghanaopenai%2Fghana-english-speech-600hrs", 406000, "corrected_text", "duration_ss", many)):
        for _ in range(12):
            for r in json.loads(get(API.format(name, random.randrange(rows), 60)))["rows"]:
                r = r["row"]
                if len(items) < part and 3 < r[dur] < 10 and len(r[col].split()) >= 7 and english(r[col]):
                    items.append({"id": f"said-{len(items):03d}", "text": r[col]})
                    (raw / f"{items[-1]['id']}.wav").write_bytes(get(r["audio"][0]["src"]))
                    time.sleep(2)
            time.sleep(4)
    (raw / "raw.json").write_text(json.dumps(items))


def save(path, a):
    with wave.open(str(path), "wb") as w:
        w.setparams((1, 2, SR, 0, "NONE", ""))
        w.writeframes((np.clip(a, -1, 1) * 32767).astype("<i2").tobytes())


def load(path):
    raw = subprocess.run(["ffmpeg", "-v", "error", "-i", path, "-ac", "1", "-ar", str(SR), "-f", "f32le", "-"], check=True, capture_output=True).stdout
    return np.frombuffer(raw, np.float32)


def main():
    out = Path(sys.argv[1])
    raw = Path(sys.argv[2]) if len(sys.argv) > 2 else out / "raw"
    raw.mkdir(parents=True, exist_ok=True)
    if not (raw / "raw.json").exists():
        fetch(raw)
    out.mkdir(parents=True, exist_ok=True)
    voice, clips = PiperVoice.load(str(VOICE)), []
    for i, (say, text) in enumerate(COMMANDS):
        a = speak(voice, (3, 14, 92)[i % 3], say)
        save(out / f"cmd-{i:02d}.wav", a / max(1, np.abs(a).max()))
        clips.append({"id": f"cmd-{i:02d}", "text": text})
    items = json.loads((raw / "raw.json").read_text())
    for x in items[:-8]:
        save(out / f"{x['id']}.wav", load(raw / f"{x['id']}.wav"))
        clips.append({"id": x["id"], "text": x["text"]})
    save(out / "talk.wav", np.concatenate([load(raw / f"{x['id']}.wav") for x in items[-8:]]))      # these are only the talk behind it
    music = raw / "music.ogg"
    if not music.exists():
        music.write_bytes(get("https://librosa.org/data/audio/Kevin_MacLeod_-_Vibe_Ace.hq.ogg"))    # CC BY 3.0
    save(out / "music.wav", load(music))
    (out / "clips.json").write_text(json.dumps(clips, indent=0))
    print(len(clips), "clips in", out)


if __name__ == "__main__":
    main()
