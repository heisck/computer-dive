"""Cuts out the sudden sounds the model learns from: `windows.npz`, 0.9 s around each, with what it was.

  python make_data.py                     # reads some 40 GB: for a machine with a fast line; needs pyarrow, fsspec, aiohttp, scipy, soundfile
From FSD50K (`Fhrozen/FSD50k`, clips labelled as a whole) and AudioSet Strong (`enyoukai/AudioSet-Strong`, sounds labelled with
their times). FSD50K's `eval` part is left alone: the finished model is measured on it.
"""
import csv
import io
import json
import random
import sys
import urllib.request
import zlib
from concurrent.futures import ThreadPoolExecutor
from math import gcd
from pathlib import Path

import fsspec
import numpy as np
import pyarrow.parquet as pq
import soundfile
from scipy.signal import resample_poly

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from dive_sounds import SR, Onsets  # noqa: E402

FSD = "https://huggingface.co/datasets/Fhrozen/FSD50k/resolve/main/"
STRONG = "https://datasets-server.huggingface.co/parquet?dataset=enyoukai/AudioSet-Strong"
KIND = {"Finger_snapping": 0, "Clapping": 1, "Knock": 2, "Doorbell": 3, "Finger snapping": 0, "Ding-dong": 3}
OTHER = 4
RARE = {"Finger snapping", "Knock", "Doorbell", "Ding-dong"}
#: too close to ours to be called something else
UNSURE = {"Applause", "Hands", "Door", "Bell", "Chime", "Slap, smack", "Percussion", "Clicking", "Music", "Human_group_actions"}
PRE, LONG = SR // 5, SR * 9 // 10
random.seed(0)


def mono(data):
    a, rate = soundfile.read(io.BytesIO(data), dtype="float32", always_2d=True)
    a = a.mean(1)[:rate * 10]
    if rate != SR:
        a = resample_poly(a, SR // gcd(SR, rate), rate // gcd(SR, rate))
    return a.astype(np.float32)


def cut(a, name, kind_at, most):
    """`kind_at(seconds)` says what began then, None for something not to learn from."""
    a = a / (np.abs(a).max() + 1e-6) * 0.5
    a = np.concatenate([np.zeros(SR // 2, np.float32), a, np.zeros(SR, np.float32)])
    a += np.random.default_rng(len(a)).standard_normal(len(a)).astype(np.float32) * 3e-4
    found = [(at, kind_at(at / SR - 0.5)) for at in Onsets().feed(a)]
    found = [f for f in found if f[1] is not None and f[0] >= PRE and f[0] - PRE + LONG <= len(a)]
    return [(name, k, (a[at - PRE:at - PRE + LONG] * 32000).astype(np.int16)) for at, k in random.sample(found, min(most, len(found)))]


def fetch(url):
    for _ in range(4):
        try:
            return urllib.request.urlopen(url, timeout=60).read()
        except OSError:
            pass


def fsd(row):
    labels = set(row["labels"].split(","))
    ours = {KIND[x] for x in labels if x in KIND}
    data = fetch(f"{FSD}clips/dev/{row['fname']}.wav")
    if not data or len(ours) > 1:
        return []
    kind = ours.pop() if ours else OTHER
    try:
        return cut(mono(data), "f" + row["fname"], lambda t: kind, 6 if kind < OTHER else 3)
    except Exception as e:                                                  # noqa: BLE001  (a clip that can't be read)
        print("skipped", row["fname"], e, flush=True)
        return []


def index():
    """Every AudioSet clip by file, in order: what is heard in it."""
    files = [f["url"] for f in json.loads(fetch(STRONG))["parquet_files"]]
    read = lambda url: pq.read_table(fsspec.filesystem("https").open(url), columns=["video_id", "events"]).to_pylist()  # noqa: E731
    with ThreadPoolExecutor(10) as pool:
        return dict(zip(files, pool.map(read, files)))


def strong(job):
    url, rows = job
    f = pq.ParquetFile(fsspec.filesystem("https").open(url, block_size=1 << 22), pre_buffer=True)
    out, first = [], 0
    for g in range(f.num_row_groups):
        n = f.metadata.row_group(g).num_rows
        part, first = rows[first:first + n], first + n
        # Each part is some 80 MB, so only those with a rare one are read; claps are common enough to come along.
        if not any(e["event_name"] in RARE for r in part for e in r["events"]):
            continue
        keep = {r["video_id"] for r in part if any(e["event_name"] in KIND for e in r["events"])}
        keep |= {r["video_id"] for r in random.sample(part, min(8, len(part)))}
        for row in f.read_row_group(g, columns=["video_id", "audio.bytes", "events"]).to_pylist():
            if row["video_id"] not in keep:
                continue

            def kind_at(t, events=row["events"]):
                on = {e["event_name"] for e in events if e["start"] - 0.06 <= t <= e["end"]}
                ours = {KIND[x] for x in on if x in KIND}
                return ours.pop() if len(ours) == 1 else None if ours or on & UNSURE else OTHER
            try:
                out += cut(mono(row["audio"]["bytes"]), "a" + row["video_id"], kind_at, 6)
            except Exception as e:                                          # noqa: BLE001
                print("skipped", row["video_id"], e, flush=True)
    print(url[-22:], len(out), flush=True)
    return out


def main():
    rows = list(csv.DictReader(io.StringIO(fetch(FSD + "labels/dev.csv").decode())))
    ours = [r for r in rows if set(r["labels"].split(",")) & KIND.keys()]
    rest = [r for r in rows if not set(r["labels"].split(",")) & (KIND.keys() | UNSURE)]
    clips = ours + random.sample(rest, 5000)
    jobs = {u: rs for u, rs in index().items() if any(e["event_name"] in RARE for r in rs for e in r["events"])}
    print(len(jobs), "AudioSet files", flush=True)
    with ThreadPoolExecutor(3) as few, ThreadPoolExecutor(6) as pool:
        b, a = few.map(strong, jobs.items()), pool.map(fsd, clips)
        got = [w for some in a for w in some] + [w for some in b for w in some]
    y = np.array([g[1] for g in got])
    print(len(got), "sounds:", np.bincount(y), "from", [len({g[0] for g in got if g[1] == k}) for k in range(5)], "clips")
    np.savez("windows.npz", x=np.stack([g[2] for g in got]), y=y, clip=np.array([zlib.crc32(g[0].encode()) for g in got]))


if __name__ == "__main__":
    main()
