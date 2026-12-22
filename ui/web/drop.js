// The agent's cursor: a dark glass pointer with softened corners and a white rim, so it shows on anything. It comes out
// of the bead to work, touches what it presses like a drop touching water, rounds into a dot to write, and goes home.
(() => {
  const { Courier, glide } = window.Motion;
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
  const outline = (/** @type {number} */ t) => POINTER.map((c, i) => c.map((p, j) => `${j === 0 ? (i ? 'L' : 'M') : j === 1 ? 'C' : ''}${mix(p[0], ROUND[i][j][0], t).toFixed(2)} ${mix(p[1], ROUND[i][j][1], t).toFixed(2)}`).join(' ')).join('') + 'Z';

  class Drop {
    /** @param {HTMLElement} el @param {(stop: any) => void} arrived */
    constructor(el, arrived) {
      this.el = el;
      this.art = /** @type {SVGElement} */ (el.querySelector('.art'));
      this.paths = [...el.querySelectorAll('.art path')];
      this.rings = [...document.querySelectorAll('.ring')];
      this.out = false;     // out of the bead
      this.size = 0; this.sizeTo = 0;
      this.home = [innerWidth / 2, 70];
      this.raf = 0;
      this.drawn = -1;
      /** @type {number[] | null} */
      this.frames = null;   // filled by the tests
      this.courier = new Courier((stop) => {
        if (stop.act === 'home') { this.sizeTo = 0; return; }
        if (stop.act === 'click') this.touch();
        if (stop.act !== 'pen') this.acted = performance.now();
        arrived(stop);
      });
      this.acted = -1e9;
    }
    get x() { return this.courier.x; }
    get y() { return this.courier.y; }

    /** @param {{x: number, y: number, act: string, label?: string}} stop */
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
      if (this.out && this.sizeTo) return;
      if (!this.out) { this.courier.place(this.home[0], this.home[1], performance.now()); this.size = 0.2; }
      this.out = true;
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
      this.rings.forEach((ring, i) => {
        /** @type {HTMLElement} */ (ring).style.translate = `${this.x}px ${this.y}px`;
        ring.animate([{ transform: 'scale(.15)', opacity: 0.95 }, { transform: 'scale(1)', opacity: 0 }],
          { duration: 420 + i * 90, delay: i * 70, easing: 'cubic-bezier(.16,.8,.3,1)', fill: 'backwards' });
      });
    }

    wake() {
      if (this.raf) return;
      this.courier.last = this.last = performance.now();
      this.raf = requestAnimationFrame((t) => this.tick(t));
      this.draw(); // no frame is lost before the first one
    }
    tick(now) {
      this.raf = 0;
      this.frames?.push(now);
      const dt = Math.min(50, Math.max(0, now - this.last)) / 1000;
      this.last = now;
      this.courier.step(now);
      this.size = glide(this.size, this.sizeTo, dt, this.sizeTo ? 18 : 26);
      this.draw();
      if (!this.sizeTo && this.size < 0.05) { this.out = false; this.size = 0; this.el.hidden = true; return; }
      if (!this.courier.settled || this.size !== this.sizeTo) this.raf = requestAnimationFrame((t) => this.tick(t));
    }

    draw() {
      const c = this.courier;
      if (this.drawn !== c.round) {
        const d = outline(c.round);
        for (const p of this.paths) p.setAttribute('d', d);
        this.drawn = c.round;
      }
      const long = 1 + c.stretch * 0.22 * (1 - c.round), wide = 1 / long;
      const press = 1 - c.squash * 0.24;
      this.el.style.transform = `translate3d(${c.x}px,${c.y}px,0)`;
      // It stretches along its own length, which leans.
      this.art.style.transform = `rotate(${c.angle - LEAN}rad) scale(${this.size * wide * press},${this.size * long * press}) rotate(${LEAN}rad)`;
      this.el.classList.toggle('flying', c.flight.active);
      this.el.classList.toggle('flip', c.x > innerWidth - 220);
    }
  }
  /** @type {any} */ (window).Drop = Drop;
})();
