// The rules of matching.rs, for pages. A test runs both on tests/matching.json, so that neither changes without the other.
(() => {
  if (globalThis.__match) return;
  const FILLER = new Set("a an the this that please".split(" "));
  const WEAK = new Set("new my your button link option".split(" "));
  const BEYOND = new Set("all later everything forever permanently anyway selected others without not no dont and as never always out".split(" "));
  const FINAL = new Set("delete remove discard erase clear reset send pay buy purchase order submit publish post follow unfollow block report merge format empty revoke deactivate uninstall transfer withdraw".split(" "));
  const SENT = new Set("message email reply comment form".split(" "));
  const KINDS = {"button": ["button", "toggle", "menu"], "box": ["textbox"], "textbox": ["textbox"], "field": ["textbox"], "bar": ["textbox"], "input": ["textbox"], "tab": ["tab"], "checkbox": ["checkbox"], "switch": ["switch", "toggle"], "menu": ["menu", "button"], "item": ["listitem", "menuitem", "treeitem"], "link": ["link"], "slider": ["slider"]};
  const norm = (s) => String(s ?? "").toLowerCase().replace(/['’]/g, "").replace(/[^\p{L}\p{N}]+/gu, " ").trim();
  // Lengths as matching.rs counts them, in bytes.
  const size = (s) => encodeURIComponent(s).replace(/%../g, "x").length;
  const telling = (n) => { const all = n.split(" "), some = all.filter((w) => !FILLER.has(w)); return some.length ? some : all; };
  const word = (a, b) => { const [s, l] = size(a) <= size(b) ? [a, b] : [b, a]; return s === l || size(s) > 3 && (l === s + "s" || l === s + "es"); };
  const unhinted = (name) => {
    const m = /^([\s\S]*)\(([^(]*)\)[\s\u200e-\u202f]*$/.exec(name);
    const bare = m?.[1].replace(/[\s\u200e-\u202f]+$/, "");
    return m && bare?.trim() && !norm(m[2]).split(" ").some((w) => BEYOND.has(w)) ? bare : null;
  };
  /** Both as norm() gives them. */
  const raw = (q, n) => {
    if (!q || !n) return 0;
    if (q === n) return 100;
    const qw = telling(q), nw = telling(n);
    if (qw.join(" ") === nw.join(" ")) return 99;
    if (q.replaceAll(" ", "") === n.replaceAll(" ", "")) return 98;
    const extra = Math.max(0, Math.min(10, (size(n) - size(q)) / 12));
    const beyond = nw.filter((b) => !qw.some((a) => word(a, b)));
    if (beyond.some((b) => BEYOND.has(b))) return 0;
    if (qw.length === 1 && FINAL.has(qw[0]) && !beyond.every((b) => b === "now" || ["send", "post", "submit"].includes(qw[0]) && SENT.has(b))) return 0;
    if (n.startsWith(q + " ")) return 84 - extra;
    if ((" " + n + " ").includes(" " + q + " ")) return 74 - extra;
    const missing = qw.filter((a) => !nw.some((b) => word(a, b)));
    if (!missing.length) return 64 - extra;
    return qw.length - missing.length >= 2 && missing.every((w) => WEAK.has(w)) ? 50 - extra : 0;
  };
  const score = (query, name, role) => {
    const q = norm(query).replace(/^the /, "");
    const of = (name) => {
      const n = norm(name), whole = raw(q, n), at = q.lastIndexOf(" "), roles = at < 0 ? null : KINDS[q.slice(at + 1)];
      if (!roles) return whole;
      const s = raw(q.slice(0, at), n);
      return Math.max(whole, s <= 0 ? 0 : !roles.includes(role) ? s - 8 : s < 98 ? Math.min(s + 8, 89) : s + 8);
    };
    const bare = unhinted(name);
    return bare === null ? of(name) : Math.max(of(name), of(bare) - 1);
  };
  /** Of `[score, name, item]`, the one that fits best; `ties`: names that score alike and can't be told apart. */
  const best = (least, all) => {
    all = all.filter((x) => x[0] >= least).sort((a, b) => b[0] - a[0]);
    if (!all.length) return {};
    const top = all[0][0], first = norm(all[0][1]), names = [];
    if (top < 100) for (const x of all) {
      if (top < 90 ? x[0] <= top - 3 : x[0] < top) break;
      if (!names.some((n) => norm(n) === norm(x[1])) && (!names.length || norm(x[1]) !== first)) names.push(x[1]);
    }
    return names.length > 1 ? { ties: names.slice(0, 5) } : { item: all[0][2] };
  };
  const nearest = (query, names) => {
    const stems = telling(norm(query)).map((w) => w.slice(0, 4)).filter(Boolean);
    let all = [...new Set(names.filter(Boolean))].map((n) => [stems.filter((w) => norm(n).includes(w)).length, n]);
    const some = all.some((x) => x[0] > 0);
    all = all.filter((x) => !some || x[0] > 0).sort((a, b) => b[0] - a[0]);
    return all.slice(0, some ? 4 : 8).map((x) => x[1].slice(0, 50));
  };
  /** A name without how many there are of something. */
  const countless = (n) => norm(String(n).toLowerCase().replace(/\(\d+\+?\)|\b\d+\+? (new|unread|more|notifications?|messages?)\b/g, "$1"));
  globalThis.__match = { norm, raw, score, unhinted, best, nearest, countless };
})();
