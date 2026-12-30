#!/usr/bin/python3
"""Stands in for the Claude CLI, to time everything around the model: it answers at once with the program FAKE_CLAUDE/asks.json has for the request, runs it
through the real tool server, and notes in FAKE_CLAUDE/log when each request came and what it would have to be sent with. A list in asks.json is a job of several steps, one program each; a number in it is so many seconds of thinking first, which an interrupt ends, and {"say": …} words outside a program. The last picture it was given is kept as FAKE_CLAUDE/picture, the last text as FAKE_CLAUDE/last."""
import base64, json, os, pathlib, queue, re, subprocess, sys, threading, time
at = pathlib.Path(os.environ["FAKE_CLAUDE"]); args = sys.argv[1:]
if args[:2] == ["auth", "status"]: print('{"loggedIn": true}'); sys.exit()
opt = lambda n: args[args.index(n) + 1] if n in args else ""
asks = json.loads((at / "asks.json").read_text()); system = len(opt("--system-prompt")); talk = []; ids = 0; pc = None
def out(m): sys.stdout.write(json.dumps(m) + "\n"); sys.stdout.flush()
def event(e): out({"type": "stream_event", "event": e})
def note(**k):
    with open(at / "log", "a") as f: f.write(json.dumps({"at": time.monotonic(), **k}) + "\n")
def rpc(method, params, answer=True):
    global ids
    ids += 1; pc.stdin.write(json.dumps({"jsonrpc": "2.0", "method": method, "params": params, **({"id": ids} if answer else {})}) + "\n"); pc.stdin.flush()
    while answer:
        m = json.loads(pc.stdout.readline())
        if m.get("id") == ids: return m.get("result") or {}
if opt("--mcp-config"):
    s = json.loads(pathlib.Path(opt("--mcp-config")).read_text())["mcpServers"]["pc"]
    pc = subprocess.Popen([s["command"], *s["args"]], env={**os.environ, **s["env"]}, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
    rpc("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "fake", "version": "0"}}); rpc("notifications/initialized", {}, False); system += len(json.dumps(rpc("tools/list", {})))
def parts(content):
    (at / "last").write_text(content if isinstance(content, str) else "\n".join(b.get("text", "") for b in content))
    if isinstance(content, list) and (p := [b.get("data") or b["source"]["data"] for b in content if b["type"] == "image"]): (at / "picture").write_bytes(base64.b64decode(p[-1]))
    return [("text", len(content.encode()))] if isinstance(content, str) else [(b["type"], len(b.get("text", "").encode()) or len(b.get("data") or b.get("source", {}).get("data", ""))) for b in content]
def start():
    n = {k: sum(x[1] for x in talk if x[0] == k) for k in ("text", "image")}; pictures = sum(x[0] == "image" for x in talk)
    note(sent="step", text=n["text"], image=n["image"], pictures=pictures, whole=system + n["text"] + n["image"])
    event({"type": "message_start", "message": {"usage": {"input_tokens": (system + n["text"]) // 4 + 1000 * pictures}}})
came = queue.Queue(); threading.Thread(target=lambda: [came.put(l) for l in sys.stdin] and None or came.put(""), daemon=True).start()
def think(seconds):
    """Whether it could think to the end."""
    event({"type": "content_block_start", "index": 0, "content_block": {"type": "thinking"}}); end = time.monotonic() + seconds
    while (left := end - time.monotonic()) > 0:
        try: got = came.get(timeout=left)
        except queue.Empty: break
        m = json.loads(got or "{}")
        if m.get("type") == "control_request" and m["request"]["subtype"] == "interrupt":
            note(sent="broken"); out({"type": "control_response", "response": {"subtype": "success", "request_id": m["request_id"], "response": {}}})
            out({"type": "result", "subtype": "error_during_execution", "is_error": True, "result": "", "usage": {}, "duration_ms": 1}); return False
        later.append(got)
    return True
later = []  # what came while a program was still being waited for
while line := later.pop(0) if later else came.get():
    m = json.loads(line)
    if m["type"] == "control_request": out({"type": "control_response", "response": {"subtype": "success", "request_id": m["request_id"], "response": {}}}); continue
    if m["type"] != "user": continue
    content = m["message"]["content"]
    if content == "/clear": talk = []; note(sent="clear"); out({"type": "result", "subtype": "success", "is_error": False, "result": "", "usage": {}}); continue
    said = content if isinstance(content, str) else content[0]["text"]; talk += parts(content)
    if said.startswith("Doing: "):  # the listener's question: yes, that is meant for us
        event({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "go"}}); out({"type": "result", "subtype": "success", "is_error": False, "result": "go", "usage": {}, "duration_ms": 1}); continue
    note(sent="ask", letters=len(said), picture=sum(n for k, n in parts(content) if k == "image"), said=said[:200], last=said[-20000:])
    out({"type": "system", "subtype": "init"}); start()
    code = next((c for a, c in asks.items() if a in said), None)
    if code in ("FAIL", "LIMIT"): out({"type": "result", "subtype": "error", "is_error": True, "result": "the service is not to be reached" if code == "FAIL" else "You've hit your limit", "usage": {}, "duration_ms": 1}); continue
    whole = True; words = "-"
    for code in (code if isinstance(code, list) else [code]) if code and pc else []:
        if isinstance(code, (int, float)):
            if whole := think(code): continue
            break
        if isinstance(code, dict):
            event({"type": "content_block_start", "index": 0, "content_block": {"type": "text"}})
            for word in re.findall(r"\S+\s*", code["say"]): event({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": word}}); time.sleep(.03)
            event({"type": "content_block_stop", "index": 0}); words = code["say"]; continue
        words = "-"; ids += 1; tool = f"toolu_{os.getpid()}_{ids}"
        event({"type": "content_block_start", "index": 0, "content_block": {"type": "tool_use", "id": tool, "name": "mcp__pc__go"}})
        event({"type": "content_block_delta", "index": 0, "delta": {"type": "input_json_delta", "partial_json": json.dumps({"code": code})}})
        event({"type": "content_block_stop", "index": 0}); event({"type": "message_stop"})
        if not os.environ.get("FAKE_EAGER"): time.sleep(.05)  # the real one is some time about it, too
        r = rpc("tools/call", {"name": "go", "arguments": {"code": code}, "_meta": {"claudecode/toolUseId": tool}}); talk += parts(r.get("content") or [])
        out({"type": "control_request", "request_id": tool, "request": {"subtype": "hook_callback", "callback_id": "over", "input": {}}})
        while (a := json.loads(got := came.get())).get("type") != "control_response": later.append(got)
        if a["response"].get("response", {}).get("continue") is not False: start()
    if whole: out({"type": "result", "subtype": "success", "is_error": False, "result": words, "usage": {}, "duration_ms": 1})
