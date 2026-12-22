#!/usr/bin/env python3
"""Public text for what generated data is weak on: real talk between people, video talk, voice commands, unfinished
turns. Runs where the training runs (Colab); writes rows_public.jsonl next to the other rows.

  python public.py DIR          DIR holds rows_train.jsonl and exclude.txt
"""
import hashlib
import io
import json
import random
import re
import sys
import tarfile
import urllib.request
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))     # voice/, where dive_gate.py is
from dive_gate import normalize, segment_a                               # noqa: E402

#: every source allows use (including commercial) with attribution
LICENCES = {
    "edinburghcstr/ami": "CC-BY-4.0, meetings between people",
    "MLCommons/peoples_speech (clean)": "CC-BY / CC0, recorded talk and broadcasts",
    "PleIAs/YouTube-Commons": "CC-BY-4.0, transcripts of CC-BY videos",
    "AmazonScience/massive (en-US)": "CC-BY-4.0, voice assistant requests",
    "clinc/clinc_oos": "CC-BY-3.0, requests and questions to assistants",
    "latishab/turns-2k": "Apache-2.0, finished / unfinished turns",
}
SOUND = " (Sound is playing on the computer; these words may come from it.)"
PLAYING = ["playing a video", "playing a youtube video", "playing a podcast", "playing music", "playing a film",
           "playing a tutorial on youtube", "playing the video the user asked for"]
HALTING = re.compile(r"\b(stop|cancel|no|not|don't|wait|undo|never mind|quit|enough|pause)\b")


def chunks(text: str, rng: random.Random):
    """Speech-sized pieces: at sentence ends where there are any, else every few words."""
    for sentence in re.split(r"(?<=[.?!])\s+", text):
        words = sentence.split()
        while words:
            n = len(words) if len(words) <= 24 else rng.randint(6, 20)
            piece, words = words[:n], words[n:]
            if len(piece) >= 3:
                yield " ".join(piece)


def column(repo: str, files: list[str], columns: list[str]):
    """Only the named columns of parquet files on the Hub: the audio beside them is never downloaded."""
    import pyarrow.parquet as pq
    from huggingface_hub import HfFileSystem
    fs = HfFileSystem()
    for f in files:
        source = pq.ParquetFile(fs.open(f"datasets/{repo}/{f}", "rb"))
        for i in range(source.num_row_groups):
            yield from source.read_row_group(i, columns=columns).to_pylist()


def take(items, n: int, rng: random.Random, pool: int = 6) -> list:
    """n different items out of the first pool*n."""
    seen, out = set(), []
    for x in items:
        if x not in seen:
            seen.add(x)
            out.append(x)
        if len(out) >= pool * n:
            break
    rng.shuffle(out)
    return out[:n]


def hub_files(repo: str, pattern: str) -> list[str]:
    from huggingface_hub import HfFileSystem
    base = f"datasets/{repo}/"
    return sorted(p[len(base):] for p in HfFileSystem().glob(base + pattern))


def ami(n, rng):
    files = hub_files("edinburghcstr/ami", "ihm/train-*.parquet")
    files = rng.sample(files, 4)
    return take((r["text"] for r in column("edinburghcstr/ami", files, ["text"]) if 3 <= len(r["text"].split()) <= 30), n, rng)


def peoples(n, rng):
    files = hub_files("MLCommons/peoples_speech", "clean/train-*.parquet")
    files = rng.sample(files, 3)
    rows = column("MLCommons/peoples_speech", files, ["text"])
    return take((c for r in rows for c in chunks(r["text"], rng)), n, rng)


def youtube(n, rng):
    import pyarrow.parquet as pq
    from huggingface_hub import hf_hub_download
    source = pq.ParquetFile(hf_hub_download("PleIAs/YouTube-Commons", "cctube_0.parquet", repo_type="dataset"))
    def pieces():
        for i in range(source.num_row_groups):
            for r in source.read_row_group(i).to_pylist():
                if str(r.get("original_language", "en")).startswith("en") and str(r.get("transcription_language", "en")).startswith("en"):
                    out = list(chunks(re.sub(r"\[[^\]]*\]", " ", r["text"] or ""), rng))
                    yield from rng.sample(out, min(8, len(out)))     # a few lines of many videos
    return take(pieces(), n, rng, pool=3)


def massive(n, rng):
    url = "https://amazon-massive-nlu-dataset.s3.amazonaws.com/amazon-massive-dataset-1.1.tar.gz"
    with urllib.request.urlopen(url, timeout=600) as r:
        archive = tarfile.open(fileobj=io.BytesIO(r.read()), mode="r:gz")
    member = next(m for m in archive.getmembers() if m.name.endswith("data/en-US.jsonl"))
    lines = archive.extractfile(member).read().decode().splitlines()
    return take((re.sub(r"^(hey |hi |okay |ok )?(olly|alexa|siri|google)[, ]+", "", json.loads(x)["utt"]) for x in lines),
                n, rng, pool=20)


def clinc(n, rng):
    from datasets import load_dataset
    data = load_dataset("clinc/clinc_oos", "plus", split="train")
    return take(data["text"], n, rng, pool=20)


def turns(rng):
    """[(text, finished)]"""
    from datasets import load_dataset
    data = load_dataset("latishab/turns-2k")
    out = []
    for split in data.values():
        cols = split.column_names
        text = next(c for c in ("content", "text", "utterance", "sentence") if c in cols)
        label = next(c for c in ("label", "labels", "eou", "is_end") if c in cols)
        for r in split:
            out.append((r[text].replace("<|user|>", "").replace("<|im_end|>", "").strip(), int(r[label])))
    return out


def build(folder: Path, seed: int = 0) -> None:
    rng = random.Random(seed)
    exclude = set((folder / "exclude.txt").read_text().split())
    running = sorted({r["a"].split(" ; they had just said:")[0] for r in map(json.loads, (folder / "rows_train.jsonl").read_text().splitlines())
                      if not r["a"].startswith("nothing")})
    rows = []

    def row(src, doing, words, me, whole, halt, w_me=1.0):
        b = " ".join(words)
        if b and hashlib.sha1(b.encode()).hexdigest() not in exclude:
            rows.append({"g": src, "src": src, "a": segment_a(doing), "b": b, "me": me, "whole": whole, "halt": halt, "w_me": w_me})

    def talk(src, lines, doing):
        for line in lines:
            words = normalize(line).split()
            if len(words) < 2:
                continue
            d = doing()
            row(src, d, words, 0, None, 0)
            if rng.random() < 0.3:
                k = rng.randrange(1, len(words))
                row(src, d, words[:k], 0, None, 0, min(1.0, 0.25 * k))

    def commands(src, lines):
        for line in lines:
            words = normalize(line).split()
            if not words:
                continue
            doing = "nothing" if rng.random() < 0.7 else rng.choice(running)
            if doing != "nothing" and rng.random() < 0.15:
                doing += SOUND
            halt = None if HALTING.search(" ".join(words)) and doing != "nothing" else 0
            row(src, doing, words, 1, 1, halt)
            if len(words) > 1 and rng.random() < 0.8:
                k = rng.randrange(1, len(words))
                row(src, doing, words[:k], 1, None, halt, min(1.0, 0.25 * k))     # `whole` comes from the teacher

    room = lambda: "nothing" if rng.random() < 0.6 else rng.choice(running)        # noqa: E731
    def video():
        x = rng.random()
        return rng.choice(PLAYING) + SOUND if x < 0.45 else "nothing" + SOUND if x < 0.8 else "nothing"

    for name, fn in (("ami", lambda: talk("ami", ami(9000, rng), room)),
                     ("peoples", lambda: talk("peoples", peoples(4000, rng), video)),
                     ("youtube", lambda: talk("youtube", youtube(6000, rng), video)),
                     ("massive", lambda: commands("massive", massive(8000, rng))),
                     ("clinc", lambda: commands("clinc", clinc(4000, rng)))):
        before = len(rows)
        try:
            fn()
        except Exception as exc:                  # noqa: BLE001  (one source gone must be seen, not fatal)
            print(f"public data: {name} FAILED: {type(exc).__name__}: {exc}", flush=True)
        print(f"public data: {name} {len(rows) - before} rows", flush=True)
    before = len(rows)
    try:
        for text, finished in turns(rng):
            words = normalize(text).split()
            if words:
                row("turns", "nothing", words, None, finished, None)
    except Exception as exc:                      # noqa: BLE001
        print(f"public data: turns FAILED: {type(exc).__name__}: {exc}", flush=True)
    print(f"public data: turns {len(rows) - before} rows", flush=True)
    (folder / "rows_public.jsonl").write_text("".join(json.dumps(r, ensure_ascii=False) + "\n" for r in rows))


if __name__ == "__main__":
    build(Path(sys.argv[1]))
