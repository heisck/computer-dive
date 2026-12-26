"""A program begins while the model is still writing it: the real CLI, with a stand-in for the service that writes slowly and, like the real one, hands a tool call over whole unless asked not to.
A plugin of a Claude session we were started from, which could hold programs back as well, doesn't get into ours. No AI needed.
scripts/headless.sh python3 tests/streamed.py"""
import http.server, threading
from lib import *
LINES, asked, wrote = 20, [], []
class Service(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *a): pass
    def do_GET(self): self.send_response(404); self.send_header("content-length", "0"); self.end_headers()
    do_HEAD = do_GET
    def do_POST(self):
        v = json.loads(self.rfile.read(int(self.headers["content-length"]))); asked.append(v); last = json.dumps(v["messages"][-2:]); work = "make it so" in last and "tool_result" not in last
        self.send_response(200); self.send_header("content-type", "text/event-stream"); self.send_header("transfer-encoding", "chunked"); self.end_headers()
        def out(**x): d = f"event: {x['type']}\ndata: {json.dumps(x)}\n\n".encode(); self.wfile.write(b"%x\r\n%s\r\n" % (len(d), d)); self.wfile.flush()
        out(type="message_start", message={"id": "m", "type": "message", "role": "assistant", "model": v["model"], "content": [], "stop_reason": None, "usage": {"input_tokens": 1, "output_tokens": 1}})
        out(type="content_block_start", index=0, content_block={"type": "tool_use", "id": f"t{len(asked)}", "name": "mcp__pc__go", "input": {}} if work else {"type": "text", "text": ""})
        eager = any(t.get("eager_input_streaming") for t in v.get("tools") or []); kept = []
        put = lambda t: out(type="content_block_delta", index=0, delta={"type": "input_json_delta", "partial_json": t} if work else {"type": "text_delta", "text": t})
        piece = lambda t: put(t) if eager or not work else kept.append(t)
        if work:
            piece('{"code":"'); wrote.append(time.time())
            for i in range(LINES): piece(f"run('date +%s.%N >>{at}')\\n"); time.sleep(.1)
            # A call can go at its bracket: the service gives what follows it, if only the end, nearly a tenth of a second later.
            piece(f"run('date +%s.%N >>{at}')"); wrote.append(time.time()); time.sleep(.5)
            piece("\\ndone()\"}"); wrote.append(time.time()); [put(t) for t in kept]
        else: piece("-")
        out(type="content_block_stop", index=0); out(type="message_delta", delta={"stop_reason": "tool_use" if work else "end_turn"}, usage={"output_tokens": 3}); out(type="message_stop"); self.wfile.write(b"0\r\n\r\n")
at = pathlib.Path(tempfile.mkdtemp()) / "ran"
server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Service); threading.Thread(target=server.serve_forever, daemon=True).start(); fails = 0
def check(good, *what): global fails; fails += not good; print("ok  " if good else "FAIL", *what, flush=True)
for k in [k for k in os.environ if k.startswith("CLAUDE")]: del os.environ[k]
c = Core("--no-ui", "--no-voice", env={"ANTHROPIC_BASE_URL": f"http://127.0.0.1:{server.server_port}", "ANTHROPIC_API_KEY": "not-a-key", "CLAUDECODE": "1", "CLAUDE_CODE_PLUGIN_DIRS": "/a/plugin", "CLAUDE_CODE_CHILD_SESSION": "1"})
c.say("make it so"); ran = [float(x) for x in at.read_text().split()] if at.exists() else []
first = (ran[0] - wrote[0]) * 1000 if ran else 1e9; check(len(ran) == LINES + 1 and first < 500, f"the first line ran {first:.0f} ms after it was begun, the whole took {(wrote[2] - wrote[0]) * 1000:.0f} ms to write, {len(ran)} of {LINES + 1} lines ran")
late = (ran[-1] - wrote[1]) * 1000 if ran else 1e9; check(late < 300, f"the last ran {late:.0f} ms after its bracket, 500 before the rest came")
def env(p):
    try: return (p / "environ").read_bytes().decode(errors="replace").split("\0") if b"--input-format" in (p / "cmdline").read_bytes() else []
    except OSError: return []
clis = [e for p in pathlib.Path("/proc").glob("[0-9]*") if f"ANTHROPIC_BASE_URL=http://127.0.0.1:{server.server_port}" in (e := env(p))]
c.close(); left = [x for e in clis for x in e if x.startswith(("CLAUDECODE=", "CLAUDE_CODE_PLUGIN_DIRS=", "CLAUDE_CODE_CHILD_SESSION="))]; check(clis and not left, "nothing of the session we were started from goes along", left)
check("working directory" not in json.dumps(asked).lower(), "nor what the CLI has to say about folders and shells")
shutil.rmtree(at.parent); print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
