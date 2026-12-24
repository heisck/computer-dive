"""The user's Chrome as it is when nobody has asked it anything yet, with another program in front: it says nothing of its tabs until it is woken. What is open is
then found by its name, comes to the front, and the pointer is seen to go there. No model."""
import threading
from chain import *
bad = 0; run = pathlib.Path(os.environ["XDG_RUNTIME_DIR"]); apps = pathlib.Path(os.environ["XDG_DATA_HOME"], "applications"); apps.mkdir(parents=True, exist_ok=True)
def check(name, ok, *said): global bad; bad += not ok; print("ok  " if ok else "FAIL", name, "|", *(str(x)[:400].replace("\n", " / ") for x in said), flush=True)
prof = run / "profile"; prof.mkdir(); (run / "launch").write_text(f'#!/bin/sh\nexec {shutil.which("google-chrome")} --user-data-dir={prof} --no-first-run --no-default-browser-check --password-store=basic "$@"\n'); (run / "launch").chmod(0o700)
(apps / "google-chrome.desktop").write_text(f"[Desktop Entry]\nType=Application\nName=Google Chrome\nExec={run}/launch %u\nStartupWMClass=google-chrome\nMimeType=x-scheme-handler/http;x-scheme-handler/https;text/html;\n")
pathlib.Path(os.environ["XDG_CONFIG_HOME"], "mimeapps.list").write_text("[Default Applications]\nx-scheme-handler/http=google-chrome.desktop\nx-scheme-handler/https=google-chrome.desktop\ntext/html=google-chrome.desktop\n")
c = Core("--no-model", "--no-ui", "--no-voice", env={"DIVE_WEB": ""}); ui = []; threading.Thread(target=lambda: [ui.append(json.loads(l)) for l in c.ui], daemon=True).start()
page = lambda n: (REPO / "tests/pages" / n).as_uri()
p = subprocess.Popen([run / "launch", page("mail.html"), page("board.html")], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
front = lambda: next((w for w in windows() if w["focused"]), {"title": "", "x": 0, "y": 0, "w": 0, "h": 0})
def soon(ok, secs=20):
    end = time.time() + secs
    while not ok() and time.time() < end: time.sleep(.05)
    return ok()
assert soon(lambda: any("Google Chrome" in w["title"] for w in windows())); time.sleep(3); first = [w["title"] for w in windows()][0]
q = subprocess.Popen(["/usr/bin/python3", str(REPO / "tests/pages/odd.py"), "Notes to self"], stdout=subprocess.DEVNULL); assert soon(lambda: "Notes" in front()["title"]); time.sleep(1)
def go(name, code, want, deep=60):
    ui.clear(); t = time.time(); r = c.ask({"t": "go", "code": code})[0]["r"]; ms = (time.time() - t) * 1000; ok = soon(lambda: want in front()["title"], 2); w = front(); at = [(m["x"], m["y"]) for m in ui if m["t"] == "cursor" and "x" in m]
    check(f"{name} ({ms:.0f} ms)", ok and "FAILED" not in r, r[:200], w["title"]); check("   the pointer goes there", bool(at) and w["x"] <= at[-1][0] <= w["x"] + w["w"] and w["y"] <= at[-1][1] <= w["y"] + deep, at, [w[k] for k in "xywh"])
go("a tab in a browser nobody has asked", "tab('board')", "board 1"); go("a window by its title", "open('Notes to self')", "Notes to self"); go("a tab by its title, opened like an app", "open('board 1')", "board 1")
# Titles as they really are: with a dash, with a file's name, with one that could be an address.
more = [subprocess.Popen(["/usr/bin/python3", str(REPO / "tests/pages/odd.py"), n], stdout=subprocess.DEVNULL) for n in ("sales.ods — LibreOffice Calc", "Weaving - Wikipedia — Reader", "todo.md (~/Documents) - Text Editor")]
assert soon(lambda: len([w for w in windows() if w["w"]]) == 5), windows(); time.sleep(2)   # each comes to the front as it starts
for asked, want in (("sales.ods", "sales.ods"), ("Weaving - Wikipedia", "Weaving"), ("todo.md", "todo.md"), ("Notes to self", "Notes")): go(f"open('{asked}')", f"open({asked!r})", want)
r = c.ask({"t": "go", "code": "open('letter.txt')"})[0]["r"]; check("a file that isn't open is not taken for a website", "FAILED" in r and len(windows()) == 5, r[:200])
for m in more: m.kill()
# A date in one go, in the user's own browser.
(run / "date.html").write_text("<title>when</title><label>Arrival <input id=a type=date></label><p><label>Leaving <input id=b type=date></label><p><label>Hours <input id=h type=number value=1></label><script>oninput=()=>document.title='when '+a.value+' '+b.value+' '+h.value+'.'</script>")
subprocess.run([run / "launch", (run / "date.html").as_uri()], capture_output=True, timeout=20); assert soon(lambda: any("when" in w["title"] for w in windows())), windows(); time.sleep(1); go("the page with the dates", "tab('when')", "when")
go("dates", "type('Arrival', '2027-03-14'); type('Leaving', '2027-11-02')", "when 2027-03-14 2027-11-02", 800)
for n in (4, 12, 4, 30, 7): go(f"a number field gets {n}", f"type('Hours', '{n}')", f"when 2027-03-14 2027-11-02 {n}.", 800)
r = c.ask({"t": "go", "code": "type('Arrival', '03/14/2027')"})[0]["r"]; check("a date written so that it isn't clear is not said to be in", "like 2027-01-31" in r and "2027-03-14" in front()["title"], r[:300])
go("back to the tabs from before", "tab('close', 'when'); tab('board')", "board 1")
n = c.look()["r"].split("\n")[0]; check("nothing was opened twice", "of 2" in n, n)
p.kill(); q.kill(); c.close(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
