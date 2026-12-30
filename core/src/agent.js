// Runs in an isolated world of every page the agent works in: describes what is on screen as text and finds targets by
// name. Element numbers stay the same for as long as the element lives.
(() => {
  if (globalThis.__dive) return;
  const ids = new WeakMap(), byId = new Map(), was = new Map();
  let next = 1;
  const idOf = (el) => { let i = ids.get(el); if (!i) { i = next++; ids.set(el, i); byId.set(i, new WeakRef(el)); } return i; };
  // In a frame from another site: its numbers start at `base`, and `part` [left, top, right, bottom] of it can be seen.
  /** @type {number[] | null} */
  let part = null;
  const at = (base, p) => { if (next === 1) next = base; part = p; };
  const shown = () => part ? [Math.max(0, part[0]), Math.max(0, part[1]), Math.min(innerWidth, part[2]), Math.min(innerHeight, part[3])] : [0, 0, innerWidth, innerHeight];
  const clean = (s, n = 90) => { s = (s || "").replace(/\s+/g, " ").trim(); return s.length > n ? s.slice(0, n - 1) + "…" : s; };
  const INTERACTIVE = "a[href],button,input,textarea,select,summary,label[for],[contenteditable=''],[contenteditable=true],[role=button],[role=link],[role=tab],[role=menuitem],[role=menuitemradio],[role=menuitemcheckbox],[role=option],[role=checkbox],[role=radio],[role=switch],[role=slider],[role=searchbox],[role=textbox],[role=combobox],[role=treeitem],[role=gridcell],[onclick],[tabindex]:not([tabindex='-1'])";
  const TEXTY = new Set(["textbox", "searchbox", "combobox"]);
  const role = (el) => {
    const r = el.getAttribute("role"); if (r) return r === "gridcell" ? "cell" : r.split(" ")[0];
    const t = el.localName;
    if (t === "a") return "link"; if (t === "button" || t === "summary") return "button"; if (t === "textarea") return "textbox"; if (t === "select") return "combobox";
    if (t === "input") { const k = el.type; return k === "checkbox" || k === "radio" ? k : k === "range" ? "slider" : ["button", "submit", "reset", "image"].includes(k) ? "button" : k === "search" ? "searchbox" : k === "file" ? "file" : "textbox"; }
    if (el.isContentEditable) return "textbox";
    return "item";
  };
  /** What is written on it, also where a component's words are handed in from outside. */
  const words = (el) => el.innerText?.trim() || [...el.querySelectorAll("slot")].flatMap((s) => s.assignedNodes({ flatten: true })).map((n) => n.textContent).join(" ");
  /** The words of a label, without what is in the field it holds. */
  const labelText = (l, el) => { if (!l.contains(el)) return words(l); let t = ""; const w = l.ownerDocument.createTreeWalker(l, 4); while (w.nextNode()) if (!w.currentNode.parentElement?.closest("select,textarea,button,style,script")) t += w.currentNode.data + " "; return t.trim() || words(l); };
  const name = (el) => {
    const by = el.getAttribute("aria-labelledby");
    if (by) { const t = by.split(/\s+/).map((i) => el.getRootNode().getElementById?.(i)?.textContent || "").join(" "); if (t.trim()) return clean(t); }
    let n = el.getAttribute("aria-label"); if (n?.trim()) return clean(n);
    if (el.labels?.length) { n = [...el.labels].map((l) => labelText(l, el)).join(" "); if (n.trim()) return clean(n); }
    if (el.localName === "input" && ["button", "submit", "reset"].includes(el.type) && el.value) return clean(el.value);
    if (!["input", "textarea", "select"].includes(el.localName)) { n = words(el); if (n?.trim()) return clean(n); const im = el.querySelector("img[alt],svg title,[aria-label]"); n = im?.getAttribute("alt") || im?.getAttribute("aria-label") || im?.textContent; if (n?.trim()) return clean(n); }
    return clean(el.getAttribute("placeholder") || el.getAttribute("title") || el.getAttribute("name") || "");
  };
  // Walks the page, open shadow roots and same-origin frames, giving each element's box in top-page coordinates.
  // `texts`: also each piece of text, where it stands among them.
  function* walk(root, ox = 0, oy = 0, texts = false) {
    if (!root) return;   // a page that has only begun has no body yet
    const tw = (root.ownerDocument || root).createTreeWalker(root, texts ? 5 : 1);
    /** @type {any} */
    let el = tw.currentNode; if (el.nodeType !== 1) el = tw.nextNode();
    while (el) {
      if (el.nodeType === 3) { if (el.data.trim()) yield [el, ox, oy, null]; el = tw.nextNode(); continue; }
      const cs = getComputedStyle(el);
      if (cs.display === "none" || el.localName === "script" || el.localName === "style" || el.localName === "noscript") {
        let n = tw.nextSibling(); while (!n && tw.parentNode()) n = tw.nextSibling(); el = n; continue;
      }
      yield [el, ox, oy, cs];
      if (el.shadowRoot) yield* walk(el.shadowRoot, ox, oy, texts);
      if (el.localName === "iframe") { try { const d = el.contentDocument; if (d?.body) { const r = el.getBoundingClientRect(); yield* walk(d.body, ox + r.x, oy + r.y, texts); } } catch { /* another site's frame: not readable from here */ } }
      el = tw.nextNode();
    }
  }
  const box = (el, ox, oy) => { const r = el.getBoundingClientRect(); return [r.x + ox, r.y + oy, r.width, r.height]; };
  const onScreen = (b) => { const [l, t, r, d] = shown(); return b[2] >= 3 && b[3] >= 3 && b[1] + b[3] > t && b[1] < d && b[0] + b[2] > l && b[0] < r; };
  const hittable = (el, b) => {
    const x = Math.min(innerWidth - 1, Math.max(0, b[0] + b[2] / 2)), y = Math.min(innerHeight - 1, Math.max(0, b[1] + b[3] / 2));
    let t = document.elementFromPoint(x, y); while (t?.shadowRoot) { const u = t.shadowRoot.elementFromPoint(x, y); if (!u || u === t) break; t = u; }
    if (!t || t.localName === "iframe" && el.ownerDocument !== document) return true;
    for (let p = t; p; p = p.parentNode || /** @type {any} */ (p).host) if (p === el) return true;
    // Words handed to a component count as its own, not as those of the button they show in.
    if (/** @type {any} */ (el.getRootNode()).host === t && el.querySelector("slot")) return true;
    // A styled twin drawn over the real control (custom tick boxes) shares its small wrapper.
    const w = el.parentElement; if (w && w !== document.body && w.contains(t)) { const o = w.getBoundingClientRect(); if (o.width * o.height <= 4 * b[2] * b[3]) return true; }
    return el.contains(t) || !!(el.labels && [...el.labels].some((l) => l.contains(t)));
  };
  const isPwd = (el) => el.type === "password" || /cc-|one-time-code|current-password|new-password/.test(el.autocomplete || "");
  const value = (el) => isPwd(el) ? (el.value ? "•••" : "") : "value" in el && !["button", "submit", "checkbox", "radio"].includes(el.type) ? (el.localName === "select" ? el.selectedOptions[0]?.text : el.value) : el.isContentEditable ? el.innerText : "";
  const state = (el) => { const s = []; if (el.disabled || el.ariaDisabled === "true") s.push("disabled"); if (el.checked || el.ariaChecked === "true") s.push("checked"); if (el.ariaSelected === "true" || (el.ariaCurrent && el.ariaCurrent !== "false")) s.push("selected"); if (el.ariaExpanded || el.localName === "summary") s.push(el.ariaExpanded === "true" || el.localName === "summary" && el.parentElement?.open ? "open" : "closed"); if (el.ariaPressed === "true") s.push("on"); if (el.indeterminate || el.ariaChecked === "mixed") s.push("partly checked"); if (el.required || el.ariaRequired === "true") s.push("required"); if (el.ariaInvalid && el.ariaInvalid !== "false") s.push("not valid"); if (el.readOnly && TEXTY.has(role(el))) s.push("read only"); if (el === deepActive()) s.push("focused"); return s; };
  const deepActive = () => { let a = document.activeElement; while (a?.shadowRoot?.activeElement) a = a.shadowRoot.activeElement; return a; };
  let others = 0; // frames from other sites that show; what is in them is read from outside
  const collect = (all) => {
    const out = []; if (!all) others = 0;
    for (const [el, ox, oy, cs] of walk(document.documentElement)) {
      if (!all && el.localName === "iframe" && !el.contentDocument && cs.visibility !== "hidden" && onScreen(box(el, ox, oy))) others++;
      if (!el.matches(INTERACTIVE) && !(cs.cursor === "pointer" && el.parentElement && getComputedStyle(el.parentElement).cursor !== "pointer")) continue;
      if (cs.visibility === "hidden" || cs.opacity === "0" && el.localName !== "input") continue;
      const b = box(el, ox, oy); if (b[2] < 3 || b[3] < 3 || (!all && !onScreen(b))) continue;
      out.push({ el, b });
    }
    return out;
  };
  /** The size of what shows of the page, if it has frames from other sites anywhere; what is in them is read from outside. */
  const foreign = () => { for (const [el] of walk(document.documentElement)) if (el.localName === "iframe" && !el.contentDocument) { const r = el.getBoundingClientRect(); if (r.width >= 40 && r.height >= 16) return [innerWidth, innerHeight]; } return null; };
  /** Whether something around it, of the same name, stands for it. */
  const twice = (el, n, set) => { for (let p = el.parentElement, i = 0; p && i < 6; p = p.parentElement, i++) if (set.has(p) && name(p) === n) return true; return false; };
  /** What a picture in a control without a name is called by who made the page. */
  const icon = (el) => {
    for (const e of [el, ...[...el.querySelectorAll("*")].slice(0, 8)]) {
      const of = e.getAttribute("data-icon") || e.getAttribute("data-lucide") || (e.localName === "use" && (e.getAttribute("href") || e.getAttribute("xlink:href") || "").split("#")[1]);
      if (of) return clean(of, 30);
      for (const c of e.classList) { const m = c.match(/^(?:fa|bi|mdi|ti|ri|lucide|glyphicon|octicon|icon)-([a-z][a-z-]{2,})$|^([a-z][a-z-]{2,})-icon$/i); if (m && !/^(solid|regular|light|brands|spin|fw|icon|small|large|button)$/.test(m[1] || m[2])) return clean(m[1] || m[2], 30); }
    }
    return "";
  };
  /** In a section that is folded away, which has a box all the same. */
  const folded = (el) => el.checkVisibility?.() === false;
  const over = (el) => el.parentElement || /** @type {any} */ (el.getRootNode()).host || el.ownerDocument.defaultView?.frameElement || null;
  const GROUPS = "fieldset,dialog,form,nav,table,iframe,section,article,aside,[role=group],[role=radiogroup],[role=region],[role=dialog],[role=alertdialog],[role=toolbar],[role=navigation],[role=tablist],[role=menu],[role=listbox],[role=list],[role=grid],[role=tree],[role=search],[role=form]";
  const title = (el) => clean(el.getAttribute("aria-label") || (el.getAttribute("aria-labelledby") || "").split(/\s+/).filter(Boolean).map((i) => el.getRootNode().getElementById?.(i)?.textContent || "").join(" ")
    || (el.localName === "fieldset" && el.querySelector("legend")?.textContent) || (el.localName === "table" && el.caption?.textContent) || (el.localName === "iframe" && el.title) || "", 60);
  /** What something is in: its row, its paragraph, its groups with their names, and whether that lies on top. Each is found once a look. */
  const around = (el, known, num) => {
    if (!el) return { row: null, cells: false, flow: null, groups: [], top: false };
    let a = known.get(el); if (a) return a;
    a = { ...around(over(el), known, num) }; const r = el.getAttribute("role") || "";
    if (el.localName === "tr" || r === "row") { a.row = num(el); a.cells = true; } else if (el.localName === "li" || el.localName === "article" || /^(listitem|treeitem|article|option)$/.test(r)) { a.row = num(el); a.cells = false; }
    a.flow = el.localName === "p" ? num(el) : /^(a|b|i|em|strong|span|code|small|sup|sub|u|mark|abbr|time)$/.test(el.localName) ? a.flow : null;
    if (el.matches(GROUPS)) { const on = r === "dialog" || r === "alertdialog" || el.localName === "dialog", n = title(el); if (on) a.top = true; if (on || n) a.groups = [...a.groups, [num(el), on ? (n ? `dialog: ${n}, on top` : "a dialog, on top") : n]]; }
    known.set(el, a); return a;
  };
  /** `aside`: a look for ourselves, after which the model still has to be told what the page called out. */
  const look = ({ max = 160, text = true, aside = false } = {}) => {
    const lines = [], seen = new Set(), bare = []; let count = 0, more = 0;
    const inter = collect(false), set = new Set(inter.map((x) => x.el));
    const items = [], told = new Map(), pieces = [], known = new Map(), nums = new Map(), num = (el) => { let i = nums.get(el); if (i === undefined) nums.set(el, i = nums.size); return i; };
    for (const { el, b } of inter) {
      const n = name(el), r = role(el);
      if (twice(el, n, set) || !hittable(el, b) || !n && r === "cell") { set.delete(el); continue; }
      // What can be pressed is told of also without a name.
      if (!n && !TEXTY.has(r) && r !== "slider") { was.set(idOf(el), [r, ""]); bare.push([b, idOf(el), r, icon(el), state(el)]); continue; }
      seen.add(n); const v = clean(value(el), 60), s = state(el); was.set(idOf(el), [r, norm(n), b[0] + b[2] / 2, b[1] + b[3] / 2, n]);
      if (el.localName === "select") s.push("options: " + clean([...el.options].map((o) => o.text.trim()).join(" | "), 160));
      const l = `${idOf(el)} ${r} "${n}"${v ? ` = "${v}"` : ""}${s.length ? ` (${s.join(", ")})` : ""}`;
      items.push([b, l]); told.set(el, [b, l, n]);
    }
    const piece = (el, b, text, name, what) => { const a = around(el, known, num); if (pieces.length < 600) pieces.push({ area: b.map((v) => Math.round(v) || 0), text, name, what, row: a.row, cells: a.cells, flow: a.flow, groups: a.groups, top: a.top }); };
    const held = (el) => { for (let p = el; p; p = over(p)) if (set.has(p)) return true; return false; };
    let drawn = 0; const sheets = [];
    if (text) for (const [el, ox, oy, cs] of walk(document.body || document.documentElement, 0, 0, true)) {
      if (!cs) {
        const p = el.parentElement, t = clean(el.data, 300); if (!p || held(p) || getComputedStyle(p).visibility === "hidden" || folded(p)) continue;
        const g = document.createRange(); g.selectNodeContents(el); const r = g.getBoundingClientRect(), b = [r.x + ox, r.y + oy, r.width, r.height]; if (!onScreen(b)) continue;
        const h = p.closest("h1,h2,h3,h4,h5,h6,[role=heading]"); if (h || t.length > 1 || p.closest("td,th,[role=gridcell],[role=cell]") || /[\p{L}\p{N}]/u.test(t)) piece(p, b, t, t, h ? "Heading" : "Words");
        continue;
      }
      const me = told.get(el); if (me) piece(el, me[0], me[1], me[2], "Control");
      else if (/^(img|svg|canvas|video|progress|meter|td|th)$/.test(el.localName) || /^(progressbar|meter|gridcell|cell|img)$/.test(el.getAttribute("role") || "")) {
        const b = box(el, ox, oy), r = el.getAttribute("role") || "", k = el.localName; if (cs.visibility === "hidden" || !onScreen(b) || held(el) || folded(el)) continue;
        if (/^(progress|meter|progressbar)$/.test(k + r) || k === "progress" || r === "meter") { const v = el.value ?? el.ariaValueNow, m = el.max ?? el.ariaValueMax; if (v != null) piece(el, b, `${name(el) || "progress"}: ${v}${m ? ` (0 to ${m})` : ""}`, "", "Words"); }
        else if (/^(td|th)$/.test(k) || /cell/.test(r)) { if (!el.innerText.trim() && !el.querySelector("img,svg,input,button,a,canvas")) piece(el, b, "", "", "Gap"); }
        else {
          const n = clean(el.getAttribute("alt") || el.getAttribute("aria-label") || "", 80), big = b[2] >= 90 && b[3] >= 60; if ((b[2] < 24 || b[3] < 24) && !(n && k === "img" && !el.naturalWidth) || k !== "canvas" && !n && !big || k === "canvas" && sheets.some((s) => s[1] === n && s[0].every((v, i) => Math.abs(v - b[i]) <= 5))) continue;
          if (k === "canvas") sheets.push([b, n]);
          if (k === "canvas" || k === "video" || !n) drawn += Math.min(b[2], innerWidth) * Math.min(b[3], innerHeight);
          piece(el, b, `(${k === "canvas" || k === "video" ? k : "picture"}${big ? ` ${Math.round(b[2])}×${Math.round(b[3])}` : ""}${n && " " + n})`, n, "Words");
        }
      }
      // Only drawn, but with a hint that says what it is.
      else if (el.title && !el.textContent.trim() && !el.querySelector("img,svg,canvas,video,input,button,a,[title]") && cs.visibility !== "hidden" && !held(el) && !folded(el)) { const b = box(el, ox, oy), n = clean(el.title, 80); if (b[2] >= 12 && b[3] >= 12 && onScreen(b)) piece(el, b, `(picture ${n})`, n, "Words"); }
      let t = ""; for (const c of el.childNodes) if (c.nodeType === 3) t += c.data; t = clean(t, 140);
      if (t.length < 2 || cs.visibility === "hidden" || folded(el)) continue;
      const b = box(el, ox, oy); if (!onScreen(b)) continue;
      let inside = false; for (let p = el; p; p = p.parentElement) if (set.has(p)) { inside = true; break; }
      if (inside || seen.has(t)) continue; seen.add(t);
      items.push([b, `${/^h[1-3]$/.test(el.localName) ? "#" : "-"} ${t}`]);
    }
    items.sort((a, c) => Math.round(a[0][1] / 12) - Math.round(c[0][1] / 12) || a[0][0] - c[0][0]);
    for (const [, l] of items) { if (count >= max) { more++; continue; } lines.push(l); count++; }
    if (more) lines.push(`… ${more} more`);
    // For programs a line for each of those without a name too, which else have only their place.
    const nameless = bare.slice(0, 40).map(([, id, r]) => `${id} ${r} ""`);
    const notes = lines.length;
    if (bare.length) {
      // Its place in words: what stands beside it, else what is nearest above.
      const by = ([x, y, w, h]) => { let best = null, least = 1e9; for (const [o, l] of items) { const q = l.match(/"([^"]+)"|^[-#] (.+)/); if (!q) continue; const dy = Math.abs(o[1] + o[3] / 2 - y - h / 2), d = Math.max(0, o[0] - x - w, x - o[0] - o[2]) + (dy < 14 ? 0 : 60 + 3 * dy); if (d < least) { least = d; best = q[1] || q[2]; } } return best && least < 300 ? ` by "${clean(best, 30)}"` : ""; };
      lines.push(`(without a name: ${bare.slice(0, 12).map(([b, id, r, i, s]) => `${id} ${r}${i && ` with the icon ${i}`}${by(b)}${s.length ? ` (${s.join(", ")})` : ""}`).join("; ")}${bare.length > 12 ? `; and ${bare.length - 12} more` : ""})`);
    }
    if (!aside) alerts();
    const v = document.querySelector("video"), se = document.scrollingElement;
    return { nameless, title: document.title, url: location.href, frames: others, w: innerWidth, h: innerHeight, scroll: se ? Math.round(scrollY / innerHeight * 10) / 10 : 0, pages: se ? Math.round(se.scrollHeight / innerHeight * 10) / 10 : 1,
      pieces, notes: lines.slice(notes), left: more, drawn: drawn / Math.max(1, innerWidth * innerHeight), busy: document.readyState === "loading",
      media: v && v.readyState ? { t: Math.round(v.currentTime), d: Math.round(v.duration) || 0, paused: v.paused } : null, lines };
  };
  /** Every control of the page, also what has to be scrolled to, in the order it is written; for programs. */
  const every = () => {
    const found = collect(true).map((x) => x.el), set = new Set(found);
    return found.filter((el) => { const n = name(el); return n ? !twice(el, n, set) : TEXTY.has(role(el)); })
      .map((el) => ({ id: String(idOf(el)), role: role(el), name: name(el), value: clean(value(el), 60), state: state(el).join(", "), to: el.href || undefined }));
  };
  const norm = (s) => __match.norm((s || "").normalize("NFKD").replace(/[\u0300-\u036f]/g, ""));
  const HINT = { button: ["button", "summary", "tab", "menuitem"], link: ["link"], box: ["textbox", "searchbox", "combobox"], field: ["textbox", "searchbox", "combobox"], bar: ["searchbox", "textbox", "combobox"], input: ["textbox", "searchbox", "combobox"], tab: ["tab"], checkbox: ["checkbox", "switch"], menu: ["button", "menuitem", "combobox"], video: ["link"], icon: ["button", "link"], option: ["option", "menuitem", "radio"] };
  const ORD = { first: 0, second: 1, third: 2, fourth: 3, fifth: 4, last: -1, "1st": 0, "2nd": 1, "3rd": 2, top: 0 };
  // Scores how well an element fits "Subscribe", "search box", "first video"... 0 means no.
  /** matching.js, and what only a page can tell: the kind asked for, and that a thing of no kind is less likely meant. `said`: the name as written. */
  const score = (q, hint, said, r, marks = []) => {
    if (!q) return hint && HINT[hint].includes(r) ? 40 : 0;
    const bare = __match.unhinted(said);
    let s = Math.max(__match.raw(q, norm(said)), bare === null ? 0 : __match.raw(q, norm(bare)) - 1, __match.headed(q, said, r));
    if (s && hint) s = !HINT[hint].includes(r) ? s - 8 : s < 98 ? Math.min(s + 12, 89) : s + 12;
    if (s && r === "item") s -= 6;
    return __match.marked(s, marks, said);
  };
  const parse = (on) => {
    let q = norm(on).replace(/^(the|a|an) /, ""), ord = null, hint = null;
    let w = q.split(" "); if (w.length > 1 && w[0] in ORD) { ord = ORD[w[0]]; w = w.slice(1); }
    const last = w[w.length - 1]?.replace(/s$/, ""); const full = w.join(" ");
    if (last in HINT) { hint = last; w = w.slice(0, -1); }
    return { q: w.join(" "), full, ord, hint, marks: __match.marks(on) };
  };
  const isVideoLink = (el) => el.localName === "a" && /\/watch\b|\/videos?\/[\w-]{5,}|\/shorts\/\w|youtu\.be\/\w|vimeo\.com\/\d/.test(el.href);
  /** The innermost element at a point, through shadow roots and frames that can be seen into. */
  const deep = (x, y) => {
    let t = document.elementFromPoint(x, y);
    for (let i = 0; t && i < 20; i++) {
      /** @type {Element | null} */
      let u = null;
      if (t.shadowRoot) u = t.shadowRoot.elementFromPoint(x, y);
      else if (t.localName === "iframe") { try { const r = t.getBoundingClientRect(); u = /** @type {any} */ (t).contentDocument?.elementFromPoint(x - r.x, y - r.y); if (u) { x -= r.x; y -= r.y; } } catch { /* from another site */ } }
      if (!u || u === t) break;
      t = u;
    }
    return t;
  };
  /** What a click on `t` presses, if anything: the control it is in, or what shows the hand. */
  const control = (t) => {
    let hand = null;
    for (let p = t; p && p !== document.body && p !== document.documentElement; p = over(p)) {
      if (p.matches?.(INTERACTIVE)) return p;
      if (getComputedStyle(p).cursor === "pointer") hand = p;
    }
    return hand;
  };
  /** What a click at a point lands on. `frame`: the window's place on the screen, of which the point then is one; `x`, `y` of the answer: where to click. */
  const under = (x, y, frame) => {
    let [dx, dy] = [0, 0];
    if (frame) {
      // Only an unzoomed page with nothing at its sides can be placed in its window.
      if (Math.abs(outerWidth - frame[2]) > 8 || Math.abs(innerWidth - frame[2]) > 8) return null;
      [dx, dy] = [frame[0] + (frame[2] - innerWidth) / 2, frame[1] + frame[3] - innerHeight];
    }
    const px = x - dx, py = y - dy, t = deep(px, py);
    if (!t || t.localName === "iframe") return null;
    // A drawing or a picture is for clicking by place: nothing is made of it.
    if (/^(canvas|video|object|embed)$/.test(t.localName)) return null;
    const is = (kind, more) => ({ is: kind, x, y, ...more });
    const told = (el, more) => is("control", { role: role(el), name: name(el), disabled: !!(/** @type {any} */ (el).disabled || el.ariaDisabled === "true"), ...more });
    const hit = control(t);
    if (hit) return told(hit);
    const beneath = document.elementsFromPoint(px, py).map(control).find((e) => e && !e.contains(t) && !t.contains(e));
    if (beneath) return is("covered", { name: name(beneath), by: cover([px, py, 0, 0]) });
    if (t.localName === "img" || t.closest?.("svg")) return null;
    if (t !== document.body && t !== document.documentElement && [...t.childNodes].some((n) => n.nodeType === 3 && n.textContent?.trim())) return is("words", { name: clean(t.textContent, 60) });
    for (const d of [3, 6]) for (const [a, b] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) {
      const near = control(deep(px + a * d, py + b * d)), r = near?.getBoundingClientRect();
      if (r && r.width * r.height < 2500) return told(near, { x: r.x + r.width / 2 + dx, y: r.y + r.height / 2 + dy });
    }
    return is("nothing");
  };
  const find = (on, opt = {}) => {
    on = String(on ?? "").trim();
    if (/^#?\d+$/.test(on)) {
      const el = byId.get(+on.replace("#", ""))?.deref();
      if (el?.isConnected) { const n = norm(name(el)); return { el, s: 100, n: 1, same: n ? collect(true).filter((c) => norm(name(c.el)) === n).length : 1 }; }
      // Drawn again since: the same control, if there is just one like it.
      const w = was.get(+on.replace("#", "")), like = w?.[1] ? collect(true).filter((c) => role(c.el) === w[0] && norm(name(c.el)) === w[1]) : [];
      if (like.length === 1) { const el = like[0].el; byId.set(+on.replace("#", ""), new WeakRef(el)); return { el, s: 100, n: 1, same: 1 }; }
      if (!opt.numericName) return { gone: true };
    }
    if (/^focused$/i.test(on)) return { el: deepActive(), s: 100, n: 1 };
    const p = parse(on), field = opt.field;
    const cands = [];
    for (const all of [false, true]) {
      for (const { el, b } of collect(all)) {
        if (all && onScreen(b)) continue;
        const r = role(el), said = name(el), n = norm(said);
        if (field && !TEXTY.has(r)) continue;
        let s = p.hint === "video" && !p.q ? (isVideoLink(el) && n ? 60 : 0) : Math.max(score(p.full, null, said, r, p.marks), score(p.q, p.hint, said, r, p.marks));
        if (p.q === "search" && r === "searchbox") s = Math.max(s, 90);
        if (!s) continue;
        if (!all && !hittable(el, b)) s -= 25;
        cands.push({ el, b, s, r, said });
      }
      if (cands.some((c) => c.s >= 50) || (cands.length && !p.q)) break;
    }
    if (!cands.length) return null;
    if (p.ord !== null) { const top = Math.max(...cands.map((c) => c.s)); const l = cands.filter((c) => c.s >= top - 15); l.sort((a, c) => Math.round(a.b[1] / 20) - Math.round(c.b[1] / 20) || a.b[0] - c.b[0]); const uniq = l.filter((c, i) => !l.slice(0, i).some((d) => d.el.contains(c.el) || c.el.contains(d.el) || (d.el.href && d.el.href === c.el.href))); let c = uniq.at(p.ord);
      // A video's thumbnail and title are separate links; the title tells more.
      if (c?.el.href) c = l.filter((d) => d.el.href === c.el.href).reduce((a, d) => (name(d.el).length > name(a.el).length ? d : a), c);
      return c ? { el: c.el, s: c.s, n: 1 } : null; }
    // Its words have changed since it was seen: what stands where it stood, if it still is the same thing but for a count.
    if (!cands.some((c) => c.s >= 45) && !field) for (const w of was.values()) {
      if (w[2] === undefined || score(p.full, null, w[4], w[0], p.marks) < 84) continue;
      const el = control(deep(w[2], w[3]));
      if (el && role(el) === w[0] && __match.countless(w[4]) && __match.countless(name(el)) === __match.countless(w[4])) return { el, s: 100, n: 1 };
    }
    cands.sort((a, c) => c.s - a.s || a.b[1] - c.b[1]);
    const best = cands[0];
    // Two that score alike under different names: pressing either could be wrong.
    if (best.s >= 45 && best.s < 100) {
      const near = cands.filter((c) => c.s > best.s - 3 && c.said && (c === best || !c.el.contains(best.el) && !best.el.contains(c.el) && !(c.el.href && c.el.href === best.el.href)));
      const { ties } = __match.best(45, near.map((c) => [c.s, c.said, c]));
      if (ties) return { ties };
      // Of the people in a list one is as likely meant as the other, however long the rest of the row is.
      const list = __match.ROWS.has(best.r) ? __match.namesakes(on, cands.filter((c) => __match.ROWS.has(c.r)).map((c) => c.said)) : [];
      if (list.length) return { ties: list };
    }
    const n = cands.filter((c) => c.s >= best.s - 1 && !c.el.contains(best.el) && !best.el.contains(c.el)).length + 1;
    return { el: best.el, s: best.s, n };
  };
  const topBox = (el) => { let [x, y, w, h] = box(el, 0, 0); for (let win = el.ownerDocument.defaultView; win !== window && win.frameElement; win = win.parent) { const r = win.frameElement.getBoundingClientRect(); x += r.x; y += r.y; } return [x, y, w, h]; };
  // Screen position of the page's top-left corner (exact under X11/Windows/macOS; the core corrects it on Wayland).
  const origin = () => [screenX + (outerWidth - innerWidth) / 2, screenY + (outerHeight - innerHeight) - (outerWidth - innerWidth) / 2];
  // `still` = only looking, so the page must not move.
  const describe = (f, still = false) => {
    const el = f.el; let b = topBox(el), went = false; const seen = onScreen(b);
    // The middle is where the click lands, so that is what has to be in view.
    const mid = [b[0] + b[2] / 2, b[1] + b[3] / 2], [l, t, r, d] = shown();
    if (!still && (!seen || mid[0] < l || mid[0] >= r || mid[1] < t + 4 || mid[1] > d - 4)) { el.scrollIntoView({ block: "center", inline: "nearest", behavior: "instant" }); const to = topBox(el); went = Math.hypot(to[0] - b[0], to[1] - b[1]) > 1; b = to; }
    let x = b[0] + b[2] / 2, y = b[1] + b[3] / 2;
    if (el.localName === "a" && b[3] > 0) { const r = [...el.getClientRects()].find((q) => q.width > 2 && q.height > 2); if (r && el.getClientRects().length > 1) { x += r.x + r.width / 2 - (el.getBoundingClientRect().x + el.getBoundingClientRect().width / 2); y += r.y + r.height / 2 - (el.getBoundingClientRect().y + el.getBoundingClientRect().height / 2); } }
    const o = origin(), covered = !hittable(el, b);
    return { id: idOf(el), x, y, box: b.map(Math.round), ox: o[0], oy: o[1], role: role(el), name: name(el), href: el.href || el.closest?.("a")?.href || "", s: Math.round(f.s), n: f.n, same: f.same, seen, went, covered, under: covered ? cover(b) : undefined, disabled: !!(el.disabled || el.ariaDisabled === "true"), pwd: isPwd(el), form: !!el.closest?.("form"), submit: el.type === "submit", ticked: ["checkbox", "switch"].includes(role(el)) ? !!(el.checked ?? el.ariaChecked === "true") : undefined, options: el.localName === "select" ? [...el.options].map((o) => o.text.trim()) : undefined };
  };
  // What lies on top, in words the user would know it by.
  const cover = (b) => {
    let t = document.elementFromPoint(b[0] + b[2] / 2, b[1] + b[3] / 2);
    for (let p = t; p && p !== document.body; p = p.parentElement) if (p.matches("dialog,[role=dialog],[role=alertdialog],[aria-modal]") || getComputedStyle(p).position === "fixed") t = p;
    if (t?.localName === "iframe") { let from = ""; try { from = new URL(/** @type {any} */ (t).src).host; } catch { /* no address */ } return clean(/** @type {any} */ (t).title || (from ? "a frame from " + from : "a frame"), 60); }
    return clean((t && (t.ariaLabel || t.querySelector?.("h1,h2,h3")?.textContent || /** @type {HTMLElement} */ (t).innerText)) || "something else", 60);
  };
  const target = (on, opt) => { const f = find(on, opt); return f?.gone || f?.ties ? f : f ? describe(f, opt?.still) : null; };
  const nearest = (on) => __match.nearest(on, collect(false).map(({ el }) => name(el)));
  // Resolves as soon as fn() gives something, checking on every DOM change and at least every 50 ms.
  /** `more`: this much longer while the page itself is still loading, as it does on a slow line. */
  const until = (fn, ms, more = 0) => new Promise((res) => {
    let v = fn(); if (v) return res(v);
    const end = performance.now() + ms; let last = performance.now(), queued = false;
    const done = (x) => { mo.disconnect(); clearInterval(iv); res(x); };
    const check = () => { queued = false; last = performance.now(); v = fn(); if (v) done(v); else if (last > end + (document.readyState === "complete" ? 0 : more)) done(null); };
    const mo = new MutationObserver(() => { if (!queued && performance.now() - last > 15) { queued = true; queueMicrotask(check); } });
    mo.observe(document, { subtree: true, childList: true, attributes: true, characterData: true });
    const iv = setInterval(check, 50);
  });
  const waitTarget = async (on, ms, opt) => (await until(() => { const t = target(on, opt); return t && !t.gone && !t.covered && !t.disabled && t.s >= 45 ? t : null; }, ms, ms < 2000 ? 0 : 8000)) || late(on, opt);
  // Time is up: say what is in the way, never settle for something that only half fits.
  const late = (on, opt) => { const t = target(on, opt); return t && (t.gone || t.ties || t.s >= 45) ? t : { none: true, near: nearest(on) }; };
  // What the page calls out by itself, each thing once: "Message sent", "Choose a date first".
  const told = new WeakMap();
  const alerts = () => {
    const out = [];
    if (location.protocol === "chrome-error:" && !told.has(document)) { out.push("(the browser) " + clean(document.body?.innerText, 200)); told.set(document, "error"); }
    for (const el of /** @type {NodeListOf<HTMLElement>} */ (document.querySelectorAll("[role=alert],[role=alertdialog],[aria-live=assertive]"))) {
      const t = onScreen(box(el, 0, 0)) && getComputedStyle(el).visibility !== "hidden" ? clean(el.innerText, 300) : "";
      if (t && told.get(el) !== t) out.push(t);
      told.set(el, t);
    }
    return out;
  };
  const waitText = async (q, ms) => {
    const n = norm(q); let looked = -1e9;
    // A control is told by its name, which needn't be written on it. To go through them all takes a while on a large page.
    const called = () => { const now = performance.now(); if (now - looked < 100) return false; looked = now; return collect(true).some(({ el }) => norm(name(el)).includes(n)); };
    const there = await until(() => norm(document.title).includes(n) || norm(document.body?.innerText).includes(n) || (location.href.toLowerCase().includes(q.toLowerCase())) || called(), ms, ms < 2000 ? 0 : 8000); if (there) alerts(); return there; };
  // Quiet = nothing changed for `quiet` ms (or `max` passed). Pages that never rest just use up `max`.
  /** At rest: nothing on the screen moves, and nothing has been changed for a while. */
  const rest = (quiet) => new Promise((res) => {
    const moves = () => document.readyState === "loading" || document.getAnimations().some((a) => { const el = /** @type {any} */ (a.effect)?.target; return a.playState === "running" && el?.isConnected && onScreen(topBox(el)); });
    if (moves()) return res(false);
    const mo = new MutationObserver(() => done(false)), t = setTimeout(() => done(!moves()), quiet);
    const done = (v) => { mo.disconnect(); clearTimeout(t); res(v); };
    mo.observe(document, { childList: true, subtree: true, attributes: true, characterData: true });
  });
  const settle = (quiet, max) => new Promise((res) => {
    let t = setTimeout(done, quiet); const cap = setTimeout(done, max);
    const mo = new MutationObserver(() => { clearTimeout(t); t = setTimeout(done, quiet); });
    function done() { mo.disconnect(); clearTimeout(t); clearTimeout(cap); res(true); }
    mo.observe(document, { subtree: true, childList: true, characterData: true });
  });
  // Whether every picture in view has loaded (or failed to), waiting for them at most `ms`.
  const pictured = (ms) => until(() => ![...document.images].some((i) => !i.complete && onScreen(box(i, 0, 0))), ms);
  // Picks from a native drop-down directly; opening its popup would freeze the page.
  const choose = (el, text) => {
    const q = norm(text), o = [...el.options].filter((o) => !o.disabled), hit = o.find((o) => norm(o.text) === q || norm(o.value) === q) || o.find((o) => norm(o.text).startsWith(q)) || o.find((o) => norm(o.text).includes(q));
    if (!q || !hit) return describe({ el, s: 100, n: 1 });
    el.focus(); el.value = hit.value; hit.selected = true;
    for (const t of ["input", "change"]) el.dispatchEvent(new Event(t, { bubbles: true }));
    return { ...describe({ el, s: 100, n: 1 }), chose: hit.text.trim() };
  };
  // Date, time and slider inputs ignore typed text; they take a value in their own format.
  const PICKER = new Set(["date", "time", "datetime-local", "month", "week", "color", "range"]);
  const inFormat = (type, text) => {
    const two = (n) => String(n).padStart(2, "0"), t = String(text).trim();
    const h = /\b(\d{1,2})(?::(\d\d))?\s*([ap])\.?m\b|\b(\d{1,2}):(\d\d)\b/i.exec(t);
    const time = h ? `${two(h[4] ?? (+h[1] % 12) + (h[3].toLowerCase() === "p" ? 12 : 0))}:${h[5] ?? h[2] ?? "00"}` : "";
    if (type === "time") return time;
    const d = new Date(t.replace(h?.[0] ?? "", "").replace(/(\d)(st|nd|rd|th)\b/gi, "$1").replace(/\b(at|of|on)\b/gi, " ").trim());
    if (isNaN(+d)) return "";
    // Without a year the next such day is meant.
    if (!/\d{4}/.test(t)) { const now = new Date(); d.setFullYear(now.getFullYear()); if (+d < +now - 864e5) d.setFullYear(now.getFullYear() + 1); }
    const day = `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`;
    return type === "date" ? day : type === "month" ? day.slice(0, 7) : type === "datetime-local" && time ? `${day}T${time}` : "";
  };
  const pick = (el, text) => {
    const d = describe({ el, s: 100, n: 1 }), was = el.value; el.focus();
    // An unusable value leaves these empty, or for sliders in the middle.
    const put = (v) => { el.value = v; return v !== "" && (el.type === "range" ? !isNaN(parseFloat(v)) : el.value !== ""); };
    if (!put(String(text).trim()) && !put(inFormat(el.type, text))) { el.value = was; return { ...d, bad: el.type }; }
    for (const t of ["input", "change"]) el.dispatchEvent(new Event(t, { bubbles: true }));
    return { ...d, chose: el.value };
  };
  const prepType = (on, clear, text) => {
    let el = on == null || on === "" ? deepActive() : find(on, { field: true })?.el || find(on)?.el;
    // A button of that name is not the field; the field may still be on its way.
    if (el && on && !TEXTY.has(role(el)) && el.localName !== "select" && !PICKER.has(el.type)) el = el.querySelector?.("input:not([type=hidden]),textarea,[contenteditable]") || null;
    if (!el || el === document.body) el = on == null || on === "" ? collect(false).map((c) => c.el).find((e) => TEXTY.has(role(e)) && hittable(e, topBox(e))) : null;
    if (!el) return null;
    if (el.localName === "select") return choose(el, text);
    if (el.disabled || el.readOnly) return null;
    if (PICKER.has(el.type)) return pick(el, text);
    const d = describe({ el, s: 100, n: 1 }); el.focus();
    if (clear) { if (el.select) el.select(); else { getSelection()?.selectAllChildren(el); } }
    else if (on) { try { if (el.setSelectionRange) el.setSelectionRange(el.value.length, el.value.length); else { const s = getSelection(); s?.selectAllChildren(el); s?.collapseToEnd(); } } catch { /* a field with no caret to move, such as an email address */ } }
    d.focused = deepActive() === el || el.contains(deepActive()); return d;
  };
  // Every control with the same role and name as the one `on` finds, wherever it is on the page.
  const clickAll = (on, set) => {
    const first = find(on)?.el; if (!first) return 0;
    const same = [...walk(document.body)].map(([el]) => el).filter((el) => el.matches(INTERACTIVE) && role(el) === role(first) && norm(name(el)) === norm(name(first)) && !el.disabled);
    const todo = set == null ? same : same.filter((el) => (el.checked ?? el.ariaChecked === "true") !== set);
    for (const el of todo) el.click(); return todo.length;
  };
  /** Something only the user may see is filled in somewhere on the page. */
  const secret = () => [...document.querySelectorAll("input"), ...[...walk(document.body)].map(([el]) => el)].some((el) => "value" in el && isPwd(el) && !!el.value);
  // What a script waits with: once the user has said stop, it never goes on.
  let halted = 0;
  const waits = () => {
    watched = performance.now() + 3000;
    const mine = halted, on = (f) => (...a) => { if (halted === mine) f(...a); };
    return [(f, ...a) => setTimeout(on(f), ...a), (f, ...a) => setInterval(on(f), ...a), (f) => requestAnimationFrame(on(f)),
      async (url, how) => { if (halted !== mine) await new Promise(() => {}); const r = await fetch(url, how); return halted === mine ? r : new Promise(() => {}); }];
  };
  const halt = () => ++halted;
  // What a script clicks and fills in is shown by the cursor as well, though no pointer was there.
  let watched = 0;
  for (const kind of ["click", "input", "change"]) addEventListener(kind, (e) => {
    const el = /** @type {Element} */ (e.composedPath()[0]), now = performance.now();
    if (e.isTrusted || now > watched || !el.getBoundingClientRect) return;
    watched = now + 3000;
    const b = topBox(el), o = origin(), [l, t, r, d] = shown();
    /** @type {any} */ (globalThis).diveSaw?.(JSON.stringify([o[0] + Math.min(r - 8, Math.max(l + 8, b[0] + b[2] / 2)), o[1] + Math.min(d - 8, Math.max(t + 8, b[1] + b[3] / 2)), kind]));
  }, { capture: true, passive: true });
  let pointer = [-1, -1], byHand = -1e9, steps = [];
  addEventListener("pointermove", (e) => {
    // Ours arrives in one jump, a hand takes many small steps, which a busy page is given several at a time.
    const merged = e.getCoalescedEvents?.();
    for (const m of merged?.length ? merged : [e]) {
      const jump = Math.hypot(m.clientX - pointer[0], m.clientY - pointer[1]) > 80;
      pointer = [m.clientX, m.clientY];
      steps = jump ? [] : steps.filter((t) => m.timeStamp - t < 500);
      if (e.isTrusted && steps.push(m.timeStamp) > 4) byHand = performance.now();
    }
  }, { capture: true, passive: true });
  /** What the user means by "this": what their mouse is on, unless we did something in the page since (`idle` ms ago), and the text they have selected. */
  const pointed = (idle) => {
    const out = [], age = performance.now() - byHand;
    if (age < 20000 && age < idle) {
      let el = document.elementFromPoint(pointer[0], pointer[1]); while (el?.shadowRoot) { const u = el.shadowRoot.elementFromPoint(pointer[0], pointer[1]); if (!u || u === el) break; el = u; }
      const c = el?.closest(INTERACTIVE), n = c && name(c), t = n || el === document.body || el === document.documentElement ? "" : clean(/** @type {any} */ (el)?.alt || /** @type {any} */ (el)?.innerText, 160);
      if (n) out.push(`their mouse is on ${idOf(c)} ${role(c)} "${n}"`); else if (t || el?.localName === "img" || el?.localName === "canvas") out.push(`their mouse is on ${t ? `"${t}"` : "a picture"} at ${pointer.map((v, i) => Math.round(v + origin()[i])).join()}`);
    }
    const a = /** @type {any} */ (deepActive()), t = a && isPwd(a) ? "" : clean(a && "selectionStart" in a && a.selectionEnd > a.selectionStart ? a.value.slice(a.selectionStart, a.selectionEnd) : String(getSelection() ?? ""), 600);
    if (t) out.push(`they have selected "${t}"`);
    return out.join("; ");
  };
  // Drawing apps take a paste only while the pointer is over the drawing: where it has to go for that, if anywhere.
  const canvas = () => {
    if (/^(textarea|input)$/.test(document.activeElement?.localName ?? "") || /** @type {HTMLElement} */ (document.activeElement)?.isContentEditable || document.elementFromPoint(pointer[0], pointer[1])?.localName === "canvas") return null;
    const x = innerWidth / 2, y = innerHeight / 2;
    return document.elementFromPoint(x, y)?.localName === "canvas" ? [x, y] : null;
  };
  // As from the clipboard, but without touching the user's: the page gets the event, and says whether it took it.
  const paste = (text) => {
    let el = document.activeElement || document.body;
    while (el.shadowRoot?.activeElement) el = el.shadowRoot.activeElement;
    if (isPwd(el)) return "secret";
    const data = new DataTransfer();
    data.setData("text/plain", text);
    const html = /^\s*<(?!svg|\?xml)[a-z!]/i.test(text);
    if (html) data.setData("text/html", text);
    if (!el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true, composed: true }))) return "taken";
    const rich = /** @type {HTMLElement} */ (el).isContentEditable;
    if (rich && html && document.execCommand("insertHTML", false, text)) return "taken";
    return rich || /^(textarea|input)$/.test(el.localName) ? "insert" : "nowhere";
  };
  const holds = (on) => { const el = (find(on, { field: true }) ?? find(on))?.el; return !!el && el === deepActive(); };
  const prose = (on) => { const el = find(on, { field: true })?.el || find(on)?.el; return el ? (el.localName === "textarea" || el.isContentEditable) && !value(el).trim() : null; };
  const scroll = (by, to, on) => {
    if (to != null) { if (/^(top|start)$/i.test(to)) scrollTo({ top: 0 }); else if (/^(bottom|end)$/i.test(to)) scrollTo({ top: 1e9 }); else { const f = find(to); let el = f?.el; if (!el) { const n = norm(to); for (const [e] of walk(document.body)) { let t = ""; for (const c of e.childNodes) if (c.nodeType === 3) t += c.data; if (norm(t).includes(n)) { el = e; break; } } } if (!el) return null; el.scrollIntoView({ block: "center" }); return true; } return true; }
    let el = on ? find(on)?.el : null; for (; el && el.scrollHeight <= el.clientHeight + 4; ) el = el.parentElement;
    if (!el || el === document.documentElement || el === document.body) { if ((document.scrollingElement?.scrollHeight ?? 0) > innerHeight + 4) { scrollBy({ top: by * innerHeight * 0.85 }); return true; } el = [...document.querySelectorAll("*")].filter((e) => e.scrollHeight > e.clientHeight + 40 && /auto|scroll/.test(getComputedStyle(e).overflowY)).sort((a, b) => b.clientWidth * b.clientHeight - a.clientWidth * a.clientHeight)[0]; if (!el) return null; }
    el.scrollBy({ top: by * el.clientHeight * 0.85 }); return true;
  };
  // A press by the real pointer gets here a moment after it was made; what follows it must not overtake it.
  let pressed = Promise.resolve(), forget = () => {};
  const arm = (times) => {
    forget();
    pressed = new Promise((done) => {
      const up = () => { if (--times <= 0) { forget(); setTimeout(done); } };
      const ENDS = ["pointerup", "pointercancel", "dragend"];
      for (const t of ENDS) addEventListener(t, up, true);
      forget = () => { for (const t of ENDS) removeEventListener(t, up, true); };
    });
  };
  /** Asked once the press has been made: that may be a while after `arm`, as when the cursor was waited for. */
  const felt = () => Promise.race([pressed, new Promise((r) => setTimeout(r, 250))]).then(() => forget());
  const heat = () => {
    // YouTube's "most replayed" curve: x runs 0..1000 over the video, smaller y = more replays. The first seconds are always high.
    const d = [...document.querySelectorAll("[class*=heat-map] path,[class*=heatmap] path")].map((p) => p.getAttribute("d") || "").sort((a, b) => b.length - a.length)[0]; if (!d) return null;
    const pts = [...d.matchAll(/(-?[\d.]+)[ ,](-?[\d.]+)/g)].map((m) => [+m[1], +m[2]]); const mx = Math.max(...pts.map((p) => p[0])); const c = pts.filter((p) => p[0] > mx * 0.03 && p[0] < mx * 0.99); if (c.length < 5 || !mx) return null;
    const best = c.reduce((b, p) => (p[1] < b[1] ? p : b)); return best[0] / mx;
  };
  const media = async (op, to) => {
    const pick = () => /** @type {HTMLMediaElement[]} */ ([...document.querySelectorAll("video,audio")]).filter((v) => v.readyState >= 1 && isFinite(v.duration)).sort((a, b) => b.clientWidth * b.clientHeight - a.clientWidth * a.clientHeight)[0];
    let v = await until(pick, 5000); if (!v) return { error: "no video or audio on this page" };
    const sec = (x) => { x = String(x ?? "").trim(); if (x.endsWith("%")) return v.duration * parseFloat(x) / 100; if (x.includes(":")) return x.split(":").reduce((a, b) => a * 60 + +b, 0); return parseFloat(x); };
    // A video that is still loading starts when it can; one the page replaces meanwhile gives way to the new one.
    const play = async () => {
      for (let tries = 0; tries < 3; tries++) {
        try { return await Promise.race([v.play(), new Promise((r) => setTimeout(r, 1500))]); } catch (e) { if (/** @type {any} */ (e).name !== "AbortError") throw e; v = (await until(pick, 2000)) || v; }
      }
    };
    if (op === "play") await play(); else if (op === "pause") v.pause(); else if (op === "toggle") v.paused ? await play() : v.pause();
    else if (op === "seek") { const rel = /^[+-]/.test(String(to)); const s = sec(to); if (isNaN(s)) return { error: "seek needs a time like 1:20, 90, +10 or 50%" }; v.currentTime = Math.max(0, rel ? v.currentTime + s : s); }
    else if (op === "rate") v.playbackRate = parseFloat(to) || 1; else if (op === "volume") { v.muted = false; v.volume = Math.min(1, Math.max(0, parseFloat(to) / (parseFloat(to) > 1 ? 100 : 1))); } else if (op === "mute") v.muted = true; else if (op === "unmute") v.muted = false;
    else if (op === "most_replayed") { document.querySelector("#movie_player")?.dispatchEvent(new MouseEvent("mousemove", { bubbles: true })); const f = await until(heat, 2500); if (f == null) return { error: "this video has no replay data yet" }; v.currentTime = v.duration * f; }
    return { t: Math.round(v.currentTime), d: Math.round(v.duration), paused: v.paused };
  };
  // Text from anywhere on the page: the lines that best fit `q` with what follows them, or the main text without a `q`.
  const read = (q) => {
    const main = q ? document.body : /** @type {HTMLElement | null} */ (document.querySelector("main article,article,main,[role=main]")) || document.body;
    const lines = (main?.innerText || "").split("\n").map((l) => l.replace(/\s+/g, " ").trim()).filter(Boolean);
    if (!q) return lines.join("\n").slice(0, 6000);
    const w = norm(q).split(" ").filter((x) => x.length > 2 || /\d/.test(x)), hits = [];
    lines.forEach((l, i) => { const n = " " + norm(l); let s = w.filter((x) => n.includes(" " + x)).length / (w.length || 1); if (s) hits.push([s + (/\d/.test(l) ? 0.1 : 0) + (l.length < 60 ? 0.1 : 0), i]); });
    if (hits.length && lines.join("\n").length <= 2000) return lines.join("\n");   // short: whole, as in matching.rs
    hits.sort((a, b) => b[0] - a[0] || a[1] - b[1]);
    const take = new Set(); let size = 0;
    for (const [, i] of hits) { if (size > 1800) break; for (let j = i; j <= i + (lines[i].length < 60 ? 3 : 0) && j < lines.length; j++) if (!take.has(j)) { take.add(j); size += Math.min(400, lines[j].length); } }
    let prev = -2; return [...take].sort((a, b) => a - b).map((i) => { const gap = i !== prev + 1 && prev >= 0 ? "…\n" : ""; prev = i; return gap + clean(lines[i], 400); }).join("\n") + (take.size ? "\n(only the lines about that; there is more here, which read() gives)" : "");
  };
  const readSoon = (q, ms) => until(() => read(q), ms);
  // Whether the field in use took what was typed. Editors that draw their own text can't be asked.
  const took = () => { const el = deepActive(); return !el || !("value" in el) || el.value !== ""; };
  /** What the rows of lists are called, and what the page is; with a place, only those of the list there: they stand under one another. */
  const rows = (x, y) => {
    const all = collect(false).filter(({ el }) => __match.ROWS.has(role(el))).map(({ el }) => ({ is: __match.heading(name(el)), r: el.getBoundingClientRect() }));
    const at = all.findLast(({ r }) => r.left <= x && x <= r.right && r.top <= y && y <= r.bottom)?.r;
    const one = all.filter(({ is, r }) => is && (!at || Math.abs(r.left - at.left) <= 8 && Math.abs(r.width - at.width) <= 8));
    return { title: document.title, rows: [...new Set(one.map((o) => o.is))].slice(0, 200) };
  };
  globalThis.__dive = { rows, under, at, every, rest, pointed, alerts, canvas, foreign, plays: () => !!document.querySelector("video,audio"), took, secret, waits, halt, arm, felt, paste, holds, prose, clickAll, look, target, waitTarget, waitText, settle, pictured, prepType, scroll, media, read, readSoon, origin, focused: () => document.hasFocus() };
})();
