"""How well and how fast the local gate judges speech. No desktop, no microphone, no subscription; well under a minute.
    stt/.venv/bin/python tests/gate.py [-v]     -v lists the CASES it gets wrong

Two sets the training never saw: the test scenarios of voice/gate/data.jsonl, and the CASES of tests/ear.py."""
import os
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path[:0] = [str(ROOT / "voice"), str(ROOT / "voice/gate")]

import dive_gate  # noqa: E402
import make_data  # noqa: E402
from dive_gate import HEADS, decide, normalize, segment_a  # noqa: E402

HALF = {f"{h}_{end}": 0.5 for h in HEADS for end in ("lo", "hi")}   # thresholds that never say "unsure"
#: what each listener verdict says about the heads; a head that is absent is not scored
MEANS = {"you": {"me": 1, "whole": 1, "halt": 0}, "more": {"me": 1, "whole": 0, "halt": 0},
         "room": {"me": 0}, "stop": {"me": 1, "halt": 1}}


def idle(a: str) -> bool:
    return not a or a.startswith("nothing")


def pct(values, p):
    v = sorted(values)
    return v[min(len(v) - 1, int(len(v) * p / 100))]


def judged(gate, pairs):
    """[{head: p}] and the time of each, without the cache."""
    out, ms = [], []
    for a, b in pairs:
        t = time.perf_counter()
        p = gate._run(a, b)
        ms.append((time.perf_counter() - t) * 1000)
        out.append(dict(zip(HEADS, p)))
    return out, ms


def head_table(title, truths, probs, thresholds):
    """truths: one set of allowed values per head per row (empty = not scored)."""
    print(f"\n{title}")
    print(f"  {'head':6s} {'rows':>5s} {'right at 0.5':>12s} | {'sure (no cloud)':>15s} {'right when sure':>15s}   thresholds")
    for h in HEADS:
        rows = [(t[h], p[h]) for t, p in zip(truths, probs) if t.get(h)]
        hi, lo = thresholds[f"{h}_hi"], thresholds[f"{h}_lo"]
        sure = [(t, p) for t, p in rows if p >= hi or p <= lo]
        right = sum(int(p >= 0.5) in t for t, p in rows) / len(rows)
        right_sure = sum(int(p >= hi) in t for t, p in sure) / max(1, len(sure))
        print(f"  {h:6s} {len(rows):5d} {right:12.1%} | {len(sure) / len(rows):15.1%} {right_sure:15.1%}   "
              f"no <= {lo:g}, yes >= {hi:g}")


def verdicts(title, rows, probs, thresholds):
    """rows: (allowed verdicts, doing, what to show). The decisions as the core would take them."""
    plain = [decide(p, d, HALF) for p, (_, d, _) in zip(probs, rows)]
    sure = [decide(p, d, thresholds) for p, (_, d, _) in zip(probs, rows)]
    taken = [(s, ok) for s, (ok, _, _) in zip(sure, rows) if s]
    lost = sum(s == "room" and "room" not in ok for s, ok in taken)
    halts = sum(s == "stop" and "stop" not in ok for s, ok in taken)
    print(f"{title}: forced verdict right {sum(g in ok for g, (ok, _, _) in zip(plain, rows)) / len(rows):.1%}; "
          f"decided without the cloud {len(taken) / len(rows):.1%}, of which right "
          f"{sum(s in ok for s, ok in taken) / max(1, len(taken)):.1%} "
          f"(requests dropped as room talk {lost}, false halts {halts})")
    return plain, sure


def main():
    try:
        gate = dive_gate.Gate()
    except Exception as exc:                                 # noqa: BLE001
        sys.exit(f"tests/gate.py: cannot load the gate in {dive_gate.MODEL_DIR}: {type(exc).__name__}: {exc}")
    meta, thresholds = gate.meta, gate.meta["thresholds"]
    size = (dive_gate.MODEL_DIR / "model.onnx").stat().st_size / 1e6
    print(f"gate: {meta['base']} ({meta['licence']}), run {meta['run']['run']}, model.onnx {size:.0f} MB, "
          f"{dive_gate.THREADS} threads")

    rows = make_data.rows_of(make_data.load(), "test")
    probs, ms = judged(gate, [(r["a"], r["b"]) for r in rows])
    truths = [{h: {r[h]} if r[h] is not None and (h != "halt" or not idle(r["a"])) else set() for h in HEADS}
              for r in rows]
    head_table(f"test scenarios of data.jsonl ({len(rows)} rows, generated speech)", truths, probs, thresholds)
    whole_rows = []
    for r, p in zip(rows, probs):
        truth = "room" if not r["me"] else "stop" if r["halt"] == 1 and not idle(r["a"]) else \
            None if r["whole"] is None else "you" if r["whole"] else "more"
        if truth:
            whole_rows.append(((truth,), r["a"], p))
    verdicts("  verdicts", [(ok, a, "") for ok, a, _ in whole_rows], [p for _, _, p in whole_rows], thresholds)

    cases = make_data.cases_full()
    probs, case_ms = judged(gate, [(segment_a(doing), normalize(text)) for doing, text, _ in cases])
    truths = []
    for doing, _, fine in cases:
        allowed = [MEANS[v] for v in fine.split()]
        truths.append({h: {m[h] for m in allowed if h in m} if all(h in m for m in allowed) else set() for h in HEADS})
        if idle(doing):
            truths[-1]["halt"] = set()
    head_table(f"tests/ear.py CASES ({len(cases)} sentences)", truths, probs, thresholds)
    shown = [(tuple(fine.split()), segment_a(doing), text) for doing, text, fine in cases]
    plain, sure = verdicts("  verdicts", shown, probs, thresholds)
    if "-v" in sys.argv:
        for (ok, a, text), got, s, p in zip(shown, plain, sure, probs):
            if got not in ok:
                print(f"      want {'/'.join(ok):8s} got {got:5s} (sure: {s or '-'}) "
                      f"me {p['me']:.2f} whole {p['whole']:.2f} halt {p['halt']:.2f}  {text!r}  [{a[:40]}]")

    ms += case_ms
    print(f"\nlatency per sentence, {len(ms)} sentences: p50 {pct(ms, 50):.1f} ms, p95 {pct(ms, 95):.1f} ms, "
          f"max {max(ms):.0f} ms (load average {os.getloadavg()[0]:.1f}, {os.cpu_count()} CPU threads)")


if __name__ == "__main__":
    main()
    sys.stdout.flush()
    os._exit(0)
