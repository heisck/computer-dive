// The bead: a glass ball with liquid in it. At rest the liquid has the shape of the agent's own cursor; it rounds off and
// ripples with the voice while the user talks, and splits and swirls while there is work. Lit pixel by pixel on a small
// canvas (about 4,000 points), so it looks like glass on any machine, with or without a GPU, and costs nothing at rest.
(() => {
  const TAU = Math.PI * 2;
  const clamp = (v, a = 0, b = 1) => (v < a ? a : v > b ? b : v);
  const mix = (a, b, t) => a + (b - a) * t;
  const step = (a, b, v) => { const t = clamp((v - a) / (b - a)); return t * t * (3 - 2 * t); };
  // Two liquids meeting: the seam between them rounds off over a distance of k.
  const blend = (d, e, k) => { const m = clamp(0.5 + (0.5 * (e - d)) / k); return mix(e, d, m) - k * m * (1 - m); };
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

  class Orb {
    /** @param {HTMLCanvasElement} canvas @param {number} size in CSS pixels */
    constructor(canvas, size) {
      this.canvas = canvas;
      this.size = size;
      this.ctx = /** @type {CanvasRenderingContext2D} */ (canvas.getContext('2d'));
      this.mode = 'idle';
      this.dark = false;
      // How much of each state shows now; they glide, so one shape turns into the next.
      this.talk = 0; this.work = 0; this.dim = 0;
      this.loud = 0; this.goal = 0; this.heard = 0;
      this.phase = 0; this.last = 0; this.raf = 0; this.even = false;
      this.scale(devicePixelRatio || 1);
    }

    scale(ratio) {
      const n = Math.round(this.size * Math.max(1, Math.min(3, ratio)));
      if (this.canvas.width === n) return;
      this.canvas.width = this.canvas.height = n;
      this.canvas.style.width = this.canvas.style.height = `${this.size}px`;
      this.image = this.ctx.createImageData(n, n);
      this.paint();
    }

    /** @param {'idle' | 'listening' | 'working' | 'muted' | 'offline'} mode */
    set(mode) { if (mode !== this.mode) { this.mode = mode; this.wake(); } }
    theme(dark) { if (dark !== this.dark) { this.dark = dark; this.paint(); } }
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
      // The droplets drift slowly, so half the frames look the same and leave the processor to the work itself.
      this.even = this.work === 1 && !this.even;
      if (!this.even) this.paint();
      if (moving && !(calm.matches && this.talk === talk && this.work === work)) this.raf = requestAnimationFrame((t) => this.tick(t));
    }

    // Distance to the liquid's surface at (x, y), negative inside. The bead has radius 1.
    shape() {
      const { talk, work, loud, phase: t } = this;
      const round = Math.max(talk, work), point = 1 - round;
      const body = mix(0.375, 0.42 + loud * 0.2, talk) * (1 - 0.1 * work);
      const orbits = [0, 1, 2].map((i) => {
        const p = t * 3.3 + i * (TAU / 3), reach = (0.4 + 0.09 * Math.sin(t * 2.1 + i * 2)) * work;
        return [Math.cos(p) * reach, Math.sin(p) * reach * 0.92, (0.215 + 0.055 * Math.sin(t * 2.6 + i * 2.1)) * step(0, 0.7, work)];
      });
      return (x, y) => {
        let d = Math.hypot(x, y) - body;
        if (point > 0) d = mix(d, pointer(x, y), point);
        if (talk > 0.01) {
          const angle = Math.atan2(y, x), far = 0.03 + loud * 0.115;
          d += -talk * far * (Math.sin(angle * 3 + t * 5.2) * 0.55 + Math.sin(angle * 2 - t * 3.9) * 0.6 + Math.sin(angle * 5 + t * 7.4) * 0.28 * loud);
        }
        if (work > 0.01) {
          d += work * 0.24; // the middle gives its liquid to the droplets
          for (const [ox, oy, r] of orbits) {
            d = blend(d, Math.hypot(x - ox, y - oy) - r, 0.2);
          }
        }
        return d;
      };
    }

    paint() {
      if (!this.image) return;
      const n = this.canvas.width, out = this.image.data, look = this.dark ? LOOK.dark : LOOK.light;
      const at = this.shape(), px = 2 / n, soft = px * 1.1, grey = this.dim;
      const lx = -0.42, ly = -0.68, lz = 0.6; // light from the upper left
      for (let j = 0, i = 0; j < n; j++) for (let c = 0; c < n; c++, i += 4) {
        const x = (c + 0.5) * px - 1, y = (j + 0.5) * px - 1, r = Math.hypot(x, y);
        const cover = clamp((1 - r) / px + 0.0);
        if (cover <= 0) { out[i + 3] = 0; continue; }
        const z = Math.sqrt(Math.max(0, 1 - r * r));
        // Glass bends what is behind it, most of all near its edge.
        const bend = 1 + 0.2 * r * r * r * r, gx = x * bend, gy = y * bend;
        const d = at(gx, gy), wet = clamp(0.5 - d / soft / 1.6);
        const down = (y + 1) / 2;
        let R = mix(look.glass[0], look.low[0], down * 0.85), G = mix(look.glass[1], look.low[1], down * 0.85), B = mix(look.glass[2], look.low[2], down * 0.85);
        // Light through the liquid colours the glass around and below it.
        const glow = Math.exp(-Math.max(0, d) * 5.2) * 0.34 * (1 - grey) + step(0.5, 1, down) * step(0.55, 0.96, r) * 0.2 * (1 - grey);
        R = mix(R, look.lit[0], glow); G = mix(G, look.lit[1], glow); B = mix(B, look.lit[2], glow);
        if (wet > 0) {
          const e = 0.02, nx = (at(gx + e, gy) - d) / e, ny = (at(gx, gy + e) - d) / e;
          const depth = clamp(-d / 0.3), lift = Math.sqrt(1 - (1 - depth) * (1 - depth));
          const flat = 1 - lift, light = clamp(0.5 + 0.5 * (nx * lx + ny * ly) * flat * 1.5 + 0.16 * lift - gy * 0.22);
          const low = clamp(1 - light * 2), high = clamp(light * 2 - 1);
          let r2 = mix(mix(look.body[0], look.deep[0], low), look.lit[0], high), g2 = mix(mix(look.body[1], look.deep[1], low), look.lit[1], high), b2 = mix(mix(look.body[2], look.deep[2], low), look.lit[2], high);
          const shine = Math.pow(clamp((nx * lx + ny * ly) * flat + lz * lift), 9) * 0.55;
          r2 = mix(r2, 255, shine); g2 = mix(g2, 255, shine); b2 = mix(b2, 255, shine);
          if (grey) { const g = 0.3 * r2 + 0.59 * g2 + 0.11 * b2; r2 = mix(r2, g, grey); g2 = mix(g2, g, grey); b2 = mix(b2, g, grey); }
          R = mix(R, r2, wet); G = mix(G, g2, wet); B = mix(B, b2, wet);
        }
        // The glass itself: a bright inner rim, a soft window of light above, a fine dark edge so it reads on white.
        const rim = step(0.8, 0.95, r) * (1 - step(0.95, 1, r)), facing = clamp(0.5 - (x * lx + y * ly) * -0.72);
        const pane = step(0.62, 0.0, Math.hypot(x * 0.82 + 0.2, (y + 0.6) * 1.75)) * 0.62;
        const white = clamp(rim * (0.25 + 0.75 * facing) * 0.9 + pane * (this.dark ? 0.5 : 0.85) + Math.pow(clamp(x * 0.42 + y * 0.68 + z * 0.1), 7) * 0.5);
        R = mix(R, 255, white); G = mix(G, 255, white); B = mix(B, 255, white);
        const line = step(0.93, 1, r) * (this.dark ? 0.5 : 0.42);
        R = mix(R, look.edge[0], line); G = mix(G, look.edge[1], line); B = mix(B, look.edge[2], line);
        out[i] = R; out[i + 1] = G; out[i + 2] = B; out[i + 3] = 255 * cover * look.alpha;
      }
      this.ctx.putImageData(this.image, 0, 0);
    }
  }
  Orb.LOOK = LOOK;
  /** @type {any} */ (window).Orb = Orb;
})();
