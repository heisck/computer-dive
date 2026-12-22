#!/usr/bin/env python3
"""Fine-tunes a small encoder with three yes/no heads and exports it to ONNX int8. Made for a T4 (Colab); runs on a
CPU too, slowly. DIR holds rows_{train,tune,test}.jsonl (make_data.py), dev.jsonl, and rows_public.jsonl if wanted.

  python train.py DIR train minilm --seed 0 [--public] [--distil 0.4]     one run, checkpoint and scores in DIR/runs
  python train.py DIR mine RUN                                             mark the hard rows, list the teacher's questions
  python train.py DIR export RUN OUT                                       model.onnx, tokenizer.json, gate.json

`dev.jsonl` (hand-written) picks the run and the thresholds; the tune rows only fit the temperatures. heldout.jsonl is
never here.
"""
import argparse
import json
import math
import random
import subprocess
import sys
import time
from pathlib import Path

import numpy as np
import torch
from torch import nn
from transformers import AutoModel, AutoTokenizer

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))     # voice/, where dive_gate.py is
from dive_gate import HEADS, Gate, encode, normalize, segment_a          # noqa: E402

BASES = {   # name: (repository, licence)
    "minilm": ("sentence-transformers/all-MiniLM-L6-v2", "Apache-2.0"),
    "minilm12": ("sentence-transformers/all-MiniLM-L12-v2", "Apache-2.0"),
    "electra": ("google/electra-small-discriminator", "Apache-2.0"),
    "distilbert": ("distilbert/distilbert-base-uncased", "Apache-2.0"),
    "deberta": ("microsoft/deberta-v3-xsmall", "MIT"),
}
GPU = torch.cuda.is_available()
MARGIN = 1.0                    # logits kept between a "sure" cut and the worst dev example
PUBLIC_WEIGHT = 0.6             # of a public row beside a generated one (--public-weight)


PUBLIC_HALT = True              # --no-public-halt: public rows teach nothing about `halt`


class Heads(nn.Module):
    """[CLS] and the mean of all tokens, then one logit per question."""

    def __init__(self, base: str):
        super().__init__()
        self.encoder = AutoModel.from_pretrained(BASES[base][0], dtype=torch.float32, attn_implementation="eager")
        self.types = base != "distilbert" and getattr(self.encoder.config, "type_vocab_size", 0) > 1
        self.drop = nn.Dropout(0.15)
        self.out = nn.Linear(2 * self.encoder.config.hidden_size, len(HEADS))

    def forward(self, input_ids, attention_mask, token_type_ids):
        x = {"input_ids": input_ids, "attention_mask": attention_mask}
        if self.types:
            x["token_type_ids"] = token_type_ids
        h = self.encoder(**x).last_hidden_state
        m = attention_mask[..., None].to(h.dtype)
        return self.out(self.drop(torch.cat([h[:, 0], (h * m).sum(1) / m.sum(1)], dim=-1)))


def read(folder: Path, name: str) -> list[dict]:
    return [json.loads(x) for x in (folder / f"{name}.jsonl").read_text().splitlines()]


def target(r: dict, head: str, distil: float) -> tuple[float, float]:
    """(target, weight) of one head of one row: the label, softened by the teacher; the teacher alone where there is
    none and it is sure."""
    if head == "halt" and "src" in r and not PUBLIC_HALT:
        return 0.0, 0.0
    y, t = r.get(head), r.get(f"t_{head}")
    w = r.get("w_me", 1.0) if head == "me" else 1.0
    public = PUBLIC_WEIGHT if "src" in r else 1.0
    if r.get("hard"):
        w *= 1.5
    if y is not None:
        if t is not None and distil:
            if "src" in r and abs(t - y) > 0.9:      # public talk the teacher is sure is mislabelled
                return 0.0, 0.0
            y = (1 - distil) * y + distil * t
        return float(y), w * public
    if t is not None and distil and (t > 0.85 or t < 0.15):
        return float(t), 0.6 * w * public
    return 0.0, 0.0


def tensors(tok, rows, distil=0.0):
    out = []
    for r in rows:
        ids, types = encode(tok, r["a"], r["b"])
        yw = [target(r, h, distil) for h in HEADS]
        out.append((ids, types, [y for y, _ in yw], [w for _, w in yw]))
    return out


def collate(items):
    n = max(len(i[0]) for i in items)
    ids = torch.tensor([i[0] + [0] * (n - len(i[0])) for i in items])
    types = torch.tensor([i[1] + [0] * (n - len(i[1])) for i in items])
    mask = torch.tensor([[1] * len(i[0]) + [0] * (n - len(i[0])) for i in items])
    return ids, mask, types, torch.tensor([i[2] for i in items]), torch.tensor([i[3] for i in items])


class Bucketed:
    """Shuffled batches of texts of similar length."""

    def __init__(self, data, size, seed):
        self.data, self.size, self.rng = data, size, random.Random(seed)

    def __len__(self):
        return math.ceil(len(self.data) / self.size)

    def __iter__(self):
        order = list(range(len(self.data)))
        self.rng.shuffle(order)
        out = []
        for i in range(0, len(order), self.size * 50):
            chunk = sorted(order[i:i + self.size * 50], key=lambda k: len(self.data[k][0]))
            out += [chunk[j:j + self.size] for j in range(0, len(chunk), self.size)]
        self.rng.shuffle(out)
        yield from out


@torch.no_grad()
def logits(model, data, batch=512):
    model.eval()
    device = next(model.parameters()).device
    out = []
    for i in range(0, len(data), batch):
        ids, mask, types, _, _ = collate(data[i:i + batch])
        with torch.autocast("cuda", enabled=GPU):
            out.append(model(ids.to(device), mask.to(device), types.to(device)).float().cpu())
    return torch.cat(out).numpy()


def sigmoid(z):
    return 1 / (1 + np.exp(-z))


def scores(p, rows) -> dict:
    out = {}
    for i, h in enumerate(HEADS):
        known = [k for k, r in enumerate(rows) if r[h] is not None and (h != "halt" or not r["a"].startswith("nothing"))]
        y = np.array([rows[k][h] for k in known])
        out[h] = round(float(((p[known, i] >= 0.5) == (y >= 0.5)).mean()), 4)
    return out


def verdict(p, doing: str) -> str:
    me, whole, halt = p
    if me < 0.5:
        return "room"
    if doing and not doing.startswith("nothing") and halt >= 0.5:
        return "stop"
    return "you" if whole >= 0.5 else "more"


def dev_score(model, tok, folder: Path) -> dict:
    """The hand-written selection set, five classes."""
    hand = read(folder, "dev")
    data = [(*encode(tok, segment_a(x["doing"]), x["text"]), [0, 0, 0], [0, 0, 0]) for x in hand]
    p = sigmoid(logits(model, data))
    right = {"me": "you", "room": "room", "video": "room", "incomplete": "more", "halt": "stop"}
    ok = [verdict(q, x["doing"]) == right[x["class"]] for q, x in zip(p, hand)]
    out = {c: sum(o for o, x in zip(ok, hand) if x["class"] == c) for c in right}
    out["all"] = round(sum(ok) / len(ok), 3)
    out["lost"] = sum(verdict(q, x["doing"]) == "room" for q, x in zip(p, hand) if x["class"] not in ("room", "video"))
    return out


def pack(data, device):
    """All rows as padded tensors that live on the GPU: a batch is one index operation, nothing crosses the bus."""
    n = max(len(d[0]) for d in data)
    ids, types, mask = (torch.zeros((len(data), n), dtype=torch.long) for _ in range(3))
    for i, d in enumerate(data):
        k = len(d[0])
        ids[i, :k], types[i, :k], mask[i, :k] = torch.tensor(d[0]), torch.tensor(d[1]), 1
    y, w = torch.tensor([d[2] for d in data]), torch.tensor([d[3] for d in data])
    return [x.to(device) for x in (ids, mask, types, y, w)], [len(d[0]) for d in data]


def train(folder: Path, base: str, seed: int = 0, public: bool = False, distil: float = 0.0, epochs: int = 3,
          batch: int = 256, lr: float = 1e-4, compiled: bool = False) -> dict:
    torch.manual_seed(seed)
    random.seed(seed)
    tok = AutoTokenizer.from_pretrained(BASES[base][0]).backend_tokenizer
    rows = read(folder, "rows_train") + (read(folder, "rows_public") if public else [])
    data = [d for d in tensors(tok, rows, distil) if any(d[3])]
    device = "cuda" if GPU else "cpu"
    name = f"{base}-s{seed}{f'-pub{PUBLIC_WEIGHT:g}' if public else ''}{'-kd' if distil else ''}{'' if PUBLIC_HALT or not public else '-nh'}{'' if epochs <= 3 else f'-e{epochs}'}"
    model = Heads(base).to(device)
    model.train()
    fn = torch.compile(model, dynamic=True) if compiled else model
    (ids, mask, types, y, w), length = pack(data, device)
    no_decay = ("bias", "LayerNorm", "layer_norm")
    groups = [{"params": [p for n, p in model.named_parameters() if not any(k in n for k in no_decay)], "weight_decay": 0.05},
              {"params": [p for n, p in model.named_parameters() if any(k in n for k in no_decay)], "weight_decay": 0.0}]
    opt = torch.optim.AdamW(groups, lr=lr, fused=GPU)
    sampler = Bucketed(data, batch, seed)
    steps = epochs * len(sampler)
    sched = torch.optim.lr_scheduler.OneCycleLR(opt, lr, total_steps=steps + 1, pct_start=0.1, anneal_strategy="linear")
    scaler = torch.amp.GradScaler(enabled=GPU)
    t0 = time.time()
    for epoch in range(epochs):
        t = time.time()
        for idx in sampler:
            n = max(length[k] for k in idx)
            i = torch.tensor(idx, device=device)
            with torch.autocast("cuda", dtype=torch.float16, enabled=GPU):
                z = fn(ids[i, :n], mask[i, :n], types[i, :n])
                loss = (nn.functional.binary_cross_entropy_with_logits(z, y[i], reduction="none") * w[i]).sum() / w[i].sum()
            scaler.scale(loss).backward()
            scaler.unscale_(opt)
            nn.utils.clip_grad_norm_(model.parameters(), 1.0)
            scaler.step(opt)
            scaler.update()
            sched.step()
            opt.zero_grad(set_to_none=True)
        if GPU:
            torch.cuda.synchronize()
            used = subprocess.run(["nvidia-smi", "--query-gpu=memory.used,utilization.gpu", "--format=csv,noheader"],
                                  capture_output=True, text=True).stdout.strip()
            print(f"  {name} epoch {epoch + 1}/{epochs}: {time.time() - t:.1f}s, {len(sampler)} steps of {batch}, model on "
                  f"{next(model.parameters()).device}, data on {ids.device}, peak {torch.cuda.max_memory_allocated() / 2**30:.1f} "
                  f"GiB, nvidia-smi {used}", flush=True)
    result = {"base": base, "seed": seed, "public": PUBLIC_WEIGHT if public else 0, "distil": distil, "epochs": epochs, "rows": len(data),
              "seconds": round(time.time() - t0)}
    for split in ("tune", "test"):
        r = read(folder, f"rows_{split}")
        result[split] = scores(sigmoid(logits(model, tensors(tok, r))), r)
    result["dev"] = dev_score(model, tok, folder)
    out = folder / "runs"
    out.mkdir(exist_ok=True)
    torch.save(model.state_dict(), out / f"{name}.pt")
    result["run"] = name
    (out / f"{name}.json").write_text(json.dumps(result))
    print(json.dumps(result), flush=True)
    return result


def mine(folder: Path, run: str, cap: int = 16000) -> None:
    """Hard rows: where a first model is wrong or unsure. They are weighted up, and only they go to the teacher."""
    info = json.loads((folder / "runs" / f"{run}.json").read_text())
    tok = AutoTokenizer.from_pretrained(BASES[info["base"]][0]).backend_tokenizer
    model = Heads(info["base"])
    model.load_state_dict(torch.load(folder / "runs" / f"{run}.pt", weights_only=True, map_location="cpu"))
    model.to("cuda" if GPU else "cpu")
    found, files = [], {}
    for name in ("rows_train", "rows_public"):
        rows = files[name] = read(folder, name)
        p = sigmoid(logits(model, tensors(tok, rows)))
        for i, r in enumerate(rows):
            for k, h in enumerate(HEADS):
                if h == "halt" and r["a"].startswith("nothing"):
                    continue
                if r[h] is not None:
                    off = abs(float(p[i, k]) - r[h])
                elif h == "whole" and r["me"] == 1:
                    off = 0.5 - abs(float(p[i, k]) - 0.5) + 0.2       # no label: how unsure
                else:
                    continue
                if off > 0.25:
                    found.append((off, name, i, h))
                    r["hard"] = 1
    found.sort(reverse=True)
    for name, rows in files.items():
        (folder / f"{name}.jsonl").write_text("".join(json.dumps(r, ensure_ascii=False) + "\n" for r in rows))
    (folder / "questions.json").write_text(json.dumps([x[1:] for x in found[:cap]]))
    print(f"mined {len(found)} hard (row, head) pairs; the hardest {min(cap, len(found))} go to the teacher", flush=True)


# ------------------------------------------------------------------ calibration, thresholds, export
def temperatures(z, rows) -> list[float]:
    """One temperature per head, so that 0.99 means 99 in 100 (fitted on the tune rows)."""
    out = []
    for i, h in enumerate(HEADS):
        known = [k for k, r in enumerate(rows) if r[h] is not None and (h != "halt" or not r["a"].startswith("nothing"))]
        y = np.array([rows[k][h] for k in known], float)
        grid = np.linspace(0.5, 5.0, 91)
        loss = [-np.mean(y * np.log(sigmoid(z[known, i] / t) + 1e-9) + (1 - y) * np.log(1 - sigmoid(z[known, i] / t) + 1e-9)) for t in grid]
        out.append(float(round(grid[int(np.argmin(loss))], 3)))
    return out


def thresholds(p, hand) -> dict:
    """From the hand-written dev set only: each cut lies MARGIN logits beyond the worst example there, so a "sure"
    answer makes no mistake on it. A dropped request or a needless halt costs more than asking the listener."""
    z = np.log(np.clip(p, 1e-7, 1 - 1e-7) / np.clip(1 - p, 1e-7, 1))
    cls = np.array([x["class"] for x in hand])
    real = np.isin(cls, ["me", "incomplete", "halt"])            # said to the assistant
    running = np.array([not x["doing"].startswith("nothing") for x in hand])
    me, whole, halt = z.T
    cuts = {"me_lo": me[real].min() - MARGIN, "me_hi": me[~real].max() + MARGIN,
            "whole_lo": whole[cls == "me"].min() - MARGIN, "whole_hi": whole[cls == "incomplete"].max() + MARGIN,
            "halt_lo": halt[running & (cls == "halt")].min() - MARGIN, "halt_hi": halt[running & (cls != "halt")].max() + MARGIN}
    return {k: round(float(sigmoid(v)), 6) for k, v in cuts.items()}


def export(folder: Path, run: str, out: Path) -> None:
    from onnxruntime.quantization import QuantType, quantize_dynamic
    info = json.loads((folder / "runs" / f"{run}.json").read_text())
    base = info["base"]
    hf = AutoTokenizer.from_pretrained(BASES[base][0])
    model = Heads(base)
    model.load_state_dict(torch.load(folder / "runs" / f"{run}.pt", weights_only=True, map_location="cpu"))
    model.eval()
    tune = read(folder, "rows_tune")
    temps = temperatures(logits(model.cuda() if GPU else model, tensors(hf.backend_tokenizer, tune)), tune)
    model.cpu()
    with torch.no_grad():   # baked into the last layer: the runtime stays a plain sigmoid
        for i, t in enumerate(temps):
            model.out.weight[i] /= t
            model.out.bias[i] /= t
    out.mkdir(parents=True, exist_ok=True)
    full = folder / "runs" / f"{run}.onnx"
    names = ["input_ids", "attention_mask", "token_type_ids"]
    used = names if model.types else names[:2]

    class Wrapped(nn.Module):
        def __init__(self):
            super().__init__()
            self.m = model

        def forward(self, *x):
            return self.m(x[0], x[1], x[2] if len(x) > 2 else None)

    dummy = tuple(torch.ones((1, 12), dtype=torch.long) for _ in used)
    torch.onnx.export(Wrapped().eval(), dummy, str(full), input_names=used, output_names=["logits"], opset_version=17,
                      dynamic_axes={n: {0: "batch", 1: "length"} for n in used}, dynamo=False)
    # Gather: the word table is much of the model. reduce_range keeps CPUs without VNNI from saturating.
    quantize_dynamic(str(full), str(out / "model.onnx"), weight_type=QuantType.QInt8, per_channel=True,
                     reduce_range=True, op_types_to_quantize=["MatMul", "Gather"])
    hf.backend_tokenizer.save(str(out / "tokenizer.json"))
    (out / "gate.json").unlink(missing_ok=True)
    gate = Gate(out)                       # the file as it will run: thresholds are taken from int8, not from torch
    hand = read(folder, "dev")
    p = np.array([gate._run(segment_a(x["doing"]), normalize(x["text"])) for x in hand])
    meta = {"base": BASES[base][0], "licence": BASES[base][1], "run": info, "temperatures": temps,
            "thresholds": thresholds(p, hand)}
    test = read(folder, "rows_test")
    q = np.array([gate._run(r["a"], r["b"]) for r in test])
    meta["int8_test"] = scores(q, test)
    (out / "gate.json").write_text(json.dumps(meta, indent=1) + "\n")
    print(f"{out}/model.onnx {(out / 'model.onnx').stat().st_size / 1e6:.1f} MB", json.dumps(meta, indent=1), flush=True)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("folder", type=Path)
    ap.add_argument("what", choices=("train", "mine", "export"))
    ap.add_argument("name", help="train: the base; export: the run")
    ap.add_argument("out", nargs="?", type=Path)
    ap.add_argument("--seed", type=int, default=0)
    ap.add_argument("--public", action="store_true")
    ap.add_argument("--public-weight", type=float, default=PUBLIC_WEIGHT)
    ap.add_argument("--no-public-halt", action="store_true")
    ap.add_argument("--distil", type=float, default=0.0)
    ap.add_argument("--epochs", type=int, default=3)
    ap.add_argument("--batch", type=int, default=256)
    ap.add_argument("--lr", type=float, default=1e-4)
    a = ap.parse_args()
    globals().update(PUBLIC_WEIGHT=a.public_weight, PUBLIC_HALT=not a.no_public_halt)
    if a.what == "train":
        train(a.folder, a.name, a.seed, a.public, a.distil, a.epochs, a.batch, a.lr)
    elif a.what == "mine":
        mine(a.folder, a.name)
    else:
        export(a.folder, a.name, a.out)


if __name__ == "__main__":
    main()
