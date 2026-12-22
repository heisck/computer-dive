#!/usr/bin/env python3
"""Who should decide what is heard? Runs every contender on heldout.jsonl (hand-written, never trained on) and prints
one table. Each run is saved in ~/.cache/computer-dive/gate-bench/results, so `report` alone re-prints it.

  stt/.venv/bin/python -I voice/gate/compare.py gate                        our trained gate
  stt/.venv/bin/python -I voice/gate/compare.py namo DIR                    videosdk-live/Namo-Turn-Detector-v1-English
  stt/.venv/bin/python -I voice/gate/compare.py turnsense DIR               latishab/turnsense
  stt/.venv/bin/python -I voice/gate/compare.py listener claude-haiku-5-5   the cloud listener (core/src/ear.txt)
  stt/.venv/bin/python -I voice/gate/compare.py main claude-sonnet-5-6      no gate: the main model gets the clause
  stt/.venv/bin/python -I voice/gate/compare.py report [-v]

`listener` and `main` use your Claude subscription (100 sentences each). `main` talks to a stand-in for the core on a
private socket, so its actions touch nothing.
"""
import json
import os
import re
import socket
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parent.parent
sys.path[:0] = [str(HERE.parent), str(HERE)]

RESULTS = Path.home() / ".cache/computer-dive/gate-bench/results"
CLASSES = ("me", "room", "video", "incomplete", "halt")
RIGHT = {"me": "you", "room": "room", "video": "room", "incomplete": "more", "halt": "stop"}


def heldout() -> list[dict]:
    return [json.loads(line) for line in (HERE / "heldout.jsonl").read_text().splitlines()]


def idle(doing: str) -> bool:
    return not doing or doing.startswith("nothing")


def rss_mb(pid="self", field="VmRSS") -> float:
    for line in Path(f"/proc/{pid}/status").read_text().splitlines():
        if line.startswith(field + ":"):
            return int(line.split()[1]) / 1024
    return 0.0


def tree_rss_mb(pid: int) -> float:
    """A process and its children: the claude program may start helpers."""
    total = 0.0
    try:
        total = rss_mb(pid)
        for task in Path(f"/proc/{pid}/task").iterdir():
            total += sum(tree_rss_mb(int(c)) for c in (task / "children").read_text().split())
    except OSError:
        pass
    return total


def save(name: str, rows: list[dict], ram_mb: float, note: str = "") -> None:
    RESULTS.mkdir(parents=True, exist_ok=True)
    head = {"name": name, "ram_mb": round(ram_mb), "note": note, "load": round(os.getloadavg()[0], 1)}
    (RESULTS / f"{name}.jsonl").write_text("".join(json.dumps(x) + "\n" for x in [head, *rows]))
    print(f"saved {RESULTS / name}.jsonl")


# ------------------------------------------------------------------ local models
def run_gate() -> None:
    before = rss_mb()
    from dive_gate import Gate, decide, segment_a, normalize
    gate = Gate()
    thresholds = gate.meta["thresholds"]
    rows = []
    for x in heldout():
        doing = x["doing"]
        t = time.perf_counter()
        p = dict(zip(("me", "whole", "halt"), gate._run(segment_a(doing), normalize(x["text"]))))
        ms = (time.perf_counter() - t) * 1000
        if p["me"] < 0.5:
            got = "room"
        elif not idle(doing) and p["halt"] >= 0.5:
            got = "stop"
        else:
            got = "you" if p["whole"] >= 0.5 else "more"
        rows.append({**x, "got": got, "ms": ms, "p": p, "sure": decide(p, doing, thresholds)})
    save("gate", rows, rss_mb() - before, f"{os.path.getsize(HERE / 'model/model.onnx') / 1e6:.0f} MB file")


def run_turn_detector(kind: str, folder: str) -> None:
    """An end-of-turn model only says finished or not: it cannot turn room talk away or hear a halt."""
    before = rss_mb()
    import numpy as np
    import onnxruntime as ort
    from tokenizers import Tokenizer
    folder = Path(folder)
    model = next(folder.glob("model_quant*.onnx"))
    tok = Tokenizer.from_file(str(folder / "tokenizer.json"))
    tok.no_padding()
    opts = ort.SessionOptions()
    opts.intra_op_num_threads, opts.inter_op_num_threads = 2, 1
    session = ort.InferenceSession(str(model), sess_options=opts, providers=["CPUExecutionProvider"])
    wanted = {i.name for i in session.get_inputs()}

    def finished(text: str) -> float:
        ids = tok.encode(f"<|user|> {text}" if kind == "turnsense" else text).ids
        x = np.array([ids], np.int64)
        feed = {"input_ids": x, "attention_mask": np.ones_like(x), "position_ids": np.arange(len(ids))[None]}
        logits = session.run(None, {k: v for k, v in feed.items() if k in wanted})[0]
        logits = logits.reshape(-1, logits.shape[-1])[-1]
        e = np.exp(logits - logits.max())
        return float(e[1] / e.sum())

    finished("hello")
    rows = []
    for x in heldout():
        t = time.perf_counter()
        p = finished(x["text"])
        rows.append({**x, "got": "you" if p >= 0.5 else "more", "ms": (time.perf_counter() - t) * 1000, "p": {"whole": p}})
    save(kind, rows, rss_mb() - before, f"{os.path.getsize(model) / 1e6:.0f} MB file; finished / unfinished only")


# ------------------------------------------------------------------ Claude through its CLI
class Cli:
    """One warm `claude` process in stream-json mode, cleared between sentences, as the core runs it."""

    def __init__(self, model: str, system: str, extra: list[str], env: dict | None = None):
        self.cwd = tempfile.mkdtemp(prefix="dive-compare-")
        self.p = subprocess.Popen(
            ["claude", "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose",
             "--include-partial-messages", "--model", model, "--effort", "low", "--strict-mcp-config",
             "--setting-sources", "", "--tools", "", "--no-session-persistence", "--system-prompt", system, *extra],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, cwd=self.cwd,
            env={**os.environ, "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1", **(env or {})})
        self.models: set = set()

    def say(self, text: str) -> tuple[str, list, float | None, float]:
        """(reply, tool calls, ms to the first word or tool, ms to the end)."""
        t0 = time.perf_counter()
        self.p.stdin.write(json.dumps({"type": "user", "message": {"role": "user", "content": text}}) + "\n")
        self.p.stdin.flush()
        reply, calls, first = "", [], None
        for line in self.p.stdout:
            m = json.loads(line)
            event = m.get("event", {})
            if first is None and event.get("type") == "content_block_start" and event["content_block"]["type"] != "thinking":
                first = (time.perf_counter() - t0) * 1000
            if m["type"] == "assistant":
                self.models.add(m["message"].get("model", "?"))
                for block in m["message"].get("content", []):
                    if block.get("type") == "text":
                        reply += block["text"]
                    elif block.get("type") == "tool_use":
                        calls.append((block["name"], block.get("input")))
            if m["type"] == "result":
                # reaching the turn limit is reported as an error; what it did by then still counts
                if m.get("is_error") and m.get("subtype") != "error_max_turns":
                    raise RuntimeError(f"claude: {m.get('subtype')}: {m.get('result')}")
                return reply.strip(), calls, first, (time.perf_counter() - t0) * 1000
        raise RuntimeError("claude stopped")

    def close(self):
        self.p.kill()


def run_listener(model: str) -> None:
    cli = Cli(model, (REPO / "core/src/ear.txt").read_text(), [])
    cli.say("Doing: nothing\nHeard: hello")
    cli.say("/clear")
    rows, ram = [], 0.0
    for x in heldout():
        reply, _, first, total = cli.say(f"Doing: {x['doing']}\nHeard: {x['text']}")
        ram = max(ram, tree_rss_mb(cli.p.pid))
        cli.say("/clear")
        got = reply.lower().rstrip(".")
        rows.append({**x, "got": got if got in ("you", "room", "more", "stop") else "?", "ms": total, "first_ms": first})
    cli.close()
    save(f"listener-{model}", rows, ram, f"ran {', '.join(sorted(cli.models))}")


def main_prompt() -> str:
    """The system prompt in core/src/prompt.rs (without compiling anything)."""
    src = (REPO / "core/src/prompt.rs").read_text()
    body = re.search(r'let mut p = String::from\(\s*"(.*?)",\s*\);', src, re.S).group(1)
    body = re.sub(r"\\\n[ \t]*", "", body)                   # a trailing backslash joins lines
    body = body.replace("\\n", "\n").replace('\\"', '"')
    kit = REPO / "ui/KIT.md"
    return body + ("\n\n" + kit.read_text() if kit.exists() else "")


def fake_core(path: str) -> None:
    """Accepts `dive mcp` and answers every tool call with success, so the model can act on nothing."""
    server = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    server.bind(path)
    server.listen(4)

    def serve(conn):
        with conn, conn.makefile("rw") as f:
            for line in f:
                m = json.loads(line)
                if m.get("t") == "call":
                    f.write(json.dumps({"id": m["id"], "content": [{"type": "text", "text": "done"}], "error": False}) + "\n")
                    f.flush()

    def accept():
        while True:
            conn, _ = server.accept()
            threading.Thread(target=serve, args=(conn,), daemon=True).start()

    threading.Thread(target=accept, daemon=True).start()


SCREEN = ('<screen>\n[window] Firefox: Home\n1 link "Mail"\n2 link "Calendar"\n3 textbox "Search"\n4 button "Menu"\n'
          '- Welcome back\n</screen>')
PLAYING = ('<screen>\n[window] Firefox: a video\n1 button "Pause"\n2 button "Mute"\n3 button "Subscribe"\n'
           '- A video is playing\n</screen>')


def run_main(model: str) -> None:
    dive = REPO / "core/target/release/dive"
    tmp = tempfile.mkdtemp(prefix="dive-fake-")
    sock = f"{tmp}/core.sock"
    fake_core(sock)
    cfg = Path(tmp) / "mcp.json"
    cfg.write_text(json.dumps({"mcpServers": {"pc": {"command": str(dive), "args": ["mcp"],
                                                     "env": {"DIVE_SOCK": sock, "DIVE_TOKEN": "x"}}}}))
    cli = Cli(model, main_prompt(), ["--mcp-config", str(cfg), "--allowedTools", "mcp__pc__*", "--max-turns", "2"],
              {"ENABLE_TOOL_SEARCH": "false"})
    rows, ram = [], 0.0
    old = RESULTS / f"main-{model}.jsonl"                    # a second run only redoes what failed
    done = {}
    if old.exists():
        head, *before = [json.loads(line) for line in old.read_text().splitlines()]
        done = {r["text"]: r for r in before if r["got"] != "error"}
        ram = head["ram_mb"]
    for x in heldout():
        doing, text = x["doing"], x["text"]
        if text in done:
            rows.append(done[text])
            continue
        screen = PLAYING if "Sound is playing" in doing else SCREEN
        plain = doing.split(" (Sound")[0]
        if idle(plain):
            msg = f"{text}\n\n{screen}"
        elif plain.startswith("the first part"):
            msg = f"(you have already started on the first part of this sentence)\n{text}\n\n{screen}"
        else:
            msg = f"(you are part way through this request: {plain})\n{text}\n\n{screen}"
        try:
            reply, calls, first, total = cli.say(msg)
            failed = False
        except RuntimeError as exc:                          # never counted as an answer
            reply, calls, first, total, failed = "", [], None, 0.0, True
            print(f"  failed on {text!r}: {exc}", file=sys.stderr)
        ram = max(ram, tree_rss_mb(cli.p.pid))
        cli.say("/clear")
        ignored = not calls and reply.strip().strip("`") in ("-", "")
        rows.append({**x, "got": "error" if failed else "ignored" if ignored else "acted" if calls else "replied", "ms": first or total,
                     "total_ms": total, "reply": reply[:200], "calls": json.dumps(calls)[:400]})
        print(f"{x['class']:10s} {rows[-1]['got']:8s} {text!r}", flush=True)
    cli.close()
    save(f"main-{model}", rows, ram, f"ran {', '.join(sorted(cli.models))}")


# ------------------------------------------------------------------ the table
def pct(values, p):
    v = sorted(values)
    return v[min(len(v) - 1, int(len(v) * p / 100))] if v else float("nan")


def score(name: str, rows: list[dict]) -> dict:
    """Per class right, and the two costs: a real request dropped, room or video talk let through."""
    main = name.startswith("main-")
    errors = sum(r["got"] == "error" for r in rows)
    rows = [r for r in rows if r["got"] != "error"]
    if errors:
        print(f"  ({name}: {errors} calls failed and are left out)")

    def right(r):
        if main:    # it has no verdicts: ignoring is right for talk not meant for it, doing something for the rest
            return (r["got"] == "ignored") == (r["class"] in ("room", "video", "incomplete"))
        return r["got"] == RIGHT[r["class"]]

    real = [r for r in rows if r["class"] in ("me", "halt", "incomplete")]
    other = [r for r in rows if r["class"] in ("room", "video")]
    # waiting for more of a finished request only delays it; calling it room talk, or ignoring it, loses it
    lost = [r for r in real if r["got"] in ("room", "ignored") and not (main and r["class"] == "incomplete")]
    passed = [r for r in other if r["got"] in (("acted", "replied") if main else ("you", "stop"))]
    false_halt = [r for r in rows if r["got"] == "stop" and r["class"] != "halt"]
    out = {c: sum(right(r) for r in rows if r["class"] == c) / max(1, sum(r["class"] == c for r in rows)) for c in CLASSES}
    out.update(total=sum(map(right, rows)) / len(rows), dropped=f"{len(lost)}/{len(real)}",
               passed=f"{len(passed)}/{len(other)}", false_halt=len(false_halt),
               p50=pct([r["ms"] for r in rows], 50), p95=pct([r["ms"] for r in rows], 95),
               wrong=[r for r in rows if not right(r)])
    return out


def chain(gate_rows: list[dict], cloud_rows: list[dict]) -> tuple[list[dict], float]:
    """The gate's verdict when it is sure, else the listener's (after having paid for both)."""
    cloud = {r["text"]: r for r in cloud_rows}
    rows = [{**g, "got": g["sure"], "ms": g["ms"]} if g["sure"] else
            {**g, "got": cloud[g["text"]]["got"], "ms": g["ms"] + cloud[g["text"]]["ms"]} for g in gate_rows]
    return rows, sum(bool(g["sure"]) for g in gate_rows) / len(gate_rows)


def report(verbose: bool) -> None:
    runs = {}
    for f in sorted(RESULTS.glob("*.jsonl")):
        head, *rows = [json.loads(line) for line in f.read_text().splitlines()]
        runs[head["name"]] = (head, rows)
    for name in [n for n in runs if n.startswith("listener-")]:
        if "gate" in runs:
            rows, share = chain(runs["gate"][1], runs[name][1])
            runs[f"gate>{name[9:]}"] = ({"ram_mb": runs["gate"][0]["ram_mb"] + runs[name][0]["ram_mb"],
                                         "note": f"gate alone decides {share:.0%}", "load": "-"}, rows)
    print(f"{len(heldout())} sentences, 20 per class. Cells: share right. main-*: right = ignored room/video/unfinished, "
          "did something for the rest.\n")
    print(f"{'contender':28s} " + " ".join(f"{c[:6]:>6s}" for c in CLASSES)
          + f" {'all':>5s} {'lost':>6s} {'passed':>6s} {'halt?':>5s} {'p50 ms':>7s} {'p95 ms':>7s} {'RAM MB':>6s}")
    notes = []
    for name, (head, rows) in runs.items():
        s = score(name, rows)
        print(f"{name:28s} " + " ".join(f"{s[c]:6.0%}" for c in CLASSES)
              + f" {s['total']:5.0%} {s['dropped']:>6s} {s['passed']:>6s} {s['false_halt']:5d} {s['p50']:7.0f} "
                f"{s['p95']:7.0f} {head['ram_mb']:6d}")
        notes.append(f"  {name}: {head['note']} (load {head['load']})")
        if verbose:
            for r in s["wrong"]:
                print(f"      {r['class']:10s} got {r['got']:7s} {r['text']!r}")
    print("\nlost = real requests dropped as room talk / ignored (worst); passed = room or video talk let through; "
          "halt? = halts raised for nothing")
    print("\n".join(notes))


def main():
    what, *args = sys.argv[1:] or ["report"]
    if what == "gate":
        run_gate()
    elif what in ("namo", "turnsense"):
        run_turn_detector(what, args[0])
    elif what == "listener":
        run_listener(args[0])
    elif what == "main":
        run_main(args[0])
    elif what == "report":
        report("-v" in args)
    else:
        raise SystemExit(__doc__)


if __name__ == "__main__":
    main()
    sys.stdout.flush()
    os._exit(0)
