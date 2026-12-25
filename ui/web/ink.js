// Strokes, handwriting, arrows, highlights, step badges and callouts, drawn in as if by the cursor.
(() => {
  const NS = 'http://www.w3.org/2000/svg';
  const ACCENT = '#2f6bff';
  const PALETTE = { accent: ACCENT, blue: ACCENT, red: '#e5484d', orange: '#f76b15', yellow: '#f5b400', green: '#18a058',
    purple: '#8250df', pink: '#e93d82', black: '#101114', white: '#ffffff', gray: '#7b808c', grey: '#7b808c' };
  const num = (v, fallback = 0) => (Number.isFinite(+v) ? +v : fallback);
  const calm = matchMedia('(prefers-reduced-motion: reduce)');
  /** Whether something is to be filled: 'none' and 'transparent' ask for the opposite. */
  const filled = (/** @type {any} */ v) => !!v && !/^(none|transparent)$/i.test(v);
  const FRAME = 16;

  const color = (c, fallback = ACCENT) => {
    if (typeof c !== 'string') return fallback;
    const named = PALETTE[c.trim().toLowerCase()];
    return named || (CSS.supports('color', c) ? c : fallback);
  };
  const probe = /** @type {CanvasRenderingContext2D} */ (document.createElement('canvas').getContext('2d'));
  // A white edge keeps dark ink readable over dark apps; pale ink gets a dark edge instead.
  const halo = (c) => {
    probe.fillStyle = '#000'; probe.fillStyle = c;
    const style = probe.fillStyle;
    const hex = typeof style === 'string' && style.startsWith('#') ? style : null;
    if (!hex) return 'rgba(255,255,255,.95)';
    const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
    return 0.299 * r + 0.587 * g + 0.114 * b > 205 ? 'rgba(16,17,20,.55)' : 'rgba(255,255,255,.95)';
  };
  const svg = (tag, attrs) => {
    const el = document.createElementNS(NS, tag);
    for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, v);
    return el;
  };
  const roundRect = (x, y, w, h, r) => {
    r = Math.max(0, Math.min(r, w / 2, h / 2));
    return `M${x + r} ${y}H${x + w - r}A${r} ${r} 0 0 1 ${x + w} ${y + r}V${y + h - r}A${r} ${r} 0 0 1 ${x + w - r} ${y + h}` +
      `H${x + r}A${r} ${r} 0 0 1 ${x} ${y + h - r}V${y + r}A${r} ${r} 0 0 1 ${x + r} ${y}Z`;
  };

  class Ink {
    /**
     * @param {Element} root @param {Element} html
     * @param {(point: {x: number, y: number} | null) => void} onPen
     */
    constructor(root, html, onPen) {
      this.root = root;
      this.html = html;
      this.onPen = onPen;
      /** @type {Map<string, {nodes: Element[], timer: number}>} */
      this.drawings = new Map();
      /** @type {{owner: object, path: SVGPathElement, len: number, start: number, duration: number}[]} */
      this.pens = [];
      this.raf = 0;
    }

    erase(id) {
      if (id === undefined || id === null) { for (const key of [...this.drawings.keys()]) this.erase(key); return; }
      const d = this.drawings.get(String(id));
      if (!d) return;
      this.drawings.delete(String(id));
      clearTimeout(d.timer);
      this.pens = this.pens.filter((p) => p.owner !== d);
      for (const el of d.nodes) {
        const fade = el.animate([{ opacity: 1 }, { opacity: 0 }], { duration: calm.matches ? 0 : 160, fill: 'forwards' });
        fade.onfinish = () => el.remove();
      }
    }

    draw(id, shapes, ttl) {
      this.erase(id);
      const halos = svg('g', {}), inks = svg('g', {});
      const group = svg('g', {});
      group.append(halos, inks);
      const layer = document.createElement('div');
      this.root.append(group);
      this.html.append(layer);
      const drawing = { nodes: [group, layer], timer: 0 };
      this.drawings.set(String(id), drawing);
      const plan = []; // {len, speed, run(delay, duration)}
      for (const shape of Array.isArray(shapes) ? shapes.slice(0, 400) : []) {
        try { this.shape(shape || {}, halos, inks, layer, plan); } catch (error) { console.error('shape', error); }
      }
      // Speeds are px per ms: a small shape is done within a quarter of a second, and however much there is to draw,
      // one drawing never takes longer than 1.2 s.
      const durations = plan.map((s) => Math.min(280, Math.max(s.min, s.len / s.speed)));
      const total = durations.reduce((a, b) => a + b, 0);
      const squeeze = total > 1200 ? 1200 / total : 1;
      let delay = -FRAME; // start one frame in, so ink shows on the very first paint
      plan.forEach((step, i) => {
        const duration = calm.matches ? 0 : durations[i] * squeeze;
        step.run(calm.matches ? 0 : delay, duration, drawing);
        delay += duration;
      });
      if (num(ttl) > 0) drawing.timer = setTimeout(() => this.erase(id), delay + num(ttl));
      this.follow();
    }

    /**
     * @param {string} d
     * @param {{c: string, width: number, fill?: string | null, transform?: {value: string, scale: number}, speed?: number, min?: number}} style
     * @param {Element} halos @param {Element} inks @param {any[]} plan
     */
    stroke(d, { c, width, fill, transform, speed = 2.8, min = 70 }, halos, inks, plan) {
      const base = { d, fill: 'none', 'stroke-linecap': 'round', 'stroke-linejoin': 'round' };
      if (transform) base.transform = transform.value;
      const scale = transform ? transform.scale : 1;
      const under = svg('path', { ...base, stroke: halo(c), 'stroke-width': (width + 4) / scale });
      const over = svg('path', { ...base, stroke: c, 'stroke-width': width / scale });
      halos.append(under);
      if (fill) {
        const area = svg('path', { d, fill, stroke: 'none' });
        if (transform) area.setAttribute('transform', transform.value);
        inks.append(area);
      }
      inks.append(over);
      const len = over.getTotalLength();
      plan.push({
        len: len * scale, speed, min,
        run: (delay, duration, owner) => {
          if (!duration) return;
          for (const path of [under, over]) {
            path.style.strokeDasharray = `${len} ${len + 8}`;
            path.animate([{ strokeDashoffset: len, opacity: 0 }, { opacity: 1, offset: 0.02 }, { strokeDashoffset: 0, opacity: 1 }],
              { duration, delay, fill: 'backwards', easing: 'cubic-bezier(.35,.1,.35,1)' }).onfinish = () => { path.style.strokeDasharray = 'none'; };
          }
          this.pens.push({ owner, path: over, len, start: performance.now() + delay, duration });
        },
      });
    }

    shape(s, halos, inks, layer, plan) {
      const c = color(s.color);
      const width = Math.min(40, Math.max(1, num(s.width, 4)));
      const fill = filled(s.fill) ? (s.fill === true ? `color-mix(in srgb, ${c} 14%, transparent)` : color(s.fill, c)) : null;
      const opts = { c, width, fill };
      const x = num(s.x), y = num(s.y);
      const add = (d, extra) => this.stroke(d, { ...opts, ...extra }, halos, inks, plan);
      const appear = (el, frames, min) => plan.push({
        len: 0, speed: 1, min,
        run: (delay, duration) => duration && el.animate(frames, { duration: 140, delay, fill: 'backwards', easing: 'cubic-bezier(.2,.8,.3,1)' }),
      });
      if (s.k === 'path' && typeof s.d === 'string') add(s.d);
      else if (s.k === 'circle') {
        const r = Math.max(1, num(s.r, 20));
        // two half arcs: one nearly-closed arc would leave the centre ill-defined
        const dx = r * 0.64, dy = r * 0.768, half = `A${r} ${r} 0 0 1`;
        add(`M${x - dx} ${y - dy}${half} ${x + dx} ${y + dy}${half} ${x - dx} ${y - dy}Z`);
      } else if (s.k === 'rect') add(roundRect(x, y, num(s.w, 40), num(s.h, 40), num(s.r, 8)));
      else if (s.k === 'arrow') {
        const x1 = num(s.x1), y1 = num(s.y1), x2 = num(s.x2), y2 = num(s.y2);
        const angle = Math.atan2(y2 - y1, x2 - x1), head = Math.max(12, width * 4.2);
        const tip = (a) => `${x2 - head * Math.cos(angle + a)} ${y2 - head * Math.sin(angle + a)}`;
        add(`M${x1} ${y1}L${x2} ${y2}`, { fill: null });
        add(`M${tip(-0.5)}L${x2} ${y2}L${tip(0.5)}`, { fill: null, min: 50 });
      } else if (s.k === 'text') this.text(s, c, width, halos, inks, layer, plan, appear);
      else if (s.k === 'highlight') {
        const mark = color(s.color);
        const rect = svg('rect', { x, y, width: Math.max(0, num(s.w)), height: Math.max(0, num(s.h)), rx: 8,
          fill: `color-mix(in srgb, ${mark} 18%, transparent)`, stroke: mark, 'stroke-width': 1.5 });
        rect.style.transformOrigin = `${x}px ${y}px`;
        inks.append(rect);
        appear(rect, [{ transform: 'scaleX(0)', opacity: 0 }, { transform: 'scaleX(1)', opacity: 1 }], 120);
      } else if (s.k === 'step') {
        const badge = document.createElement('div');
        badge.className = 'step';
        badge.textContent = String(s.n ?? '').slice(0, 3);
        badge.style.left = `${x}px`;
        badge.style.top = `${y}px`;
        if (s.color) badge.style.background = c;
        layer.append(badge);
        appear(badge, [{ transform: 'translate(-50%,-50%) scale(.4)', opacity: 0 }, { transform: 'translate(-50%,-50%) scale(1)', opacity: 1 }], 110);
      }
    }

    // Plain text is handwritten; text with `fill` is a callout card, set in type so longer notes stay readable, and so is text in a font asked for.
    text(s, c, width, halos, inks, layer, plan, appear) {
      const fill = filled(s.fill), y = num(s.y), size = Math.min(160, Math.max(11, num(s.size, fill ? 15 : 30)));
      const string = String(s.text ?? '').slice(0, 600);
      // As wide as asked; else what there is to the right of it, but never a narrow column for want of room there: then it begins further left.
      const room = Math.min(innerWidth - 32, Math.max(120, num(s.w) || Math.max(innerWidth - num(s.x) - 16, 440)));
      const left = (/** @type {number} */ wide) => Math.min(num(s.x), Math.max(16, innerWidth - 16 - wide));
      const scale = size / 19;
      const hand = !s.font || window.dive.font(s.font) === window.dive.font('hand');
      const written = fill || !hand ? null : window.Hand.layout(string, room / scale);
      if (written) {
        const x = left((written.width + 3) * scale), weight = s.width ? width : Math.max(2, size / 11);
        for (const stroke of written.strokes) {
          const tx = x + (stroke.x * scale), ty = y + stroke.y * scale;
          const value = `translate(${tx + 14 * scale * 0.12} ${ty}) scale(${scale}) skewX(-7)`;
          this.stroke(stroke.d, { c, width: weight, transform: { value, scale }, speed: 1.4, min: 16 }, halos, inks, plan);
        }
        return;
      }
      const card = document.createElement('div');
      card.className = fill ? 'callout' : 'typed';
      card.textContent = string;
      card.style.fontSize = `${size}px`;
      card.style.width = 'max-content';
      card.style.maxWidth = `${fill && !num(s.w) ? Math.min(room, 320 + size * 4) : room}px`;
      window.dive.face(card, s.font);
      card.style.top = `${y}px`;
      // A card stands on glass (lens.js). Its place is shifted with the whole layer, so it is asked where it is.
      if (fill) {
        card.dataset.glass = '';
        /** @type {any} */ (card).lensBox = () => { const r = card.getBoundingClientRect(); return [r.x, r.y, r.width, r.height]; };
      }
      if (s.color) { card.style.setProperty('--accent-ink', c); card.style.setProperty('--edge', halo(c)); }
      if (s.color && fill) card.style.color = c;
      layer.append(card);
      card.style.left = `${left(card.offsetWidth)}px`;
      appear(card, [{ clipPath: 'inset(0 100% 0 0)', opacity: 0 }, { clipPath: 'inset(0 0 0 0)', opacity: 1 }], 160);
    }

    // Moves the pen (the cursor) along whatever stroke is being written right now.
    follow() {
      cancelAnimationFrame(this.raf);
      const tick = (now) => {
        this.pens = this.pens.filter((p) => now < p.start + p.duration && p.path.isConnected);
        const pen = this.pens.find((p) => now >= p.start);
        if (pen) {
          const point = pen.path.getPointAtLength(pen.len * Math.min(1, (now - pen.start) / pen.duration));
          const m = pen.path.getCTM();
          this.onPen(m ? point.matrixTransform(m) : point);
        }
        if (this.pens.length) this.raf = requestAnimationFrame(tick);
        else this.onPen(null);
      };
      this.raf = requestAnimationFrame(tick);
    }
  }
  window.Ink = Ink;
})();
