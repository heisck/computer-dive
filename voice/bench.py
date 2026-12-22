#!/usr/bin/env python3
"""Replays the test clips at real time and reports latency, clause splitting and WER.

  stt/.venv/bin/python voice/bench.py [--fast|--sim] [--only youtube,stop] [--left-context 1.0] [--hold 0.3] [--threads 6] [-v]
  stt/.venv/bin/python voice/bench.py --pause 0.3 --pause 0.6        pauses mid-clause: how often they end the utterance
                                                                     (DIVE_GATE=1 in front: with the local gate, off otherwise)

Truth for timing comes from the clip itself: a whole-file decode gives the word positions, and the end of a clause is the
last loud 10 ms frame before the next word starts (the model's own word ends run early, so they are not used).
"""
import argparse
import difflib
import json
import os
import sys
import time
from pathlib import Path

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from dive_session import SR, Config, Session             # noqa: E402
from dive_stt import DEFAULT_THREADS                     # noqa: E402
from dive_text import make_word                          # noqa: E402
from dive_voice import Engine, read_wav                  # noqa: E402

CLIPS = Path(__file__).parent / "tests" / "clips"


def norm(text):
    return [w for w in (make_word(t, 0, 0).norm for t in text.replace(".com", " com").split()) if w]


def wer(ref, hyp):
    d = list(range(len(hyp) + 1))
    for i, r in enumerate(ref, 1):
        prev, d[0] = d[0], i
        for j, h in enumerate(hyp, 1):
            prev, d[j] = d[j], min(d[j] + 1, d[j - 1] + 1, prev + (r != h))
    return d[-1]


def loud_frames(audio):
    f = audio[: len(audio) // 160 * 160].reshape(-1, 160)
    rms = np.sqrt((f * f).mean(axis=1))
    return rms > max(0.015, 3 * float(np.median(rms[:40])))


def clause_ends(entry, audio, words):
    """Acoustic end (s) of each expected clause."""
    loud = loud_frames(audio)
    have = [w.norm for w in words]
    want = [t for c in entry["clauses"] for t in norm(c)]
    where = {}
    for a, b, n in difflib.SequenceMatcher(a=want, b=have, autojunk=False).get_matching_blocks():
        where.update({a + k: b + k for k in range(n)})
    ends, pos = [], 0
    for clause in entry["clauses"]:
        pos += len(norm(clause))
        j = next((where[i] for i in range(pos - 1, -1, -1) if i in where), len(words) - 1)
        lo = int(words[j].start * 100)
        hi = int(words[j + 1].start * 100) if j + 1 < len(words) else len(loud)
        idx = np.flatnonzero(loud[lo:hi])
        ends.append((lo + idx[-1] + 1) / 100 if idx.size else words[j].end)
    return ends


def simulate(engine, audio, emit, config, clock):
    """The real pipeline on a virtual clock: a decode arrives 40 ms + 100 ms per second of audio after it was asked for
    (what this i5 does with 4 threads when nothing else runs). Repeatable, and independent of machine load."""
    engine.vad.reset()
    audio = np.concatenate([audio, np.zeros(SR * 5 // 2, np.float32)])
    pending = []
    session = Session(emit, engine.vad, lambda job: pending.append(job), lambda: session.pos / SR, config,
                      gate=engine.gate)
    clock["now"] = session.now
    for i in range(0, len(audio), 320):
        session.feed(audio[i:i + 320])
        if pending and session.pos >= pending[0].end + SR * (0.04 + 0.1 * len(pending[0].audio) / SR):
            job = pending.pop()
            session.on_result(job, engine._decode(job))
    session.finish()


def utterances(engine, audio, config):
    """How many times the listener was told the speaker had finished."""
    got, clock = [], {}
    simulate(engine, audio, got.append, config, clock)
    return [m["text"] for m in got if m["t"] == "clause" and m["final"]]


def cut_offs(engine, manifest, seconds, config, verbose):
    """A pause put in the middle of each clause (simulated time): how often the utterance is closed there."""
    cut = tried = 0
    for entry in manifest:
        audio = read_wav(str(CLIPS / f"{entry['name']}.wav"))
        words = engine.stt.transcribe(audio)
        have = [w.norm for w in words]
        plain = None
        for clause in entry["clauses"]:
            want = norm(clause)
            found = [i for i in range(len(have) - len(want) + 1) if have[i:i + len(want)] == want]
            if len(want) < 2 or not found:
                continue
            j = found[0] + (len(want) + 1) // 2
            # the quietest 10 ms near where the next word starts
            lo = max(0, int((words[j].start - 0.08) * 100))
            frames = audio[lo * 160:(lo + 16) * 160]
            frames = frames[: len(frames) // 160 * 160].reshape(-1, 160)
            at = (lo + int((frames * frames).mean(axis=1).argmin())) * 160
            paused = np.concatenate([audio[:at], np.zeros(int(SR * seconds), np.float32), audio[at:]])
            plain = len(utterances(engine, audio, config)) if plain is None else plain
            got = utterances(engine, paused, config)
            tried += 1
            if len(got) > plain:
                cut += 1
                if verbose:
                    print(f"  cut in {entry['name']} after {' '.join(have[:j])!r}: {got}")
    print(f"pause of {seconds:.2f}s inside a clause: utterance closed there {cut} of {tried} times")


def pct(values, p):
    return f"{np.percentile(values, p):.0f}" if len(values) else "-"


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--fast", action="store_true", help="no real-time pacing: text results only, no latency")
    ap.add_argument("--sim", action="store_true", help="virtual clock with a fixed decode cost: repeatable latency estimate")
    ap.add_argument("--only")
    ap.add_argument("--pause", type=float, action="append",
                    help="instead: put a pause this long (s) inside each clause and count cut-offs; repeatable")
    ap.add_argument("--left-context", type=float, default=Config.left_context_s)
    ap.add_argument("--hold", type=float, default=Config.hold_s)
    ap.add_argument("--hotwords", default="", help="comma separated, added to the built-in list")
    ap.add_argument("--no-base-hotwords", action="store_true")
    ap.add_argument("--span", type=float, default=Config.agree_span_s)
    ap.add_argument("--first-decode", type=float, default=Config.first_decode_s)
    ap.add_argument("--sentence-silence", type=float)
    ap.add_argument("--threads", type=int, default=DEFAULT_THREADS)
    ap.add_argument("-v", "--verbose", action="store_true")
    args = ap.parse_args()
    manifest = json.loads((CLIPS / "manifest.json").read_text())
    if args.only:
        manifest = [m for m in manifest if m["name"] in args.only.split(",")]
    if args.sentence_silence:
        import dive_text
        dive_text.SENTENCE_SILENCE_S = args.sentence_silence
    engine = Engine(args.threads)
    sys.stdout.reconfigure(line_buffering=True)
    if args.no_base_hotwords:
        import dive_stt
        dive_stt.BASE_HOTWORDS = ()
    engine.stt.set_hotwords([w for w in args.hotwords.split(",") if w])
    if args.pause:
        config = Config(left_context_s=args.left_context, hold_s=args.hold, agree_span_s=args.span,
                        first_decode_s=args.first_decode)
        for seconds in args.pause:
            cut_offs(engine, manifest, seconds, config, args.verbose)
        return

    first, gaps, lag_mid, lag_final, reported = [], [], [], [], []
    errs = base_errs = refs = right = total = hit = want = 0
    wrong = []
    for entry in manifest:
        audio = read_wav(str(CLIPS / f"{entry['name']}.wav"))
        full = engine.stt.transcribe(audio)
        ends = clause_ends(entry, audio, full) if entry["clauses"] else []
        got = []

        clock = {"now": lambda: engine.clock.now()}

        def emit(m):
            got.append((None if args.fast else clock["now"](), m))

        config = Config(left_context_s=args.left_context, hold_s=args.hold, agree_span_s=args.span,
                        first_decode_s=args.first_decode)
        if args.sim:
            simulate(engine, audio, emit, config, clock)
        else:
            engine.run_file(audio, emit, realtime=not args.fast, config=config)
        partials = [(t, m) for t, m in got if m["t"] == "partial"]
        clauses = [(t, m) for t, m in got if m["t"] == "clause"]
        last_stable = {m["utt"]: m["stable"] for _, m in partials}
        hyp = norm(" ".join(last_stable[u] for u in sorted(last_stable)))
        ref = norm(entry["text"])
        errs += wer(ref, hyp)
        base_errs += wer(ref, norm(" ".join(w.text for w in full)))
        refs += len(ref)
        texts = [" ".join(norm(m["text"])) for _, m in clauses]
        expect = [" ".join(norm(c)) for c in entry["clauses"]]
        total += 1
        want += len(expect)
        hit += sum(b.size for b in difflib.SequenceMatcher(a=expect, b=texts, autojunk=False).get_matching_blocks())
        if len(texts) == len(expect):
            right += 1
        else:
            wrong.append(f"  {entry['name']}: expected {expect}\n  {' ' * len(entry['name'])}  got      {texts}")
        if args.verbose:
            print(f"{entry['name']:12s} {[m['text'] for _, m in clauses]}")
        if args.fast or not expect:
            continue
        onset = np.flatnonzero(loud_frames(audio))
        if partials and onset.size:
            first.append((partials[0][0] - onset[0] / 100) * 1000)
        for (ta, a), (tb, b) in zip(partials, partials[1:]):
            if a["utt"] == b["utt"] and not any(m["t"] == "vad" and not m["speaking"] and ta < t <= tb for t, m in got):
                gaps.append((tb - ta) * 1000)
        # match emitted clauses to expected ones by text, so one missed split does not shift every later number
        sm = difflib.SequenceMatcher(a=norm(" | ".join(expect)), b=norm(" | ".join(texts)), autojunk=False)
        ends_of = {}
        pos = 0
        for i, c in enumerate(expect):
            pos += len(norm(c))
            ends_of[pos - 1] = ends[i]
        to_ref = {}
        for a, b, n in sm.get_matching_blocks():
            to_ref.update({b + k: a + k for k in range(n)})
        pos = 0
        for (t, m), text in zip(clauses, texts):
            pos += len(norm(text))
            k = to_ref.get(pos - 1)
            if k in ends_of:
                lag = (t - ends_of[k]) * 1000
                (lag_final if m["final"] else lag_mid).append(lag)
                reported.append(m["lag_ms"])
                if args.verbose:
                    print(f"             lag {lag:5.0f} ms (reported {m['lag_ms']}) final={m['final']} {m['text']!r}")

    if args.sim:
        print("\nSIMULATED TIME (decode = 40 ms + 100 ms per s of audio); decode ms below is wall clock and load-dependent")
    print(f"\nclips {total}, left context {args.left_context}s, hold {args.hold}s, span {args.span}s, threads {args.threads}, "
          f"load {os.getloadavg()[0]:.1f}")
    print(f"WER streaming {100 * errs / max(refs, 1):.1f}%  whole-file {100 * base_errs / max(refs, 1):.1f}%  "
          f"({errs} / {base_errs} errors in {refs} words)")
    print(f"clause count right on {right}/{total} clips; clauses word-for-word right {hit}/{want}")
    for line in wrong:
        print(line)
    d = engine.decode_ms
    print(f"decode ms            p50 {pct(d, 50)}  p95 {pct(d, 95)}  n={len(d)}")
    if not args.fast:
        for name, v in (("first partial ms", first), ("partial gap ms", gaps), ("clause lag ms", lag_mid + lag_final),
                        ("  mid-speech", lag_mid), ("  final", lag_final), ("  lag_ms as sent", reported)):
            print(f"{name:20s} p50 {pct(v, 50)}  p95 {pct(v, 95)}  n={len(v)}")


if __name__ == "__main__":
    main()
    sys.stdout.flush()
    os._exit(0)
