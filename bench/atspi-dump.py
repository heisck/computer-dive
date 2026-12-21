"""Times a full AT-SPI2 accessibility-tree walk on Linux and prints a compact text screen description sample."""
import sys, time
import gi
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi

INTERESTING = {"push button", "toggle button", "check box", "radio button", "menu item", "link", "entry", "text", "combo box",
               "page tab", "list item", "tree item", "heading", "label", "image", "slider", "spin button", "document web", "frame", "tool bar"}

def walk(acc, depth, out, stats, max_depth=60):
    stats["nodes"] += 1
    try:
        role = acc.get_role_name()
        states = acc.get_state_set()
        if depth >= 2 and not states.contains(Atspi.StateType.SHOWING):
            return
        name = acc.get_name() or ""
        if role in INTERESTING and (name or role in ("entry", "text")):
            try:
                ext = acc.get_extents(Atspi.CoordType.SCREEN)
                out.append(f"{'  '*min(depth,8)}{role} \"{name[:60]}\" @{ext.x},{ext.y} {ext.width}x{ext.height}")
            except Exception:
                out.append(f"{'  '*min(depth,8)}{role} \"{name[:60]}\"")
        if depth >= max_depth:
            return
        for i in range(acc.get_child_count()):
            child = acc.get_child_at_index(i)
            if child is not None:
                walk(child, depth + 1, out, stats)
    except Exception:
        stats["errors"] += 1

desktop = Atspi.get_desktop(0)
for rnd in range(2):
    t0 = time.perf_counter(); out = []; stats = {"nodes": 0, "errors": 0}
    apps = []
    for i in range(desktop.get_child_count()):
        app = desktop.get_child_at_index(i)
        if app is None: continue
        a0 = time.perf_counter(); n0 = stats["nodes"]
        walk(app, 0, out, stats)
        apps.append((app.get_name(), stats["nodes"] - n0, round((time.perf_counter() - a0) * 1000)))
    ms = (time.perf_counter() - t0) * 1000
    text = "\n".join(out)
    print(f"round {rnd}: {ms:.0f} ms, nodes={stats['nodes']}, errors={stats['errors']}, lines={len(out)}, chars={len(text)} (~{len(text)//4} tokens)")
print("per app (name, nodes, ms):", apps)
print("--- sample ---"); print(text[:2500])
