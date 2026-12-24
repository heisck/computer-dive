"""How fast the voice is on this computer: stt/.venv/bin/python bench/speak-bench.py [THREADS…]
Each round waits for the computer to be calm (others under 15% of it) for up to a minute, and says how busy it was."""
import os, resource, statistics as st, subprocess, sys, time
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "../voice"))
TEXTS = """The meeting moved to Thursday at three, and Anna will join by phone.
You have two new messages, one from the bank and one from your brother.
It's raining in Accra now, but the sky should clear before evening.
Your battery is almost empty, so plug it in soon.
Sent.
There are three ways to do this, and the quickest one takes about a minute.""".splitlines()
def busy(s=.5):
    read = lambda: [int(x) for x in open("/proc/stat").readline().split()[1:9]]
    a = read(); time.sleep(s); b = read(); d = [y - x for x, y in zip(a, b)]
    return 1 - (d[3] + d[4]) / max(1, sum(d))
def calm(most=.15, wait=float(os.environ.get("WAIT", "60"))):
    end = time.monotonic() + wait
    while (b := busy()) > most and time.monotonic() < end: pass
    return b
def one(threads):
    os.environ["DIVE_SPEAK_THREADS"] = str(threads)
    import speak_models
    before = calm(); t = time.perf_counter(); m = speak_models.load(); load = time.perf_counter() - t; rows = []
    for text in ["Ready."] + TEXTS * 2:
        t, first, n, c = time.perf_counter(), None, 0, time.process_time()
        for a, _ in m.stream(text, ""):
            first = first or time.perf_counter() - t; n += len(a)
        rows.append((first, time.perf_counter() - t, n / m.rate, time.process_time() - c))
    cold, rows = rows[0], rows[1:]; long = sum(r[2] for r in rows)
    print(f"threads {threads or 'own choice'}: loaded in {load * 1000:.0f} ms, first word ever {cold[0] * 1000:.0f} ms; first sound {st.median(r[0] for r in rows) * 1000:.0f} ms (worst {max(r[0] for r in rows) * 1000:.0f}); "
          f"real-time factor {sum(r[1] for r in rows) / long:.3f}, CPU {sum(r[3] for r in rows) / long:.2f} s per s; peak {resource.getrusage(resource.RUSAGE_SELF).ru_maxrss // 1024} MB; others {before:.0%}", flush=True)
if os.environ.get("ONE"): one(int(os.environ["ONE"]))
else:
    for n in sys.argv[1:] or ["0", "1", "2", "4"]: subprocess.run([sys.executable, __file__], env={**os.environ, "ONE": n})
