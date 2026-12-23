// The agent's cursor: a dark glass pointer with softened corners and a white rim, so it shows on anything. It comes out
// of the bead to work, touches what it presses like a drop touching water, rounds into a dot to write, and goes home.
// All places are desktop coordinates; it is shown by sprite.js.
(() => {
  const { Courier, glide } = window.Motion;
  const Sprite = /** @type {any} */ (window).Sprite;
  // The pointer's corners from its tip on, clockwise, and how much each is rounded.
  const CORNERS = [[0, 0, 1.6], [18.4, 19.8, 3.2], [11.2, 27.6, 3], [0.4, 27, 3.2]];
  const LEAN = Math.atan2(7.5, 18.6); // from straight down to the way its body lies
  const DOT = 6.4;
  const mix = (a, b, t) => a + (b - a) * t;

  // Four corners, each a curve between two points; in the dot they are four arcs of a circle.
  const POINTER = CORNERS.map(([x, y, r], i) => {
    const on = (/** @type {number[]} */ to) => {
      const far = Math.hypot(to[0] - x, to[1] - y);
      return (/** @type {number} */ d) => [x + ((to[0] - x) * d) / far, y + ((to[1] - y) * d) / far];
    };
    const from = on(CORNERS[(i + 3) % 4]), to = on(CORNERS[(i + 1) % 4]);
    return [from(r), from(r * 0.4), to(r * 0.4), to(r)];
  });
  // Each keeps the direction it starts and ends in, so the outline stays smooth on the way.
  const ROUND = CORNERS.map(([x, y], i) => {
    const [px, py] = CORNERS[(i + 3) % 4], [nx, ny] = CORNERS[(i + 1) % 4];
    const a = Math.atan2(y - py, x - px) - Math.PI / 2, turn = (Math.atan2(ny - y, nx - x) - Math.PI / 2 - a + Math.PI * 4) % (Math.PI * 2), b = a + turn, k = (4 / 3) * Math.tan(turn / 4);
    return [[1, 0, a], [1, k, a], [1, -k, b], [1, 0, b]].map(([c, s, r]) => [DOT * (Math.cos(r) * c - Math.sin(r) * s), DOT * (Math.sin(r) * c + Math.cos(r) * s)]);
  });
  const outline = (/** @type {number} */ t) => {
    const path = new Path2D();
    POINTER.forEach((c, i) => {
      const [a, b, d, e] = c.map((p, j) => [mix(p[0], ROUND[i][j][0], t), mix(p[1], ROUND[i][j][1], t)]);
      if (i) path.lineTo(a[0], a[1]); else path.moveTo(a[0], a[1]);
      path.bezierCurveTo(b[0], b[1], d[0], d[1], e[0], e[1]);
    });
    path.closePath();
    return path;
  };
  const BLUE = '#2f6bff', SIDE = 60, RING = 68, MIDDLE = [8, 17]; // how large the two sprites are, and the middle of the pointer from its tip
  // Its soft shadow: the same outline a little lower, a few times over, wider and fainter.
  const SHADE = [[9, 0.05], [7, 0.07], [5.6, 0.1]];
  const RIPPLES = [{ after: 0, lasts: 420, r: 21, wide: 2 }, { after: 70, lasts: 510, r: 30, wide: 1.25 }];

  class Drop {
    /** @param {HTMLElement} el @param {HTMLElement} ripple @param {(stop: any) => void} arrived */
    constructor(el, ripple, arrived) {
      this.el = el;
      this.sprite = new Sprite('cursor', el, SIDE, SIDE);
      this.ripple = new Sprite('ring', ripple, RING, RING);
      this.act = '';        // what it is doing where it is: type, scroll
      this.touched = 0; this.at = [0, 0]; // when the click was whose rings still spread, and where
      this.out = false;     // out of the bead
      this.size = 0; this.sizeTo = 0;
      this.home = [innerWidth / 2, 70];
      this.raf = 0; this.blink = 0;
      this.path = outline(0); this.drawn = 0;
      /** @type {number[] | null} */
      this.frames = null;   // filled by the tests
      this.courier = new Courier((stop) => {
        if (stop.act === 'home') { this.sizeTo = 0; return; }
        this.act = stop.act;
        if (stop.act === 'click') this.touch();
        if (stop.act !== 'pen') this.acted = performance.now();
        arrived(stop);
      });
      this.acted = -1e9;
    }
    get x() { return this.courier.x; }
    get y() { return this.courier.y; }

    /** @param {{x: number, y: number, act: string}} stop */
    visit(stop) {
      this.leave();
      this.courier.roundTo = 0;
      this.courier.visit(stop, performance.now());
      this.wake();
    }
    /** As a dot, at (x, y) this very frame. */
    pen(x, y) {
      this.leave();
      this.courier.roundTo = 1;
      this.courier.place(x, y, performance.now());
      this.wake();
    }
    /** As a dot, on its way to where it will write. */
    approach(x, y) {
      this.leave();
      this.courier.roundTo = 1;
      this.courier.stops = [];
      this.courier.visit({ x, y, act: 'pen' }, performance.now());
      this.wake();
    }
    /** Not on its way to act on something, so it may write. */
    free() { return !this.courier.stops.some((s) => s.act !== 'pen' && s.act !== 'home') && (!this.courier.now || this.courier.now.act === 'pen' || this.courier.now.act === 'home') && performance.now() - this.acted > 260; }
    leave() {
      const homing = this.courier.now?.act === 'home' || this.courier.stops.some((s) => s.act === 'home');
      if (this.out && this.sizeTo && !homing) return;
      if (!this.out) { this.courier.place(this.home[0], this.home[1], performance.now()); this.size = 0.2; }
      this.out = true;
      this.act = '';
      this.courier.stops = this.courier.stops.filter((s) => s.act !== 'home');
      if (this.courier.now?.act === 'home') this.courier.now = null;
      this.sizeTo = 1;
      this.el.hidden = false;
    }
    goHome() {
      if (!this.out || this.courier.now?.act === 'home' || this.courier.stops.some((s) => s.act === 'home')) return;
      this.courier.roundTo = 0;
      this.courier.visit({ x: this.home[0], y: this.home[1], act: 'home' }, performance.now());
      this.wake();
    }

    touch() {
      this.courier.press();
      this.touched = performance.now();
      this.at = [this.x, this.y];
      this.wake();
    }
    /** @param {number} density the screen's pixels for each of ours */
    scale(density) {
      this.sprite.scale(density); this.ripple.scale(density);
      if (this.out && !this.raf) this.draw(); // standing still, nothing else would
    }

    wake() {
      if (this.raf) return;
      this.courier.last = this.last = performance.now();
      this.draw(); // no frame is lost before the first one
      if (this.moves) this.raf = requestAnimationFrame((t) => this.tick(t));
    }
    get moves() { return this.touched > 0 || (this.out && (!this.courier.settled || this.size !== this.sizeTo)); }
    tick(now) {
      this.raf = 0;
      this.frames?.push(now);
      const dt = Math.min(50, Math.max(0, now - this.last)) / 1000;
      this.last = now;
      this.courier.step(now);
      this.size = glide(this.size, this.sizeTo, dt, this.sizeTo ? 18 : 26);
      this.spread(now);
      if (!this.sizeTo && this.size < 0.05) {
        if (this.out) this.sprite.hide();
        this.out = false; this.size = 0; this.el.hidden = true;
      } else this.draw();
      if (this.moves) this.raf = requestAnimationFrame((t) => this.tick(t));
    }

    /** The rings of the last click, spreading. */
    spread(now) {
      if (!this.touched) return;
      const age = now - this.touched;
      if (age > 580) { this.touched = 0; this.ripple.hide(); return; }
      const half = RING / 2, left = Math.floor(this.at[0] - half), top = Math.floor(this.at[1] - half), g = this.ripple.clean(this.at[0] - left, this.at[1] - top);
      for (const { after, lasts, r, wide } of RIPPLES) {
        const u = Math.min(1, (age - after) / lasts);
        if (u < 0) continue;
        const size = 0.15 + 0.85 * (1 - (1 - u) ** 4), ring = r * size;
        g.globalAlpha = 0.95 * (1 - (1 - (1 - u) ** 4));
        for (const [colour, width] of [['#fff', (wide + 3) * size], [BLUE, wide * size]]) {
          g.beginPath();
          g.arc(0, 0, ring - (wide * size) / 2, 0, Math.PI * 2);
          g.strokeStyle = /** @type {string} */ (colour); g.lineWidth = /** @type {number} */ (width);
          g.stroke();
        }
      }
      g.globalAlpha = 1;
      this.ripple.show(left, top);
    }

    draw() {
      const c = this.courier;
      if (this.drawn !== c.round) { this.path = outline(c.round); this.drawn = c.round; }
      const long = 1 + c.stretch * 0.22 * (1 - c.round), wide = 1 / long, press = 1 - c.squash * 0.24, turn = c.angle - LEAN;
      const sx = this.size * wide * press, sy = this.size * long * press;
      // The middle of its body goes to the middle of the canvas; the tip lands on the very spot, down to parts of a pixel.
      const [mx, my] = MIDDLE.map((v) => v * (1 - c.round)), a = (mx * Math.cos(LEAN) - my * Math.sin(LEAN)) * sx, b = (mx * Math.sin(LEAN) + my * Math.cos(LEAN)) * sy;
      const left = Math.floor(c.x + a * Math.cos(turn) - b * Math.sin(turn) - SIDE / 2), top = Math.floor(c.y + a * Math.sin(turn) + b * Math.cos(turn) - SIDE / 2);
      const g = this.sprite.clean(c.x - left, c.y - top);
      g.save();
      g.rotate(turn); g.scale(sx, sy); g.rotate(LEAN); // it stretches along its own length, which leans
      g.lineJoin = 'round';
      g.translate(0, 2);
      for (const [width, dark] of SHADE) { g.strokeStyle = `rgba(6,12,40,${dark})`; g.lineWidth = width; g.stroke(this.path); }
      g.translate(0, -2);
      g.strokeStyle = 'rgba(14,16,22,.42)'; g.lineWidth = 5.6; g.stroke(this.path);
      g.fillStyle = g.strokeStyle = '#fff'; g.lineWidth = 4; g.stroke(this.path); g.fill(this.path);
      const smoke = g.createLinearGradient(-DOT * c.round, -DOT * c.round, mix(11, 1.3, c.round), mix(27.6, DOT, c.round));
      smoke.addColorStop(0, '#4a4e59'); smoke.addColorStop(0.55, '#24262d'); smoke.addColorStop(1, '#15161a');
      g.fillStyle = smoke; g.fill(this.path);
      g.restore();
      if (!c.flight.active && !c.round) this.sign(g);
      if (Sprite.native) this.sprite.show(left, top); else this.sprite.show(left - c.x, top - c.y);
      if (!Sprite.native) this.el.style.transform = `translate(${c.x}px,${c.y}px)`;
    }

    /** What it does where it stands: a caret that blinks, or arrows. */
    sign(g) {
      clearTimeout(this.blink);
      if (this.act === 'type') {
        this.blink = setTimeout(() => { if (this.out && !this.raf) this.draw(); }, 400);
        if (Math.floor(performance.now() / 400) % 2) return;
        g.fillStyle = '#fff'; g.fillRect(24.5, -5.5, 5, 17);
        g.fillStyle = BLUE; g.fillRect(26, -4, 2, 14);
      } else if (this.act === 'scroll') {
        for (const [tip, base] of [[-4, 2.1], [12, 5.9]]) {
          g.beginPath(); g.moveTo(30.5, tip); g.lineTo(35, base); g.lineTo(26, base); g.closePath();
          g.strokeStyle = 'rgba(255,255,255,.9)'; g.lineWidth = 1.6; g.stroke();
          g.fillStyle = BLUE; g.fill();
        }
      }
    }
  }
  /** @type {any} */ (window).Drop = Drop;
})();
