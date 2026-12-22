#!/usr/bin/env python3
"""Writes data.jsonl (generated utterances with marks) and turns it into labelled training rows.

  stt/.venv/bin/python voice/gate/make_data.py --generate [--calls 46 --jobs 6]   ask Claude (your subscription)
  stt/.venv/bin/python voice/gate/make_data.py                                    rebuild data.jsonl from saved answers

A line of data.jsonl: {"g": scenario, "doing": …, "to": "me"|"room", "say": [clause, …]}. In a clause, `|` follows a
word where the words so far can already be carried out, `!` a word from which it is clear the running work should halt.
`examples()` expands these lines into (doing, words) rows with word-by-word prefixes. Labels are None where unknown.
"""
import argparse
import ast
import concurrent.futures
import difflib
import hashlib
import json
import os
import random
import re
import shutil
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from dive_gate import SAME, normalize, segment_a          # noqa: E402
from dive_text import VERBS                               # noqa: E402

DATA = HERE / "data.jsonl"
RAW = Path.home() / ".cache/computer-dive/gate-train/raw"
CASES_FILE = HERE.parent.parent / "tests" / "ear.py"
MODEL = "claude-sonnet-5-6"
SOUND = " (Sound is playing on the computer; these words may come from it.)"

# ------------------------------------------------------------------ prompts
SYSTEM = "You write training data for a small speech classifier. You output only JSON lines: no prose, no code fences."

TASK = """A voice assistant operates the user's computer (browser, apps, files, windows, settings, media, mail, chat apps,
search, drawing on the screen, explaining what is on screen, games, small screen programs). Its microphone is always on, so
it also hears people talking to each other, phone calls, and TV or video sound. Write what it would hear, as a speech
recogniser would transcribe it: lowercase or lightly punctuated, with fillers, restarts, repeated words and now and then a
misheard word.

One JSON object per line:
{{"s":7,"doing":"nothing","to":"me","say":["open the camera|","and take a picture|"]}}

- s: scenario number. A scenario is one situation: the same doing, about 4 different utterances (mix of to=me and to=room,
  and of halting and not halting where something is running). Write {scenarios} scenarios.
- doing: what the assistant is doing right now. One of: "nothing"; a short description of the running request, worded as
  the user's request or as an activity (e.g. "find a cheap flight to kumasi", "typing the minutes into the document");
  "nothing; just finished: <request> → <short reply>"; or "SAME", meaning the assistant already started on the first part
  of the very sentence the user is still saying.
- to: "me" = said to the assistant (commands, questions, answers, game moves; people rarely name it, so a bare
  instruction a computer could deal with is for it). "room" = said to a person, about people's own lives, one side of a
  phone call, or sound from TV/video.
- say: the utterance as one or more clauses (split where one instruction ends and the next begins).

Marks inside the text of a clause, placed directly after a word:
- "|" : counting from the very start of the utterance, the words up to here already make a complete instruction, question
  or answer that could be acted on as it stands. Put it at EVERY such point, e.g. "send a message to esi| saying i'm
  running late|". "i want you to open", "and then i want you to", "search for the", "can you" get no mark. A false start
  or half sentence has no mark at its end. (For to=room, mark complete sentences the same way.)
- "!" : put after the FIRST word by which it is clear the speaker wants the running work to halt ("oh forget! the
  flight"): they object, take it back, or want something else instead. Any wording counts, including indirect ones.
  Only for to=me while something is running. Every halting line needs one.
  Additions ("and also…"), answers, speeding up, praise, "don't stop", and unrelated extra requests are NOT halting.

Make every line different in wording, length (2 to 40 words) and opening. Use invented names and places only, no real
personal data. Do not reuse the example phrases above.

This batch — focus: {focus}
Speakers: {dialect}
"""

FOCUS = {
    "commands": "clear commands when nothing is running, over many different apps and tasks; a few room-talk lines for contrast",
    "ramble": "long rambling users giving instructions ('so what i want you to do is, like, …'), with self-corrections before "
              "anything has run, many clauses, and filler; include unfinished versions that trail off",
    "questions": "questions and lookups for the assistant (facts, weather, prices, what is on screen, explain this), and "
                 "questions people ask EACH OTHER that sound similar",
    "halt": "something is running and the user objects, takes it back or changes their mind, in very varied and indirect "
            "wording (not only 'stop'); also some lines in the same situation that do not halt, and room talk with 'no', 'stop', 'wait'",
    "keep": "something is running and the user adds, answers a question, tweaks (faster, bigger, a different number), "
            "encourages, or asks for an unrelated extra thing; NONE of these halt. Also a few that do halt, and some room talk",
    "home": "people at home talking to each other with words that sound like computer commands (open, close, play, stop, "
            "turn off, send, search, go back, delete, click) but about doors, food, children, chores, bodies, cars; mostly room, "
            "some real commands to the assistant for contrast",
    "phone": "one side of phone calls and conversations about people's lives, work, money, news, plans and gossip, including "
             "'can you send it to me' said to the person on the phone; mostly room, a few commands to the assistant for contrast",
    "tv": "sound from TV, radio, films, adverts, sports commentary, tutorials and youtube videos (narrators saying things like "
          "'now go to settings', 'hit subscribe'); doing is often something like playing a video; mostly room, a few real "
          "interruptions from the user for contrast",
    "same": "doing is always \"SAME\": the rest of a long sentence whose beginning the assistant already started on. Lines are "
            "either the whole sentence so far or only its later part ('and then …'); almost all continue without halting, "
            "about one in eight changes their mind mid-sentence ('…no wait, not that')",
    "games": "playing a game with the assistant (moves, positions, turns) and controlling a running screen program "
             "(faster, left a bit, that's enough, five not six); plus family talk in the same room",
    "fragments": "very short and unfinished speech: false starts, half sentences, lone words, 'um', 'so', 'i want you to', "
                 "'can you just', trailing 'the', both to the assistant and to people; plus their finished versions",
}
#: how many of each, in the order they are asked for
PLAN = ["halt", "keep", "home", "commands", "ramble", "tv", "phone", "halt", "questions", "same", "keep", "home",
        "fragments", "halt", "commands", "tv", "games", "ramble", "halt", "keep", "home", "phone", "same", "fragments",
        "halt", "commands", "questions", "ramble", "halt", "keep", "home", "tv", "commands", "same", "halt", "fragments",
        "phone", "ramble", "games", "keep", "home", "halt", "commands", "questions", "tv", "halt"]
DIALECTS = ["Ghanaian English (with some local turns of phrase)", "Indian English", "British English", "American English",
            "Nigerian and other West African English", "a mix: Ghanaian, Indian, British and American speakers"]


def prompt(i: int) -> str:
    return TASK.format(scenarios=30, focus=FOCUS[PLAN[i % len(PLAN)]], dialect=DIALECTS[i % len(DIALECTS)])


def generate(i: int) -> str:
    out = RAW / f"c{i:02d}.jsonl"
    if out.exists() and out.stat().st_size > 2000:
        return f"c{i:02d} already there"
    t = time.time()
    r = subprocess.run(["claude", "-p", "--model", MODEL, "--setting-sources", "", "--tools", "", "--strict-mcp-config",
                        "--no-session-persistence", "--system-prompt", SYSTEM],
                       input=prompt(i), capture_output=True, text=True, cwd=RAW.parent, timeout=900)
    if r.returncode != 0:
        return f"c{i:02d} FAILED ({r.returncode}): {(r.stderr or r.stdout)[:300]}"
    out.write_text(r.stdout)
    return f"c{i:02d} {PLAN[i % len(PLAN)]}: {r.stdout.count(chr(10))} lines in {time.time() - t:.0f} s"


# ------------------------------------------------------------------ the held-out test must not leak in
def cases_full() -> list[tuple[str, str, str]]:
    """CASES of tests/ear.py as (doing, words, fine verdicts), taken from its assignments without running it."""
    names: dict = {"__builtins__": {}}
    for node in ast.parse(CASES_FILE.read_text()).body:
        if isinstance(node, ast.Assign):
            try:
                exec(compile(ast.Module([node], []), str(CASES_FILE), "exec"), names)
            except NameError:                            # its lines that read the command line and the prompt
                continue
            if "CASES" in names:
                return names["CASES"]
    raise SystemExit(f"make_data: no CASES list found in {CASES_FILE}")


def cases() -> list[str]:
    return [normalize(text) for _, text, _ in cases_full()]


def hand_set(name: str) -> list[dict]:
    """Hand-written sentences, filtered out of the training data like the CASES: `dev` picks the model,
    `heldout` is only for the final comparison."""
    return [json.loads(line) for line in (HERE / f"{name}.jsonl").read_text().splitlines()]


def too_close(text: str, held_out: list[str]) -> bool:
    a = text.split()
    for case in held_out:
        b = case.split()
        if text == case:
            return True
        if len(b) >= 4 and f" {case} " in f" {text} ":
            return True
        if len(a) >= 3 and len(b) >= 3:
            if difflib.SequenceMatcher(a=a, b=b, autojunk=False).ratio() >= 0.8:
                return True
            if len(set(a) & set(b)) / len(set(a) | set(b)) >= 0.7:
                return True
    return False


def similar_meaning(texts: list[str], held_out: list[str], threshold: float = 0.82) -> set[int]:
    """Indices of texts an off-the-shelf sentence embedder calls a paraphrase of a held-out sentence."""
    import torch
    from transformers import AutoModel, AutoTokenizer
    torch.set_num_threads(4)
    name = "sentence-transformers/all-MiniLM-L6-v2"
    tok = AutoTokenizer.from_pretrained(name, local_files_only=True)
    model = AutoModel.from_pretrained(name, local_files_only=True).eval()

    def embed(batch):
        e = tok(batch, padding=True, truncation=True, max_length=64, return_tensors="pt")
        with torch.no_grad():
            h = model(**e).last_hidden_state
        m = e["attention_mask"][..., None]
        return torch.nn.functional.normalize((h * m).sum(1) / m.sum(1), dim=-1)

    ref = embed([c for c in held_out if len(c.split()) >= 4])
    bad = set()
    for i in range(0, len(texts), 128):
        sim = (embed(texts[i:i + 128]) @ ref.T).max(dim=1).values
        bad.update(i + k for k, s in enumerate(sim.tolist()) if s >= threshold)
    return bad


# ------------------------------------------------------------------ data.jsonl
def marked(clause: str) -> list[tuple[str, bool, bool]]:
    """[(word, whole after it, halt clear from it)] of one marked clause."""
    out: list = []
    for raw in clause.split():
        whole, halt = "|" in raw, "!" in raw          # models put it either side of the word; both mean this word
        word = normalize(raw.replace("|", " "))
        if word:
            parts = word.split()
            out += [(p, False, False) for p in parts[:-1]]
            out.append((parts[-1], whole, halt))
        elif out and (whole or halt):
            w, a, b = out[-1]
            out[-1] = (w, a or whole, b or halt)
    return out


def build() -> None:
    held_out = _held_out()
    rows, seen, bad_lines = [], set(), 0
    for f in sorted(RAW.glob("c*.jsonl")):
        for line in f.read_text().splitlines():
            line = line.strip().rstrip(",")
            if not line.startswith("{"):
                continue
            try:
                r = json.loads(line)
                say = [" ".join(str(c).split()) for c in r["say"] if str(c).strip()]
                to, doing = r["to"], " ".join(str(r["doing"]).split())
                if to not in ("me", "room") or not say or not doing:
                    raise ValueError
            except (ValueError, KeyError, TypeError):
                bad_lines += 1
                continue
            text = normalize(" ".join(say).replace("|", " "))
            key = (doing, text)
            if not text or key in seen:
                continue
            seen.add(key)
            rows.append({"g": f"{f.stem}s{r.get('s', 0)}", "doing": doing, "to": to, "say": say})
    texts = [normalize(" ".join(r["say"]).replace("|", " ")) for r in rows]
    drop = {i for i, t in enumerate(texts) if too_close(t, held_out)}
    n_text = len(drop)
    drop |= similar_meaning(texts, held_out)
    rows = [r for i, r in enumerate(rows) if i not in drop]
    DATA.write_text("".join(json.dumps(r, ensure_ascii=False) + "\n" for r in rows))
    print(f"{DATA}: {len(rows)} utterances, {len({r['g'] for r in rows})} scenarios; dropped {n_text} too close in "
          f"wording and {len(drop) - n_text} in meaning to the held-out sentences (tests/ear.py, heldout.jsonl), "
          f"{bad_lines} unreadable lines", flush=True)


# ------------------------------------------------------------------ expansion into training rows
FILLERS = ["um", "uh", "like", "you know", "erm", "abeg", "okay so", "so", "hmm", "please"]


def noisy(words: list[str], rng: random.Random) -> list[str]:
    """Fillers and stumbles, never after the last word: that would change whether it is whole."""
    words = list(words)
    for _ in range(rng.choice([1, 1, 2])):
        i = rng.randrange(len(words))
        if rng.random() < 0.7:
            words[i:i] = rng.choice(FILLERS[:5] if i else FILLERS).split()
        else:
            words[i:i] = [words[i]]
    return words


def examples(r: dict, rng: random.Random, extra_prefixes: int = 2) -> list[dict]:
    """Rows of one utterance: {g, a, b, me, whole, halt, w_me}; None = no label."""
    clauses = [marked(c) for c in r["say"]]
    clauses = [c for c in clauses if c]
    if not clauses:
        return []
    me = 1 if r["to"] == "me" else 0
    doing = SAME if r["doing"] == "SAME" else r["doing"]
    idle = doing == "nothing" or doing.startswith("nothing;")
    flat = [w for c in clauses for w in c]
    bang = next((i for i, w in enumerate(flat) if w[2]), None)
    halting = me == 1 and bang is not None and not idle
    held_out = _held_out()

    def row(context: list, start: int, k: int, state: str) -> dict | None:
        """Words start..start+k of the utterance, with the clauses before them as context."""
        words = [w[0] for w in flat[start:start + k]]
        last = flat[start + k - 1]
        end = start + k - 1
        full = end == len(flat) - 1
        halt = 0
        if halting:
            halt = 1 if end >= bang else None
            if halt and start > bang:            # the take-back was in an earlier clause: this part is what they want
                halt = None
        weight = 1.0 if full or (halting and halt) else min(1.0, 0.25 * k)
        if rng.random() < 0.18:
            words = noisy(words, rng)
        text = " ".join(words)
        if too_close(text, held_out):
            return None
        return {"g": r["g"], "a": segment_a(state, " ".join(context)), "b": text, "me": me,
                "whole": int(last[1]) if me else None, "halt": halt, "w_me": weight}

    def ends(n: int, start: int) -> list[int]:
        """Prefix lengths to keep: every complete point, the end, and a few others."""
        keep = {k for k in range(1, n + 1) if flat[start + k - 1][1]} | {n}
        others = [k for k in range(1, n + 1) if k not in keep]
        keep |= set(rng.sample(others, min(extra_prefixes, len(others))))
        if halting and start <= bang < start + n:
            keep.add(bang - start + 1)
        return sorted(keep)

    state = doing
    if rng.random() < (0.3 if "video" in doing or "music" in doing else 0.05):
        state = doing + SOUND
    out = [row([], 0, k, state) for k in ends(len(flat), 0)]
    # what the voice side sends after a clause has gone: the unsent part, with what went before as context
    start = 0
    for i, clause in enumerate(clauses[:-1]):
        start += len(clause)
        context = [" ".join(w[0] for w in c) for c in clauses[:i + 1]]
        running = state if rng.random() < 0.5 else SAME          # the core may or may not have started on it
        rest = len(clauses[i + 1])
        out += [row(context, start, k, running) for k in ends(rest, start) if rng.random() < 0.5 or k == rest]
    return [x for x in out if x]


_CASES: list | None = None


def _held_out() -> list[str]:
    global _CASES
    if _CASES is None:
        _CASES = cases() + [normalize(r["text"]) for name in ("heldout", "dev") for r in hand_set(name)]
    return _CASES


def split_of(group: str) -> str:
    """"train", "tune" (thresholds) or "test" (the numbers), by scenario so near-copies are never on both sides."""
    n = int(hashlib.sha1(group.encode()).hexdigest(), 16) % 100
    return "tune" if n < 8 else "test" if n < 16 else "train"


ASKING = ["and i want you to", "and then i want you to", "and then", "also can you", "and after that", "then i need you to"]


def compounds(rows: list[dict], rng: random.Random, n: int = 700) -> list[dict]:
    """"open x and i want you to open …": a finished request, then one still being said."""
    mine = [r for r in rows if r["to"] == "me" and "!" not in "".join(r["say"]) and r["say"][-1].endswith("|")]
    second = [r for r in mine if normalize(r["say"][0]).split()[:1][0] in VERBS]
    out = []
    for i in range(n):
        a, b = rng.choice(mine), rng.choice(second)
        out.append({"g": a["g"], "doing": a["doing"], "to": "me",
                    "say": [*a["say"], f"{rng.choice(ASKING)} {b['say'][0]}"]})
    return out


def rows_of(lines: list[dict], split: str, seed: int = 0, extra_prefixes: int = 2) -> list[dict]:
    """Every training or evaluation row of one split, the same on each run."""
    rng = random.Random(seed)
    lines = [r for r in lines if split_of(r["g"]) == split]
    lines = lines + compounds(lines, rng, len(lines) // 7)
    seen, out = set(), []
    for r in lines:
        for x in examples(r, rng, extra_prefixes):
            if (x["a"], x["b"]) not in seen:
                seen.add((x["a"], x["b"]))
                out.append(x)
    return out


def load() -> list[dict]:
    return [json.loads(line) for line in DATA.read_text().splitlines()]


def write_rows(folder: Path) -> None:
    """What train.py reads: the rows of each split, the dev set, and hashes of every held-out sentence."""
    folder.mkdir(parents=True, exist_ok=True)
    lines = load()
    for split in ("train", "tune", "test"):
        rows = rows_of(lines, split, extra_prefixes=3 if split == "train" else 2)
        (folder / f"rows_{split}.jsonl").write_text("".join(json.dumps(r, ensure_ascii=False) + "\n" for r in rows))
        print(f"{split}: {len(rows)} rows", flush=True)
    shutil.copy(HERE / "dev.jsonl", folder / "dev.jsonl")
    (folder / "exclude.txt").write_text("\n".join(sorted(hashlib.sha1(t.encode()).hexdigest() for t in _held_out())))


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--generate", action="store_true")
    ap.add_argument("--calls", type=int, default=len(PLAN))
    ap.add_argument("--jobs", type=int, default=6)
    ap.add_argument("--rows", type=Path, help="only write the training folder for train.py from data.jsonl")
    args = ap.parse_args()
    if args.rows:
        write_rows(args.rows)
        sys.stdout.flush()
        os._exit(0)
    RAW.mkdir(parents=True, exist_ok=True)
    if args.generate:
        with concurrent.futures.ThreadPoolExecutor(args.jobs) as pool:
            for msg in pool.map(generate, range(min(args.calls, 50))):
                print(msg, flush=True)
    build()
    os._exit(0)


if __name__ == "__main__":
    main()
