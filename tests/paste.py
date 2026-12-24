"""The `paste` action, and presses, drags, keys and the wheel on a page that draws itself, in the order they were asked for. No model: paste.py"""
import re
from lib import *
P=pathlib.Path(os.environ["XDG_RUNTIME_DIR"])/"p.html"
P.write_text('''<title>Paste</title><input id=a aria-label=Name><input type=password aria-label=Secret><input autocomplete=cc-number aria-label=Card><textarea id=t aria-label=Notes></textarea><div contenteditable aria-label=Rich role=textbox id=r></div><div contenteditable aria-label=Plain role=textbox id=p></div><button onclick=1>Canvas</button><p id=o></p><script>addEventListener("paste",e=>{if(document.activeElement.id=="r"){e.preventDefault();document.querySelector("#o").textContent="page took "+e.clipboardData.getData("text/html")+"|"+e.clipboardData.getData("text/plain").length}})</script>''')
c=Core("--no-model","--no-ui","--no-voice",url=P.as_uri()); bad=0
def t(n,a,want,js=None,val=None):
    global bad
    r=c.act(*a); got=" / ".join(x["r"] for x in r); ok=want in got
    if js: v=c.act({"do":"script","text":"return "+js})[0]["r"]; ok&=val in v; got+=" => "+v
    bad+=not ok; print("ok  " if ok else "FAIL",n,got[:200])
t("into a field",[{"do":"paste","on":"Name","text":"sam"}],"pasted","a.value","sam")
t("lines into a text box",[{"do":"paste","on":"Notes","text":"a\tb\nc\td"}],"pasted","JSON.stringify(t.value)","a\\tb\\nc\\td")
t("the page takes html", [{"do": "paste", "on": "Rich", "text": "<b>hi</b>"}], "pasted", "o.textContent", "<b>hi")
t("html stays rich by itself", [{"do": "paste", "on": "Plain", "text": "<b>hi</b>"}], "pasted", "p.innerHTML", "<b>hi‹/b>")
t("the caret stays where it was put",[{"do":"click","on":"Name"},{"do":"key","text":"Home"},{"do":"paste","on":"Name","text":"Uncle "}],"pasted","a.value","Uncle sam")
t("password refused",[{"do":"paste","on":"Secret","text":"x"}],"password")
t("card refused",[{"do":"paste","on":"Card","text":"4111"}],"password or card")
t("what a script returned",[{"do":"script","text":"return 'x'.repeat(9000)"},{"do":"paste","on":"Notes"}],"pasted","t.value.length","9007")
t("nowhere is said",[{"do":"paste","on":"Canvas","text":"x"}],"nothing there takes text")
K = P.with_name("k.html"); K.write_text("<title>Canvas</title><body style='margin:0;overflow:hidden'><canvas width=1200 height=600></canvas>")
c.act({"do": "open", "on": K.as_uri()}, {"do": "script", "text": "window.L=[];for(const t of ['pointerdown','pointerup','paste','wheel','keydown'])addEventListener(t,e=>L.push(t+(e.code||'')+(e.deltaY>0?'+':'')),true)"})
seen = "L.splice(0).join(' ')"
t("a press comes before what follows it", [{"do": "click", "on": "640,500"}, {"do": "paste", "text": "x"}], "clicked", seen, "pointerdown pointerup paste")
t("so does a drag", [{"do": "drag", "on": "900,700", "to": "700,500"}, {"do": "paste", "text": "x"}], "dragged", seen, "pointerdown pointerup paste")
t("the wheel turns where nothing scrolls", [{"do": "scroll", "by": 1}, {"do": "wait", "ms": 200}], "wheel", seen, "wheel+")
t("keys by their other names", [{"do": "key", "text": "Page_Down"}, {"do": "key", "text": "ctrl+shift+comma"}], "pressed", seen, "keydownPageDown keydownComma")
# In a program of the desktop: one click, the end of the text, then more of it into the same field. A second click there selected the last line, which the new one replaced.
f = P.with_name("a list to add to.txt"); f.write_text("rice\nbeans\n"); ed = subprocess.Popen(["gnome-text-editor", "-s", str(f)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
def wins(): r = subprocess.run("gdbus call --session --dest org.computerdive.Shell --object-path /org/computerdive/Shell --method org.computerdive.Shell.GetWindows", shell=True, capture_output=True, text=True).stdout; return json.loads(r[r.index("["):r.rindex("]") + 1])
for on in ("text", "place"):
    end = time.time() + 15; n = None
    while not n and time.time() < end: n = re.search(r"(d\d+) textbox", c.look()["r"]); time.sleep(.2)
    if not n: bad += 1; print("FAIL", "the text editor is read", c.look()["r"][:600]); break
    w = next(w for w in wins() if "Text Editor" in w["title"]); on = n[1] if on == "text" else f"{w['x'] + w['w'] // 2},{w['y'] + w['h'] // 2}"; more = "yam" if on == n[1] else "salt"
    r = c.act({"do": "click", "on": on}, {"do": "key", "text": "ctrl+End"}, {"do": "paste", "on": on, "text": more + "\n"}, {"do": "key", "text": "ctrl+s"}); time.sleep(.6)
    t_ = f.read_text(); ok = all(k in t_ for k in ("rice", "beans", more)); bad += not ok; print("ok  " if ok else "FAIL", "more into the text editor by", on, "|", repr(t_), [x["r"][:120] for x in r])
ed.kill(); f.unlink()
said = c.ask({"t": "nonsense"}, limit=5)[0]["r"]; ok = "no request" in said; bad += not ok; print("ok  " if ok else "FAIL", "an unknown request is answered", said[:200]); c.close(); print("FAILED" if bad else "ALL PASSED",bad); sys.exit(bool(bad))
