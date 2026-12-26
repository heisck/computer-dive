"""What is pasted right after everything was selected takes its place, whichever way the window came to the front. No model."""
from chain import *
fails = 0; docs = pathlib.Path(os.environ["DIVE_RUN_HOME"], "Documents"); docs.mkdir(parents=True, exist_ok=True)
c = Core("--no-model", "--no-ui", "--no-voice"); f = docs / "notice.txt"; new = "The first line, put right, and long enough not to be typed.\nThe second one too."
q = subprocess.Popen(["/usr/bin/python3", str(REPO / "tests/pages/odd.py"), "Notes to self"]); mine = title("Notes to self")["id"]
def front(id): subprocess.run(["gdbus", "call", "--session", "--dest", "org.computerdive.Shell", "--object-path", "/org/computerdive/Shell", "--method", "org.computerdive.Shell.FocusWindow", str(id)], capture_output=True)
go = lambda s: c.ask({"t": "go", "code": s})[0]["r"]
other_ = docs / "shopping.txt"; other_.write_text("milk\neggs\n")
for n in range(int(os.environ.get("TIMES", 3))):
    f.write_text("The frist line.\nThe secnod one.\n"); p = subprocess.Popen(["gnome-text-editor", str(other_), str(f)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL); title("notice.txt"); time.sleep(3); front(mine); time.sleep(1)
    o = go("open('notice.txt')"); time.sleep(1.5); r = go(f"key('ctrl+a')\npaste({json.dumps(new)})\nkey('ctrl+s')\nwait(500)"); ok = f.read_text().strip() == new; fails += not ok
    print("ok  " if ok else "FAIL", "pasted over what was selected |", "" if ok else (f.read_text(), o[:300], r[:400]), flush=True); p.kill(); p.wait(); time.sleep(.5)
q.kill(); c.close(); print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
