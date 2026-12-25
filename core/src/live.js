// What a live program can call. Everything waits by itself, so nothing here needs `await`, though it does no harm.
(() => {
  const host = (what, args) => JSON.parse(__host(what, JSON.stringify(args ?? {})));
  const middle = (b) => `${b.cx ?? b.x + (b.w ?? 0) / 2},${b.cy ?? b.y + (b.h ?? 0) / 2}`;
  const spot = (on) => on == null ? undefined : typeof on === "object" ? String(on.id ?? on.name ?? (typeof on.x === "number" && typeof on.y === "number" ? middle(on) : on)) : String(on);
  let source = "";
  /** A plain number to wait is a guess at how long something takes to show, unless it sets a pace: written beside a loop, or come to again. */
  let loops = false, waited = new Set();
  const guessed = () => { const from = String(new Error().stack), again = waited.has(from); waited.add(from); return !loops && !again; };
  /** A value that was never found turns into a word when it is put in a text; going on with it would do or say something made up. */
  const whole = (a) => {
    for (const v of ["open", "click", "tab", "say"].includes(a.do) ? [a.on, a.text, ...a.many ?? []] : []) {
      const gap = /\bundefined\b|\bNaN\b|\[object Object\]/.exec(v ?? "")?.[0];
      if (gap && !source.includes(gap)) throw new Error(`"${v.slice(0, 80)}" has ${gap} in it: something it was made of was not found`);
    }
    return a;
  };
  const act = (a) => { host("act", whole(a)); };
  const words = (x) => typeof x === "string" ? x : x instanceof Error ? x.message : JSON.stringify(x, (k, v) => typeof v === "function" ? undefined : v) ?? String(x);
  /** Its look comes first, so that it is known when the words begin to be written; after them does too. */
  const told = (/** @type {any[]} */ [a, b]) => a && typeof a === "object" && !Array.isArray(a) && typeof b === "string" ? [b, a] : [a, b];
  const item = (line) => {
    const m = /^([dp]?\d+) (\S+) "(.*?)"(?: = "(.*)")?(?: \((.*)\))?$/s.exec(line);
    if (m) return { id: m[1], role: m[2], name: m[3], value: m[4] ?? "", state: m[5] ?? "" };
    const t = /^([-#]) (.*)$/s.exec(line);
    return t ? { role: t[1] === "#" ? "heading" : "text", name: t[2], value: "", state: "" } : null;
  };
  const heard = {};
  const all = {
    open: (on, o) => act({ do: "open", on: spot(on), ...o }),
    click: (on, o) => act(Array.isArray(on) ? { do: "click", many: on.map(spot), ...o } : { do: "click", on: spot(on), ...o }),
    hover: (on) => act({ do: "hover", on: spot(on) }),
    drag: (on, to) => act(Array.isArray(on) && to === undefined ? { do: "drag", many: on.map(spot) } : { do: "drag", on: spot(on), to: spot(to) }),
    type: (on, text, o) => text === undefined ? act({ do: "type", on: "", text: String(on) }) : act({ do: "type", on: spot(on) ?? "", text: String(text), ...o }),
    paste: (text, on) => act({ do: "paste", on: spot(on) ?? "", text: words(text) }),
    key: (text, times) => act({ do: "key", text, times }),
    scroll: (to) => act(typeof to === "number" ? { do: "scroll", by: to } : { do: "scroll", to }),
    say: (...a) => { const [text, o] = told(a); act({ ...o, do: "say", text: words(text) }); },
    done: (...a) => { const [text, o] = told(a); if (text) act({ ...o, do: "say", text: words(text), last: true }); host("over"); },
    goal: (text) => { host("goal", { text: words(text ?? "") }); },
    lookup: (question) => host("lookup", { question }),
    later: (when, what, o) => host("later", when === undefined ? {} : { when: String(when), what: words(what ?? ""), every: o?.every }),
    unplan: (id) => host("later", { drop: Number(String(id).replace("#", "")) }),
    cancel: () => {},
    back: () => act({ do: "back" }), forward: () => act({ do: "forward" }),
    tab: (op, on) => act(op === "close" ? { do: "tab", op, on: spot(on) } : { do: "tab", on: spot(op) }),
    window: (op, on) => act({ do: "window", op, on }),
    system: (op, to) => host("act", { do: "system", op, to }),
    media: (op, to) => host("act", { do: "media", op, to }),
    screenshot: () => act({ do: "screenshot" }),
    read: (about) => host("read", { on: about ?? "" }),
    see: (about, o) => {
      if (about && typeof about === "object") [about, o] = ["", about];
      const got = host("see", { window: o?.window, all: o?.all });
      const [, ...lines] = typeof got === "string" ? got.split("\n") : [];
      const w = String(about ?? "").toLowerCase().split(/\s+/).filter(Boolean);
      return (typeof got === "string" ? lines.map(item) : got).filter((x) => x && w.every((q) => `${x.role} ${x.name} ${x.value}`.toLowerCase().includes(q)));
    },
    page: (fn, ...args) => host("page", { code: typeof fn === "function" ? `return await (${fn})(...${JSON.stringify(args)})` : /\breturn\b/.test(fn) ? fn : `return (${fn}\n)` }),
    run: (command) => host("run", { command }),
    picture: (area) => { host("picture", { area: area?.past ? undefined : area, past: area?.past }); },
    room: () => host("room"),
    draw: (s, o) => host("draw", { shapes: [s].flat(), o: { ...o, ttl: o?.ms } }),
    erase: (id) => { host("erase", { id }); },
    widget: (id, html, o) => { host("widget", { ...o, id, html }); },
    reflex: (fn, o) => host("reflex", { ...o, code: typeof fn === "function" ? `const mem = ${JSON.stringify(o?.mem ?? {})}, play = ${fn}; function frame(s, io) { return play(s, io, mem); }` : fn }),
    when: (sound, fn) => { heard[host("when", { sound, on: typeof fn === "function" })] = fn; },
    listen: (rule, o) => { host("listen", { rule: rule ?? "", until: o?.until }); },
    called: (name) => { host("called", { name }); },
    speech: (on) => host("speech", { on: on !== "off" && on !== false }),
    colors: (o) => host("colors", typeof o === "string" ? { orb: o, liquid: o, cursor: o } : { ...o }),
    voice: (name) => host("voice", { name: name ?? "" }),
    clone: () => host("clone"),
    remember: (text, instead) => { host("remember", { text: words(text ?? ""), instead }); },
    log: (...a) => { host("log", { text: a.map(words).join(" ") }); },
    wait: (what, ms) => {
      if (typeof ms === "object") ms = ms?.ms;
      if (typeof what === "number") return void host("sleep", { ms: what, rest: guessed() });
      if (typeof what !== "function") return act({ do: "wait", text: String(what), ms });
      for (const end = Date.now() + (ms ?? 10000); ;) {
        let v; try { v = what(); } catch (e) { if (!words(e).startsWith("the page went away")) throw e; }     // on its way to the next page
        if (v) { host("met"); return v; }
        if (Date.now() > end) throw new Error(`still not so after ${ms ?? 10000} ms`);
        host("sleep", { ms: 40 });
      }
    },
  };
  // A browser's names for the page in use, and its dates and numbers, which this engine has not got.
  const its = (k) => all.page(`return (${k})`);
  const location = new Proxy({}, { get: (_, k) => typeof k !== "string" ? undefined : k === "toString" ? () => its("location.href") : its(`location[${JSON.stringify(k)}]`), set: (_, k, v) => { all.open(v); return true; } });
  const document = new Proxy({}, { get: (_, k) => {
    if (k === "location") return location;
    if (["title", "readyState", "URL"].includes(String(k))) return its(`document.${String(k)}`);
    throw new Error(`document.${String(k)} is only there inside page(() => …)`);
  } });
  const format = (kind) => function (l, o) {
    const by = (what) => (...a) => all.page(`const [l, o, a] = ${JSON.stringify([l, o, a.map((x) => x instanceof Date ? { at: +x } : x)])}; return new Intl.${kind}(l, o).${what}(...a.map((x) => x?.at !== undefined ? new Date(x.at) : x))`);
    return { format: by("format"), formatToParts: by("formatToParts"), resolvedOptions: by("resolvedOptions"), select: by("select") };
  };
  const Intl = Object.fromEntries(["DateTimeFormat", "NumberFormat", "RelativeTimeFormat", "ListFormat", "PluralRules", "DisplayNames"].map((k) => [k, format(k)]));
  const local = (kind, base) => /** @this {any} */ function (l, o) {
    const date = this instanceof Date;
    return !date && !l && !o ? String(this) : format(kind)(l, { ...base(o), ...o }).format(date ? this : Number(this));
  };
  const day = { year: "numeric", month: "numeric", day: "numeric" }, clock = { hour: "numeric", minute: "numeric", second: "numeric" };
  /** @type {any} */ (Date.prototype).toLocaleDateString = local("DateTimeFormat", (o) => o ? {} : day);
  /** @type {any} */ (Date.prototype).toLocaleTimeString = local("DateTimeFormat", (o) => o && (o.hour || o.minute || o.timeStyle) ? {} : clock);
  /** @type {any} */ (Date.prototype).toLocaleString = local("DateTimeFormat", (o) => o ? {} : { ...day, ...clock });
  /** @type {any} */ (Number.prototype).toLocaleString = local("NumberFormat", () => ({}));
  Object.assign(globalThis, all, { location, document, Intl, sleep: (ms) => all.wait(ms), console: { log: all.log, error: all.log } });
  const Fn = /** @type {FunctionConstructor} */ ((async () => {}).constructor);
  globalThis.__source = (code) => {
    source = (source + code).slice(-40000);
    loops = /\b(for|while)\b|\.(forEach|map|reduce)\s*\(/.test(code.replace(/(["'`])(?:\\.|(?!\1)[^\\])*\1/g, ""));
    waited = new Set();
  };
  globalThis.__whole = (code) => { try { new Fn(code); return true; } catch { return false; } };
  /** The programs it has kept from earlier, each by its name; the code is only fetched when one is called. */
  let mine = [];
  globalThis.__keep = (names) => {
    for (const n of mine) delete globalThis[n];
    mine = names;
    for (const n of names) globalThis[n] = (...a) => {
      const code = host("kept", { name: n });
      source = (source + code).slice(-40000);
      const at = Date.now();
      let r;
      try { r = (0, eval)(`(${code}\n)`)(...a); } catch (e) { host("went", { name: n, well: false }); throw new Error(`in ${n}: ${words(e)}`, { cause: e }); }
      host("went", { name: n, well: true, ms: Date.now() - at });
      return r;
    };
  };
  globalThis.__heard = (sound) => { heard[sound]?.(); };
  globalThis.__last = (r) => { const v = r?.value; if (v !== undefined && v !== null && typeof v !== "function") all.log(v); };
})();
