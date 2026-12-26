"""A page that makes its whole list anew after every click: the next buttons told of before are still pressed when all is as it was, and none is when a row went
and another stands in its place. No model."""
from chain import *
PAGE = """<title>Rows</title><div id=l></div><script>let N=['Dentist','Rent','Paint','School','Market'],S=N.map(()=>''),L=[];function show(){l.innerHTML='';N.forEach((t,i)=>{const r=document.createElement('div');r.style='display:flex;gap:9px;padding:9px';
r.innerHTML='<span style="width:300px">'+t+'</span>';for(const k of ['star','bell','bin']){const b=document.createElement('button');b.style='width:38px;height:38px;color:'+(S[i].includes(k)?'red':'gray');b.innerHTML='<svg width=20 height=20><circle cx=10 cy=10 r=8 /></svg>';
b.onclick=()=>{L.push(k+t);if(k=='bin'){N.splice(i,1);S.splice(i,1)}else S[i]+=k;setTimeout(()=>{show();document.title='Rows '+L.join(' ')},LATE)};r.append(b)}l.append(r)})}show()</script>"""
run = pathlib.Path(os.environ["XDG_RUNTIME_DIR"]); bad = n = 0; c = Core("--no-model", "--no-ui", "--no-voice"); go = lambda s: c.ask({"t": "go", "code": s}, limit=60)[0]["r"]
# Which buttons, row by row three each, and what may have been pressed.
CASES = [("the same again", [3, 10, 4, 0], {"starRent bellSchool bellRent starDentist"}), ("one after the other", [3, 10, 0], {"starRent bellSchool starDentist"}),
         ("a row went", [2, 8, 11], {"binDentist", "binDentist binPaint", "binDentist binPaint binSchool"})]
for late in (0, 40, 90):
    f = run / f"rows{late}.html"; f.write_text(PAGE.replace("LATE", str(late))); p = other(sys.argv[1] if sys.argv[1:] else "chrome-read", f.as_uri()); title("Rows")
    for name, which, may in CASES * 2:
        go("window('raise', 'Rows'); key('F5'); wait(700)"); pick = f"const b = see('').filter((x) => x.role == 'button'), w = {which}.map((i) => b[i].id); if (b.length != 15) throw Error('buttons ' + b.length); "
        r = go(pick + ("click(w)" if "again" in name else f"for (const x of w) {{ click(x); {'' if 'other' not in name else 'wait(200)'} }}")); time.sleep(.5)
        t = title("Rows")["title"].split(" - ")[0].split(" — ")[0].removeprefix("Rows").strip(); ok = t in may; n += 1; bad += not ok
        print("ok  " if ok else "FAIL", f"{name}, made anew after {late} ms:", t, "" if ok else r[:300].replace("\n", " / "), flush=True)
    p.terminate(); time.sleep(.5)
c.close(); print("FAILED" if bad else "ALL PASSED", f"{bad} of {n}"); sys.exit(bool(bad))
