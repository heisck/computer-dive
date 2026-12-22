"""The local gate: is this said to the assistant, is it a whole instruction, does it mean halt?

A small encoder (voice/gate/model, trained by voice/gate/train.py) read on every partial and clause, meant to spare
the cloud listener what is plainly room talk. The model there now did not pass (voice/gate/README.md), so the voice
process leaves it off. `python voice/dive_gate.py "open youtube" [doing]` judges one line.
"""
from __future__ import annotations

import json
import os
import re
import sys
from functools import lru_cache
from pathlib import Path

import numpy as np

MODEL_DIR = Path(os.environ.get("DIVE_GATE_DIR", Path(__file__).resolve().parent / "gate" / "model"))
HEADS = ("me", "whole", "halt")
#: what the core tells its listener when the running work came from earlier in this same sentence
SAME = "the first part of this very sentence, which they are still saying"
THREADS = 2
MAX_A, MAX_B = 40, 64           # tokens of context and of words; the newest words matter most


def normalize(text: str) -> str:
    """Lowercase words only: the recogniser's capitals and full stops say nothing about who is being spoken to."""
    text = text.lower().replace("’", "'")
    return " ".join(re.sub(r"[^\w']+", " ", text).replace("_", " ").split())


def segment_a(doing: str, earlier: str = "") -> str:
    """The first half of the pair: what is running, then what this utterance has already said."""
    a = " ".join(doing.split()).lower() or "nothing"
    earlier = normalize(earlier)
    return f"{a} ; they had just said: {earlier}" if earlier else a


def encode(tokenizer, a: str, b: str) -> tuple[list[int], list[int]]:
    """(ids, token types) of [CLS] a [SEP] b [SEP]; long context keeps both ends, long speech keeps its end."""
    # some tokenizer.json files pad every text to a fixed length; the "last tokens" of that would be all padding
    tokenizer.no_padding()
    tokenizer.no_truncation()
    cls, sep = tokenizer.token_to_id("[CLS]"), tokenizer.token_to_id("[SEP]")
    x = tokenizer.encode(a, add_special_tokens=False).ids
    if len(x) > MAX_A:
        x = x[:MAX_A // 2] + x[-(MAX_A - MAX_A // 2):]
    y = tokenizer.encode(normalize(b), add_special_tokens=False).ids[-MAX_B:]
    first = [cls, *x, sep]
    return first + y + [sep], [0] * len(first) + [1] * (len(y) + 1)


def decide(p: dict, doing: str, thresholds: dict) -> str | None:
    """The listener's answer ("room", "stop", "you" or "more") when the gate is sure enough to give it, else None."""
    t = thresholds
    if "their rule:" in doing.lower():      # the user's own rule on who is meant; the gate never learned to follow one
        return None
    if p["me"] <= t["me_lo"]:
        return "room"
    if p["me"] < t["me_hi"]:
        return None
    if doing and not doing.startswith("nothing"):
        if p["halt"] >= t["halt_hi"]:
            return "stop"
        if p["halt"] > t["halt_lo"]:
            return None
    return "you" if p["whole"] >= t["whole_hi"] else "more" if p["whole"] <= t["whole_lo"] else None


class Gate:
    def __init__(self, path: Path = MODEL_DIR, threads: int = THREADS):
        import onnxruntime as ort
        from tokenizers import Tokenizer
        self.tokenizer = Tokenizer.from_file(str(path / "tokenizer.json"))
        opts = ort.SessionOptions()
        opts.intra_op_num_threads, opts.inter_op_num_threads = threads, 1
        # idle threads that spin would take the CPU the recogniser is using
        opts.add_session_config_entry("session.intra_op.allow_spinning", "0")
        self.session = ort.InferenceSession(str(path / "model.onnx"), sess_options=opts,
                                            providers=["CPUExecutionProvider"])
        self.inputs = {i.name for i in self.session.get_inputs()}     # some encoders take no token types
        meta = path / "gate.json"
        self.meta = json.loads(meta.read_text()) if meta.exists() else {}
        self._judge = lru_cache(maxsize=256)(self._run)     # partials often repeat the same words
        self._run("nothing", "hello")                       # the first run is slow

    def _run(self, a: str, b: str) -> tuple[float, ...]:
        ids, types = encode(self.tokenizer, a, b)
        x = np.array([ids], np.int64)
        feed = {"input_ids": x, "attention_mask": np.ones_like(x), "token_type_ids": np.array([types], np.int64)}
        logits = self.session.run(None, {k: v for k, v in feed.items() if k in self.inputs})[0][0]
        return tuple(float(p) for p in 1 / (1 + np.exp(-logits)))

    def sure_whole(self, p: float) -> bool | None:
        """True / False when `whole` = p is past a threshold, None when the gate doesn't know."""
        t = self.meta.get("thresholds", {})
        return True if p >= t.get("whole_hi", 2) else False if p <= t.get("whole_lo", -1) else None

    def judge(self, text: str, doing: str = "", earlier: str = "") -> dict:
        return {k: round(p, 3) for k, p in zip(HEADS, self._judge(segment_a(doing, earlier), normalize(text)))}

    def sure(self, text: str, doing: str = "", earlier: str = "") -> str | None:
        """The verdict when no listener is needed (see decide). Cached with judge: one inference for both.
        Only the verdicts listed under "answers" in gate.json: a model answers none until it has passed on
        heldout.jsonl (gate/README.md), and export never lists any."""
        t = self.meta.get("thresholds")
        p = dict(zip(HEADS, self._judge(segment_a(doing, earlier), normalize(text))))
        got = decide(p, doing, t) if t else None
        return got if got in self.meta.get("answers", ()) else None


def load() -> Gate | None:
    """The gate for the live voice process, or None with one line on stderr saying why; the core then asks its listener.

    A model that gate.json does not clear to answer anything is left unloaded. DIVE_GATE=1 loads it all the same
    (scores in the messages, longer waits on unfinished sentences, still no "sure"); DIVE_GATE=0 never loads."""
    asked = os.environ.get("DIVE_GATE")
    if asked == "0":
        return None
    try:
        if asked != "1" and not json.loads((MODEL_DIR / "gate.json").read_text()).get("answers"):
            print(f'dive-gate: off: the model in {MODEL_DIR} is not cleared to answer anything (no "answers" in '
                  f"gate.json); DIVE_GATE=1 loads it anyway", file=sys.stderr, flush=True)
            return None
        return Gate(MODEL_DIR)
    except Exception as exc:                                 # noqa: BLE001  (speech must work without the gate)
        why = " ".join(str(exc).split())[:300]
        print(f"dive-gate: off, every sentence goes to the cloud listener: cannot load {MODEL_DIR}: "
              f"{type(exc).__name__}: {why}", file=sys.stderr, flush=True)
        return None


_gate: Gate | None = None


def judge(text: str, doing: str = "") -> dict:
    """{"me": p, "whole": p, "halt": p} for these words while the assistant is doing `doing` ("" = nothing)."""
    global _gate
    if _gate is None:
        _gate = Gate()
    return _gate.judge(text, doing)


if __name__ == "__main__":
    if len(sys.argv) < 2:
        raise SystemExit(__doc__)
    print(json.dumps(judge(sys.argv[1], sys.argv[2] if len(sys.argv) > 2 else "")))
