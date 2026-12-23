// The bead: a glass ball with liquid in it. At rest the liquid has the shape of the agent's own cursor; it rounds off and
// ripples with the voice while the user talks, and while there is work it pours into a pool that a drop keeps leaping out
// of and diving back into. Lit pixel by pixel on a small canvas (about 4,000 points), so it looks like glass on any
// machine, with or without a GPU, and costs nothing at rest.
// The glass never changes, so all of it is worked out once; a frame is only the liquid, with nothing slower than a square root
// per point: the pages share one thread, and what the bead takes, the cursor and the answers have to wait for.
(() => {
  const clamp = (v, a = 0, b = 1) => (v < a ? a : v > b ? b : v);
  const mix = (a, b, t) => a + (b - a) * t;
  const step = (a, b, v) => { const t = clamp((v - a) / (b - a)); return t * t * (3 - 2 * t); };
  // The liquid from its shadowed side to its lit side, and the glass around it.
  const LOOK = {
    light: { deep: [10, 26, 150], body: [34, 78, 255], lit: [128, 190, 255], glass: [247, 249, 252], low: [214, 221, 232], edge: [120, 130, 150], alpha: 0.94 },
    dark: { deep: [16, 36, 176], body: [52, 100, 255], lit: [150, 206, 255], glass: [52, 56, 66], low: [20, 22, 28], edge: [196, 206, 226], alpha: 0.95 },
  };
  // The cursor's outline (drop.js), drawn in by as much as its corners are rounded.
  const EDGE = [[-0.3, -0.5], [0.34, 0.2], [0.11, 0.45], [-0.28, 0.43]], SOFT = 0.085;
  const pointer = (x, y) => {
    let near = Infinity, inside = true;
    for (let i = 0; i < 4; i++) {
      const [ax, ay] = EDGE[i], [bx, by] = EDGE[(i + 1) % 4], ex = bx - ax, ey = by - ay, px = x - ax, py = y - ay;
      const t = clamp((px * ex + py * ey) / (ex * ex + ey * ey));
      near = Math.min(near, Math.hypot(px - ex * t, py - ey * t));
      if (ex * py - ey * px < 0) inside = false;
    }
    return (inside ? -near : near) - SOFT;
  };
  const calm = matchMedia('(prefers-reduced-motion: reduce)');
  const LIGHT = [-0.42, -0.68, 0.6]; // from the upper left
  // How much light still gets through the glass at a distance of i / 256 from the liquid.
  const FADE = Float32Array.from({ length: 257 }, (_, i) => Math.exp((-i / 256) * 5.2) * 0.34);
  const SEAM = 0.2; // two liquids meeting: the seam between them rounds off over this distance
  // The pool and the dive, in radii of the bead and in seconds; y grows downwards.
  const POOL = 0.18, WALL = 1.0; // its surface, and the inside of the glass (as bent)
  const POUR = 0.3, CYCLE = 1.65, SWELL = 0.34, SINK = 0.1, GRAVITY = 10; // before the first dive; one of them
  const COLUMNS = 64, PER = (COLUMNS - 1) / 2.5; // the surface is worked out this often across the bead, from x = -1.25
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
      this.mode = 'idle';
      this.dark = false;
      // How much of each state shows now; they glide, so one shape turns into the next.
      this.talk = 0; this.work = 0; this.dim = 0;
      this.loud = 0; this.goal = 0; this.heard = 0;
      this.phase = 0; this.last = 0; this.raf = 0;
      // The dive: when the work began, the drop that leaps, and how high the pool stands and how it slopes across the bead.
      this.from = 0;
      this.drop = { x: 0, y: 0, r: 0, long: 1, cos: 0, sin: -1, from: 0, neck: 0, thin: 0, at: 0, hit: -1, side: 1, n: 0 };
      this.surface = new Float32Array(COLUMNS); this.lean = new Float32Array(COLUMNS);
      this.scale(devicePixelRatio || 1);
    }

    /** @param {number} ratio pixels for each of ours @param {number} [grain] how many of them the screen shows as one */
    scale(ratio, grain = this.grain) {
      const n = Math.round(this.size * Math.max(1, Math.min(3, ratio)));
      if (this.canvas.width === n && this.grain === grain) return;
      this.grain = grain;
      this.canvas.width = this.canvas.height = n;
      this.canvas.style.width = this.canvas.style.height = `${this.size}px`;
      this.image = this.ctx.createImageData(n, n);
      this.raw = new Uint8ClampedArray(n * n * 4);
      this.glass();
      this.paint();
    }

    /** @param {'idle' | 'listening' | 'working' | 'muted' | 'offline'} mode */
    set(mode) { if (mode !== this.mode) { this.mode = mode; this.wake(); } }
    theme(dark) { if (dark !== this.dark) { this.dark = dark; this.glass(); this.paint(); } }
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
      this.last = now;
      this.phase += dt * (calm.matches ? 0 : 1);
      const moving = this.talk !== talk || this.work !== work || this.dim !== dim || this.loud > 0 || talk || work;
      this.paint();
      if (moving && !(calm.matches && this.talk === talk && this.work === work)) this.raf = requestAnimationFrame((t) => this.tick(t));
    }

    // Everything about a point of the bead (radius 1) that is the same in every frame.
    glass() {
      const n = this.canvas.width, px = 2 / n, look = this.dark ? LOOK.dark : LOOK.light, out = this.image.data;
      const [lx, ly] = LIGHT, all = [], where = new Int32Array(n * n).fill(-1);
      const bent = (c, j) => {
        // Glass bends what is behind it, most of all near its edge.
        const x = (c + 0.5) * px - 1, y = (j + 0.5) * px - 1, r = Math.hypot(x, y), bend = 1 + 0.2 * r * r * r * r;
        return [x * bend, y * bend];
      };
      for (let j = 0; j < n; j++) for (let c = 0; c < n; c++) {
        const x = (c + 0.5) * px - 1, y = (j + 0.5) * px - 1, r = Math.hypot(x, y), cover = clamp((1 - r) / px / this.grain);
        if (cover <= 0) { out[(j * n + c) * 4 + 3] = 0; continue; }
        const [gx, gy] = bent(c, j), rho = Math.hypot(gx, gy), z = Math.sqrt(Math.max(0, 1 - r * r)), down = (y + 1) / 2, a = Math.atan2(gy, gx);
        // The glass itself: a bright inner rim, a soft window of light above, a fine dark edge so it reads on white.
        const rim = step(0.8, 0.95, r) * (1 - step(0.95, 1, r)), facing = clamp(0.5 - (x * lx + y * ly) * -0.72);
        const pane = step(0.62, 0.0, Math.hypot(x * 0.82 + 0.2, (y + 0.6) * 1.75)) * 0.62;
        const white = clamp(rim * (0.25 + 0.75 * facing) * 0.9 + pane * (this.dark ? 0.5 : 0.85) + Math.pow(clamp(x * 0.42 + y * 0.68 + z * 0.1), 7) * 0.5);
        const line = step(0.93, 1, r) * (this.dark ? 0.5 : 0.42);
        where[j * n + c] = all.length;
        // Deep inside the liquid, away from any surface, a point is the same in every frame too: its colour there (see paint).
        const light = clamp(0.66 - gy * 0.22), shine = Math.pow(LIGHT[2], 9) * 0.55;
        const sunk = look.body.map((v, k) => mix(light < 0.5 ? mix(v, look.deep[k], 1 - light * 2) : mix(v, look.lit[k], light * 2 - 1), 255, shine));
        all.push({
          sunk, i: (j * n + c) * 4, gx, gy, rho, point: pointer(gx, gy), waves: [2, 3, 5].flatMap((k) => [Math.sin(a * k), Math.cos(a * k)]),
          dx: 1 / (bent(c + 1, j)[0] - gx), dy: 1 / (bent(c, j + 1)[1] - gy),
          // Light that has come through the liquid gathers at the bottom.
          low: step(0.5, 1, down) * step(0.55, 0.96, r) * 0.2,
          base: look.glass.map((v, k) => mix(v, look.low[k], down * 0.85)),
          // What lies over the liquid only dims it and adds to it.
          keep: (1 - white) * (1 - line), over: look.edge.map((v) => 255 * white * (1 - line) + v * line), alpha: Math.round(255 * cover * look.alpha),
        });
      }
      const row = (/** @type {(p: any) => number} */ f) => Float32Array.from(all, f), three = (/** @type {(p: any, k: number) => number} */ f) => [0, 1, 2].map((k) => row((p) => f(p, k)));
      this.still = {
        i: Int32Array.from(all, (p) => p.i), gx: row((p) => p.gx), gy: row((p) => p.gy), rho: row((p) => p.rho), point: row((p) => p.point),
        waves: [0, 1, 2, 3, 4, 5].map((k) => row((p) => p.waves[k])), dx: row((p) => p.dx), dy: row((p) => p.dy), low: row((p) => p.low), dim: row((p) => p.alpha / 255),
        base: three((p, k) => p.base[k]), over: three((p, k) => p.over[k]), keep: row((p) => p.keep), alpha: row((p) => p.alpha),
        // The point to the right and the one below; at the rim, where there is no liquid, the point itself.
        right: Int32Array.from(all, (p, k) => { const m = where[p.i / 4 + 1] ?? -1; return m < 0 ? k : m; }),
        below: Int32Array.from(all, (p, k) => { const m = where[p.i / 4 + n] ?? -1; return m < 0 ? k : m; }),
        sunk: Float32Array.from(all.flatMap((p) => p.sunk)),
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
      const pointed = 1 - Math.max(talk, work), body = mix(0.375, 0.42 + loud * 0.2, talk);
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
      const { i: at, gy, dx, dy, low, base, over, keep, alpha, dim, right, below, sunk } = still, far = this.liquid(still), n = far.length;
      // For its own window the colours come blue first, and as faint as they are see-through.
      // With reduced motion the loop stops, so nothing would bring a window of its own along when the bead moves.
      const apart = !calm.matches && !!this.apart?.can(), red = apart ? 2 : 0, blue = 2 - red;
      const out = apart ? this.raw : this.image.data, look = this.dark ? LOOK.dark : LOOK.light, grey = this.dim, clear = 1 - grey;
      const [lx, ly, lz] = LIGHT, edge = 1 / ((2 / this.canvas.width) * 1.1 * 1.6);
      const [bR, bG, bB] = base, [oR, oG, oB] = over, [lR, lG, lB] = look.lit, [mR, mG, mB] = look.body, [dR, dG, dB] = look.deep;
      for (let k = 0; k < n; k++) {
        const d = far[k], i = at[k];
        let wet = 0.5 - d * edge, R = 0, G = 0, B = 0;
        // The glass shows where the liquid doesn't cover it whole, coloured by the light that has come through the liquid.
        if (wet < 1) {
          const glow = ((d <= 0 ? FADE[0] : d >= 1 ? FADE[256] : FADE[(d * 256) | 0]) + low[k]) * clear;
          R = bR[k] + (lR - bR[k]) * glow; G = bG[k] + (lG - bG[k]) * glow; B = bB[k] + (lB - bB[k]) * glow;
        }
        if (wet > 0) {
          if (wet > 1) wet = 1;
          let r, g, b;
          if (d <= -0.3) { r = sunk[3 * k]; g = sunk[3 * k + 1]; b = sunk[3 * k + 2]; } else {
            const lit = (far[right[k]] - d) * dx[k] * lx + (far[below[k]] - d) * dy[k] * ly;
            let dry = 1 + d / 0.3;
            if (dry > 1) dry = 1;
            const lift = Math.sqrt(1 - dry * dry), flat = 1 - lift;
            let light = 0.5 + 0.75 * lit * flat + 0.16 * lift - gy[k] * 0.22;
            light = light < 0 ? 0 : light > 1 ? 1 : light;
            if (light < 0.5) { const v = 1 - light * 2; r = mR + (dR - mR) * v; g = mG + (dG - mG) * v; b = mB + (dB - mB) * v; }
            else { const v = light * 2 - 1; r = mR + (lR - mR) * v; g = mG + (lG - mG) * v; b = mB + (lB - mB) * v; }
            let shine = lit * flat + lz * lift;
            if (shine > 0) {
              if (shine > 1) shine = 1;
              const two = shine * shine, four = two * two;
              shine = four * four * shine * 0.55;
              r += (255 - r) * shine; g += (255 - g) * shine; b += (255 - b) * shine;
            }
          }
          if (grey) { const v = 0.3 * r + 0.59 * g + 0.11 * b; r += (v - r) * grey; g += (v - g) * grey; b += (v - b) * grey; }
          R += (r - R) * wet; G += (g - G) * wet; B += (b - B) * wet;
        }
        const f = apart ? dim[k] : 1;
        out[i + red] = (R * keep[k] + oR[k]) * f; out[i + 1] = (G * keep[k] + oG[k]) * f; out[i + blue] = (B * keep[k] + oB[k]) * f; out[i + 3] = alpha[k];
      }
      if (apart) this.apart?.show(new Uint32Array(this.raw.buffer), this.canvas.width);
      else this.ctx.putImageData(this.image, 0, 0);
      if (apart === this.away) return;
      this.away = apart;
      this.canvas.style.visibility = apart ? 'hidden' : '';
      clearTimeout(this.back);
      // The page needs a few frames to show it again.
      if (!apart) this.back = setTimeout(() => this.apart?.show(null, 0), 150);
    }
  }
  Orb.LOOK = LOOK;
  /** @type {any} */ (window).Orb = Orb;
})();
