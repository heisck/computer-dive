"""Addresses open in the user's own browser, and it is worked there: tabs, whole pages, scrolling, typing. No model. A browser with a profile made for this.
   theirs.py chrome|firefox"""
import http.server, threading, urllib.parse
from chain import *
which = sys.argv[1] if len(sys.argv) > 1 else "chrome"; bad = 0; run = pathlib.Path(os.environ["XDG_RUNTIME_DIR"]); home = run.parent / "home"
def check(name, ok, said=""):
    global bad; bad += not ok; print("ok  " if ok else "FAIL", name, "" if ok else f"| {str(said)[:600]}".replace("\n", " / "), flush=True)
got = []
class Pages(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        u = urllib.parse.urlparse(self.path); got.append(self.path); name = u.path.strip("/") or "start"
        body = "".join(f"<h2>Part {i}</h2><p>Words of part {i}, worth {i * 7} coins. <a href='/to{i}'>link {i}</a> <button onclick=\"this.textContent='done {i}'\">Follow</button></p>" for i in range(60)) if name == "long" else "<p>Little to see.</p>"
        out = f"<title>{name} page</title><body><h1>{name}</h1><label>Your name <input id=n></label> <label>Remarks <textarea oninput=\"document.title='said '+this.value\"></textarea></label>{body}".encode()
        self.send_response(200); self.send_header("content-type", "text/html"); self.end_headers(); self.wfile.write(out)
    def log_message(self, *a): pass
srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Pages); threading.Thread(target=srv.serve_forever, daemon=True).start(); base = f"http://127.0.0.1:{srv.server_port}"
# The browser's launcher as installed, but with a profile of its own: neither the test nor the core may touch the real one.
prof = run / "profile"; prof.mkdir(); apps = pathlib.Path(os.environ["XDG_DATA_HOME"], "applications"); apps.mkdir(parents=True, exist_ok=True)
if which == "firefox":
    (prof / "user.js").write_text("".join(f'user_pref("{k}",{v});' for k, v in {"browser.aboutwelcome.enabled": "false", "datareporting.policy.dataSubmissionEnabled": "false", "browser.shell.checkDefaultBrowser": "false", "termsofuse.acceptedVersion": "999", "browser.preonboarding.enabled": "false"}.items()))
    entry, name, line = "org.mozilla.firefox.desktop", "Firefox", f"firefox --profile {prof} %u"
else: entry, name, line = "google-chrome.desktop", "Google Chrome", f"{shutil.which('google-chrome')} --user-data-dir={prof} --no-first-run --no-default-browser-check --password-store=basic %U"
(apps / entry).write_text(f"[Desktop Entry]\nType=Application\nName={name}\nExec={line}\nStartupWMClass={'org.mozilla.firefox' if which == 'firefox' else 'google-chrome'}\nMimeType=x-scheme-handler/http;x-scheme-handler/https;text/html;\n")
pathlib.Path(os.environ["XDG_CONFIG_HOME"], "mimeapps.list").write_text(f"[Default Applications]\nx-scheme-handler/http={entry}\nx-scheme-handler/https={entry}\ntext/html={entry}\n")
c = Core("--no-model", "--no-ui", "--no-voice", env={"DIVE_WEB": "", "HOME": str(home), "MOZ_ENABLE_WAYLAND": "1"})
def go(code):
    t = time.time(); r = c.ask({"t": "go", "code": code}, limit=40)[0]["r"]; go.ms = (time.time() - t) * 1000; return r
def step(name, code, want, no="FAILED"):
    r = go(code); check(f"{name} ({go.ms:.0f} ms)", want in r and no not in r, r); return r
own = lambda: [w["title"] for w in windows() if "Testing" in w["app"] or "Chromium" in w["app"]]
step("an address opens in the user's browser, started for it", f"open('{base}/one')", f"in the user's {name}"); check("not in ours", not own(), own())
r = step("what is there is told, with its address", "log(read(''))", "Little to see"); check("the head says where", f"{base}/one" in c.look()["r"], c.look()["r"][:300])
r = step("the next one, in the same tab", f"open('{base}/two')", "two page"); check("just one tab", "[tab" not in c.look()["r"].split("\n")[0], c.look()["r"][:200])
step("one more tab when asked for", f"open('{base}/long', {{new: true}})", "[tab 2 of 2")
step("the whole page is read, not only what shows", "log(read('part 47'))", "worth 329 coins")
step("waiting for words further down", "wait('Words of part 58')", "")
r = step("a control further down is brought into view and clicked", "click('link 40')", "to40 page"); step("back", "back()", "long page")
step("everything on the page, with where links lead", "log(see('link 33', {all: true}))", "/to33" if which == "chrome" else "link 33")
step("scrolling", "scroll(2)", "scrolled 2"); step("to words", "scroll('Part 30')", "in view"); step("and to the top", "scroll('top')", "")
step("filling a field by name", "type('Remarks', 'hello there')", "typed into"); step("and it arrived", "wait(100)", "said hello there")
r = go(f"key('ctrl+t'); type('{base}/typed'); key('Delete'); key('Enter'); wait('Little to see')"); check("typing without a field goes to what has the keyboard", "/typed" in got, r)
step("a tab by its words", "tab('two page')", "two page"); step("closing one by its words", "tab('close', 'typed page')", "closed 1 tab")
step("no such tab", "tab('nothing like it')", "no tab matches", "\0")
import socket as so; free = so.socket(); free.bind(('127.0.0.1', 0)); shut = free.getsockname()[1]; free.close()
r = go(f"open('http://127.0.0.1:{shut}/')"); check("a page that doesn't load is told of", "did not load" in r or "has not come up" in r, r)
r = go(f"open('{base}/ours', {{own: true}})"); check("our own only when asked for", "FAILED" not in r and "ours page" in r and own(), (r, own()))
r = step("and the user's again without saying so", f"open('{base}/three')", f"in the user's {name}")
c.close(); srv.shutdown(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
