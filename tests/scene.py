"""Whether the description tells what a person sees: names, values, states, groups, rows, tables, dialogs, frames, shadow parts, drawings. No model.
   scene.py [chrome | firefox | own]   Run it at SCALE=1.25 SIZE=1920x1080 too."""
import sys; which = sys.argv[1] if len(sys.argv) > 1 else "chrome"; sys.argv = ["describe.py", "/tmp", which]
import pathlib; bench = pathlib.Path(__file__).resolve().parent.parent / "bench/describe.py"
exec(bench.read_text().split('if how == "apps":')[0].replace("__file__", repr(str(bench))))
import re
fails = 0
def show(case):
    go(f"open({json.dumps(PAGES[case])}{', {own: true}' if which == 'own' else ''})"); settle(1.2, 8); go("window('maximize')"); time.sleep(.6); c.ask({"t": "shot", "path": str(run / "x.jpg")}); l = c.look()["r"]
    if which == "own": go("scroll('bottom')"); time.sleep(.4); l += "\n" + c.look()["r"]  # its window is smaller here
    return l
def told(case, l, *want, no=()):
    global fails
    for w in want:
        ok = re.search(w, l, re.M) is not None; fails += not ok; print("ok  " if ok else "FAIL", case, "tells", w)
    for w in no:
        ok = re.search(w, l, re.M) is None; fails += not ok; print("ok  " if ok else "FAIL", case, "leaves out", w)
    if fails: print(l)
N = r"d?\d+ "
l = show("states"); told("states", l, r"^# Settings of the workshop", r'^\[Delivery\]\n ' + N + 'radio "By post"\n ' + N + r'radio "Collect it" \(checked\)\n ' + N + r'radio "By drone" \(disabled\)', r'^\[Billing\]\n ' + N + r'radio "By post" \(checked\)',
    r'checkbox "All branches" \(partly checked\)', r'textbox "Full name" = "Ama Boateng" \(required', r'textbox "Email" = "ama@" \(not valid', r'"Country" = "Ghana" \(' + (".*" if which == "firefox" else r".*options: Ghana \| Togo \| Benin"), r'"Password" = "•••"', r'"Note" = "Fixed by the office" \(read only',
    r'(toggle|switch) "Quiet mode" \(checked\)', r'(toggle|switch) "Turbo"$', r"Tank: 40", r'tab "Open jobs" \| ' + N + r'tab "Finished jobs" \(selected\)', r"Job \| Hours \| Paid\n- Table \| 12 \| yes\n- Chair \| 5 \| no", r'Oak plank (\| )?24.00 \| ' + N + 'button "Add to cart"',
    r'"Pin" \(on\)', r"A bench with two legs", no=(r"hunter2", r"Hidden words", r"^ ?- Delivery$"))
r = go("see('Country').map((x) => x.role + ' ' + x.value).join('~')"); ok = "combobox Ghana" in r; fails += not ok; print("ok  " if ok else "FAIL", "a program sees a drop-down with brackets in its options |", r[:120].replace("\n", " "))
l = show("frames"); told("frames", l, "Trip planner", r'button "Start again"', r'button "Next step"', r"Book a table at The Lantern", r'"Your name"', r'checkbox "Remind me" \(checked\)', r'button "Deep button"')
l = show("shadow"); told("shadow", l, r'- Tea (\| )?4.20 \| ' + N + 'button "Buy"', r'- Coffee (\| )?6.80 \| ' + N + 'button "Buy"', r'checkbox "Gift wrap" \(checked\)')
l = show("sheet"); told("sheet", l, r'"Formula" = "=SUM\(B2:B3\)"', r'A \| B \| C \| D', r'3 \| .*"?Food"? \| .*"?430"? \| .*"?395"?', r'"1630" \(selected', r"5 to 2\d \(empty\)", r'tab "Sheet 1" \(selected\)', no=("something is drawn",))
l = show("canvas"); told("canvas", l, r'button "New game"', "White to move", r"\(canvas ", r"\(picture Draw an arrow\).*\(picture Rub out\)", no=(r"\(canvas.*\n- \(canvas",))
# Where a program looks, each thing still has a line of its own.
r = go("see().map((x) => x.name || x.text).join('~')"); ok = "New game" in r and "Undo" in r and " | " not in r.split("\n")[0]; fails += not ok; print("ok  " if ok else "FAIL", "programs see them one by one |", r[:120].replace("\n", " "))
c.close(); print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
