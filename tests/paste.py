"""The `paste` action, and presses, drags, keys and the wheel on a page that draws itself, in the order they were asked for. No model: paste.py"""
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
said = c.ask({"t": "nonsense"}, limit=5)[0]["r"]; ok = "no request" in said; bad += not ok; print("ok  " if ok else "FAIL", "an unknown request is answered", said[:200]); c.close(); print("FAILED" if bad else "ALL PASSED",bad); sys.exit(bool(bad))
