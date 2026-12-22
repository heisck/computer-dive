#!/usr/bin/env python3
"""A large open model (Apache-2.0) answers the gate's three questions; the small model learns from its probabilities.

  python teacher.py DIR          adds t_me / t_whole / t_halt to the hard rows listed in questions.json (GPU)
"""
import json
import sys
import time
from pathlib import Path

import torch

MODEL = "Qwen/Qwen3-8B"
SYSTEM = """A voice assistant operates the user's computer. Its microphone is always on, so it hears the user giving it
instructions or asking things, people talking to each other or on the phone, and sound from videos. People rarely call
the assistant by name. You get what the assistant is doing and the words heard so far, often cut off. Answer the
question with one word: yes or no."""
QUESTIONS = {
    "me": "Were these words said to the assistant (not to a person, not about people's own lives, not from a video)?",
    "whole": "Do the words so far already make a complete instruction or question that could be carried out as it "
             "stands (not cut off in the middle)?",
    "halt": "Is the speaker objecting to, taking back or changing what the assistant is doing right now, so that it "
            "should halt at once?",
}


def load():
    from transformers import AutoModelForCausalLM, AutoTokenizer, BitsAndBytesConfig
    tok = AutoTokenizer.from_pretrained(MODEL, padding_side="left")
    model = AutoModelForCausalLM.from_pretrained(
        MODEL, device_map="cuda", dtype=torch.float16, attn_implementation="sdpa",
        quantization_config=BitsAndBytesConfig(load_in_4bit=True, bnb_4bit_quant_type="nf4",
                                               bnb_4bit_compute_dtype=torch.float16)).eval()
    ids = lambda words: sorted({tok.encode(w, add_special_tokens=False)[0] for w in words})     # noqa: E731
    return tok, model, ids(["yes", "Yes", " yes", " Yes"]), ids(["no", "No", " no", " No"])


@torch.inference_mode()
def ask(teacher, items: list[tuple[str, str, str]], batch: int = 48) -> list[float]:
    """P(yes) for each (head, doing, words)."""
    tok, model, yes, no = teacher
    prompts = [tok.apply_chat_template(
        [{"role": "system", "content": SYSTEM},
         {"role": "user", "content": f"Doing: {a}\nHeard: {b}\nQuestion: {QUESTIONS[h]}"}],
        tokenize=False, add_generation_prompt=True, enable_thinking=False) for h, a, b in items]
    order = sorted(range(len(items)), key=lambda i: len(prompts[i]))       # less padding
    out = [0.0] * len(items)
    t = time.time()
    for n, start in enumerate(range(0, len(order), batch)):
        idx = order[start:start + batch]
        x = tok([prompts[i] for i in idx], return_tensors="pt", padding=True, add_special_tokens=False).to("cuda")
        logits = model(**x, logits_to_keep=1).logits[:, -1].float()
        y, m = logits[:, yes].logsumexp(-1), logits[:, no].logsumexp(-1)
        for i, p in zip(idx, torch.sigmoid(y - m).tolist()):
            out[i] = p
        if n % 100 == 99:
            done = start + len(idx)
            print(f"  teacher {done}/{len(items)}, {done / (time.time() - t):.0f} questions/s", flush=True)
    return out


def check(teacher, folder: Path, n: int = 300) -> dict:
    """How often the teacher agrees with the generated labels: whether it is worth learning from."""
    rows = [json.loads(x) for x in (folder / "rows_tune.jsonl").read_text().splitlines()]
    out = {}
    for head in QUESTIONS:
        some = [r for r in rows if r[head] is not None and (head != "halt" or not r["a"].startswith("nothing"))][:n]
        p = ask(teacher, [(head, r["a"], r["b"]) for r in some])
        out[head] = round(sum((q >= 0.5) == bool(r[head]) for q, r in zip(p, some)) / len(some), 3)
    return out


def label(teacher, folder: Path) -> None:
    """Answers the questions `train.py mine` listed in questions.json: [file, row, head]."""
    wanted = json.loads((folder / "questions.json").read_text())
    files = {name: [json.loads(x) for x in (folder / f"{name}.jsonl").read_text().splitlines()]
             for name in {w[0] for w in wanted}}
    print(f"teacher: {len(wanted)} questions", flush=True)
    answers = ask(teacher, [(h, files[name][i]["a"], files[name][i]["b"]) for name, i, h in wanted])
    for (name, i, h), p in zip(wanted, answers):
        files[name][i][f"t_{h}"] = round(p, 3)
    for name, rows in files.items():
        (folder / f"{name}.jsonl").write_text("".join(json.dumps(r, ensure_ascii=False) + "\n" for r in rows))


if __name__ == "__main__":
    folder = Path(sys.argv[1])
    t = load()
    print("teacher agreement with generated labels:", check(t, folder), flush=True)
    label(t, folder)
