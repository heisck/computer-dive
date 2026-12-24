"""How well and how soon speech is understood as people really say it, through the real voice process and a real sound server.
    scripts/headless.sh python3 tests/ears.py DIR [--runs 5] [--conds near,quiet,...] [--hogs N] [--voice OTHER/voice] [--python PYTHON] [--out FILE]
DIR/clips.json is [{"id", "text"}], each with an id.wav (16 kHz, mono); voice/tests/make_ears.py makes one from public recordings.
Every condition is one long recording, played into a simulated room that the voice process hears as its microphone. Said once per run: word error
rate and how long after the last sound of a clip its last words came. A pass takes a minute or two a condition. Compare two versions with --voice in turn, and look at the load printed beside."""
import argparse, json, os, re, socket, statistics, subprocess, sys, threading, time, wave, zlib
from pathlib import Path

import numpy as np

SR, GAP = 16000, 1.8
REPO = Path(__file__).resolve().parent.parent
ALL = "near quiet faint headset talk music video rambling".split()
CK = re.compile(r"\b(c\.? ?k\b\.?|(see|sea|si|cee) ?(kay|key|k)\b|si[ck]*k(i|y|ey)\b|seekay\b)", re.I)


def norm(text):
    text = CK.sub("ck", text)
    text = re.sub(r"\bt[- ]?(3|three)[- ]?code", "t3code", text.lower())
    text = re.sub(r"\b(you|git|whats|chess) (tube|hub|app|board)\b", r"\1\2", text)
    try:
        from whisper_normalizer.english import EnglishTextNormalizer
        norm.n = getattr(norm, "n", None) or EnglishTextNormalizer()
        text = norm.n(text)
    except ImportError:
        text = re.sub(r"[^a-z0-9' ]", " ", text)
    return [w for w in text.split() if w not in ("and", "then", "um", "uh")]    # clauses leave these out on purpose


def errors(ref, hyp):
    d = list(range(len(hyp) + 1))
    for i, r in enumerate(ref, 1):
        p, d[0] = d[0], i
        for j, h in enumerate(hyp, 1):
            p, d[j] = d[j], min(d[j] + 1, d[j - 1] + 1, p + (r != h))
    return d[-1]


def read(path):
    with wave.open(str(path)) as w:
        assert (w.getframerate(), w.getnchannels(), w.getsampwidth()) == (SR, 1, 2), path
        return np.frombuffer(w.readframes(w.getnframes()), "<i2").astype(np.float32) / 32768


def loud(a):
    """Which 20 ms of it hold the voice."""
    e = np.sqrt((a[:len(a) // 320 * 320].reshape(-1, 320) ** 2).mean(1))
    return e > 0.1 * np.sort(e)[int(0.95 * len(e))]


def at(a, db):
    f, on = a[:len(a) // 320 * 320].reshape(-1, 320), loud(a)
    return a * (10 ** (db / 20) / np.sqrt((f[on] ** 2).mean()))


def room(n, db, seed):
    """A quiet room with a fan and mains hum."""
    rng = np.random.default_rng(seed)
    x = np.fft.rfft(rng.standard_normal(n)) / np.maximum(np.fft.rfftfreq(n, 1 / SR), 40) ** 0.8
    a = np.fft.irfft(x, n)
    a += 0.3 * a.std() * np.sin(2 * np.pi * 100 * np.arange(n) / SR)
    return a / a.std() * 10 ** (db / 20)


def headset(a):
    """A Bluetooth headset in a call: 250 to 3400 Hz, one byte a sample."""
    x, f = np.fft.rfft(a), np.fft.rfftfreq(len(a), 1 / SR)
    b = np.fft.irfft(x * (1 / (1 + (f / 3400) ** 16)) * (1 / (1 + (250 / np.maximum(f, 1)) ** 8)), len(a))
    y = np.round(np.sign(b) * np.log1p(255 * np.minimum(np.abs(b), 1)) / np.log1p(255) * 127) / 127
    return np.sign(y) * (256 ** np.abs(y) - 1) / 255


def scene(cond, clips, folder):
    """(the whole recording, [(from, to, last sound, words)])"""
    parts, said, pos = [np.zeros(int(1.5 * SR))], [], 1.5
    groups = [clips[i:i + 3] for i in range(0, len(clips) - 2, 3)] if cond == "rambling" else [[c] for c in clips]
    for g in groups:
        a = np.concatenate([x for i, c in enumerate(g) for x in ((np.zeros(int((0.5 + 0.2 * i) * SR)),) if i else ()) + (at(read(folder / f"{c['id']}.wav"), 0),)])
        end = (np.flatnonzero(loud(a))[-1] + 1) * 0.02
        said.append((pos, pos + len(a) / SR + GAP, pos + end, " ".join(c["text"] for c in g)))
        parts += [a, np.zeros(int(GAP * SR))]
        pos += len(a) / SR + GAP
    a = np.concatenate(parts)
    n, seed = len(a), zlib.crc32(cond.encode())
    g = lambda db: 10 ** (db / 20)
    if cond in ("near", "rambling", "video"):
        a = a * g(-22) + room(n, -60, seed)
    elif cond == "quiet":
        a = a * g(-34) + room(n, -54, seed)
    elif cond == "faint":
        a = a * g(-46) + room(n, -62, seed)
    elif cond == "headset":
        a = headset(a * g(-26) + room(n, -55, seed))
    else:
        b = read(folder / f"{cond}.wav")
        a = a * g(-24) + at(np.resize(b, n), -36) + room(n, -60, seed)
    return np.clip(a, -1, 1), said


sh = lambda *a: subprocess.run([str(x) for x in a], check=True, capture_output=True, text=True).stdout


class Voice:
    def __init__(self, python, folder, names, extra):
        rt = os.environ["XDG_RUNTIME_DIR"]
        path = f"{rt}/ears-{time.monotonic_ns()}.sock"
        s = socket.socket(socket.AF_UNIX)
        s.bind(path)
        s.listen(1)
        env = {**os.environ, "DIVE_SOCK": path, "DIVE_TOKEN": "x", **({"PYTHONPATH": extra} if extra else {})}
        self.p = subprocess.Popen([python, "-u", str(folder / "dive_voice.py")], env=env, stderr=open(f"{rt}/ears.err", "w"))
        self.c, _ = s.accept()
        self.f = self.c.makefile("rw")
        self.got, self.ready = [], threading.Event()
        threading.Thread(target=self.follow, daemon=True).start()
        assert self.ready.wait(90), open(f"{rt}/ears.err").read()[-2000:]
        self.tell(t="hotwords", words=names)
        self.tell(t="mic", on=True)

    def tell(self, **m):
        self.f.write(json.dumps(m) + "\n")
        self.f.flush()

    def follow(self):
        for line in self.f:
            m = json.loads(line)
            if m["t"] in ("clause", "partial", "error", "ready"):
                self.got.append((time.monotonic(), m))
            if m["t"] == "ready":
                print("  ", m["detail"], flush=True)
                self.ready.set()

    def memory(self):
        t = open(f"/proc/{self.p.pid}/smaps_rollup").read()
        return int(re.search(r"^Pss:\s+(\d+)", t, re.M)[1]) // 1024

    def close(self):
        self.p.terminate()
        self.p.wait()


def play(wav, video=None):
    """Plays it into the room and returns when its first sample was heard there. `video` comes from the computer's own speakers meanwhile."""
    films = subprocess.Popen(["sh", "-c", 'while paplay --device=quiet "$0"; do :; done', video], start_new_session=True) if video else None
    rec = subprocess.Popen(["parec", "--device=room.monitor", "--raw", f"--rate={SR}", "--channels=1", "--format=s16le", "--latency-msec=20"], stdout=subprocess.PIPE)
    start = [0.0]

    def listen():
        while raw := rec.stdout.read(640):
            x = np.flatnonzero(np.frombuffer(raw, "<i2"))
            if x.size and not start[0]:
                start[0] = time.monotonic() - 0.02 + x[0] / SR
    threading.Thread(target=listen, daemon=True).start()
    time.sleep(0.3)
    sh("paplay", "--device=room", wav)
    rec.terminate()
    rec.wait()
    if films:
        os.killpg(films.pid, 15)
    return start[0]


def score(said, got, t0):
    """Each utterance belongs to the clip that was being said when its first words were: late ones are not taken for the next clip's."""
    when, words = {}, {}
    for t, m in got:
        if m["t"] == "clause" and not m.get("behind"):       # somebody else, says the voice process
            words.setdefault(m["utt"], []).append((t, m))
            if m["text"]:
                when.setdefault(m["utt"], t - m["lag_ms"] / 1000 - t0)
    out = []
    for a, b, end, text in said:
        utts = [u for u, t in when.items() if a <= t < b]
        heard = " ".join(next((m["whole"] for _, m in words[u] if m.get("whole")), " ".join(m["text"] for _, m in words[u])) for u in utts)
        last = max((t for u in utts for t, _ in words[u]), default=None)
        out.append((text, heard, None if last is None else last - t0 - end, len(utts)))
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("dir", type=Path)
    ap.add_argument("--runs", type=int, default=5)
    ap.add_argument("--conds", default=",".join(ALL))
    ap.add_argument("--hogs", type=int, default=0, help="this many busy loops beside it")
    ap.add_argument("--voice", type=Path, default=REPO / "voice")
    ap.add_argument("--python", default=str(REPO / "stt/.venv/bin/python"))
    ap.add_argument("--path", default="", help="PYTHONPATH for it")
    ap.add_argument("--names", default="CK,Paint,T3 Code,Claude,WhatsApp,Chrome,Spotify,Firefox,GitHub,Telegram,Settings,Files,Terminal,Calculator")
    ap.add_argument("--out", type=Path)
    ap.add_argument("-v", action="store_true")
    a = ap.parse_args()
    if not os.environ.get("DIVE_HEADLESS"):
        sys.exit("run it through scripts/headless.sh: it plays sound")
    sh("pactl", "load-module", "module-null-sink", "sink_name=room", f"rate={SR}", "channels=1")
    sh("pactl", "set-default-source", "room.monitor")
    clips = json.loads((a.dir / "clips.json").read_text())
    rt, scenes = os.environ["XDG_RUNTIME_DIR"], {}
    for cond in a.conds.split(","):
        x, said = scene(cond, clips, a.dir)
        with wave.open(f"{rt}/{cond}.wav", "wb") as w:
            w.setparams((1, 2, SR, 0, "NONE", ""))
            w.writeframes((x * 32767).astype("<i2").tobytes())
        scenes[cond] = said
    if "video" in scenes:
        with wave.open(f"{rt}/film.wav", "wb") as w:
            w.setparams((1, 2, SR, 0, "NONE", ""))
            w.writeframes((np.clip(at(read(a.dir / "talk.wav"), -30), -1, 1) * 32767).astype("<i2").tobytes())
        sh("pactl", "load-module", "module-loopback", "source=quiet.monitor", "sink=room", "latency_msec=40", "source_dont_move=true", "sink_dont_move=true")
    voice = Voice(a.python, a.voice, a.names.split(","), a.path)
    time.sleep(1)
    hogs = [subprocess.Popen([sys.executable, "-c", "while True: pass"]) for _ in range(a.hogs)]
    rows, ducked = {c: [] for c in scenes}, False
    try:
        for run in range(a.runs):
            for cond, said in scenes.items():
                voice.got.clear()
                film = f"{rt}/film.wav" if cond == "video" else None
                if (film is not None) != ducked:
                    ducked = not ducked
                    voice.tell(t="duck", on=ducked)      # as the core says it while something plays
                t0 = play(f"{rt}/{cond}.wav", film)
                until = time.monotonic() + 30             # on a busy machine the last words can take long
                while time.monotonic() < until and time.monotonic() - max([t0 + said[-1][2], *(t for t, _ in voice.got)]) < 3:
                    time.sleep(0.2)
                got = score(said, list(voice.got), t0)
                wrong = sum(errors(norm(t), norm(h)) for t, h, _, _ in got)
                late = sorted(x for _, _, x, _ in got if x is not None)
                row = dict(cond=cond, run=run, wer=100 * wrong / sum(len(norm(t)) for t, *_ in got), p50=late[len(late) // 2] * 1000 if late else None,
                           p90=late[int(0.9 * len(late))] * 1000 if late else None, missed=sum(not h for _, h, _, _ in got), first=sum(norm(t)[:1] != norm(h)[:1] for t, h, _, _ in got), load=os.getloadavg()[0],
                           error=[m["detail"] for _, m in voice.got if m["t"] == "error"], got=got)
                rows[cond].append(row)
                if a.out:
                    with a.out.open("a") as f:
                        f.write(json.dumps({"voice": str(a.voice), "hogs": a.hogs, **row}) + "\n")
                print(f"  run {run} {cond:9s} WER {row['wer']:5.1f}  last words {row['p50'] or 0:5.0f} / {row['p90'] or 0:5.0f} ms  first word wrong {row['first']}  nothing heard {row['missed']}  load {row['load']:.1f}", *row["error"], flush=True)
                if a.v and not run:
                    for t, h, x, n in got:
                        if norm(t) != norm(h):
                            print(f"      {t!r}\n   -> {h!r} ({n})")
        print(f"\n{'':10s}WER median (lowest to highest)   last words after the last sound, ms: p50, p90 (medians of {a.runs} runs)   first word wrong, nothing heard   load")
        for cond, r in rows.items():
            w = sorted(x["wer"] for x in r)
            med = lambda k: statistics.median(x[k] or 0 for x in r)
            print(f"{cond:10s}{statistics.median(w):5.1f} ({w[0]:.1f} to {w[-1]:.1f})   {med('p50'):5.0f} {med('p90'):5.0f}   {med('first'):g}, {med('missed'):g} of {len(scenes[cond])}   {min(x['load'] for x in r):.0f} to {max(x['load'] for x in r):.0f}")
        print("memory", voice.memory(), "MB of its own share")
    finally:
        [h.kill() for h in hogs]
        voice.close()


if __name__ == "__main__":
    main()
