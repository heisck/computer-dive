// The bead: a glass ball with liquid in it. At rest the liquid has the shape of the agent's own cursor; it rounds off and
// ripples with the voice while the user talks, and splits and swirls while there is work. Lit pixel by pixel on a small
// canvas (about 4,000 points), so it looks like glass on any machine, with or without a GPU, and costs nothing at rest.
// The glass never changes, so all of it is worked out once; a frame is only the liquid, with nothing slower than a square root
// per point: the pages share one thread, and what the bead takes, the cursor and the answers have to wait for.
(() => {
  const TAU = Math.PI * 2;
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

  class Orb {
    /** @param {HTMLCanvasElement} canvas @param {number} size in CSS pixels
     * @param {{can: () => boolean, show: (px: Uint32Array | null, side: number) => void}} [apart] a window of its own for the bead (sprite.js),
     *   for as long as only its inside moves */
    constructor(canvas, size, apart) {
      this.canvas = canvas;
      this.size = size;
      this.apart = apart;
      this.away = false; this.back = 0;
      this.ctx = /** @type {CanvasRenderingContext2D} */ (canvas.getContext('2d'));
      this.mode = 'idle';
      this.dark = false;
      // How much of each state shows now; they glide, so one shape turns into the next.
      this.talk = 0; this.work = 0; this.dim = 0;
      this.loud = 0; this.goal = 0; this.heard = 0;
      this.phase = 0; this.last = 0; this.raf = 0;
      this.scale(devicePixelRatio || 1);
    }

    /** @param {number} ratio pixels for each of ours @param {number} [grain] how many of them the screen shows as one */
    scale(ratio, grain = this.grain ?? 1) {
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
      this.talk = ease(this.talk, talk, 11);
      this.work = ease(this.work, work, 8);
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
        all.push({
          i: (j * n + c) * 4, gx, gy, rho, point: pointer(gx, gy), waves: [2, 3, 5].flatMap((k) => [Math.sin(a * k), Math.cos(a * k)]),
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
        far: new Float32Array(all.length),
      };
    }

    // How far each point is from the liquid's surface, negative inside.
    liquid() {
      const { talk, work, loud, phase: t } = this, { gx, gy, rho, point, waves, far } = this.still, n = far.length;
      const pointed = 1 - Math.max(talk, work), body = mix(0.375, 0.42 + loud * 0.2, talk) * (1 - 0.1 * work);
      for (let k = 0; k < n; k++) far[k] = rho[k] - body;
      if (pointed > 0) for (let k = 0; k < n; k++) far[k] += (point[k] - far[k]) * pointed;
      if (talk > 0.01) {
        const high = -talk * (0.03 + loud * 0.115), [s2, c2, s3, c3, s5, c5] = waves;
        const a = high * 0.55 * Math.cos(t * 5.2), b = high * 0.55 * Math.sin(t * 5.2), c = high * 0.6 * Math.cos(t * 3.9), d = -high * 0.6 * Math.sin(t * 3.9);
        const e = high * 0.28 * loud * Math.cos(t * 7.4), f = high * 0.28 * loud * Math.sin(t * 7.4);
        for (let k = 0; k < n; k++) far[k] += s3[k] * a + c3[k] * b + s2[k] * c + c2[k] * d + s5[k] * e + c5[k] * f;
      }
      if (work > 0.01) {
        for (let k = 0; k < n; k++) far[k] += work * 0.24; // the middle gives its liquid to the droplets
        for (let i = 0; i < 3; i++) {
          const p = t * 3.3 + i * (TAU / 3), reach = (0.4 + 0.09 * Math.sin(t * 2.1 + i * 2)) * work;
          const ox = Math.cos(p) * reach, oy = Math.sin(p) * reach * 0.92, r = (0.215 + 0.055 * Math.sin(t * 2.6 + i * 2.1)) * step(0, 0.7, work);
          for (let k = 0; k < n; k++) {
            const x = gx[k] - ox, y = gy[k] - oy, e = Math.sqrt(x * x + y * y) - r, d = far[k];
            const m = 0.5 + (0.5 * (e - d)) / SEAM;
            far[k] = m <= 0 ? e : m >= 1 ? d : e + (d - e) * m - SEAM * m * (1 - m);
          }
        }
      }
      return far;
    }

    paint() {
      if (!this.still) return;
      const { i: at, gy, dx, dy, low, base, over, keep, alpha, dim, right, below } = this.still, far = this.liquid(), n = far.length;
      // For its own window the colours come blue first, and as faint as they are see-through.
      const apart = !!this.apart?.can(), red = apart ? 2 : 0, blue = 2 - red;
      const out = apart ? this.raw : this.image.data, look = this.dark ? LOOK.dark : LOOK.light, grey = this.dim, clear = 1 - grey;
      const [lx, ly, lz] = LIGHT, edge = 1 / ((2 / this.canvas.width) * 1.1 * 1.6);
      const [bR, bG, bB] = base, [oR, oG, oB] = over, [lR, lG, lB] = look.lit, [mR, mG, mB] = look.body, [dR, dG, dB] = look.deep;
      for (let k = 0; k < n; k++) {
        const d = far[k], i = at[k];
        // Light through the liquid colours the glass around and below it.
        const glow = ((d <= 0 ? FADE[0] : d >= 1 ? FADE[256] : FADE[(d * 256) | 0]) + low[k]) * clear;
        let R = bR[k] + (lR - bR[k]) * glow, G = bG[k] + (lG - bG[k]) * glow, B = bB[k] + (lB - bB[k]) * glow;
        let wet = 0.5 - d * edge;
        if (wet > 0) {
          if (wet > 1) wet = 1;
          const lit = (far[right[k]] - d) * dx[k] * lx + (far[below[k]] - d) * dy[k] * ly;
          let dry = 1 + d / 0.3;
          dry = dry < 0 ? 0 : dry > 1 ? 1 : dry;
          const lift = Math.sqrt(1 - dry * dry), flat = 1 - lift;
          let light = 0.5 + 0.75 * lit * flat + 0.16 * lift - gy[k] * 0.22;
          light = light < 0 ? 0 : light > 1 ? 1 : light;
          let r, g, b;
          if (light < 0.5) { const v = 1 - light * 2; r = mR + (dR - mR) * v; g = mG + (dG - mG) * v; b = mB + (dB - mB) * v; }
          else { const v = light * 2 - 1; r = mR + (lR - mR) * v; g = mG + (lG - mG) * v; b = mB + (lB - mB) * v; }
          let shine = lit * flat + lz * lift;
          if (shine > 0) {
            if (shine > 1) shine = 1;
            const two = shine * shine, four = two * two;
            shine = four * four * shine * 0.55;
            r += (255 - r) * shine; g += (255 - g) * shine; b += (255 - b) * shine;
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
