#!/usr/bin/env python3
"""Kinds of pages: when what a click brings is there, when the screen has come to rest, when we look, and whether that look is good enough to go on from. No model.
OTHER=/path/to/old/dive SCALE=1.25 SIZE=1920x1080 scripts/headless.sh python3 bench/kinds.py ROUNDS [own|chrome|firefox ...] [KIND ...]
"""
import sys, pathlib; bench = pathlib.Path(__file__).resolve().parent; sys.path.insert(0, str(bench.parent / "tests"))
rounds, args = int(sys.argv[1]), sys.argv[2:]; sys.argv = sys.argv[:1]
from chain import *
import lib, http.server, functools, io, threading, urllib.parse
from collections import defaultdict
from PIL import Image
times = []; off = time.time() - time.monotonic()
class Pages(http.server.SimpleHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *a): pass
    def plain(self, body=b"", kind="text/plain"):
        self.send_response(200); self.send_header("content-type", kind); self.send_header("content-length", str(len(body))); self.end_headers(); self.wfile.write(body)
    def do_GET(self):
        u = urllib.parse.urlparse(self.path); q = urllib.parse.unquote(u.query)
        if u.path == "/times": times.append({k: v / 1e3 - off for k, v in json.loads(q).items()}); self.plain()
        elif u.path == "/in": time.sleep(int(q.split("&")[0]) / 1e3); self.plain()
        elif u.path == "/later": time.sleep(.7); self.plain()
        elif u.path == "/picture":
            time.sleep(int(q.split("&")[0]) / 1e3); b = io.BytesIO(); Image.effect_noise((360, 240), 60).save(b, "png"); self.plain(b.getvalue(), "image/png")
        else: super().do_GET()
srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), functools.partial(Pages, directory=REPO / "tests/pages")); threading.Thread(target=srv.serve_forever, daemon=True).start()
KINDS = ["at-once", "pictures500", "pictures1000", "pictures3000", "skeleton800", "waits", "lazy", "grows", "idle", "answer300", "answer800", "answer2000", "film", "carousel"]
browsers = [a for a in args if a in ("own", "chrome", "firefox")] or ["own", "chrome", "firefox"]; kinds = [a for a in args if a in KINDS] or KINDS
bins = {"old": pathlib.Path(os.environ.get("OTHER") or lib.BIN), "new": lib.BIN}; bins = {k: v for k, v in bins.items() if k in os.environ.get("ONLY", "new")}
run = pathlib.Path(os.environ["XDG_RUNTIME_DIR"]); HOWS = {"text": "", "picture": "; picture()", "waited": "; wait(1500); picture()"}; rows = defaultdict(list)
def marks(): return [(int(t) / 1e6, w) for t, w in re.findall(r"^mark (\d+) (.+)$", (run / "marks").read_text(errors="replace"), re.M)]
Core("--no-model", "--no-ui", "--no-voice").close()  # what is started from here on can be read
for br in browsers:
    for kind in kinds:
        url = f"http://127.0.0.1:{srv.server_port}/after.html?{kind}"; p = None
        if br != "own": p = other({"chrome": "chrome-read"}.get(br, br), url); title("after " + kind); time.sleep(2)
        for which, b in bins.items():
            lib.BIN = b; err = open(run / "marks", "w+"); keep = os.dup(2); os.dup2(err.fileno(), 2)
            try: c = Core("--no-model", "--no-ui", "--no-voice", env={"DIVE_DEBUG": "1", **({} if br == "own" else {"DIVE_WEB": ""})})
            finally: os.dup2(keep, 2); os.close(keep)
            c.ask({"t": "go", "code": "window('maximize', 'after')" if p else f"open('{url}')"}); time.sleep(1.5)
            for r in range(rounds * len(HOWS) if kind != "lazy" else 1):
                f = c.connect("voice"); f.write(json.dumps({"t": "vad", "speaking": True}) + "\n"); f.flush(); time.sleep(.6); f.close()  # the screen is looked at from the first words on
                how = list(HOWS)[r % len(HOWS)]; (run / "marks").open("r+").truncate(0); times.clear(); t = time.monotonic()
                # An idle page is clicked for nothing, so that the click is known from our own mark.
                said = c.ask({"t": "go", "code": ("scroll(1)" if kind == "lazy" else "click('Go')") + HOWS[how]})[0]["r"]; end = time.monotonic() + 6
                while not times and time.monotonic() < end: time.sleep(.05)
                if not times: rows[br, kind, which, how].append(None); print(br, kind, which, how, "no times", said[:200].replace("\n", " / ")); continue
                a, m = times[0], marks(); click = a["click"]; ms = lambda x: (x - click) * 1e3; first = lambda w: next((ms(x) for x, k in m if k == w and x >= click - .5), None); k = re.findall(r"answer number \d+", c.look()["r"])
                good = kind == "idle" or bool(k) and k[-1] in said
                rows[br, kind, which, how].append({"over": first("looks"), "need": ms(a["need"]) if "need" in a else 0, "last": ms(a["last"]) if "last" in a else 0, "rest": max([ms(x) for x, w in m if w.startswith("moved") and x > click] or [0]), "calm": first("calm"), "sent": first("result"), "good": good})
                if os.environ.get("EACH"): print(br, kind, which, how, {k: v if isinstance(v, bool) or v is None else round(v) for k, v in rows[br, kind, which, how][-1].items()}, flush=True)
            c.close(); err.close()
        if p: p.terminate(); time.sleep(.4)
        for which in bins:
            for how in HOWS:
                v = [x for x in rows[br, kind, which, how] if x]
                if not v: continue
                mid = lambda k: round(pct([x[k] for x in v if x[k] is not None] or [0], .5)); w = [x["sent"] - x["need"] for x in v if x["good"]]
                print(f"{br:8}{kind:13}{which} {how:8} needed {mid('need'):5} | last of it {mid('last'):5} | last movement {mid('rest'):5} | program over {mid('over'):4} | calm {mid('calm'):5} | sent {mid('sent'):5} | good {sum(x['good'] for x in v)}/{len(v)} | after it was there {round(pct(w, .5)) if w else '-'}", flush=True)
