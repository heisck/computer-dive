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
    for (const v of ["open", "click", "hover", "drag", "tab", "say"].includes(a.do) ? [a.on, a.to, a.text, ...a.many ?? []] : []) {
      const gap = /\bundefined\b|\bNaN\b|\[object Object\]/.exec(v ?? "")?.[0];
      if (gap && !source.includes(gap)) throw new Error(`"${v.slice(0, 80)}" has ${gap} in it: something it was made of was not found`);
    }
    return a;
  };
  /** What a step that worked gives back, so that it can be asked about: `if (click(…))`, `.valueOf`. */
  const DONE = Object.freeze(new Boolean(true));
  const act = (a) => { host("act", whole(a)); return DONE; };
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
    say: (...a) => { const [text, o] = told(a); return act({ ...o, do: "say", text: words(text) }); },
    done: (...a) => { const [text, o] = told(a); if (text) act({ ...o, do: "say", text: words(text) }); host("over"); },
    goal: (text) => { host("goal", { text: words(text ?? "") }); },
    desktop: () => host("desktop"),
    lookup: (question) => host("lookup", { question }),
    guide: (name) => { host("guide", { name: String(name ?? "") }); },
    later: (when, what, o) => host("later", when === undefined ? {} : { when: String(when), what: words(what ?? ""), every: o?.every }),
    unplan: (id) => host("later", { drop: Number(String(id).replace("#", "")) }),
    cancel: () => {},
    back: () => act({ do: "back" }), forward: () => act({ do: "forward" }),
    tab: (op, on) => act(op === "close" ? { do: "tab", op, on: spot(on) } : { do: "tab", on: spot(op) }),
    window: (op, on) => act({ do: "window", op, on }),
    system: (op, to) => host("act", { do: "system", op, to }),
    media: (op, to) => host("act", { do: "media", op, to }),
    screenshot: () => act({ do: "screenshot" }),
    // Finding nothing is an answer, not a failure: the program goes on, and the next one is told.
    read: (about) => { try { return host("read", { on: about ?? "" }); } catch (e) { if (!words(e).startsWith("nothing about")) throw e; all.log(words(e)); return ""; } },
    see: (about, o) => {
      if (about && typeof about === "object") [about, o] = ["", about];
      let got;
      try { got = host("see", { window: o?.window, all: o?.all }); } catch (e) { if (o?.window || !words(e).includes("no desktop window is active")) throw e; all.log(words(e)); return []; }
      // What a field holds may go over several lines.
      const lines = [];
      for (const l of typeof got === "string" ? got.split("\n").slice(1) : []) /^[dp]?\d+ \S+ ".*?" = "/.test(lines.at(-1)) && !item(lines.at(-1)) ? lines.push(`${lines.pop()}\n${l}`) : lines.push(l);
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
    reflex: (fn, o) => {
      if (fn === null) return host("reflex", { code: null });
      const got = host("reflex", { ...o, code: typeof fn === "function" ? `${around(String(fn))}let log; globalThis.mem = { ...globalThis.__mem, ...${JSON.stringify(o?.mem ?? {})} }; const __play = ${fn}; globalThis.frame = (s, io) => { log ??= io.log; return __play(s, io, globalThis.mem); };` : fn });
      // What came of it, to take apart; put in a text it reads as it came.
      try { const r = JSON.parse(got); return r && typeof r === "object" ? Object.defineProperty(r, "toString", { value: () => got }) : got; } catch { return got; }
    },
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
  /** What a function given to reflex() takes from the program around it, which runs elsewhere: functions and plain values it names. */
  const around = (fn) => {
    const out = [], seen = new Set();
    for (const todo = [fn]; todo.length;) {
      for (const n of todo.pop().match(/[A-Za-z_$][\w$]*/g) ?? []) {
        if (seen.has(n) || built.has(n)) continue;
        seen.add(n);
        const d = Object.getOwnPropertyDescriptor(globalThis, n);
        if (!d || !("value" in d)) continue;
        if (typeof d.value === "function") { todo.push(String(d.value)); out.push(`var ${n} = (${d.value});\n`); }
        else if (JSON.stringify(d.value) !== undefined) out.push(`var ${n} = ${JSON.stringify(d.value)};\n`);
      }
    }
    return out.join("");
  };

  // What any JavaScript has that this engine has not.
  const bytes = (/** @type {string} */ s) => Uint8Array.from(unescape(encodeURIComponent(s)), (c) => c.charCodeAt(0));
  class TextEncoder { encode(s = "") { return bytes(String(s)); } }
  class TextDecoder { decode(b) { const s = Array.from(b?.buffer ? new Uint8Array(b.buffer, b.byteOffset, b.byteLength) : new Uint8Array(b ?? []), (c) => String.fromCharCode(c)).join(""); try { return decodeURIComponent(escape(s)); } catch { return s; } } }
  class URLSearchParams {
    constructor(from = "") {
      const plain = (s) => decodeURIComponent(s.replace(/\+/g, " "));
      this.all = typeof from !== "string" ? (Array.isArray(from) ? from : Object.entries(from)).map(([k, v]) => [String(k), String(v)]) : from.replace(/^\?/, "").split("&").filter(Boolean).map((p) => { const at = p.indexOf("="); return at < 0 ? [plain(p), ""] : [plain(p.slice(0, at)), plain(p.slice(at + 1))]; });
    }
    get(k) { return this.all.find((p) => p[0] === k)?.[1] ?? null; }
    getAll(k) { return this.all.filter((p) => p[0] === k).map((p) => p[1]); }
    has(k) { return this.all.some((p) => p[0] === k); }
    delete(k) { this.all = this.all.filter((p) => p[0] !== k); }
    append(k, v) { this.all.push([String(k), String(v)]); }
    set(k, v) { const at = this.all.findIndex((p) => p[0] === k); if (at < 0) return this.append(k, v); this.all = this.all.filter((p, i) => p[0] !== k || i === at); this.all[at] = [k, String(v)]; }
    entries() { return this.all.map((p) => [p[0], p[1]])[Symbol.iterator](); }
    keys() { return this.all.map((p) => p[0])[Symbol.iterator](); }
    values() { return this.all.map((p) => p[1])[Symbol.iterator](); }
    forEach(f) { for (const [k, v] of this.all) f(v, k, this); }
    [Symbol.iterator]() { return this.entries(); }
    toString() { return this.all.map((p) => p.map((x) => encodeURIComponent(x).replace(/%20/g, "+")).join("=")).join("&"); }
  }
  class URL {
    given = ["", ""]; protocol = ""; host = ""; hostname = ""; port = ""; pathname = ""; hash = "";
    constructor(url, base) {
      let s = String(url).trim();
      if (!/^[a-z][\w+.-]*:/i.test(s)) {
        if (base === undefined) throw new TypeError(`"${s.slice(0, 80)}" is not a whole address`);
        const b = new URL(base), dir = b.pathname.slice(0, b.pathname.lastIndexOf("/") + 1);
        s = s.startsWith("//") ? b.protocol + s : s.startsWith("/") ? b.origin + s : s.startsWith("?") ? b.origin + b.pathname + s : s.startsWith("#") ? b.origin + b.pathname + b.search + s : b.origin + dir + s;
      }
      const m = /^([a-z][\w+.-]*:)(?:\/\/(?:([^/?#@]*)@)?([^/?#]*))?([^?#]*)(\?[^#]*)?(#.*)?$/i.exec(s);
      if (!m) throw new TypeError(`"${s.slice(0, 80)}" is not an address`);
      const [, protocol, user = "", host = "", path, search = "", hash = ""] = m, port = /:(\d*)$/.exec(host)?.[1] ?? "";
      const out = [];
      for (const p of path.split("/")) p === ".." ? out.length > 1 && out.pop() : p !== "." && out.push(p);
      Object.assign(this, { protocol: protocol.toLowerCase(), host: host.toLowerCase(), hostname: host.toLowerCase().replace(/:\d*$/, ""), port, pathname: out.join("/") || (host ? "/" : ""), hash: hash === "#" ? "" : hash });
      this.username = user.split(":")[0]; this.password = user.split(":")[1] ?? "";
      this.search = search;
    }
    /** As it was given, until something in it is changed: "?123" and "?123=" are not the same address. */
    get search() { const q = String(this.searchParams); return q === this.given[1] ? this.given[0] : q && "?" + q; }
    set search(q) { this.searchParams = new URLSearchParams(q); this.given = [q.replace(/^\??(?=.)/, "?").replace(/^\?$/, ""), String(this.searchParams)]; }
    get origin() { return this.host ? `${this.protocol}//${this.host}` : "null"; }
    get href() { return (this.host || this.protocol === "file:" ? `${this.protocol}//${this.username ? this.username + (this.password && ":" + this.password) + "@" : ""}${this.host}` : this.protocol) + this.pathname + this.search + this.hash; }
    toString() { return this.href; }
    toJSON() { return this.href; }
  }
  const copy = (v, seen = new Map()) => {
    if (typeof v === "function" || typeof v === "symbol") throw new Error("a function can't be copied");
    if (!v || typeof v !== "object") return v;
    if (seen.has(v)) return seen.get(v);
    const kind = v.constructor;
    if (v instanceof Date || v instanceof RegExp || ArrayBuffer.isView(v)) return new kind(v);
    const out = Array.isArray(v) ? [] : v instanceof Map ? new Map() : v instanceof Set ? new Set() : {};
    seen.set(v, out);
    if (v instanceof Map) for (const [k, x] of v) out.set(copy(k, seen), copy(x, seen));
    else if (v instanceof Set) for (const x of v) out.add(copy(x, seen));
    else for (const k of Object.keys(v)) out[k] = copy(v[k], seen);
    return out;
  };
  const random = (a) => { for (let i = 0; i < a.length; i++) a[i] = Math.floor(Math.random() * 2 ** (8 * a.BYTES_PER_ELEMENT)); return a; };
  const crypto = { getRandomValues: random, randomUUID: () => "10000000-1000-4000-8000-100000000000".replace(/[018]/g, (c) => (+c ^ random(new Uint8Array(1))[0] & 15 >> +c / 4).toString(16)) };
  class Segmenter {
    constructor(_, o) { this.by = o?.granularity ?? "grapheme"; }
    segment(input) {
      const text = String(input);
      // Marks, joiners and skin tones go with what stands before them, and flags come in pairs.
      const part = this.by === "word" ? /\p{L}[\p{L}\p{M}\p{N}'’_]*|\p{N}+(?:[.,]\p{N}+)*|\s+|./gsu : this.by === "sentence" ? /[^.!?…。！？]*(?:[.!?…。！？]+[\p{Pe}\p{Pf}"']*\s*|$)/gu
        : /\r\n|\p{RI}{2}|.(?:\p{M}|\p{Emoji_Modifier}|[\u{FE0F}\u{E0020}-\u{E007F}\u{200C}]|\u200d.)*/gsu;
      const all = [...text.matchAll(part)].filter((m) => m[0]).map((m) => ({ segment: m[0], index: m.index, input: text, ...this.by === "word" && { isWordLike: /[\p{L}\p{N}]/u.test(m[0]) } }));
      return { containing: (at = 0) => all.find((s) => at >= s.index && at < s.index + s.segment.length), [Symbol.iterator]: () => all[Symbol.iterator]() };
    }
  }
  // Nothing here runs by itself, so what is to run later is waited for where it is asked.
  const setTimeout = (fn, ms, ...a) => { all.wait(Number(ms) || 0); fn(...a); return 0; };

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
  Object.assign(Intl, { Segmenter });
  Object.assign(globalThis, { TextEncoder, TextDecoder, URL, URLSearchParams, structuredClone: (v) => copy(v), crypto, setTimeout, clearTimeout: () => {} });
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
  globalThis.__last = (r) => { const v = r?.value; if (v !== undefined && v !== null && v !== DONE && typeof v !== "function") all.log(v); };
  // The number of a control written without its quotes: click(d42).
  for (let i = 1; i <= 4000; i++) {
    const name = `d${i}`;
    Object.defineProperty(globalThis, name, { configurable: true, get: () => name, set: (value) => { Object.defineProperty(globalThis, name, { configurable: true, enumerable: true, writable: true, value }); } });
  }
  /** What is there before any program: none of it is the program's own. */
  const built = new Set(Object.getOwnPropertyNames(globalThis));
})();
