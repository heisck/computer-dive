// How the agent's cursor moves. Its work is often quicker than the eye, so the cursor visits every place in turn and
// hurries when it falls behind. Where it is to act it gets there at once, so that the work can wait for it (core app.rs). No page here, so tests can run it on its own.
(() => {
  const MAX_MS = 300;
  const FLY = 70; // ms to where it is to act, however far; the core counts with it
  /** How long a flight of `d` pixels takes, on its way to write or home. @param {number} d */
  const flightMs = (d) => Math.min(MAX_MS, 130 + d * 0.16);
  /** One flight from (x0, y0) to (x1, y1): entry tangent (mx, my), arc (bx, by), start t0, duration T.
   * @typedef {{x0: number, y0: number, x1: number, y1: number, mx: number, my: number, bx: number, by: number, t0: number, T: number}} Segment */

  // Eased, with a slight arc. A new target mid-flight keeps the current position and velocity, so there is no jump.
  class Flight {
    constructor(x = 0, y = 0) {
      this.x = x;
      this.y = y;
      this.vx = 0;
      this.vy = 0;
      /** @type {Segment | null} */
      this.seg = null;
      this.last = -1e9;
    }
    get active() { return this.seg !== null; }
    /** @param {number} x @param {number} y @param {number} ms @param {number} now */
    to(x, y, ms, now) {
      this.step(now);
      const gap = now - this.last;
      this.last = now;
      if (!(ms > 0)) { this.x = x; this.y = y; this.vx = this.vy = 0; this.seg = null; return; }
      // A stream of targets (a drag at 60/s) must track closely instead of restarting a long flight each time.
      const streaming = gap < 45;
      const T = streaming ? Math.min(ms, MAX_MS, Math.max(16, gap * 1.5)) : Math.min(ms, MAX_MS);
      const dx = x - this.x, dy = y - this.y, d = Math.hypot(dx, dy);
      if (d < 0.5 && !this.seg) { this.x = x; this.y = y; return; }
      let mx, my, bow = 0;
      if (this.seg) {
        mx = this.vx * T; my = this.vy * T;
        const m = Math.hypot(mx, my), cap = 1.5 * d;
        if (m > cap && m > 0) { mx *= cap / m; my *= cap / m; }
      } else {
        mx = dx * 0.7; my = dy * 0.7; // gathers speed, lands softly
        if (!streaming) bow = Math.min(d * 0.08, 42);
      }
      let nx = d ? -dy / d : 0, ny = d ? dx / d : 0;
      if (ny > 0) { nx = -nx; ny = -ny; } // always bow upwards, like a hand would
      this.seg = { x0: this.x, y0: this.y, x1: x, y1: y, mx, my, bx: nx * bow, by: ny * bow, t0: now, T };
    }
    /** @param {number} now */
    step(now) {
      const s = this.seg;
      if (!s) return false;
      const u = Math.min(1, Math.max(0, (now - s.t0) / s.T));
      if (u >= 1) { this.x = s.x1; this.y = s.y1; this.vx = this.vy = 0; this.seg = null; return true; }
      const u2 = u * u, u3 = u2 * u;
      const h00 = 2 * u3 - 3 * u2 + 1, h10 = u3 - 2 * u2 + u, h01 = 3 * u2 - 2 * u3;
      const d00 = 6 * u2 - 6 * u, d10 = 3 * u2 - 4 * u + 1, d01 = -d00;
      const bump = 16 * u2 * (1 - u) * (1 - u), dbump = 32 * u * (1 - u) * (1 - 2 * u);
      this.x = h00 * s.x0 + h10 * s.mx + h01 * s.x1 + s.bx * bump;
      this.y = h00 * s.y0 + h10 * s.my + h01 * s.y1 + s.by * bump;
      this.vx = (d00 * s.x0 + d10 * s.mx + d01 * s.x1 + s.bx * dbump) / s.T;
      this.vy = (d00 * s.y0 + d10 * s.my + d01 * s.y1 + s.by * dbump) / s.T;
      return true;
    }
  }

  /** A place to visit. @typedef {{x: number, y: number, act: string}} Stop */
  const idly = (/** @type {Stop} */ s) => s.act === 'pen' || s.act === 'home'; // nothing waits for it there
  const FAR_BEHIND = 6; // more places waiting than this, and the oldest are skipped
  const glide = (v, to, dt, rate) => (Math.abs(to - v) < 0.002 ? to : v + (to - v) * (1 - Math.exp(-dt * rate)));

  class Courier {
    /** @param {(stop: Stop) => void} arrived called when the cursor gets to a place */
    constructor(arrived) {
      this.flight = new Flight();
      this.arrived = arrived;
      /** @type {Stop[]} */
      this.stops = [];
      /** @type {Stop | null} */
      this.now = null;
      this.angle = 0;      // radians away from its resting direction
      this.stretch = 0;    // along its flight
      this.squash = 0;     // pressed against something
      this.round = 0;      // 0 = a pointer with its tip on the spot, 1 = a dot around it
      this.roundTo = 0;
      this.last = 0;
    }
    get x() { return this.flight.x; }
    get y() { return this.flight.y; }
    get moving() { return this.flight.active || this.stops.length > 0 || this.now !== null; }
    get settled() { return !this.moving && !this.angle && !this.stretch && !this.squash && this.round === this.roundTo; }

    /** @param {Stop} stop @param {number} now */
    visit(stop, now) {
      // Work doesn't queue behind a flight to write or home: from wherever it is, it turns.
      if (!idly(stop)) {
        this.stops = this.stops.filter((s) => !idly(s));
        if (this.now && idly(this.now)) this.now = null;
      }
      const before = this.stops[this.stops.length - 1] ?? this.now;
      // Drags stream their positions; only the newest matters.
      if (stop.act === 'drag' && before?.act === 'drag') { this.stops = []; this.now = stop; this.flight.to(stop.x, stop.y, 60, now); return; }
      this.stops.push(stop);
      if (this.stops.length > FAR_BEHIND) this.stops.splice(0, this.stops.length - FAR_BEHIND);
      this.next(now);
    }
    place(x, y, now) { this.stops = []; this.now = null; this.flight.to(x, y, 0, now); }
    press() { this.squash = 1; }

    next(now) {
      if (this.now || !this.stops.length) return;
      this.now = /** @type {Stop} */ (this.stops.shift());
      const far = Math.hypot(this.now.x - this.x, this.now.y - this.y);
      this.flight.to(this.now.x, this.now.y, far < 1 ? 0 : (idly(this.now) ? flightMs(far) : FLY) / (1 + this.stops.length * 0.6), now);
    }

    /** @param {number} now */
    step(now) {
      const dt = Math.min(50, Math.max(0, now - this.last)) / 1000;
      this.last = now;
      this.flight.step(now);
      if (this.now && !this.flight.active) {
        const stop = this.now;
        this.now = null;
        this.arrived(stop);
      }
      this.next(now);
      // The tip leads the way, as far as its speed carries it, and swings back to rest on arrival.
      const { vx, vy } = this.flight, speed = Math.hypot(vx, vy);
      let turn = speed > 0.25 ? Math.atan2(vy, vx) - Courier.REST : 0;
      turn = Math.atan2(Math.sin(turn), Math.cos(turn)) * Math.min(1, speed / 2.2) * 0.75 * (1 - this.round);
      this.angle = glide(this.angle, turn, dt, turn ? 26 : 16);
      this.stretch = glide(this.stretch, Math.min(1, speed / 5), dt, 24);
      this.squash = glide(this.squash, 0, dt, 13);
      this.round = glide(this.round, this.roundTo, dt, 22);
    }
  }
  Courier.REST = Math.atan2(-18.6, -7.5); // at rest the tip points up and a little to the left

  const api = { Flight, Courier, FLY, MAX_MS, flightMs, glide };
  if (typeof module !== 'undefined') module.exports = api; else window.Motion = api;
})();
