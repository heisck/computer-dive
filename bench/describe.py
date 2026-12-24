#!/usr/bin/env python3
"""What a person sees next to what the model is told: a picture and the description of each of many different screens. No model.
SCALE=1.25 SIZE=1920x1080 scripts/headless.sh python3 bench/describe.py OUT chrome|firefox|own|apps [CASE ...]
Writes OUT/<how>-<case>.jpg and .txt (the time it took, its size, then the text). The browser has a profile made for this; public pages are only opened and read."""
import sys, pathlib; sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent / "tests"))
out, how, *only = pathlib.Path(sys.argv[1]).resolve(), *sys.argv[2:]; sys.argv = sys.argv[:1]
from lib import *
import http.server, functools, threading
out.mkdir(parents=True, exist_ok=True)
class Quiet(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *a): pass
srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), functools.partial(Quiet, directory=REPO / "tests/pages")); threading.Thread(target=srv.serve_forever, daemon=True).start()
here = f"http://127.0.0.1:{srv.server_port}/"; other = f"http://localhost:{srv.server_port}/"  # another site, as browsers see it
PAGES = {"mail": here + "mail.html", "states": here + "states.html", "frames": here + "frames.html?" + other, "shadow": here + "shadow.html", "sheet": here + "sheet.html", "canvas": here + "canvas.html",
    "shop": "https://books.toscrape.com/catalogue/category/books/travel_2/index.html", "map": "https://www.openstreetmap.org/#map=14/5.5560/-0.1969", "video": "https://www.youtube.com/results?search_query=how+chess+engines+work",
    "paint": "https://jspaint.app/", "form": "https://www.selenium.dev/selenium/web/web-form.html", "wiki": "https://en.wikipedia.org/wiki/Accra", "news": "https://news.ycombinator.com/", "code": "https://github.com/rust-lang/rust/issues"}
run = pathlib.Path(os.environ["XDG_RUNTIME_DIR"]); home = pathlib.Path(os.environ["DIVE_RUN_HOME"]); prof = run / "profile"; prof.mkdir()
apps = pathlib.Path(os.environ["XDG_DATA_HOME"], "applications"); apps.mkdir(parents=True, exist_ok=True)
if how == "firefox":
    (prof / "user.js").write_text("".join(f'user_pref("{k}",{v});' for k, v in {"browser.aboutwelcome.enabled": "false", "datareporting.policy.dataSubmissionEnabled": "false", "browser.shell.checkDefaultBrowser": "false", "termsofuse.acceptedVersion": "999", "browser.preonboarding.enabled": "false"}.items()))
    entry, name, line, cls = "org.mozilla.firefox.desktop", "Firefox", f"firefox --profile {prof} %u", "org.mozilla.firefox"
else: entry, name, line, cls = "google-chrome.desktop", "Google Chrome", f"{shutil.which('google-chrome')} --user-data-dir={prof} --no-first-run --no-default-browser-check --password-store=basic %U", "google-chrome"
(apps / entry).write_text(f"[Desktop Entry]\nType=Application\nName={name}\nExec={line}\nStartupWMClass={cls}\nMimeType=x-scheme-handler/http;x-scheme-handler/https;text/html;\n")
pathlib.Path(os.environ["XDG_CONFIG_HOME"], "mimeapps.list").write_text(f"[Default Applications]\nx-scheme-handler/http={entry}\nx-scheme-handler/https={entry}\ntext/html={entry}\n")
c = Core("--no-model", "--no-ui", "--no-voice", env={"DIVE_WEB": "own" if how == "own" else "", "HOME": str(home), "MOZ_ENABLE_WAYLAND": "1", "DIVE_LEARN": "off"})
def go(code): return c.ask({"t": "go", "code": code}, limit=60)[0]["r"]
def settle(least, most):
    time.sleep(least); had, end = -1, time.time() + most
    while time.time() < end and (had < 300 or "[still loading]" in c.look()["r"].split("\n")[0] or had != (had := len(c.look()["r"]))): time.sleep(.6)
def keep(case):
    c.ask({"t": "shot", "path": str(out / f"{how}-{case}.jpg")})  # the screen is being looked at during a request
    ms = [c.look()["ms"] for _ in range(4)]; l = c.look()["r"]; c.ask({"t": "shot", "path": str(out / f"{how}-{case}.jpg")})
    (out / f"{how}-{case}.txt").write_text(f"{pct(ms, .5):.0f} ms, {len(l)} letters, {l.count(chr(10))} lines\n{l}\n"); print(case, f"{pct(ms, .5):.0f} ms, {len(l)} letters", l.split("\n")[0][:110], flush=True)
alone = lambda cmd: subprocess.Popen(["env", "-i", *[f"{k}={v}" for k, v in {**os.environ, "HOME": str(home), "GTK_A11Y": "atspi"}.items() if k not in ("REAL_HOME", "REAL_DBUS")], *cmd], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
def programs():
    """What to start for each case, with something of its own to show."""
    work = home / "Project"; work.mkdir(); (work / "main.py").write_text("import sys\n\ndef greet(name):\n    return f'Hello {name}'\n\nprint(greet(sys.argv[1]))\n"); (work / "notes.md").write_text("# Notes\nBuy rice\n"); (work / "Pictures").mkdir()
    lo = ["libreoffice", f"-env:UserInstallation=file://{run}/lo", "--norestore", "--nologo"]
    long = "The market opened at six and by noon most of the yam had gone. Traders from the north brought onions, and the rain held off until four. "
    (work / "report.fodt").write_text(report(["Market report", *(f"{n}. {long * 3}" for n in range(1, 25))]))
    items = "Yam Rice Beans Onions Pepper Tomatoes Plantain Cassava Maize Okra Garlic Ginger".split()
    (work / "sales.fods").write_text(sheet([["Item", "Price", "Sold", "Town", "Seller"], *([t, 3 + n * 1.5, 40 - n, ["Accra", "Tamale", "Kumasi"][n % 3], ["Ama", "Kofi"][n % 2]] for n, t in enumerate(items))]))
    return {"settings": ["gnome-control-center", "display"], "files": ["nautilus", str(work)], "editor": ["gnome-text-editor", str(work / "notes.md")],
        "writer": [*lo, str(work / "report.fodt")], "calc": [*lo, str(work / "sales.fods")],
        "vscode": ["code", "--user-data-dir", str(run / "code"), "--extensions-dir", str(run / "ext"), "--disable-workspace-trust", "--skip-welcome", "--skip-release-notes", "--password-store=basic", str(work), str(work / "main.py")]}
if how == "apps":
    for case, cmd in programs().items():
        if only and case not in only: continue
        p = alone(cmd); settle(6 if case in ("vscode", "writer", "calc") else 2, 6); go("window('maximize')"); time.sleep(1); keep(case); go("window('close')"); time.sleep(.6)
else:
    for n, (case, url) in enumerate((k, v) for k, v in PAGES.items() if not only or k in only):
        go(f"open({json.dumps(url)}{', {own: true}' if how == 'own' else ''})" + ("; window('maximize')" if n == 0 else "")); settle(2.5 if n == 0 else 1, float(os.environ.get("WAIT", 9)))
        if case == "canvas" and how != "own": go("click('640,420')"); time.sleep(.3)
        keep(case)
c.close()
