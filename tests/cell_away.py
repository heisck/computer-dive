"""The user goes to a window of their own at any moment around a click into a cell and the paste after it: it stands in the cell when it is said to, never in the user's window, and it is not refused for want of a field, as LibreOffice had not told yet that the cell has the keyboard. No model."""
import collections, re, threading
from chain import *
home = pathlib.Path(os.environ["DIVE_RUN_HOME"]); docs = home / "Documents"; docs.mkdir(parents=True, exist_ok=True); f = docs / "sales.fods"; f.write_text(sheet([["Item", "Price", "Sold"], ["Yam", 3, 40], ["Rice", 4.5, 39], ["Beans", 6, 5]]))
c = Core("--no-model", "--no-ui", "--no-voice"); go = lambda s: c.ask({"t": "go", "code": s})[0]["r"]; look = lambda: c.look()["r"]; notes = home / "notes"
def until(what, limit):
    end = time.time() + limit
    while not re.search(what, r := look()) and time.time() < end: time.sleep(.2)
    return r
def focus(i): subprocess.run(["gdbus", "call", "--session", "--dest", "org.computerdive.Shell", "--object-path", "/org/computerdive/Shell", "--method", "org.computerdive.Shell.FocusWindow", str(i)], capture_output=True)
q = subprocess.Popen(["/usr/bin/python3", "-u", REPO / "tests/pages/odd.py", "Notes to self"], stdout=notes.open("w"), stderr=subprocess.DEVNULL); mine = title("Notes to self")["id"]
subprocess.Popen(["libreoffice", f"-env:UserInstallation=file://{os.environ['XDG_RUNTIME_DIR']}/lo", "--norestore", "--nologo", str(f)], env={**os.environ, "HOME": str(home)}, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
title("sales.fods", 60); go("window('maximize')"); r = until(r"y of its row: [^\n]*\n(.*\n)*?.*row 2 .*Yam", 40); at = dict(re.findall(r"\b([A-Z]) (\d+)", re.search(r"y of its row: (.*)", r)[1])); y = dict(re.findall(r"row (\d+) \(y (\d+)\)", r)); all_ = collections.Counter(); odd = []
for i in range(32):
    go("window('raise', 'sales')"); late = .1 + .025 * (i // 2)
    if i % 2: focus(mine); time.sleep(.3)
    t = threading.Thread(target=lambda: (time.sleep(late), focus(mine))); t.start(); x = go(f"click('{at['D']},{y['2']}'); paste('W{i}'); key('Enter')"); t.join(); time.sleep(.3)
    go("window('raise', 'sales'); wait(200)"); there = bool(re.search(rf"Yam \| 3 \| 40 \| W{i}\b", until(rf"Yam \| 3 \| 40 \| W{i}\b", 1))); done = "FAILED" not in x
    k = "refused for want of a field" if "nothing has the keyboard" in x else "done" if done and there else "told that keys were lost" if "may not all have arrived" in x else "said to be done, not there" if done else "left, the user is elsewhere"; all_[k] += 1
    if k not in ("done", "told that keys were lost", "left, the user is elsewhere"): odd.append((late, i % 2, x[:300].replace("\n", " / ")))
theirs = notes.read_text().replace("\n", " "); bad = bool(odd or theirs); print("ok  " if not bad else "FAIL", dict(all_), "| in the user's window:", theirs or "nothing", *odd[:3], flush=True)
c.close(); q.kill(); print("FAILED" if bad else "ALL PASSED", int(bad)); sys.exit(bad)
