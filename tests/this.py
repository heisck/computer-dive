"""What "this" means: what the user's own mouse is on, and what they have selected. No model. A real pointer moves over a real page."""
from lib import *
import re
sys.path.insert(0, str(REPO / "ui/tests"))
from desktop import Desktop
page = pathlib.Path(os.environ["XDG_RUNTIME_DIR"], "this.html"); page.write_text("<title>This</title><body style='margin:0'><button style='position:fixed;left:200px;top:200px;width:300px;height:80px'>Blue shoes</button><p style='position:fixed;left:200px;top:400px;font-size:30px'>Akwaaba means welcome</p><input id=s style='position:fixed;left:200px;top:500px' value='alpha beta'><input id=p type=password style='position:fixed;left:200px;top:560px'>")
c = Core("--no-model", "--no-voice", url=page.as_uri()); d = Desktop(); d.pump(2); d.hide_overview(); d.pump(.5); fails = 0
go = lambda code: c.ask({"t": "go", "code": code})[0]["r"]; got = lambda: c.ask({"t": "pointed"})[0]["r"]
def check(name, good, note): global fails; fails += not good; print("ok  " if good else "FAIL", name, repr(note), flush=True)
# The pointer is moved in the screen's own pixels, pages count as windows do: not the same where the screen is set to 125%.
move = lambda x, y: d.move(x * k, y * k)
def hand(x, y):
    for i in range(12): move(x - 60 + 5 * (i + 1), y); d.pump(.02)
    d.pump(.1)
r = go("page(() => [screenX + (outerWidth - innerWidth) / 2, screenY + outerHeight - innerHeight].map(Math.round).join())"); print(r); o = [int(v) for v in re.search(r"^(-?\d+),(-?\d+)$", r, re.M).groups()]
k = d.frame[1] / int(re.search(r"^\d+$", go("log(page(() => screen.width))"), re.M)[0])
hand(o[0] + 350, o[1] + 240); r = got(); check("a button", 'button "Blue shoes"' in r and "their mouse is on" in r, r)
hand(o[0] + 260, o[1] + 450); r = got(); check("words", "Akwaaba means welcome" in r, r)
go('click("Blue shoes")'); r = got(); check("not after we did something", "mouse" not in r, r)
hand(o[0] + 350, o[1] + 240); r = got(); check("again once they move", "Blue shoes" in r, r)
go("page(() => { const e = document.getElementById('s'); e.focus(); e.setSelectionRange(6, 10) })"); r = got(); check("the text selected in a field", 'selected "beta"' in r, r)
go("page(() => { document.activeElement.blur(); getSelection().selectAllChildren(document.querySelector('p')) })"); r = got(); check("the text selected on the page", 'selected "Akwaaba means welcome"' in r, r)
go("page(() => { const e = document.getElementById('p'); e.value = 'hunter2'; e.focus(); e.select() })"); r = got(); check("never a password", r == "" or "selected" not in r, r)
go('click("Blue shoes")')
go("page(() => { window.jam = setInterval(() => { const t = performance.now(); while (performance.now() - t < 100); }, 110) })")
move(o[0] + 900, o[1] + 600); d.pump(.8); hand(o[0] + 350, o[1] + 240); r = got(); check("a hand on a page that is busy", 'button "Blue shoes"' in r, r)
c.close(); print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
