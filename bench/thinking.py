#!/usr/bin/env python3
"""What thinking costs before the first action: the real instructions, one `go` tool, the same requests with each way of thinking, all ways side by side.
bench/thinking.py [ROUNDS] [MODEL:EFFORT:THINKING ...]     THINKING is adaptive, disabled or enabled. Uses the AI subscription.
IMAGE=file.jpg sends that picture with every request, as the program does with its screenshot."""
import base64, concurrent.futures, json, os, pathlib, re, statistics, subprocess, sys, tempfile, time
repo = pathlib.Path(__file__).resolve().parent.parent
rounds = int(sys.argv[1]) if len(sys.argv) > 1 else 3
ways = sys.argv[2:] or ["claude-sonnet-5-6:low:adaptive", "claude-sonnet-5-6:low:disabled"]
src = (repo / "core/src/prompt.rs").read_text()
def const(name):
    s = re.search(rf'const {name}: &str = "((?:[^"\\]|\\.)*)"', src, re.S).group(1)
    return re.sub(r"\\n", "\n", re.sub(r"\\\n\s*", "", s)).replace('\\"', '"')
system = const("SYSTEM") + "\n\nWhat `go` does: " + const("GO")
tmp = pathlib.Path(tempfile.mkdtemp())
(tmp / "mcp.py").write_text('''import json,sys
for l in sys.stdin:
    m=json.loads(l); i=m.get("id")
    if i is None: continue
    r={}
    if m["method"]=="initialize": r={"protocolVersion":m["params"]["protocolVersion"],"capabilities":{"tools":{}},"serverInfo":{"name":"pc","version":"1"}}
    elif m["method"]=="tools/list": r={"tools":[{"name":"go","description":"Runs JavaScript that works the computer, each statement the moment you have written it.","inputSchema":{"type":"object","required":["code"],"properties":{"code":{"type":"string"}}}}]}
    elif m["method"]=="tools/call": r={"content":[{"type":"text","text":"done"}]}
    print(json.dumps({"jsonrpc":"2.0","id":i,"result":r}),flush=True)
''')
(tmp / "mcp.json").write_text(json.dumps({"mcpServers": {"pc": {"command": sys.executable, "args": [str(tmp / "mcp.py")]}}}))
SCREEN = "\n\n<screen>\nGoogle Chrome — YouTube — https://www.youtube.com/ [tab 1 of 3: 2 Mail 3 Notes] [screen 1 of 4]\n1 button \"Guide\"\n2 link \"YouTube Home\"\n3 combobox \"Search\"\n4 button \"Search\"\n5 button \"Create\"\n6 link \"Home\"\n7 link \"Shorts\"\n8 link \"Subscriptions\"\n9 link \"The best phones of the year\"\n10 link \"How chess engines work\"\n11 link \"Lo-fi beats to study to\"\nwindows: Google Chrome (in front), Text Editor, Files\n</screen>"
ASKS = ["Search for chess openings and open the first video", "Open a new tab with wikipedia and look up Accra there", "Minimize this and open the text editor, then write a haiku about rain in it", "Close the other two tabs and scroll down a bit", "Open jspaint and draw me a chessboard with pieces on it"]

IMAGE = base64.b64encode(open(os.environ["IMAGE"], "rb").read()).decode() if os.environ.get("IMAGE") else None

class Cli:
    def __init__(s, way):
        model, effort, thinking = way.split(":")
        s.way = way
        s.p = subprocess.Popen(["claude", "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--include-partial-messages", "--model", model, "--effort", effort, "--thinking", thinking,
            "--thinking-display", "summarized", "--strict-mcp-config", "--setting-sources", "", "--tools", "", "--no-session-persistence", "--system-prompt", system, "--mcp-config", str(tmp / "mcp.json"), "--allowedTools", "mcp__pc__*"],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, cwd=tmp, text=True, env={**os.environ, "ENABLE_TOOL_SEARCH": "false", "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1"})
    def ask(s, text):
        t0 = time.monotonic(); m = {}; kind = None; code = ""
        content = [{"type": "text", "text": text}, {"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": IMAGE}}] if IMAGE and "<screen>" in text else text
        s.p.stdin.write(json.dumps({"type": "user", "message": {"role": "user", "content": content}}) + "\n"); s.p.stdin.flush()
        for l in s.p.stdout:
            e = json.loads(l); now = round((time.monotonic() - t0) * 1000)
            if e["type"] == "result":
                m["done"] = now; m["out"] = e["usage"]["output_tokens"]; m["error"] = e.get("is_error"); m["code"] = code; m["steps"] = e.get("num_turns")
                if m["error"]: m["why"] = e.get("result")
                return m
            ev = e.get("event") or {}
            if ev.get("type") == "message_start": m.setdefault("begins", now)
            if ev.get("type") == "content_block_start":
                kind = ev["content_block"]["type"]; m.setdefault({"thinking": "thinks", "tool_use": "acts", "text": "talks"}.get(kind, kind), now)
            if ev.get("type") == "content_block_delta" and ev["delta"].get("type") == "input_json_delta": code += ev["delta"]["partial_json"]
got = {}
def run(way):
    c, out = Cli(way), []
    c.ask("(ready?) reply with -")
    for a in ASKS * rounds:
        c.ask("/clear"); m = c.ask(a + SCREEN); out.append(m)
        print(way, "|", a[:30], "|", {k: v for k, v in m.items() if k != "code"}, m["code"][:int(os.environ.get("CODE", 160))], flush=True)
    c.p.kill(); got[way] = out
with concurrent.futures.ThreadPoolExecutor(len(ways)) as pool: list(pool.map(run, ways))
mid = lambda x: round(statistics.median(x)) if x else None
for w in ways:
    g = got[w]
    print(f"{w}: begins {mid([m['begins'] for m in g if 'begins' in m])}, acts {mid([m['acts'] for m in g if 'acts' in m])} ms (worst {max([m['acts'] for m in g if 'acts' in m] or [0])}), done {mid([m['done'] for m in g])} ms, tokens {mid([m['out'] for m in g])}, thought in {sum('thinks' in m for m in g)} of {len(g)}, no action in {sum('acts' not in m for m in g)}")
