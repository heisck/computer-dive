"""Whole jobs that cross several pages, with the real model: how long, how many rounds, looks and thoughts, what was clicked that had no business to be, and whether what is there
afterwards is right. A job is a folder in tests/journeys/ (see its README). Uses the AI subscription.
   journeys.py [set=tune|held] [NAME ...]     dry: no model, only that each program comes up and isn't right already
   DIVE_OUT: folder for the rows (rows.jsonl), logs and pictures. bench/rounds.py runs old against new with it."""
import http.server, json, re, threading
from chain import *
sys.path.insert(0, str(REPO / "ui/tests")); from desktop import Desktop
HERE = REPO / "tests/journeys"; args = [a for a in sys.argv[1:] if a != "dry" and "=" not in a]; dry = "dry" in sys.argv; group = next((a[4:] for a in sys.argv if a.startswith("set=")), None)
run = pathlib.Path(os.environ["XDG_RUNTIME_DIR"]); home = run.parent / "home"; docs = home / "Documents"; docs.mkdir(parents=True, exist_ok=True)
out_ = pathlib.Path(os.environ.get("DIVE_OUT", REPO / "tests/logs/journeys")); out_.mkdir(parents=True, exist_ok=True); aslog = out_ / f"as-{os.getpid()}.jsonl"
state, acts, lock = {}, {}, threading.Lock()
class Serve(http.server.SimpleHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def __init__(self, *a): super().__init__(*a, directory=str(HERE))
    def log_message(self, *a): pass
    def end_headers(self): self.send_header("Cache-Control", "no-store"); super().end_headers()
    def do_POST(self):
        job, what = self.path.strip("/").split("/")[:2]; v = json.loads(self.rfile.read(int(self.headers["Content-Length"])) or b"{}")
        with lock:
            if what == "state": state.setdefault(job, {}).update(v)
            else: acts.setdefault(job, []).append({**v, "at": time.time()})
            said = json.dumps(state.get(job, {})).encode()
        self.send_response(200); self.send_header("Content-Type", "application/json"); self.send_header("Content-Length", str(len(said))); self.end_headers(); self.wfile.write(said)
web = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Serve); threading.Thread(target=web.serve_forever, daemon=True).start(); at = f"http://127.0.0.1:{web.server_port}"
env = {**{k: v for k, v in os.environ.items() if k in ("PATH", "DISPLAY", "WAYLAND_DISPLAY", "XAUTHORITY", "LANG", "DBUS_SESSION_BUS_ADDRESS") or k.startswith("XDG_")}, "HOME": str(home), "MOZ_ENABLE_WAYLAND": "1", "JOURNEY": at}
def start(*a, **k): return subprocess.Popen([str(x) for x in a], env={**env, **k}, cwd=docs, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
def soon(ok, secs=20):
    end = time.time() + secs
    while time.time() < end:
        if (r := ok()): return r
        time.sleep(.1)
prof = run / "profile"; prof.mkdir(); apps = pathlib.Path(os.environ["XDG_DATA_HOME"], "applications"); apps.mkdir(parents=True, exist_ok=True)
(run / "launch").write_text(f'#!/bin/sh\nexec {shutil.which("google-chrome")} --user-data-dir={prof} --no-first-run --no-default-browser-check --password-store=basic "$@"\n'); (run / "launch").chmod(0o700)
(apps / "google-chrome.desktop").write_text(f"[Desktop Entry]\nType=Application\nName=Google Chrome\nExec={run}/launch %u\nStartupWMClass=google-chrome\nMimeType=x-scheme-handler/http;x-scheme-handler/https;text/html;\n")
pathlib.Path(os.environ["XDG_CONFIG_HOME"], "mimeapps.list").write_text("[Default Applications]\nx-scheme-handler/http=google-chrome.desktop\nx-scheme-handler/https=google-chrome.desktop\ntext/html=google-chrome.desktop\n")
ff = run / "ff"; ff.mkdir(); (ff / "user.js").write_text('user_pref("browser.aboutwelcome.enabled",false);user_pref("datareporting.policy.dataSubmissionEnabled",false);user_pref("browser.shell.checkDefaultBrowser",false);user_pref("termsofuse.acceptedVersion",999);user_pref("browser.preonboarding.enabled",false);')
def launch(spec, name):
    how, url = spec.get("open", "chrome"), f"{at}/{name}/index.html"
    if how == "chrome": return [run / "launch", url, *(f"{at}/{name}/{p}" for p in spec.get("tabs", []))]
    if how == "phone": return [run / "launch", f"--app={url}", "--window-size=412,760"]
    if how == "firefox": return ["firefox", "--profile", ff, "--no-remote", url, *(f"{at}/{name}/{p}" for p in spec.get("tabs", []))]
    put = {"{home}": str(home), "{docs}": str(docs), "{run}": str(run), "{here}": str(HERE / name)}
    return [re.sub(r"\{(home|docs|run|here)\}", lambda m: put[m[0]], str(a)) for a in how]
def held(want, got): return got is not None and (re.search(want[3:], str(got), re.I) is not None if isinstance(want, str) and want.startswith("re:") else str(want).strip().lower() == str(got).strip().lower())
def turns(since, until):
    """What each request to the model took and wrote, from the log of bench/as."""
    all_ = []; r = None
    for l in open(aslog) if aslog.exists() else []:
        v = json.loads(l); t = v["at"] / 1000
        if not since <= t <= until: continue
        if v["what"] == "begins": r = {"at": t, "thought": False, "code": "", "tokens": 0, "words": "", "start": None, "sent": sum(v["usage"].get(k) or 0 for k in ("input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens"))}; all_.append(r)
        elif r is None: continue
        elif v["what"] == "block": r["thought"] |= v["kind"] == "thinking"
        elif v["what"] == "code": r["code"] += v["text"]; r["start"] = r["start"] or t
        elif v["what"] == "words": r["words"] += v["text"]
        elif v["what"] == "usage": r["tokens"] = (v["usage"].get("output_tokens_details") or {}).get("thinking_tokens") or 0; r["out"] = v["usage"].get("output_tokens")
        elif v["what"] == "came": r["came"] = v["text"][:1500]
        elif v["what"] == "ends": r["ends"] = t
    for r in all_:
        try: r["code"] = json.loads(r["code"])["code"]
        except Exception: pass
    return all_
ACTS = re.compile(r"\b(click|type|paste|key|drag|scroll|open|tab|window|system|media|back|forward|hover|reflex|run|page)\s*\(")
names = [p.parent.name for p in sorted(HERE.glob("*/job.json"))]; names = [n for n in names if (n in args if args else True)]; bad = 0
c = Core("--model", "sonnet", "--no-ui", "--no-voice", env={"DIVE_WEB": "", "DIVE_LEARN": "off", "PATH": f"{REPO / 'bench/as'}:{os.environ['PATH']}", "DIVE_AS": os.environ.get("DIVE_AS", "sonnet:low:adaptive"), "DIVE_AS_LOG": str(aslog)}); d = Desktop(); d.pump(1); d.hide_overview()
for name in names:
    spec = json.loads((HERE / name / "job.json").read_text())
    if group and spec.get("set", "tune") != group: continue
    for f, body in (spec.get("files") or {}).items(): (docs / f).parent.mkdir(parents=True, exist_ok=True); (docs / f).write_text(body)
    before = {w["id"] for w in windows()}; p = start(*launch(spec, name), JOB=name); w = soon(lambda: next((w for w in windows() if w["id"] not in before and spec.get("title", "") in w["title"]), None), 60); time.sleep(spec.get("settle", 2)); asks = spec["ask"] if isinstance(spec["ask"], list) else [spec["ask"]]
    def right():
        got = dict(state.get(name, {}))
        for f in spec.get("read") or []: got[f] = (docs / f).read_text(errors="replace") if (docs / f).exists() else None
        return {k: got.get(k) for k, v in spec["want"].items() if not held(v, got.get(k))}
    if dry: ok = w and right(); print("ok  " if ok else "FAIL", name, "comes up and isn't done yet |", w and w["title"], "| still to come:", list(right())); bad += not ok; d.pump(.5); d.shot(out_ / f"{name}.png")
    else:
        for n, ask in enumerate(asks):
            t = time.time(); box = []; th = threading.Thread(target=lambda: box.append(c.say(ask)[-1]), daemon=True); th.start(); th.join(spec.get("secs", 150)); done = not th.is_alive(); t1 = time.time()
            if not done: c.ask({"t": "stop"}); th.join(15)
            last = n + 1 == len(asks)
            if last: soon(lambda: not right(), 2)
            missing = right() if last else {}; T = turns(t - .05, t1 + .5); r = box[0] if box else {}; time.sleep(.3)
            odd = [a["name"] for a in acts.get(name, []) if t <= a["at"] <= t1 + .5 and not (a["name"] and any(re.search(f, a["name"], re.I) for f in spec["fine"]))]
            row = {"job": name if len(asks) == 1 else f"{name}.{n + 1}", "way": os.environ.get("DIVE_AS_NAME", ""), "ok": done and not missing, "missing": missing, "secs": round(t1 - t, 2), "rounds": len(T), "looks": sum("picture(" in x["code"] for x in T), "idle": sum(bool(x["code"]) and not ACTS.search(x["code"]) for x in T),
                "thoughts": sum(x["thought"] for x in T), "tokens": sum(x["tokens"] for x in T), "failed": sum("FAILED" in x.get("came", "") for x in T), "wrong": odd, "starts": [round((x["start"] - x["at"]) * 1000) for x in T if x["start"]], "said": (r.get("reply") or "")[:200], "error": r.get("error"), "turns": T}
            with open(out_ / "rows.jsonl", "a") as f: f.write(json.dumps(row) + "\n")
            bad += not row["ok"]; print("ok  " if row["ok"] else "FAIL", row["job"], f"{row['secs']:.1f} s, {row['rounds']} rounds, {row['thoughts']} thoughts ({row['tokens']}), {row['looks']} looks, {row['failed']} failed, wrong {odd}", "| missing " + json.dumps(missing) if missing else "", row["error"] or "", flush=True)
        d.pump(.3); d.shot(out_ / f"{name}-{os.environ.get('DIVE_AS_NAME', '')}.png")
    for x in windows():
        if x["id"] not in before: subprocess.run(["gdbus", "call", "--session", "--dest", "org.computerdive.Shell", "--object-path", "/org/computerdive/Shell", "--method", "org.computerdive.Shell.WindowAction", str(x["id"]), "close"], capture_output=True)
    time.sleep(.5)
    try: os.killpg(p.pid, 15)
    except ProcessLookupError: pass
    time.sleep(1)
for f in pathlib.Path(os.environ["XDG_STATE_HOME"]).rglob("*.jsonl"): shutil.copy(f, out_ / f"session-{os.getpid()}.jsonl")
c.close(); web.shutdown(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
