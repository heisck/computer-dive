"""What it says, transcribed back by the listening model: stt/.venv/bin/python voice/tests/say_and_hear.py [VOICE] [DIR]
Answers as the AI writes them, through the same steps as live. DIR keeps the sound. No loudspeaker, no microphone, no network."""
import json
import os
import re
import sys
import time
import wave

import numpy as np

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
import speak_models  # noqa: E402
from dive_stt import Phonon  # noqa: E402
from speak_text import Pieces  # noqa: E402

# (as written, words that have to be heard, words that must not be)
CASES = [
    ("Done.", "done", ""),
    ("Sent!", "sent", ""),
    ("👍", "", ""),
    ("Yes, it's open.", "yes open", ""),
    ("The total is $1,249.50, due on 14 March 2027.", "total forty nine fifty march", "dollar sign"),
    ("Your train leaves at 7:45 from platform 12.", "train leaves seven forty five platform twelve", ""),
    ("Version 3.5.1 is 20% faster and 2.4 GB smaller.", "three five one twenty percent faster gigabytes smaller", ""),
    ("Call +44 20 7946 0958 before 5 pm.", "call before five", ""),
    ("Kwame Asante, Siobhán O'Neill and Zoë Müller are coming.", "are coming", ""),
    ("I wrote to anna.k@example.com.", "wrote example com", ""),
    ("It's at https://example.com/a/b?q=1&x=%20y, in the **second** tab.", "at the link in the second tab", "http slash percent asterisk"),
    ("Here's [the report](https://docs.example.com/d/1a2b3c).", "here is the report", "docs http"),
    ("Run `sudo dnf install -y ffmpeg && reboot` to finish.", "run the code on the screen to finish", "sudo reboot"),
    ("Like this:\n```python\nfor i in range(10):\n    print(i)\n```\nIt counts to nine.", "like this it counts to nine", "range print python"),
    ("I found three:\n- **Red** – 12 left\n- **Blue** – 3 left\n- Green", "found three red twelve left blue three green", "asterisk dash minus"),
    ("| City | Temp |\n|---|---|\n| Accra | 31 |\n| London | 6 |", "city accra thirty one london six", "dash"),
    ("The CPU, the GPU and the USB port of the ThinkPad X1 are fine.", "port fine", ""),
    ("Are you sure? This can't be undone…", "are you sure this undone", ""),
    ("Dr. Mensah moved it to 3 p.m. on Fri., e.g. after lunch.", "moved three after lunch", ""),
    ("I looked through the whole folder and there were quite a few files in it that had not been opened for more than two years so I moved those into the archive and left everything else exactly where it was because you said that you still need the invoices and the photos from the trip to the coast.", "looked through the whole folder archive invoices photos from the trip to the coast", ""),
    ("Open 9–17, or 10 – 12 on Sunday.", "open nine to seventeen or ten to twelve on sunday", "minus"),
    ("It's -5 °C now.", "minus five", ""),
    ("Tomorrow: rain, 12°/7°, wind 30 km/h.", "tomorrow rain twelve seven wind", ""),
    ("He said \"wait\", (then nothing) – and left.", "he said wait then nothing and left", ""),
]
ALIKE = {"$": " ", "%": " percent ", "&": " and "}
NUM = dict(zip("0 1 2 3 4 5 6 7 8 9 10 11 12".split(), "zero one two three four five six seven eight nine ten eleven twelve".split()))
TENS = "zero ten twenty thirty forty fifty sixty seventy eighty ninety".split()


def plain(t: str) -> list[str]:
    t = t.lower().replace("here's", "here is").replace("it's", "it is").replace("gb", " gigabytes")
    for a, b in ALIKE.items():
        t = t.replace(a, b)
    out = []
    for w in re.findall(r"[a-z']+|\d+", t.replace(",", "")):
        if w.isdigit() and w not in NUM:
            for two in ([w[:-2], w[-2:]] if len(w) > 2 else [w]):
                n = int(two or 0)
                out += [NUM[str(n)]] if str(n) in NUM else [TENS[n // 10 % 10], *([NUM[str(n % 10)]] if n % 10 else [])] if n < 100 else [str(n)]
        else:
            out.append(NUM.get(w, w))
    return out


def main():
    voice, keep = (sys.argv[1:] + ["", ""])[:2]
    only = [int(n) for n in os.environ.get("ONLY", "").split()] or range(len(CASES))
    from scipy.signal import resample_poly
    say, hear = speak_models.load(), Phonon()
    fails, rows = 0, []
    for i in only:
        text, must, never = CASES[i]
        p, pieces = Pieces(), []
        for k in range(0, len(text), 4):
            pieces += p.feed(text[k:k + 4])
        pieces += p.feed("", True)
        t, first, parts = time.perf_counter(), None, []
        for piece in pieces:
            for a, _ in say.stream(piece, voice):
                first = first or time.perf_counter() - t
                parts.append(a)
        took = time.perf_counter() - t
        sound = np.concatenate(parts) if parts else np.zeros(0, np.float32)
        if keep and len(sound):
            os.makedirs(keep, exist_ok=True)
            with wave.open(f"{keep}/{i:02}.wav", "wb") as w:
                w.setparams((1, 2, say.rate, 0, "NONE", ""))
                w.writeframes((np.clip(sound, -1, 1) * 32767).astype("<i2").tobytes())
        got = ""
        if len(sound):
            at16 = np.concatenate([np.zeros(4800), resample_poly(sound, 2, 3), np.zeros(4800)]).astype(np.float32)
            got = " ".join(w.text for k in range(0, len(at16), 16000 * 14) for w in hear.transcribe(at16[k:k + 16000 * 14]))
        words = plain(got)
        lacks, wrong = [w for w in must.split() if w not in words], [w for w in never.split() if w in words]
        bad = lacks or wrong or bool(must) != bool(len(sound))
        fails += bool(bad)
        rows.append((first, took, len(sound) / say.rate))
        print("FAIL" if bad else "ok  ", repr(text[:60]), "→", pieces if bad else "", repr(got), f"lacks {lacks}" if lacks else "", f"has {wrong}" if wrong else "", flush=True)
    print(json.dumps({"rtf": round(sum(r[1] for r in rows) / sum(r[2] for r in rows), 3)}))
    print("FAILED" if fails else "ALL PASSED", fails)
    return bool(fails)


if __name__ == "__main__":
    sys.exit(main())
