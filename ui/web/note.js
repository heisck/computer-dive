// What the agent says, written on the screen by its own cursor: it flies to a calm spot, rounds into a dot, and the
// text follows it as fast as the model writes. On a plain background it is just text; over anything busy, a bubble grows
// with the words. Light Markdown only: **bold**, `code`, line breaks, short lists.
(() => {
  const { glide } = window.Motion;
  const calm = matchMedia('(prefers-reduced-motion: reduce)');
  const PAD_X = 16, PAD_Y = 11, SPEED = 60, WITHIN = 0.35; // characters per second at least; seconds behind the model at most
  const PLAIN = 15; // the usual letter size
  const READ_LEAST = 2000; // ms, however short it is
  /** How long it takes someone who also watches and talks to read this many words; the core counts the same. */
  const reading = (words) => Math.min(15000, Math.max(READ_LEAST, 1200 + 280 * words));
  /** How much wider the column gets for bigger letters. */
  const bigger = (size) => Math.min(2.4, Math.max(1, (Number(size) || PLAIN) / PLAIN));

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

  /** @typedef {{el: HTMLElement, seen: Text, rest: HTMLElement, w: string, s: string, b: number, at: number}} Written */

  class Note {
    over = false; leaving = 0; stalled = 0; raf = 0;
    text = ''; final = false; open = false; tone = 'done';
    parsed = parse('', true);
    /** @type {Written[]} */
    words = [];
    /** @type {Written | null} */
    pen = null;
    chars = 0; total = 0; first = 0; rate = 0; // written so far, of all there is, and which word is next
    /** @type {any} */ changing = 0;
    /** @type {any} */ again = null; // the start of what may be the same answer in another look
    x = 0; y = 0; w = 0; h = 0; vw = 0; vh = 0; wide = 0; // the text's box, and the bubble on its way to it
    ready = 0; last = 0; long = false;
    leaves = false; // being wiped
    n = 0; readBy = 0; // which answer it is, and when they will have read it
    talking = false; talked = 0;
    /** @param {HTMLElement} root @param {any} drop @param {() => void} changed @param {() => number[]} home @param {() => void} done */
    constructor(root, drop, changed, home, done) {
      this.root = root;
      this.done = done; // the cursor has nothing more to write
      this.drop = drop;
      this.changed = changed;
      this.home = home; // the bead: [x, y, w, h]
      this.el = document.createElement('section');
      this.el.className = 'note';
      this.el.innerHTML = '<i class="bubble"></i><div class="text" aria-live="polite"></div><i class="marks"></i>';
      this.bubble = /** @type {HTMLElement} */ (this.el.children[0]);
      this.body = /** @type {HTMLElement} */ (this.el.children[1]);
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
      this.text = ''; this.final = false; this.open = false; this.leaves = false; this.tone = 'done';
      this.parsed = parse('', true);
      this.words = [];
      this.pen = null;
      this.chars = 0; this.total = 0; this.first = 0; this.rate = 0;
      this.w = this.h = this.vw = this.vh = 0;
      this.body.replaceChildren();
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
      if (m.t === 'say_delta') return !!m.start && !((m.color || m.size) && this.text.trim().startsWith(String(m.text).trim()));
      return this.final && String(m.text).trim() !== this.text.trim();
    }

    /** Whoever talks reads more slowly, so it doesn't leave meanwhile. */
    spoken(on) { this.talking = on; }

    get writing() { return this.open && !(this.final && this.chars >= this.total); }

    /** Where and how it stands. The core looks for a calm spot; without one it goes under the bead. */
    begin(m) {
      this.clear();
      const [bx, by, bw, bh] = this.home();
      const spot = Array.isArray(m.at) && m.at.every(Number.isFinite) ? m.at : null;
      const width = Math.min(spot?.[2] || 440 * bigger(m.size), innerWidth - 32);
      this.wide = width;
      const under = by + bh / 2 < innerHeight / 2;
      this.x = Math.max(16, Math.min(spot ? spot[0] : bx + bw / 2 - 150, innerWidth - 16 - Math.min(width, 260)));
      this.y = Math.max(16, Math.min(spot ? spot[1] : under ? by + bh + 18 : by - 90, innerHeight - 70));
      this.el.style.left = `${this.x}px`;
      this.el.style.top = `${this.y}px`;
      this.body.style.maxWidth = `${Math.min(width, innerWidth - 16 - this.x) - 2 * PAD_X}px`;
      this.look(m);
      this.ground(m);
      if (m.n) this.n = m.n;
      this.open = true;
      this.drop.approach(this.x + PAD_X, this.y + PAD_Y + 10);
      this.ready = performance.now() + (calm.matches ? 0 : 190); // the dot gets there first
      this.wake();
    }

    /** To another place: it has outgrown this one, or something else has come up here. */
    move(m) {
      if (!this.open || !Array.isArray(m.at) || !m.at.every(Number.isFinite)) return;
      const [x, y, width] = m.at;
      this.x = Math.max(16, Math.min(x, innerWidth - 80));
      this.y = Math.max(16, Math.min(y, innerHeight - 40));
      this.wide = Math.min(width, innerWidth - 16 - this.x);
      this.el.style.transition = calm.matches ? '' : 'left .18s cubic-bezier(.2, .8, .3, 1), top .18s cubic-bezier(.2, .8, .3, 1)';
      this.el.style.left = `${this.x}px`;
      this.el.style.top = `${this.y}px`;
      this.body.style.maxWidth = `${this.wide - 2 * PAD_X}px`;
      this.ground(m);
      this.measure();
      this.wake();
      if (this.final && !this.writing) this.changed();
    }

    /** What it stands on: nothing at all, so it needs no bubble, light or dark. */
    ground(m) {
      this.el.classList.toggle('plain', !!m.plain);
      this.el.classList.toggle('on-dark', !!m.plain && !!m.dark);
    }

    look(m) {
      this.el.style.setProperty('--size', `${Math.max(12, Math.min(96, Number(m.size) || PLAIN))}px`);
      if (typeof m.color === 'string' && CSS.supports('color', m.color)) this.el.style.setProperty('--pen', m.color);
      this.tone = m.tone === 'warn' || m.tone === 'ask' ? m.tone : 'done';
      this.el.dataset.tone = this.tone;
    }

    /** A piece of an answer that is still being written. */
    push(m) {
      // It may be the answer that stands there, in another look: wait and see before starting over.
      if (m.start) this.again = this.open && this.final && (m.color || m.size) ? { ...m, text: '' } : null;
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
      if (!text.trim()) return;
      if (m.n && this.open && !this.final) this.n = m.n;
      if (this.open && this.final && text.trim() === this.text.trim() && (m.color || m.size || !m.at)) { if (m.n) this.n = m.n; return this.restyle(m); }
      if (!this.open || this.final) this.begin({ ...again, ...m });
      else { if (m.tone) this.look(m); this.move(m); }
      this.text = text;
      this.final = true;
      this.update();
    }

    /** "Write that in red": the same words, marked and then changed where they stand. */
    restyle(m) {
      this.el.classList.add('marked');
      this.drop.approach(this.x + this.w, this.y + this.h);
      clearTimeout(this.changing);
      this.changing = setTimeout(() => {
        const size = m.size || parseFloat(this.el.style.getPropertyValue('--size'));
        this.look({ ...m, size });
        if (m.at) this.move(m);
        else {
          // Bigger words get a wider column, and move left only as far as they must.
          if (m.size) this.body.style.maxWidth = `${Math.min(440 * bigger(size), innerWidth - 32) - 2 * PAD_X}px`;
          this.x = Math.max(16, Math.min(this.x, innerWidth - 16 - this.body.offsetWidth - 2 * PAD_X));
          this.el.style.left = `${this.x}px`;
          this.measure();
        }
        this.wake();
        this.changing = setTimeout(() => { this.el.classList.remove('marked'); this.finish(); }, 260);
      }, 280);
    }

    update() {
      this.parsed = parse(this.text, this.final);
      const { words, blocks } = this.parsed;
      let keep = 0;
      const same = (a, b) => a && b && a.w.trimEnd() === b.w.trimEnd() && a.s === b.s && a.b === b.b;
      while (keep < this.words.length && same(this.words[keep], words[keep])) keep++;
      for (const gone of this.words.splice(keep)) gone.el.remove();
      for (const line of [...this.body.children].slice(keep ? this.words[keep - 1].b + 1 : 0)) line.remove();
      // A word kept may have gained the space after it.
      let at = 0;
      this.words.forEach((word, i) => {
        word.at = at;
        if (word.w !== words[i].w) { word.w = words[i].w; word.rest.textContent = word.w.slice(word.seen.length); this.first = Math.min(this.first, i); }
        at += word.w.length;
      });
      for (let i = keep; i < words.length; i++) {
        const { w, s, b } = words[i];
        while (this.body.children.length <= b) {
          const block = blocks[this.body.children.length], line = document.createElement('div');
          line.className = `${block.kind}${block.gap ? ' gap' : ''}`;
          if (block.mark) line.dataset.mark = block.mark;
          line.hidden = true;
          this.body.append(line);
        }
        // The part not written yet already takes its place, so words never jump to the next line half written.
        const el = document.createElement('span'), rest = document.createElement('i'), seen = document.createTextNode('');
        el.className = s;
        rest.textContent = w;
        el.append(seen, rest);
        el.hidden = true;
        this.body.children[b].append(el);
        this.words.push({ el, seen, rest, w, s, b, at });
        at += w.length;
      }
      this.total = at;
      this.first = Math.min(this.first, keep);
      this.chars = Math.min(this.chars, at);
      this.wake();
    }

    wake() {
      if (this.raf) return;
      this.last = performance.now();
      this.raf = requestAnimationFrame((t) => this.tick(t));
    }

    tick(now) {
      this.raf = 0;
      const dt = Math.min(60, Math.max(0, now - this.last)) / 1000;
      this.last = now;
      if (now < this.ready || !this.total) { if (now < this.ready || !this.final) this.raf = requestAnimationFrame((t) => this.tick(t)); return; }
      if (this.el.hidden) { this.el.hidden = false; this.vw = this.vh = 26; }
      const left = this.total - this.chars;
      if (left > 0) {
        this.rate = Math.max(SPEED, left / (this.final ? WITHIN * 2.2 : WITHIN), this.rate * (this.final ? 1 : 0.97));
        this.chars = calm.matches ? this.total : Math.min(this.total, this.chars + this.rate * dt);
        this.write();
      }
      // While it writes, the bubble has room for the dot too; then it closes in on the words.
      const w = this.chars < this.total || !this.final ? Math.min(this.w + 14, Math.max(this.w, this.wide)) : this.w;
      this.vw = Math.abs(w - this.vw) < 0.3 ? w : glide(this.vw, w, dt, 30);
      this.vh = Math.abs(this.h - this.vh) < 0.3 ? this.h : glide(this.vh, this.h, dt, 26);
      this.bubble.style.width = `${this.vw}px`;
      this.bubble.style.height = `${this.vh}px`;
      if (this.chars < this.total) this.lead();
      else if (left > 0) { this.lead(); if (this.final) this.finish(); }
      if (this.chars < this.total || this.vw !== w || this.vh !== this.h) this.raf = requestAnimationFrame((t) => this.tick(t));
    }

    write() {
      const upto = Math.floor(this.chars);
      for (let i = this.first; i < this.words.length && this.words[i].at < upto; i++) {
        const word = this.words[i], n = Math.min(word.w.length, upto - word.at);
        word.el.hidden = false;
        /** @type {HTMLElement} */ (word.el.parentElement).hidden = false;
        word.seen.data = word.w.slice(0, n);
        word.rest.textContent = word.w.slice(n);
        this.pen = word;
        if (n === word.w.length) this.first = i + 1;
      }
      this.measure();
    }

    measure() {
      const most = innerHeight - 24 - this.y;
      const full = this.body.scrollHeight;
      // Longer than the space below: the note moves up first, then its oldest lines scroll away.
      if (full + 2 * PAD_Y > most && this.y > 60) {
        this.y = Math.max(60, this.y - (full + 2 * PAD_Y - most));
        this.el.style.top = `${this.y}px`;
      }
      const high = Math.min(full, innerHeight - 24 - this.y - 2 * PAD_Y);
      this.body.style.maxHeight = `${innerHeight - 24 - this.y - 2 * PAD_Y}px`;
      if (full > high + 1) this.body.scrollTop = full;
      this.long = full > high + 1;
      this.w = this.body.offsetWidth + 2 * PAD_X;
      this.h = high + 2 * PAD_Y;
    }

    /** The dot runs just ahead of the last letter. */
    lead() {
      if (!this.pen || !this.drop.free()) return;
      const range = document.createRange();
      range.setStart(this.pen.seen, 0);
      range.setEnd(this.pen.seen, this.pen.seen.length);
      const rects = range.getClientRects(), box = rects[rects.length - 1];
      if (box) this.drop.pen(box.right + 9, box.top + box.height / 2);
    }

    /** Written: the dot lets go of the text, waits beside it for a moment and goes home. */
    finish() {
      if (this.drop.free()) this.drop.approach(this.x + this.w + 14, this.y + this.h - PAD_Y - 10);
      this.done();
      this.readBy = performance.now() + reading(this.count());
      this.talked = 0;
      this.changed();
      this.rest();
    }

    count() { return this.text.split(/\s+/).filter(Boolean).length; }

    // Long enough to read it: a question waits much longer for its reply.
    rest(ms = this.tone === 'ask' ? 90000 : Math.max(6000, 1.8 * reading(this.count()))) {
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
      const still = this.text;
      this.leaves = true;
      const wipe = this.el.animate([{ clipPath: 'inset(-20px -40px -40px -20px)' }, { clipPath: 'inset(-20px -40px -40px 100%)' }],
        { duration: calm.matches ? 0 : 170, easing: 'cubic-bezier(.4,0,.7,1)', fill: 'forwards' });
      wipe.onfinish = () => { if (this.text === still) { this.clear(); this.changed(); } };
    }

    /** Where it stands, once it is written. */
    box() { return this.open && this.final && !this.writing ? [this.x, this.y, this.w, this.h].map(Math.round) : null; }

    /** Clicks go through a note, except one that has to be scrolled. */
    rects() { return this.open && this.final && this.long ? [[this.x, this.y, this.w, this.h]] : []; }
  }
  /** @type {any} */ (window).Note = Note;
})();
