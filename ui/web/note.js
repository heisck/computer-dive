// What the agent says, written on the screen by its own cursor: it flies to a calm spot, rounds into a dot, and the
// text follows it as fast as the model writes. On a plain background it is just text; over anything busy, a bubble grows
// with the words. Once a letter can be seen it stays where it is: only its ground changes, unless it is asked to move.
// Light Markdown only: **bold**, `code`, line breaks, short lists.
// The words are laid out once, when they come; writing them only uncovers them, so a frame costs next to nothing.
(() => {
  const { glide } = window.Motion;
  const calm = matchMedia('(prefers-reduced-motion: reduce)');
  const PAD_X = 16, PAD_Y = 11, SPEED = 60, WITHIN = 0.35; // characters per second at least; seconds behind the model at most
  const PLAIN = 17, LARGEST = 160; // the usual letter size (core/src/place.rs counts with the same), and the largest
  const MARGIN = 44, STEP = 96, CAP = 24; // room in its window for the shadow, by how much the window grows, and the bubble's round ends (answer.css)
  const LAG = /** @type {any} */ (window).__DIVE_HOST__ ? 55 : 0; // ms that a page's picture is on the screen later than the dot, which has a window of its own
  const FLIGHT = 190, WHOLE = 110; // ms the dot has to get there, and how much longer the first letter waits for all of the text, to be placed by
  const READ_LEAST = 2000; // ms, however short it is
  /** How long it takes someone who also watches and talks to read a text, counted in quarters of a plain word: a long word takes
   *  longer, and so do numbers, paths and code, by their length, and each new line. The core counts the same (app.rs). */
  const reading = (/** @type {string} */ text) => {
    let quarters = 0, lines = 0;
    for (const line of text.split('\n')) {
      const before = quarters;
      for (const token of line.split(/\s+/)) {
        const word = token.split('](')[0].replace(/[*`[\]]/g, '');
        if (!/[\p{Alphabetic}\p{N}]/u.test(word)) continue;
        // Written without spaces, so each sign counts.
        const signs = word.match(/[\u3040-\u30ff\u3400-\u9fff\uac00-\ud7af]/g)?.length ?? 0, n = [...word].length - signs;
        quarters += 2 * signs + (!n ? 0 : /[0-9/\\_=<>{}@#$%&+|~^]/.test(word) ? Math.max(4, n) : 4 + Math.floor(Math.max(0, n - 8) / 2));
      }
      if (quarters > before) lines++;
    }
    return Math.max(READ_LEAST, 1200 + 75 * (quarters + 2 * Math.max(0, lines - 1)));
  };
  /** How much wider the column gets for bigger letters. */
  const bigger = (size) => Math.min(2.4, Math.max(1, (Number(size) || PLAIN) / PLAIN));

  // Letters that are to come are already laid out but see-through, and the newest ones are still fading in (answer.css). Marking them this
  // way is all a frame has to do. Clipping the text instead doesn't work: WebKitGTK shows the changed clip only once it is taken away.
  /** @type {[any, number, number][]} */
  const VEILS = /** @type {[string, number, number][]} */ ([['fresh', -4, -2], ['fresher', -2, 0], ['ahead', 0, Infinity]]).map(([name, from, to]) => {
    const veil = new (/** @type {any} */ (window).Highlight)();
    /** @type {any} */ (CSS).highlights.set(name, veil);
    return [veil, from, to];
  });

  const probe = /** @type {CanvasRenderingContext2D} */ (document.createElement('canvas').getContext('2d', { willReadFrequently: true }));
  const rgb = (/** @type {string} */ c) => {
    probe.clearRect(0, 0, 1, 1); probe.fillStyle = c; probe.fillRect(0, 0, 1, 1);
    return [...probe.getImageData(0, 0, 1, 1).data].slice(0, 3);
  };
  const light = (/** @type {number[]} */ c) => c.map((v) => (v / 255 <= 0.04045 ? v / 255 / 12.92 : ((v / 255 + 0.055) / 1.055) ** 2.4)).reduce((a, v, i) => a + v * [0.2126, 0.7152, 0.0722][i], 0);
  /** This colour on light or dark ground: the same hue, but as much lighter or darker as it takes to be read easily. */
  const legible = (/** @type {string} */ c, /** @type {boolean} */ dark) => {
    const from = rgb(c), ground = dark ? 0.012 : 1;
    let now = from;
    for (let k = 0.05; k <= 1 && (Math.max(light(now), ground) + 0.05) / (Math.min(light(now), ground) + 0.05) < 5.5; k += 0.05) now = from.map((v) => Math.round(v + ((dark ? 255 : 0) - v) * k));
    return `rgb(${now.join()})`;
  };

  const looks = (/** @type {any} */ m) => !!(m.color || m.size || m.font || m.bare !== undefined);

  /** @typedef {{w: string, s: string, b: number}} Word  @typedef {{kind: string, mark: string, gap: boolean}} Block */
  /** @param {string} source @param {boolean} final */
  function parse(source, final) {
    let text = source.slice(0, 6000).replace(/\r/g, '');
    if (!final) {
      // A link that is still arriving would show its brackets and address for a moment.
      const open = text.lastIndexOf('[');
      if (open >= 0 && text.length - open < 300 && !/^\[[^\]\n]*\](\([^)\n]*\)|[^(])/.test(text.slice(open))) text = text.slice(0, open);
    }
    text = text.replace(/\[([^\]\n]*)\]\([^)\n]*\)/g, '$1');
    /** @type {Block[]} */
    const blocks = [];
    /** @type {Word[]} */
    const words = [];
    let gap = false;
    for (const raw of text.split('\n')) {
      let line = raw.trim();
      if (!line) { gap = blocks.length > 0; continue; }
      if (line.startsWith('```') || (!final && /^([-*•#]+|\d{1,2}[.)])$/.test(line))) continue;
      let kind = 'p', mark = '', m;
      if ((m = /^[-*•]\s+(.*)/.exec(line))) { kind = 'li'; mark = '•'; line = m[1]; }
      else if ((m = /^(\d{1,2})[.)]\s+(.*)/.exec(line))) { kind = 'li'; mark = `${m[1]}.`; line = m[2]; }
      else if ((m = /^#{1,6}\s+(.*)/.exec(line))) line = `**${m[1]}**`;
      const b = blocks.push({ kind, mark, gap }) - 1;
      gap = false;
      let bold = false, code = false;
      for (const part of line.split(/(\*\*|`)/)) {
        if (part === '`') code = !code;
        else if (part === '**' && !code) bold = !bold;
        else if (!part) continue;
        else if (code) words.push({ w: part, s: 'c', b });
        else {
          const plain = part.replace(/(^|\s)\*(\S(?:[^*]*\S)?)\*(?=\s|[.,!?;:)]|$)/g, '$1$2');
          for (const w of plain.match(/\s*\S+\s*|\s+/g) ?? []) words.push({ w, s: bold ? 'b' : '', b });
        }
      }
    }
    // The last word may still be growing.
    if (!final && words.length && !/\s$/.test(source)) words.pop();
    return { blocks, words };
  }

  /** A word: where its text is, how many letters come before it, and its own [left, top, right, bottom] in the text; then how wide and
   * deep the text is up to its end.
   * @typedef {Word & {node: Text, start: number, at: number, box: number[], right: number, deep: number}} Written */
  /** What it stands in. `put` moves the window it has in the host to [x, y, w, h] of the desktop; in a browser it is a part of the page.
   * @typedef {{changed: () => void, bead: () => number[], done: () => void, screen: () => number[], put?: (at: number[]) => void}} Stage */

  class Note {
    over = false; leaving = 0; stalled = 0; raf = 0;
    text = ''; final = false; open = false; tone = 'done';
    parsed = parse('', true);
    /** @type {Written[]} */
    words = [];
    chars = 0; total = 0; now = 0; rate = 0; // letters written so far, of all there are; the word it is at; letters a second
    /** @type {any} */ changing = 0;
    /** @type {any} */ again = null; // the start of what may be the same answer in another look
    x = 0; y = 0; px = 0; py = 0; // where it goes, and where it is on its way there
    w = 0; h = 0; vw = 0; vh = 0; wide = 0; // the written text's box, the bubble on its way to it, and the widest it may get
    tip = [0, 0, 0]; full = 0; tall = 0; put = ''; // where the last letter is, how high all of the text is, and the window
    began = 0; last = 0; long = false; shown = false; // when it began, and whether a letter has been seen
    leaves = false; // being wiped
    finished = false; // all of it is written, and the stage has been told
    n = 0; readBy = 0; // which answer it is, and when they will have read it
    talking = false; talked = 0;
    /** @type {number[][]} */ trail = []; // where the dot is to be, and since when
    lit = 0; bare = false; dark = true; color = ''; // paragraphs it has got to; without a bubble whatever is behind it; the colour asked for
    /** @param {HTMLElement} root @param {any} drop @param {Stage} stage */
    constructor(root, drop, stage) {
      this.drop = drop;
      this.stage = stage;
      this.el = document.createElement('section');
      this.el.className = 'note';
      this.el.innerHTML = '<i class="bubble" data-glass="dark"><i><b></b></i><i><b></b></i><i><b></b></i></i><div class="text" aria-live="polite"><div class="lines"></div></div><i class="marks"></i>';
      this.bubble = /** @type {HTMLElement} */ (this.el.children[0]);
      this.body = /** @type {HTMLElement} */ (this.el.children[1]);
      this.lines = /** @type {HTMLElement} */ (this.body.children[0]);
      // Where real glass goes under it (lens.js). The compositor draws that, a few pictures ahead of the page, so glass that grew along
      // would be seen empty in front of the words. Until they are all there the page draws the bubble itself (answer.css).
      /** @type {any} */ (this.bubble).lensBox = () => this.el.classList.contains('writing') ? [0, 0, 0, 0]
        : [this.el.offsetLeft, this.el.offsetTop, Math.round(this.vw), Math.round(this.vh)];
      this.el.hidden = true;
      root.append(this.el);
      this.el.onpointerenter = () => { this.over = true; clearTimeout(this.leaving); };
      this.el.onpointerleave = () => { this.over = false; if (this.final) this.rest(2500); };
      this.el.onclick = () => { if (!String(getSelection())) this.erase(); };
      this.clear();
    }

    clear() {
      cancelAnimationFrame(this.raf);
      clearTimeout(this.leaving);
      clearTimeout(this.stalled);
      this.raf = 0;
      clearTimeout(this.changing);
      this.again = null;
      this.text = ''; this.final = false; this.open = false; this.leaves = false; this.tone = 'done'; this.shown = false; this.finished = false;
      this.parsed = parse('', true);
      this.words = [];
      this.lit = 0; this.trail = []; this.bare = false; this.color = '';
      for (const [veil] of VEILS) veil.clear();
      this.chars = 0; this.total = 0; this.now = 0; this.rate = 0; this.full = 0; this.tall = 0; this.long = false;
      this.w = this.h = this.vw = this.vh = 0;
      this.lines.replaceChildren();
      this.lines.className = 'lines';
      this.lines.style.clipPath = this.body.style.cssText = '';
      for (const a of this.el.getAnimations()) a.cancel();
      this.el.className = 'note';
      this.el.style.cssText = '';
      this.el.hidden = true;
    }

    /** How long they still need for it, in ms. */
    unread() {
      if (!this.open || this.leaves) return 0;
      if (this.writing || !this.final) return READ_LEAST;
      return Math.max(0, this.readBy - performance.now());
    }

    /** Whether this is about something else than the answer that stands there or is being written. */
    other(m) {
      if (m.t === 'say_move') return false;
      if (m.t === 'say_delta') return !!m.start && !(looks(m) && this.text.trim().startsWith(String(m.text).trim()));
      return this.final && String(m.text).trim() !== this.text.trim();
    }

    /** Whoever talks reads more slowly, so it doesn't leave meanwhile. */
    spoken(on) { this.talking = on; }

    get writing() { return this.open && !(this.final && this.chars >= this.total); }

    /** Where and how it stands. The core looks for a calm spot; without one it goes under the bead. */
    begin(m) {
      this.clear();
      const [bx, by, bw, bh] = this.stage.bead(), H = this.stage.screen()[1];
      this.look(m);
      if (m.n) this.n = m.n;
      this.open = true;
      this.el.classList.add('writing');
      // It is laid out already, unseen, while the dot is on its way.
      this.el.hidden = false;
      this.el.style.visibility = 'hidden';
      this.to(Array.isArray(m.at) && m.at.every(Number.isFinite) ? m.at : [bx + bw / 2 - 150, by + bh / 2 < H / 2 ? by + bh + 18 : by - 90], 440 * bigger(m.size));
      this.ground(m);
      this.began = performance.now();
      this.wake();
    }

    /** While it can't be seen yet: to stand at [x, y, width], or in a column this wide. */
    to([x, y, width], usual) {
      const [W, H] = this.stage.screen(), wide = Math.min(width || usual, W - 32);
      this.x = this.px = Math.max(16, Math.min(x, W - 16 - Math.min(wide, 260)));
      this.y = this.py = Math.max(16, Math.min(y, H - 70));
      this.widest(wide);
      this.place();
      this.drop.approach(this.x + PAD_X, this.y + PAD_Y + 10);
    }

    /** No wider than this, and not past the edge of the screen. */
    widest(width) {
      this.wide = Math.min(width, this.stage.screen()[0] - 16 - this.x);
      this.body.style.maxWidth = `${this.wide - 2 * PAD_X}px`;
    }

    /** Another place or another ground for it. A place is only taken while it can't be seen yet, or when `asked` to move there. */
    move(m, asked = false) {
      if (!this.open) return;
      const at = Array.isArray(m.at) && m.at.every(Number.isFinite) ? m.at : null;
      // What is said of another place says nothing about what it stands on here.
      if (at && this.shown && !asked) { if (m.bare !== undefined) this.ground({ bare: m.bare }); return; }
      if (at && !this.shown) this.to(at, this.wide);
      else if (at) {
        const [x, y, width] = at, [W, H] = this.stage.screen();
        this.x = Math.max(16, Math.min(x, W - 80));
        this.y = Math.max(16, Math.min(y, H - 40));
        if (calm.matches) { this.px = this.x; this.py = this.y; }
        this.widest(width);
      }
      if (at || m.plain !== undefined || m.bare !== undefined) this.ground(m);
      this.layout(0);
      this.wake();
      if (this.final && !this.writing) this.changed();
    }
    changed() { this.stage.changed(); }

    /** Puts it where it is now. */
    place() {
      const x = Math.round(this.px), y = Math.round(this.py);
      if (!this.stage.put) { this.el.style.left = `${x}px`; this.el.style.top = `${y}px`; return; }
      this.el.style.left = this.el.style.top = `${MARGIN}px`;
      this.tall = Math.max(this.tall, Math.ceil((Math.min(this.full, this.stage.screen()[1]) + 2 * PAD_Y + 2 * MARGIN) / STEP) * STEP);
      const at = [x - MARGIN, y - MARGIN, Math.ceil(this.wide) + 2 * MARGIN, this.tall], key = at.join();
      if (key !== this.put) { this.put = key; this.stage.put(at); }
    }

    /** What it stands on: nothing at all, so it needs no bubble, light or dark. If it is to have none whatever is there, its letters get an outline. */
    ground(m) {
      if (m.bare !== undefined) this.bare = !!m.bare;
      // With real glass to stand on, words go on it even where the screen is calm enough to do without.
      const calmGround = !!m.plain && !document.documentElement.classList.contains('lensed');
      const plain = calmGround || this.bare, dark = calmGround ? !!m.dark : !this.bare || !this.color || light(rgb(this.color)) > 0.3;
      this.el.classList.toggle('plain', plain);
      this.el.classList.toggle('on-dark', plain && dark);
      this.el.classList.toggle('outlined', this.bare && !calmGround);
      this.dark = dark;
      this.paint();
    }

    paint() {
      if (this.color) this.el.style.setProperty('--pen', this.bare && this.el.classList.contains('outlined') ? this.color : legible(this.color, this.dark)); else this.el.style.removeProperty('--pen');
    }

    look(m) {
      this.el.style.setProperty('--size', `${Math.max(12, Math.min(LARGEST, Number(m.size) || PLAIN))}px`);
      if (typeof m.color === 'string' && CSS.supports('color', m.color)) { this.color = m.color; this.el.classList.add('coloured'); this.paint(); }
      if (m.font) window.dive.face(this.body, m.font);
      this.tone = m.tone === 'warn' || m.tone === 'ask' ? m.tone : 'done';
      this.el.dataset.tone = this.tone;
    }

    /** A piece of an answer that is still being written. */
    push(m) {
      // It may be the answer that stands there, in another look: wait and see before starting over.
      if (this.leaves && !m.start) return;
      if (m.start) this.again = this.open && !this.leaves && this.final && looks(m) ? { ...m, text: '' } : null;
      if (this.again) {
        this.again.text += String(m.text ?? '');
        if (this.text.trim().startsWith(this.again.text.trim())) return;
        m = this.again;
        this.again = null;
      }
      if (m.start || !this.open || this.final) this.begin(m); else this.move(m);
      this.text += String(m.text ?? '');
      this.update();
      // If the end never comes (the model stopped, the core restarted), what there is still goes away.
      clearTimeout(this.stalled);
      this.stalled = setTimeout(() => this.say({ text: this.text }), 8000);
    }

    /** The whole answer. */
    say(m) {
      const text = String(m.text ?? '');
      clearTimeout(this.stalled);
      const again = this.again;
      this.again = null;
      // Nothing came of what was being written: it must not stand open, unseen, for ever.
      if (!text.trim()) { if (this.open && !this.final) this.erase(); return; }
      if (m.n && this.open && !this.final) this.n = m.n;
      // One that is being wiped is gone already: whatever comes now starts anew.
      const stands = this.open && !this.leaves;
      if (stands && this.final && text.trim() === this.text.trim() && (looks(m) || !m.at)) { if (m.n) this.n = m.n; return this.restyle(m); }
      if (!stands || this.final) this.begin({ ...again, ...m });
      else {
        const size = this.el.style.getPropertyValue('--size');
        if (m.tone) this.look(m);
        this.move(m);
        // A look that came after the words: larger letters don't stay squeezed into the column chosen for small ones.
        if (this.shown && this.el.style.getPropertyValue('--size') !== size) this.widen(Math.max(this.wide, Math.min(m.at?.[2] ?? 440 * bigger(m.size), this.stage.screen()[0] - 32)));
        this.layout(0);
      }
      this.text = text;
      this.final = true;
      // All of it is known before any of it is seen: its lines can be made about equally long, with no word left alone.
      if (!this.shown) this.lines.classList.add('whole');
      this.update();
    }

    /** "Write that in red": the same words, marked and then changed where they stand. */
    restyle(m) {
      clearTimeout(this.leaving); // it was about to go: not while it is being changed
      this.el.classList.add('marked');
      this.drop.approach(this.x + this.w, this.y + this.h);
      clearTimeout(this.changing);
      this.changing = setTimeout(() => {
        const size = m.size || parseFloat(this.el.style.getPropertyValue('--size')), W = this.stage.screen()[0];
        this.look({ ...m, size });
        if (m.at) this.move(m, true);
        else {
          if (m.bare !== undefined) this.ground({ bare: m.bare, plain: m.plain ?? (this.el.classList.contains('plain') && !this.el.classList.contains('outlined')), dark: m.dark ?? this.dark });
          this.widen(m.size ? Math.min(440 * bigger(size), W - 32) : this.wide, !!m.size);
          this.layout(0);
        }
        this.wake();
        this.changing = setTimeout(() => { this.el.classList.remove('marked'); this.finish(); }, 260);
      }, 280);
    }

    /** Bigger words get a wider column, and move left and up only as far as they must. */
    widen(width, bigger = true) {
      const [W, H] = this.stage.screen();
      this.body.style.maxHeight = ''; // `fit` sets it anew, if it is still too long
      this.body.style.maxWidth = `${width - 2 * PAD_X}px`;
      this.x = this.px = Math.max(16, Math.min(this.x, W - 16 - this.body.offsetWidth - 2 * PAD_X));
      if (bigger) this.y = this.py = Math.max(16, Math.min(this.y, H - 24 - this.lines.offsetHeight - 2 * PAD_Y));
      this.widest(width);
    }

    update() {
      this.parsed = parse(this.text, this.final);
      const { words, blocks } = this.parsed, same = (a, b) => a && b && a.w.trimEnd() === b.w.trimEnd() && a.s === b.s && a.b === b.b;
      let keep = 0;
      while (keep < this.words.length && same(this.words[keep], words[keep])) keep++;
      if (keep < this.words.length) {
        // It turned out to be something else: that paragraph and all after it are written anew.
        const from = Math.min(this.words[keep].b, words[keep]?.b ?? Infinity);
        for (const line of [...this.lines.children].slice(from)) line.remove();
        this.lit = Math.min(this.lit, from);
        keep = this.words.findIndex((w) => w.b >= from);
        this.words.splice(keep);
      }
      // A word kept may have gained the space after it.
      const last = this.words[keep - 1];
      if (last && last.w !== words[keep - 1].w) { last.node.appendData(words[keep - 1].w.slice(last.w.length)); last.w = words[keep - 1].w; }
      for (let i = keep, at = last ? last.at + last.w.length : 0; i < words.length; i++) {
        const { w, s, b } = words[i], before = this.words[i - 1];
        while (this.lines.children.length <= b) {
          const block = blocks[this.lines.children.length], line = document.createElement('div');
          line.className = `${block.kind}${block.gap ? ' gap' : ''}`;
          if (block.mark) line.dataset.mark = block.mark;
          this.lines.append(line);
        }
        let node = before && before.b === b && before.s === s ? before.node : null;
        if (!node) {
          node = document.createTextNode('');
          const line = this.lines.children[b];
          if (s) { const span = document.createElement('span'); span.className = s; span.append(node); line.append(span); } else line.append(node);
        }
        this.words.push({ w, s, b, at, node, start: node.length, box: [0, 0, 0, 0], right: 0, deep: 0 });
        node.appendData(w);
        at += w.length;
      }
      const end = this.words[this.words.length - 1];
      this.total = end ? end.at + end.w.length : 0;
      this.chars = Math.min(this.chars, this.total);
      this.now = Math.min(this.now, Math.max(0, keep - 1));
      this.layout(keep);
      this.wake();
    }

    /** Where every word stands, from this one on. The only place where the page is asked to lay anything out. */
    layout(from) {
      const o = this.lines.getBoundingClientRect(), range = document.createRange();
      for (let i = from; i < this.words.length; i++) {
        const word = this.words[i], before = this.words[i - 1], pre = word.w.length - word.w.trimStart().length;
        range.setStart(word.node, word.start + pre);
        range.setEnd(word.node, word.start + Math.max(pre, word.w.trimEnd().length));
        // One too long for a line is broken: its last part is where it ends.
        const rects = range.getClientRects(), r = rects[rects.length - 1];
        word.box = r ? [r.left - o.left, r.top - o.top, r.right - o.left, r.bottom - o.top] : before?.box ?? [0, 0, 0, 0];
        word.right = Math.max(before?.right ?? 0, word.box[2]);
        word.deep = Math.max(before?.deep ?? 0, word.box[3]);
      }
      this.full = o.height;
      this.write();
      this.place();
    }

    wake() {
      if (this.raf) return;
      this.last = performance.now();
      this.raf = requestAnimationFrame((t) => this.tick(t));
    }

    tick(now) {
      this.raf = 0;
      // By the clock, so that the words are on time on a busy computer too, which shows few frames.
      const dt = Math.min(250, Math.max(0, now - this.last)) / 1000;
      this.last = now;
      // With no word yet there is nothing to do until more comes, which wakes it.
      const waits = !this.shown && now - this.began < (calm.matches ? 0 : FLIGHT) + (this.final ? 0 : WHOLE);
      if (waits || !this.total) { if (waits) this.raf = requestAnimationFrame((t) => this.tick(t)); return; }
      if (!this.shown) { this.shown = true; this.el.style.visibility = ''; this.vw = 2 * CAP; this.vh = 26; }
      const near = (v, to, rate) => (Math.abs(to - v) < 0.3 ? to : glide(v, to, dt, rate));
      const left = this.total - this.chars;
      if (left > 0) {
        this.rate = Math.max(SPEED, left / (this.final ? WITHIN * 2.2 : WITHIN), this.rate * (this.final ? 1 : 0.97));
        this.chars = calm.matches ? this.total : Math.min(this.total, this.chars + this.rate * dt);
        this.write();
      }
      if (this.px !== this.x || this.py !== this.y) { this.px = near(this.px, this.x, 24); this.py = near(this.py, this.y, 24); this.place(); }
      // While it writes, the bubble has room for the dot too; then it closes in on the words.
      const w = this.chars < this.total || !this.final ? Math.min(this.w + 14, Math.max(this.w, this.wide)) : this.w;
      // Never behind the letters: they would stand on whatever is there.
      this.vw = Math.max(near(this.vw, w, 30), 2 * CAP, this.w - PAD_X + 8);
      this.vh = Math.max(near(this.vh, this.h, 26), this.h - PAD_Y + 4);
      this.grow();
      if (this.chars < this.total) this.lead();
      // The end may bring no new letter (it ended in a space or a line break), and is the end all the same.
      else if (left > 0 || this.final && !this.finished) { this.lead(); if (this.final) this.finish(); }
      if (this.chars < this.total || Math.abs(this.vw - w) > 0.3 && this.vw > this.w - PAD_X + 8 && this.vw > 2 * CAP || this.vh !== this.h || this.px !== this.x || this.py !== this.y) this.raf = requestAnimationFrame((t) => this.tick(t));
    }

    /** The bubble as large as it is now, in whole pixels of the screen so that its pieces meet. */
    grow() {
      const w = Math.round(this.vw), h = Math.round(this.vh), [, middle, end] = /** @type {HTMLElement[]} */ ([...this.bubble.children]);
      this.bubble.style.width = `${w}px`;
      this.bubble.style.height = `${h}px`;
      middle.style.transform = `translateX(${CAP}px) scaleX(${(w - 2 * CAP) / 8})`;
      end.style.transform = `translateX(${w - CAP}px)`;
    }

    /** Uncovers the text as far as the letters have got. */
    write() {
      while (this.now + 1 < this.words.length && this.words[this.now + 1].at < this.chars) this.now++;
      const word = this.words[this.now];
      if (!word) return;
      const [l, t, r, b] = word.box, pre = word.w.length - word.w.trimStart().length, long = Math.max(1, word.w.trim().length);
      const x = l + (r - l) * Math.max(0, Math.min(1, (this.chars - word.at - pre) / long)), before = this.words[this.now - 1];
      this.tip = [x, t, b];
      this.uncover();
      // An outline can't be made see-through that way, so it is clipped as well; the marked letters see to it that this is painted.
      this.lines.style.clipPath = this.chars < this.total && this.el.classList.contains('plain') ? `polygon(-20px -20px, 9999px -20px, 9999px ${t}px, ${x + 1}px ${t}px, ${x + 1}px ${b}px, -20px ${b}px)` : '';
      this.fit(Math.max(before?.right ?? 0, x), word.deep);
    }

    uncover() {
      const at = Math.floor(this.chars), word = this.words[this.now];
      for (const [veil, from, to] of VEILS) {
        veil.clear();
        const a = Math.max(0, at + from), b = Math.min(this.total, at + to);
        if (at >= this.total || a >= b) continue;
        const range = document.createRange();
        range.setStart(...this.letter(a, 0));
        range.setEnd(...this.letter(b, 1));
        veil.add(range);
      }
      // The marks of a list come with their first word.
      for (; this.lit <= word.b; this.lit++) this.lines.children[this.lit]?.classList.add('on');
    }

    /** Where letter `i` is, or with `end` where the one before it ends. @returns {[Text, number]} */
    letter(i, end) {
      let low = 0, high = this.words.length - 1;
      while (low < high) { const middle = (low + high + 1) >> 1; if (this.words[middle].at + end <= i) low = middle; else high = middle - 1; }
      const { node, start, at } = this.words[low], to = Math.min(node.length, start + i - at);
      // Not through the middle of one that takes two places.
      return [node, /[\uDC00-\uDFFF]/.test(node.data[to] ?? '') ? to - 1 : to];
    }

    /** The size it has with this much written. All there is of it may need it to begin higher up; once it is seen it stays, grows down, and then
     * its oldest lines scroll away. */
    fit(right, deep) {
      const H = this.stage.screen()[1], need = this.full + 2 * PAD_Y;
      if (!this.shown && need > H - 24 - this.y && this.y > 60) this.y = this.py = Math.max(60, H - 24 - need);
      const most = H - 24 - this.y - 2 * PAD_Y, high = Math.min(deep, most);
      this.long = deep > most + 1;
      if (this.long) { this.body.style.maxHeight = `${most}px`; this.body.scrollTop = deep - most; }
      this.w = Math.ceil(right) + 2 * PAD_X;
      this.h = high + 2 * PAD_Y;
    }

    /** The dot runs just ahead of the last letter. */
    lead() {
      const [x, t, b] = this.tip, now = performance.now();
      this.trail.push([now, this.px + PAD_X + x + 9, this.py + PAD_Y + (t + b) / 2 - this.body.scrollTop]);
      while (this.trail.length > 1 && this.trail[1][0] <= now - LAG) this.trail.shift();
      if (this.drop.free()) this.drop.pen(this.trail[0][1], this.trail[0][2]);
    }

    /** Written: the dot lets go of the text, waits beside it for a moment and goes home. */
    finish() {
      this.finished = true;
      this.el.classList.remove('writing');
      if (this.drop.free()) this.drop.approach(this.x + this.w + 14, this.y + this.h - PAD_Y - 10);
      this.stage.done();
      this.readBy = performance.now() + reading(this.text);
      this.talked = 0;
      this.changed();
      this.rest();
    }

    // Long enough to read it, and some more: a question waits much longer for its reply.
    rest(ms) {
      const read = reading(this.text);
      ms ??= this.tone === 'ask' ? 90000 : read + Math.min(12000, Math.max(4000, 0.8 * read));
      clearTimeout(this.leaving);
      if (this.over) return;
      this.leaving = setTimeout(() => {
        // Up to 20 s more while they talk; a room where it never gets quiet doesn't keep it for ever.
        if (this.talking && this.talked < 20) { this.talked++; this.rest(1000); return; }
        this.erase();
      }, ms);
    }

    /** Wiped away from left to right, like off a board. */
    erase() {
      if (!this.open) return;
      clearTimeout(this.stalled);
      const still = this.text;
      this.leaves = true;
      const wipe = this.el.animate([{ clipPath: 'inset(-20px -40px -40px -20px)' }, { clipPath: 'inset(-20px -40px -40px 100%)' }],
        { duration: calm.matches ? 0 : 170, easing: 'cubic-bezier(.4,0,.7,1)', fill: 'forwards' });
      wipe.onfinish = () => { if (this.text === still) { this.clear(); this.changed(); } };
    }

    /** Where it stands, once it is written. */
    box() { return this.open && this.final && !this.writing ? [this.x, this.y, this.w, this.h].map(Math.round) : null; }

    /** Clicks go through a note, except one that has to be scrolled. */
    rects() { return this.open && this.final && this.long ? [[this.el.offsetLeft, this.el.offsetTop, this.w, this.h]] : []; }
  }
  Note.reading = reading;
  /** @type {any} */ (window).Note = Note;
})();
