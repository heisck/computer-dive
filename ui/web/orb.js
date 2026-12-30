// The bead: a ball of clear liquid glass. At rest the agent's own cursor (pointer.js) lies in it; when the user talks the
// cursor melts into liquid that rounds off and ripples with the voice, and while there is work it pours into a pool that a
// drop keeps leaping out of and diving back into.
// With the GNOME extension loaded the glass itself is drawn by the compositor, which has what is behind it to bend
// (shell-extension/glass.js), and this draws only what lies inside. Without it the glass is drawn here, clear, with its
// bright rim but nothing bent: a page can't see the desktop behind its window.
// The glass never changes, so all of it is worked out once; a frame is only the liquid, with nothing slower than a square root
// per point: the pages share one thread, and what the bead takes, the cursor and the answers have to wait for.
(() => {
  const clamp = (v, a = 0, b = 1) => (v < a ? a : v > b ? b : v);
  const mix = (a, b, t) => a + (b - a) * t;
  const step = (a, b, v) => { const t = clamp((v - a) / (b - a)); return t * t * (3 - 2 * t); };
  const Pointer = /** @type {any} */ (window).Pointer;
  // The liquid from its shadowed side to its lit side, unless the user wants another colour. It starts out in the cursor's.
  const BLUE = { ...Pointer.shades('#224eff', 0.5), deep: [10, 26, 150], lit: [128, 190, 255] };
  const { MIDDLE } = Pointer; // of the cursor, from its tip: what lies in the middle of the bead
  const LARGEST = 1; // of the cursor's units, for a user with a huge pointer: it still has to fit
  // The cursor's outline for the liquid that starts as it, in its own units from its tip, drawn in by as much as its corners are
  // then rounded.
  const EDGE = [[2.1, 5.2], [15.6, 19.6], [10.6, 25.4], [2.4, 25]], SOFT = 2;
  /** How far (x, y) is from the cursor, negative inside; all in the cursor's units from the bead's middle. */
  const pointer = (x, y) => {
    let near = Infinity, inside = true;
    for (let i = 0; i < 4; i++) {
      const ax = EDGE[i][0] - MIDDLE[0], ay = EDGE[i][1] - MIDDLE[1], bx = EDGE[(i + 1) % 4][0] - MIDDLE[0], by = EDGE[(i + 1) % 4][1] - MIDDLE[1];
      const ex = bx - ax, ey = by - ay, px = x - ax, py = y - ay;
      const t = clamp((px * ex + py * ey) / (ex * ex + ey * ey));
      near = Math.min(near, Math.hypot(px - ex * t, py - ey * t));
      if (ex * py - ey * px < 0) inside = false;
    }
    return (inside ? -near : near) - SOFT;
  };
  // The liquid has let go of the cursor's shape by then, and only from there on takes its own colour: a blue cursor is never seen.
  const ROUNDED = 0.45;
  const calm = matchMedia('(prefers-reduced-motion: reduce)');
  const LIGHT = [-0.42, -0.68, 0.6]; // from the upper left
  const SEAM = 0.2; // two liquids meeting: the seam between them rounds off over this distance
  // The pool and the dive, in radii of the bead and in seconds; y grows downwards.
  const POOL = 0.18, WALL = 1.0; // its surface, and the inside of the glass (as bent)
  const POUR = 0.3, CYCLE = 1.65, SWELL = 0.34, SINK = 0.1, GRAVITY = 10; // before the first dive; one of them
  const COLUMNS = 64, PER = (COLUMNS - 1) / 2.5; // the surface is worked out this often across the bead, from x = -1.25
  const NOD = 550; // ms for which it shows that it has heard them
  const NEAR = 0.62; // how far from itself the leaping drop still shows
  /** The same number for the same dive every time, so no two dives are alike and none depends on luck. */
  const chance = (n, k) => { const v = Math.sin(n * 127.1 + k * 311.7 + 1) * 43758.5453; return v - Math.floor(v); };
  const bell = (t, from, to) => (t > from && t < to ? Math.sin((Math.PI * (t - from)) / (to - from)) : 0);
  const gauss = (v) => Math.exp(-v * v);
  /** A distance from something small, growing faster past `near`: its tint of the glass is gone before the point where it is
   * no longer worked out, so no edge shows there. */
  const fade = (d, near, faster) => (d > near ? near + (d - near) * faster : d);
  /** Two liquids joining, rounded off over `seam`. */
  const join = (a, b, seam) => { const m = 0.5 + (0.5 * (b - a)) / seam; return m <= 0 ? b : m >= 1 ? a : b + (a - b) * m - seam * m * (1 - m); };

  /** The glass as this page draws it itself, at (x, y) of a bead of radius 1: clear in the middle, a soft glow and a thin
   * bright line along the rim, brightest towards the light and away from it, and a fine dark edge so it shows on white.
   * As red, green, blue and how much of it, the colours as faint as that. shell-extension/glass.js draws the same rim. */
  const clear = (x, y, r, half, lx, ly) => {
    const lit = r > 0 ? (x * lx + y * ly) / r / Math.hypot(lx, ly) : 0, to = Math.max(lit, 0), from = Math.max(-lit, 0), bevel = step(0.62, 1, r);
    let R = 0, A = 0, B = 0;
    const put = (/** @type {number} */ value, /** @type {number} */ blue, /** @type {number} */ a) => { R = value * a + R * (1 - a); B = blue * a + B * (1 - a); A = a + A * (1 - a); };
    put(12, 24, bevel * 0.1 * (1 - Math.abs(lit)));
    put(255, 255, bevel * bevel * (0.34 * to + 0.24 * from));
    put(12, 24, step(1 - 1.2 / half, 1 - 0.1 / half, r) * 0.34);
    put(255, 255, clamp(gauss((r - 1 + 1.1 / half) / (0.6 / half)) * (0.3 + 0.7 * to * to + 0.55 * from * from)));
    return [R, R, B, A];
  };

  class Orb {
    /** @param {HTMLCanvasElement} canvas @param {number} size in CSS pixels
     * @param {{can: () => boolean, show: (px: Uint32Array | null, side: number) => void}} [apart] a window of its own for the bead (sprite.js),
     *   for as long as only its inside moves */
    constructor(canvas, size, apart) {
      this.canvas = canvas;
      this.size = size;
      this.apart = apart;
      this.away = false; this.back = 0;
      this.grain = 1;
      this.ctx = /** @type {CanvasRenderingContext2D} */ (canvas.getContext('2d'));
      this.image = this.ctx.createImageData(1, 1); this.raw = new Uint8ClampedArray(4); // scale() makes them the right size
      this.arrow = document.createElement('canvas'); // the resting cursor, drawn once for each scale
      this.mode = 'idle';
      this.unit = 0; // pixels for one of the cursor's units
      this.liquor = BLUE; // the liquid's colour
      /** @type {number[] | null} */
      this.tint = null; // the glass's own; clear without one
      this.under = false; // the compositor draws the glass under this page
      // How much of each state shows now; they glide, so one shape turns into the next.
      this.talk = 0; this.work = 0; this.dim = 0;
      this.loud = 0; this.goal = 0; this.heard = 0;
      this.nodded = -1e9; this.flash = 0; // when it last showed that it had heard them, and how bright that is now
      this.phase = 0; this.last = 0; this.raf = 0;
      // The dive: when the work began, the drop that leaps, and how high the pool stands and how it slopes across the bead.
      this.from = 0;
      this.drop = { x: 0, y: 0, r: 0, long: 1, cos: 0, sin: -1, from: 0, neck: 0, thin: 0, at: 0, hit: -1, side: 1, n: 0 };
      this.surface = new Float32Array(COLUMNS); this.lean = new Float32Array(COLUMNS);
      this.scale(devicePixelRatio || 1);
    }

    /** @param {number} ratio pixels for each of ours @param {number} [grain] how many of them the screen shows as one */
    scale(ratio, grain = this.grain) {
      const n = Math.round(this.size * Math.max(1, Math.min(3, ratio))), unit = Math.min(LARGEST, Pointer.unit);
      if (this.canvas.width === n && this.grain === grain && this.unit === unit) return;
      this.grain = grain;
      this.unit = unit;
      this.canvas.width = this.canvas.height = n;
      this.canvas.style.width = this.canvas.style.height = `${this.size}px`;
      this.image = this.ctx.createImageData(n, n);
      this.raw = new Uint8ClampedArray(n * n * 4);
      this.dress();
    }

    /** In the colours that hold now. @param {{orb?: string, liquid?: string}} [colours] new ones; the cursor's is Pointer's */
    dress(colours) {
      if (colours) {
        this.liquor = colours.liquid ? Pointer.shades(colours.liquid, 0.5) : BLUE;
        this.tint = colours.orb ? Pointer.shades(colours.orb, 0).body : null;
      }
      const n = this.arrow.width = this.arrow.height = this.canvas.width; // empties it too
      const g = /** @type {CanvasRenderingContext2D} */ (this.arrow.getContext('2d')), k = (n / this.size) * this.unit;
      g.setTransform(k, 0, 0, k, n / 2 - k * MIDDLE[0], n / 2 - k * MIDDLE[1]);
      Pointer.paint(g, Pointer.outline(0), 0);
      this.glass();
      this.paint();
    }

    /** @param {'idle' | 'listening' | 'working' | 'muted' | 'offline'} mode */
    set(mode) { if (mode !== this.mode) { this.mode = mode; this.wake(); } }
    /** @param {boolean} under the compositor draws the glass under this page */
    lens(under) { if (under !== this.under) { this.under = under; this.glass(); this.paint(); } }
    /** Heard, while it works: the liquid lights up once. */
    nod() { this.nodded = performance.now(); this.wake(); }
    level(v) { this.goal = v < 0.02 ? 0 : Math.pow(clamp(v), 0.7); this.heard = performance.now(); }

    wake() {
      if (this.raf) return;
      this.last = performance.now();
      this.raf = requestAnimationFrame((t) => this.tick(t));
    }

    tick(now) {
      this.raf = 0;
      const dt = Math.min(60, now - this.last) / 1000;
      const talk = this.mode === 'listening' ? 1 : 0, work = this.mode === 'working' ? 1 : 0, dim = this.mode === 'muted' || this.mode === 'offline' ? 1 : 0;
      const ease = (v, to, rate) => (calm.matches || Math.abs(to - v) < 0.004 ? to : v + (to - v) * (1 - Math.exp(-dt * rate)));
      if (now - this.heard > 250) this.goal = 0;
      if (work && this.work < 0.5) this.from = this.phase; // a new piece of work begins with the pouring
      this.talk = ease(this.talk, talk, 11);
      this.work = ease(this.work, work, 7);
      this.dim = ease(this.dim, dim, 9);
      this.loud = ease(this.loud, talk ? this.goal : 0, this.goal > this.loud ? 26 : 8);
      const since = (now - this.nodded) / NOD;
      this.flash = since < 1 ? Math.sin(Math.PI * Math.sqrt(Math.max(since, 0))) : 0;
      this.last = now;
      this.phase += dt * (calm.matches ? 0 : 1);
      const moving = this.talk !== talk || this.work !== work || this.dim !== dim || this.loud > 0 || since < 1 || talk || work;
      this.paint();
      if (moving && !(calm.matches && since >= 1 && this.talk === talk && this.work === work)) this.raf = requestAnimationFrame((t) => this.tick(t));
    }

    /** The glass at `r` from the middle, with its own colour under what light does to it. @param {number} r @param {number[]} lit R, G, B, A */
    stained(r, [R, G, B, A]) {
      if (!this.tint) return [R, G, B, A];
      const much = (0.34 + 0.3 * step(0.45, 0.95, r)) * (1 - A); // deeper towards the rim, where there is more of it to look through
      const [tR, tG, tB] = this.tint;
      return [R + tR * much, G + tG * much, B + tB * much, A + much];
    }

    // Everything about a point of the bead (radius 1) that is the same in every frame.
    glass() {
      const n = this.canvas.width, px = 2 / n, half = this.size / 2;
      const [lx, ly] = LIGHT, all = [], where = new Int32Array(n * n).fill(-1);
      const out = this.image.data;
      const bent = (c, j) => {
        // Glass bends what is inside it, most of all near its edge.
        const x = (c + 0.5) * px - 1, y = (j + 0.5) * px - 1, r = Math.hypot(x, y), bend = 1 + 0.2 * r * r * r * r;
        return [x * bend, y * bend];
      };
      for (let j = 0; j < n; j++) for (let c = 0; c < n; c++) {
        const x = (c + 0.5) * px - 1, y = (j + 0.5) * px - 1, r = Math.hypot(x, y), cover = clamp((1 - r) / px / this.grain);
        if (cover <= 0) { out[(j * n + c) * 4 + 3] = 0; continue; }
        const [gx, gy] = bent(c, j), rho = Math.hypot(gx, gy), a = Math.atan2(gy, gx);
        where[j * n + c] = all.length;
        all.push({
          i: (j * n + c) * 4, gx, gy, rho, point: pointer((gx * half) / this.unit, (gy * half) / this.unit) * (this.unit / half), waves: [2, 3, 5].flatMap((k) => [Math.sin(a * k), Math.cos(a * k)]),
          dx: 1 / (bent(c + 1, j)[0] - gx), dy: 1 / (bent(c, j + 1)[1] - gy),
          // Deep inside the liquid, away from any surface, only its height changes its colour.
          light: clamp(0.66 - gy * 0.22), cover, glass: this.stained(r, this.under ? [0, 0, 0, 0] : clear(x, y, r, half, lx, ly)),
        });
      }
      const row = (/** @type {(p: any) => number} */ f) => Float32Array.from(all, f), four = (/** @type {(p: any, k: number) => number} */ f) => [0, 1, 2, 3].map((k) => row((p) => f(p, k)));
      this.still = {
        i: Int32Array.from(all, (p) => p.i), gx: row((p) => p.gx), gy: row((p) => p.gy), rho: row((p) => p.rho), point: row((p) => p.point),
        waves: [0, 1, 2, 3, 4, 5].map((k) => row((p) => p.waves[k])), dx: row((p) => p.dx), dy: row((p) => p.dy), light: row((p) => p.light),
        cover: row((p) => p.cover), glass: four((p, k) => p.glass[k]),
        // The point to the right and the one below; at the rim, where there is no liquid, the point itself.
        right: Int32Array.from(all, (p, k) => { const m = where[p.i / 4 + 1] ?? -1; return m < 0 ? k : m; }),
        below: Int32Array.from(all, (p, k) => { const m = where[p.i / 4 + n] ?? -1; return m < 0 ? k : m; }),
        // For the pool: which part of its surface a point is under, and how far it is from the inside of the glass.
        column: Uint8Array.from(all, (p) => (p.gx + 1.25) * PER), along: row((p) => ((p.gx + 1.25) * PER) % 1), wall: row((p) => p.rho - WALL),
        far: new Float32Array(all.length),
      };
    }

    /** The drop, `t` seconds after the pouring: it swells out of the pool, pinches off, leaps on a parabola and dives back.
     * `hit` is how long ago it touched the surface again, at `at`. */
    leap(t) {
      const o = this.drop;
      o.r = 0; o.hit = -1; o.neck = 0;
      if (t < 0) return o;
      const n = Math.floor(t / CYCLE), now = t - n * CYCLE, side = n % 2 ? -1 : 1;
      const r = 0.165 + 0.03 * chance(n, 1), apex = -0.43 - 0.13 * chance(n, 2);
      const x0 = -side * (0.08 + 0.1 * chance(n, 3)), x1 = side * (0.2 + 0.14 * chance(n, 4));
      const free = POOL - 1.9 * r, deep = POOL + 0.6 * r; // where it leaves the pool, and where it has gone under
      const speed = Math.sqrt(2 * GRAVITY * (free - apex)), up = speed / GRAVITY, flight = up + Math.sqrt((2 * (deep - apex)) / GRAVITY);
      const touch = up + Math.sqrt((2 * (POOL - r - apex)) / GRAVITY), tau = now - SWELL;
      let vx = 0, vy;
      o.at = x1; o.side = side; o.n = n; o.from = x0;
      if (tau < 0) { // out of the pool, ever faster, up to the speed it leaves with
        const u = now / SWELL, under = POOL + r - free, power = (speed * SWELL) / under;
        o.x = x0; o.y = POOL + r - under * Math.pow(u, power); o.r = r * step(0, 0.55, u);
        vy = -speed * Math.pow(u, power - 1);
      } else if (tau < flight) {
        vx = (x1 - x0) / flight; vy = -speed + GRAVITY * tau;
        o.x = x0 + vx * tau; o.y = free - speed * tau + (GRAVITY / 2) * tau * tau; o.r = r;
      } else { // under the surface, slowing, and part of the pool again
        const u = (tau - flight) / SINK;
        vy = GRAVITY * (flight - up) * Math.max(0, 1 - u);
        o.x = x1; o.y = deep + GRAVITY * (flight - up) * SINK * (Math.min(1, u) - Math.min(1, u * u) / 2); o.r = r * Math.max(0, 1 - u);
      }
      const v = Math.hypot(vx, vy);
      // Stretched along its way, and it quivers for a moment after it has torn free.
      o.long = 1 + 0.12 * v + (tau > 0 && tau < flight ? 0.16 * Math.exp(-9 * tau) * Math.sin(30 * tau) : 0);
      o.cos = v ? vx / v : 0; o.sin = v ? vy / v : -1;
      o.hit = tau - touch;
      // What still ties it to the pool: a neck that thins at its waist until it breaks, and is drawn in.
      o.neck = 0.6 * r * step(-0.6 * SWELL, -0.35 * SWELL, tau) * (1 - step(0.06, 0.13, tau));
      o.thin = 1.3 * step(-0.3 * SWELL, 0.07, tau);
      return o;
    }

    /** The pool's surface across the bead: a travelling wave, and what a drop that has just dived in does to it. */
    swell(level, gate) {
      const { surface, lean, drop: { at, hit, side } } = this, t = this.phase, wave = calm.matches ? 0 : 1;
      for (let i = 0; i < COLUMNS; i++) {
        const x = i / PER - 1.25;
        let y = level + wave * (0.028 * Math.sin(x * 5.2 - t * 4.4) + 0.014 * Math.sin(x * 8.7 + t * 3.1));
        if (hit > 0 && hit < 0.65) {
          const off = Math.abs(x - at), ahead = (x - at) * side > 0 ? 1.15 : 0.8; // it splashes more the way it was going
          y += gate * 0.17 * bell(hit, 0, 0.24) * gauss(off / 0.19); // it dips,
          y -= gate * 0.13 * ahead * bell(hit, 0, 0.32) * gauss((off - 0.23 - hit * 0.45) / 0.11); // a crown rises around the dip,
          y -= gate * 0.16 * bell(hit, 0.17, 0.42) * gauss(off / 0.11); // the middle springs back up,
          if (hit > 0.1) { // and two ripples run out to the glass
            const q = off - 0.32 - (hit - 0.1) * 1.6;
            y -= gate * 0.065 * step(0.1, 0.22, hit) * (1 - step(0.4, 0.65, hit)) * Math.cos(q * 13) * gauss(q / 0.3);
          }
        }
        surface[i] = y;
      }
      for (let i = 0; i < COLUMNS; i++) {
        const slope = (surface[Math.min(i + 1, COLUMNS - 1)] - surface[Math.max(i - 1, 0)]) * (PER / 2);
        lean[i] = 1 / Math.sqrt(1 + slope * slope);
      }
    }

    // How far each point is from the liquid's surface, negative inside.
    liquid(still) {
      const { talk, work, loud, phase: t } = this, { rho, point, waves, far } = still, n = far.length;
      const pointed = 1 - step(0, ROUNDED, Math.max(talk, work)), body = mix(0.375, 0.42 + loud * 0.2, talk);
      for (let k = 0; k < n; k++) far[k] = rho[k] - body;
      if (pointed > 0) for (let k = 0; k < n; k++) far[k] += (point[k] - far[k]) * pointed;
      if (talk > 0.01) {
        const high = -talk * (0.03 + loud * 0.115), [s2, c2, s3, c3, s5, c5] = waves;
        const a = high * 0.55 * Math.cos(t * 5.2), b = high * 0.55 * Math.sin(t * 5.2), c = high * 0.6 * Math.cos(t * 3.9), d = -high * 0.6 * Math.sin(t * 3.9);
        const e = high * 0.28 * loud * Math.cos(t * 7.4), f = high * 0.28 * loud * Math.sin(t * 7.4);
        for (let k = 0; k < n; k++) far[k] += s3[k] * a + c3[k] * b + s2[k] * c + c2[k] * d + s5[k] * e + c5[k] * f;
      }
      if (work > 0.002) this.pour(still);
      return far;
    }

    /** The shape so far gathers into a ball and falls into a pool that rises under it; then the drop dives. */
    pour({ gx, gy, column, along, wall, far }) {
      const { work, surface, lean } = this, n = far.length;
      // While the work ends, the drop and its splash are drawn back into the pool before it drains.
      const gate = step(0.4, 1, work), drop = this.leap(this.phase - this.from - POUR);
      this.swell(mix(1.3, POOL, step(0.05, 0.9, work)), gate);
      const round = step(0, 0.35, work), fall = 0.75 * step(0.15, 0.9, work), size = 0.39 * (1 - step(0.55, 0.98, work)), tall = 1 / (1 + 1.2 * work * (1 - work));
      for (let k = 0; k < n; k++) {
        const i = column[k], f = along[k];
        // Straight down to the surface; near it, where the light falls, straight across to it.
        let d = surface[i] + (surface[i + 1] - surface[i]) * f - gy[k];
        const close = 1 - 4 * (d < 0 ? -d : d);
        if (close > 0) d *= 1 - (1 - lean[i] - (lean[i + 1] - lean[i]) * f) * close;
        // Only what is inside the glass, with the corner between surface and glass rounded.
        const side = wall[k], near = 0.12 - Math.abs(d - side);
        d = (d > side ? d : side) + (near > 0 ? (near * near) / 0.48 : 0);
        if (size > 0) {
          const x = gx[k], y = (gy[k] - fall) * tall, ball = Math.sqrt(x * x + y * y) - size;
          d = join(far[k] + (ball - far[k]) * round, d, SEAM);
        }
        far[k] = d;
      }
      const r = drop.r * gate;
      if (r > 0.01) {
        const { x, y, cos, sin } = drop, long = 1 / (r * drop.long), wide = Math.sqrt(drop.long) / r, across = 1 / wide;
        for (let k = 0; k < n; k++) {
          const px = gx[k] - x, py = gy[k] - y;
          if (px > NEAR || px < -NEAR || py > NEAR || py < -NEAR) continue; // too far off even to tint the glass
          const a = (px * cos + py * sin) * long, b = (py * cos - px * sin) * wide;
          far[k] = join(far[k], fade((Math.sqrt(a * a + b * b) - 1) * across, 0.015, 5), 0.13);
        }
      }
      const neck = drop.neck * gate;
      if (neck > 0.01) {
        const { x, y, from, thin } = drop, ex = x - from, ey = y - POOL, long = 1 / (ex * ex + ey * ey);
        const left = Math.min(x, from) - 0.45, right = Math.max(x, from) + 0.45, top = Math.min(y, POOL) - 0.45, bottom = Math.max(y, POOL) + 0.45;
        for (let k = 0; k < n; k++) {
          if (gx[k] < left || gx[k] > right || gy[k] < top || gy[k] > bottom) continue;
          const px = gx[k] - from, py = gy[k] - POOL;
          let h = (px * ex + py * ey) * long;
          h = h < 0 ? 0 : h > 1 ? 1 : h;
          const qx = px - ex * h, qy = py - ey * h;
          far[k] = join(far[k], fade(Math.sqrt(qx * qx + qy * qy) - neck * (1 - thin * 4 * h * (1 - h)), 0.14, 3), 0.07);
        }
      }
      // Two droplets fly off the crown, no two alike.
      const { hit, at, side, n: dive } = drop;
      if (hit > 0.02 && hit < 0.3) for (let i = 0; i < 2; i++) {
        const way = i ? -side : side, much = 0.7 + 0.6 * chance(dive, 5 + i);
        const x = at + way * (0.2 + hit * (i ? 0.8 : 1.5) * much), y = POOL - 0.07 - (i ? 1.7 : 2.6) * much * hit + 8 * hit * hit;
        const small = (i ? 0.05 : 0.07) * gate * (1 - step(0.18, 0.3, hit));
        for (let k = 0; k < n; k++) {
          const px = gx[k] - x, py = gy[k] - y;
          if (px > 0.3 || px < -0.3 || py > 0.3 || py < -0.3) continue;
          const e = fade(Math.sqrt(px * px + py * py) - small, 0.015, 5);
          if (e < far[k]) far[k] = e;
        }
      }
    }

    paint() {
      const still = this.still;
      if (!still || !this.image) return;
      // The resting cursor gives way to liquid of its own shape, which turns blue as it takes the next one.
      const much = Math.max(this.talk, this.work), liquid = step(0, 0.16, much), arrow = (1 - step(0.02, 0.2, much)) * (1 - 0.55 * this.dim);
      const { i: at, gy, dx, dy, light: tone, cover, glass, right, below } = still, far = liquid > 0 ? this.liquid(still) : still.far, n = far.length;
      // For its own window the colours come blue first, and as faint as they are see-through.
      // With reduced motion the loop stops, so nothing would bring a window of its own along when the bead moves.
      const apart = !calm.matches && !arrow && !!this.apart?.can(), red = apart ? 2 : 0, blue = 2 - red;
      const out = apart ? this.raw : this.image.data;
      const [lx, ly, lz] = LIGHT, px = 2 / this.canvas.width, edge = 1 / (px * 1.1 * 1.6), half = this.size / 2;
      // The cursor's rim and the line around it stay with the liquid, so it shows on anything.
      const rim = 1.7 / half, line = rim + 0.9 / half;
      const turned = step(ROUNDED, 0.85, much), now = (/** @type {string} */ side) => Pointer.look[side].map((v, k) => mix(v, this.liquor[side][k], turned));
      const [mR, mG, mB] = now('body'), [lR, lG, lB] = now('lit'), [dR, dG, dB] = now('deep'), [rR, rG, rB] = now('rim'), [eR, eG, eB] = now('line');
      const [sR, sG, sB, sA] = glass, sunken = Math.pow(lz, 9) * 0.55;
      for (let k = 0; k < n; k++) {
        const i = at[k];
        // What is there so far, as faint as it is see-through: the glass, if it is drawn here.
        let R = sR[k], G = sG[k], B = sB[k], A = sA[k];
        const d = far[k];
        if (liquid > 0 && d < line + 0.06) {
          let over = clamp(0.5 - (d - line) * edge) * liquid * 0.36;
          R = eR * over + R * (1 - over); G = eG * over + G * (1 - over); B = eB * over + B * (1 - over); A = over + A * (1 - over);
          over = clamp(0.5 - (d - rim) * edge) * liquid * 0.94;
          R = rR * over + R * (1 - over); G = rG * over + G * (1 - over); B = rB * over + B * (1 - over); A = over + A * (1 - over);
          let wet = 0.5 - d * edge;
          if (wet > 0) {
            wet = (wet > 1 ? 1 : wet) * liquid;
            let r, g, b;
            let light = tone[k], shine = sunken;
            if (d > -0.3) {
              const lit = (far[right[k]] - d) * dx[k] * lx + (far[below[k]] - d) * dy[k] * ly;
              let dry = 1 + d / 0.3;
              if (dry > 1) dry = 1;
              const lift = Math.sqrt(1 - dry * dry), flat = 1 - lift;
              light = 0.5 + 0.75 * lit * flat + 0.16 * lift - gy[k] * 0.22;
              light = light < 0 ? 0 : light > 1 ? 1 : light;
              shine = lit * flat + lz * lift;
              if (shine > 0) {
                if (shine > 1) shine = 1;
                const two = shine * shine, four = two * two;
                shine = four * four * shine * 0.55;
              } else shine = 0;
            }
            if (light < 0.5) { const v = 1 - light * 2; r = mR + (dR - mR) * v; g = mG + (dG - mG) * v; b = mB + (dB - mB) * v; }
            else { const v = light * 2 - 1; r = mR + (lR - mR) * v; g = mG + (lG - mG) * v; b = mB + (lB - mB) * v; }
            shine += (1 - shine) * this.flash * 0.6;
            r += (255 - r) * shine; g += (255 - g) * shine; b += (255 - b) * shine;
            R = r * wet + R * (1 - wet); G = g * wet + G * (1 - wet); B = b * wet + B * (1 - wet); A = wet + A * (1 - wet);
          }
        }
        const c = cover[k];
        // The canvas wants the colours whole, and apart how faint they are.
        const whole = apart ? c : A > 0 ? 1 / A : 0;
        out[i + red] = R * whole; out[i + 1] = G * whole; out[i + blue] = B * whole; out[i + 3] = A * c * 255;
      }
      if (apart) this.apart?.show(new Uint32Array(this.raw.buffer), this.canvas.width);
      else {
        this.ctx.putImageData(this.image, 0, 0);
        if (arrow > 0) {
          this.ctx.globalAlpha = arrow;
          this.ctx.drawImage(this.arrow, 0, 0);
          this.ctx.globalAlpha = 1;
        }
      }
      if (apart === this.away) return;
      this.away = apart;
      this.canvas.style.visibility = apart ? 'hidden' : '';
      clearTimeout(this.back);
      // The page needs a few frames to show it again.
      if (!apart) this.back = setTimeout(() => this.apart?.show(null, 0), 150);
    }
  }
  /** @type {any} */ (window).Orb = Orb;
})();
