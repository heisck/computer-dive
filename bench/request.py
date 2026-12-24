#!/usr/bin/env python3
"""What each part of a real request costs until the first action: the whole of what the live program sends, and the same with parts taken away.
bench/request.py SCREENS ROUNDS ARM [ARM ...]     SCREENS: a folder written by describe.py. Uses the AI subscription: one request a run, ended after its first program.
ARM: live, or live with changes, as `live-picture-known` or `bare+picture`; parts: nudge (a last line that asks for the program at once) picture known extras (KIT, habits, wishes, fonts) piece (a sentence still being said) history (one long conversation).
`@model:effort`, `=N` (JPEG quality N; 100 + N: WebP; 200 + N: WebP at half the size) `~folder` (screens described by another version) and `%file` (other instructions, a copy of prompt.rs) may follow. All arms run side by side, but only one uploads at a time."""
import base64, io, json, os, pathlib, re, statistics, subprocess, sys, tempfile, threading, time
repo = pathlib.Path(__file__).resolve().parent.parent
shots, rounds, arms = pathlib.Path(sys.argv[1]), int(sys.argv[2]), sys.argv[3:]
PARTS = {"picture", "known", "extras", "piece", "history", "nudge"}
def consts(path):
    src = pathlib.Path(path).read_text()
    def const(name):
        s = re.search(rf'const {name}: &str = "((?:[^"\\]|\\.)*)"', src, re.S).group(1)
        return re.sub(r"\\n", "\n", re.sub(r"\\\n\s*", "", s)).replace('\\"', '"')
    return const("SYSTEM"), const("GO")
# As many and as long as after a few days of use, but made up.
HABITS = ["Name every step you can foresee in the first program instead of looking first.", "After opening a site, act on the names you expect there; do not wait for a fixed time.", "Read a list with see() in one go and loop over it, rather than one item a turn.",
    "When a click by place does nothing, take the control's name or a key instead.", "Use the site's own search address when you know it; it saves a page.", "Check the result inside the program and end it with done().", "Prefer keys over menus in editors that have them.", "Take a picture only of the part that matters.", "Do not repeat a step that failed twice; look it up."]
WISHES = ["Open new sites in a new tab unless I say otherwise.", "Never close tabs I did not ask you to close.", "Play music on YouTube, not in an app.", "Keep answers to one short line.", "Use the dark theme where a page offers one."]
KNOWN = ["search_on_site(site, words) – opens the site's results for the words (asked as: search {site} for {words})", "open_latest(channel) – opens the newest video of a channel (asked as: play the latest from {channel})", "write_note(title, text) – a new note in the text editor, saved under its title (asked as: note down {text})",
    "- the text editor: Ctrl+S on a new file opens a dialog whose name field already has the keyboard; type the name and press Enter", "- web search pages: results are links; the first ones may be advertisements, marked Sponsored", "- Wikipedia: `see('…', {all: true})` gives every link with its address, which is quicker than scrolling",
    "- shops: the basket count at the top changes once a thing is in it; no page is loaded", "- file dialogs: a full path typed into the name field goes straight there"]
ASKS = {"mail": ["Write to Nadia that Friday lunch works for me", "okay can you start a new mail to Andrew Park and tell him that the"], "shop": ["Open the book about the Himalayas and put it in the basket", "go to the travel books and open the"], "news": ["Open the first story in a new tab and tell me what it says", "scroll down a bit and open the comments of the"],
    "form": ["Put my name Kofi in the first field, pick two in the dropdown and submit it", "in the text input write hello and then in the"], "wiki": ["How many people live there?", "okay so now search for Kumasi and then"], "states": ["Set delivery to by post and turn turbo on", "make the speed one fifty and the country"]}
def content(ask, screen, parts, quality, shots):
    t = ask + (" …" if "piece" in parts else "")
    if "known" in parts: t += "\n\n<known>\n" + "\n".join(KNOWN) + "\n</known>"
    t += f"\n\n<screen>\n{(shots / f'chrome-{screen}.txt').read_text().split(chr(10), 1)[1].strip()}\n</screen>"
    if "nudge" in parts: t += "\n(Write the program at once; think only if something has gone wrong.)"
    if "picture" not in parts: return t, 0
    j = (shots / f"chrome-{screen}.jpg").read_bytes()
    if quality:
        from PIL import Image
        b = io.BytesIO(); im = Image.open(io.BytesIO(j)); im = im.resize((768, 432), Image.LANCZOS) if quality > 200 else im; im.save(b, "webp" if quality > 100 else "jpeg", quality=quality % 100); j = b.getvalue()
    t += "\nscreen area x=0 y=0 w=1536 h=864; " + ("1 image pixel = 2.00 screen pixels, so give a place in it as `i640,400` and it is worked out for you" if quality > 200 else "a place in it is that place on the screen, `640,400`")
    return [{"type": "text", "text": t}, {"type": "image", "source": {"type": "base64", "media_type": "image/webp" if quality > 100 else "image/jpeg", "data": base64.b64encode(j).decode()}}], len(j)
tmp = pathlib.Path(tempfile.mkdtemp())
(tmp / "mcp.py").write_text('''import json,sys
for l in sys.stdin:
    m=json.loads(l); i=m.get("id")
    if i is None: continue
    r={}
    if m["method"]=="initialize": r={"protocolVersion":m["params"]["protocolVersion"],"capabilities":{"tools":{}},"serverInfo":{"name":"pc","version":"1"}}
    elif m["method"]=="tools/list": r={"tools":[{"name":"go","description":"Runs JavaScript that works the computer, each statement the moment you have written it. What there is to call stands in your instructions.","inputSchema":{"type":"object","required":["code"],"properties":{"code":{"type":"string"}}}}]}
    elif m["method"]=="tools/call": r={"content":[{"type":"text","text":"<done>\\ndone\\n</done>"}]}
    print(json.dumps({"jsonrpc":"2.0","id":i,"result":r}),flush=True)
''')
(tmp / "mcp.json").write_text(json.dumps({"mcpServers": {"pc": {"command": sys.executable, "args": [str(tmp / "mcp.py")]}}}))
fonts = sorted({l.split(",")[0].strip() for l in subprocess.run(["fc-list", ":lang=en", "family"], capture_output=True, text=True).stdout.splitlines()} - {""}); fonts = [f for f in fonts if not f.startswith((".", "Noto Sans ", "Noto Serif "))][:60]
line = threading.Lock()
class Arm:
    def __init__(s, spec):
        s.spec = spec; m = re.fullmatch(r"(live|bare)([^@=%~]*)(?:@([^=%~]+))?(?:=(\d+))?(?:~([^%]+))?(?:%(.+))?", spec); s.shots = pathlib.Path(m[5] or shots); s.quality = int(m[4] or 0)
        s.parts = {"picture", "known", "extras", "piece"} if m[1] == "live" else set()
        for sign, p in re.findall(r"([+-])(\w+)", m[2]): assert p in PARTS, p; (s.parts.add if sign == "+" else s.parts.discard)(p)
        model, effort = (m[3] or "claude-sonnet-5-6:low").split(":"); SYSTEM, GO = consts(m[6] or repo / "core/src/prompt.rs"); p = SYSTEM
        if "extras" in s.parts: p += "\n\n" + (repo / "ui/KIT.md").read_text() + "\n\nWhat your own record has taught you about how to work:\n" + "\n".join("- " + h for h in HABITS) + "\n\nWhat they have told you about how they want things, which holds unless they say otherwise:\n" + "\n".join("- " + w for w in WISHES)
        p += "\n\nWhat `go` does: " + GO
        if "extras" in s.parts: p += f"\n\nFonts on this computer (any other shows as a plain one, unless the page brings it): {', '.join(fonts)}."
        s.p = subprocess.Popen(["claude", "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--include-partial-messages", "--model", model, "--effort", effort, "--thinking-display", "summarized",
            "--strict-mcp-config", "--setting-sources", "", "--tools", "", "--no-session-persistence", "--system-prompt", p, "--mcp-config", str(tmp / "mcp.json"), "--allowedTools", "mcp__pc__*"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, cwd=tmp, text=True,
            env={**os.environ, "ENABLE_TOOL_SEARCH": "false", "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1"}); s.out = []
        s.send({"type": "control_request", "request_id": "hooks", "request": {"subtype": "initialize", "hooks": {"PostToolUse": [{"matcher": "mcp__pc__.*", "hookCallbackIds": ["over"]}]}}})
    def send(s, v): s.p.stdin.write(json.dumps(v) + "\n"); s.p.stdin.flush()
    def sent(s):
        r = subprocess.run(["ss", "-tinHp"], capture_output=True, text=True).stdout.replace("\n\t", " ").splitlines()
        return sum(int(x) for l in r if f"pid={s.p.pid}," in l for x in re.findall(r"bytes_sent:(\d+)", l))
    def ask(s, c):
        m = {}; code = ""; kind = None; line.acquire(); held = True; before = s.sent(); t0 = time.monotonic()
        s.send({"type": "user", "message": {"role": "user", "content": c}})
        for l in s.p.stdout:
            e = json.loads(l); now = round((time.monotonic() - t0) * 1000); ev = e.get("event") or {}
            if e["type"] == "result":
                if held: line.release()
                if e.get("is_error") and e.get("result"): print(s.spec, "ERROR", str(e.get("result"))[:200])
                m["code"] = code; return m
            if ev.get("type") == "message_start" and "begins" not in m:
                u = ev["message"]["usage"]; m |= {"begins": now, "read": u.get("cache_read_input_tokens", 0), "new": u["input_tokens"] + u.get("cache_creation_input_tokens", 0), "kb": (s.sent() - before) // 1000}; held = False; line.release()
            if ev.get("type") == "content_block_start": kind = ev["content_block"]["type"]; m.setdefault({"thinking": "thinks", "tool_use": "acts", "text": "talks"}.get(kind, kind), now)
            if ev.get("type") == "content_block_delta" and ev["delta"].get("type") == "input_json_delta":
                code += ev["delta"]["partial_json"]
            # As the live program does it: a finished program ends the turn, so there is no second step.
            if e["type"] == "control_request": s.send({"type": "control_response", "response": {"subtype": "success", "request_id": e["request_id"], "response": {"continue": False, "stopReason": "the job is done and the user has seen it"}}})
    def clear(s):
        s.send({"type": "user", "message": {"role": "user", "content": "/clear"}})
        for l in s.p.stdout:
            if json.loads(l)["type"] == "result": return
    def go(s):
        s.ask("Starting up. Reply with just `-`.")
        for n in range(rounds):
            name = list(ASKS)[n % len(ASKS)]; c, size = content(ASKS[name]["piece" in s.parts], name, s.parts, s.quality, s.shots)
            if "history" not in s.parts: s.clear()
            m = s.ask(c); m["jpg"] = size // 1000; s.out.append(m)
            if os.environ.get("SHOW"): print(f"{s.spec} | {name} | { {k: v for k, v in m.items() if k != 'code'} } {m['code'][:int(os.environ['SHOW'])]}", flush=True)
        s.p.kill()
for d in {re.search(r"~([^%]+)", a)[1] if "~" in a else str(shots) for a in arms}:  # before anything is sent
    if gone := [f"chrome-{k}{e}" for k in ASKS for e in (".txt", ".jpg") if not (pathlib.Path(d) / f"chrome-{k}{e}").exists()]: sys.exit(f"{d} has no {', '.join(gone)}")
all = [Arm(a) for a in arms]; ts = [threading.Thread(target=a.go) for a in all]; [t.start() for t in ts]; [t.join() for t in ts]
mid = lambda x: round(statistics.median(x)) if x else 0
print(f"{'':34} acts: middle (quarter to three quarters) | begins | thought in, for | sent KB | tokens read / new")
for a in all:
  for g, of in [(a.out, "")] if "history" not in a.parts else [(a.out[i * len(a.out) // 3:(i + 1) * len(a.out) // 3], f" turns {i * len(a.out) // 3 + 1}-{(i + 1) * len(a.out) // 3}") for i in range(3)]:
    act = sorted(m["acts"] for m in g if "acts" in m); q = lambda f: act[min(len(act) - 1, int(len(act) * f))] if act else 0
    print(f"{a.spec + of:34} {mid(act):5} ({q(.25)} to {q(.75)}) | {mid([m['begins'] for m in g if 'begins' in m]):5} | {sum('thinks' in m for m in g)} of {len(g)}, {mid([m.get('acts', m.get('talks', 0)) - m['thinks'] for m in g if 'thinks' in m]):5} | {mid([m.get('kb', 0) for m in g]):4} | {mid([m.get('read', 0) for m in g])} / {mid([m.get('new', 0) for m in g])} | no action {sum('acts' not in m for m in g)}")
