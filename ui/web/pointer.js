// What the agent's cursor looks like, in the one place both of those that show it take it from: on the screen (drop.js)
// and resting inside the bead (orb.js). A pointer with softened corners, black unless the user
// wants another colour, and a light rim (a dark one round a light colour), so it shows on anything.
(() => {
  // The pointer's corners from its tip on, clockwise, and how much each is rounded.
  const CORNERS = [[0, 0, 1.6], [18.4, 19.8, 3.2], [11.2, 27.6, 3], [0.4, 27, 3.2]];
  const DOT = 6.4;
  // All of it is drawn in its own units; this many of them, rim and all, are as large as the user's own pointer (Adwaita's is
  // 12 by 20 of the 24 pixels it is named for).
  const UNIT = 0.62 / 24;
  /** The middle of its body: where it would balance. What stands there looks centred, which the middle of its box does not. */
  const MIDDLE = (() => {
    let x = 0, y = 0, all = 0;
    CORNERS.forEach(([ax, ay], i) => {
      const [bx, by] = CORNERS[(i + 1) % 4], part = ax * by - bx * ay;
      x += (ax + bx) * part; y += (ay + by) * part; all += part * 3;
    });
    return [x / all, y / all];
  })();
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
  const BLACK = '#141519';
  const rgb = (/** @type {string} */ hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
  const css = (/** @type {number[]} */ c, a = 1) => `rgba(${c.map(Math.round)},${a})`;
  /** A colour with its lit and its shadowed side, and what sets it apart from anything: a rim, and a line around that.
   * @param {string} hex @param {number} lift how light its lit side is */
  const shades = (hex, lift) => {
    const body = rgb(hex), light = 0.299 * body[0] + 0.587 * body[1] + 0.114 * body[2] > 185, pale = [255, 255, 255], dark = [14, 16, 22];
    return { body, lit: body.map((v) => mix(v, 255, lift)), deep: body.map((v) => v * 0.42), rim: light ? dark : pale, line: light ? pale : dark };
  };
  // Its soft shadow: the same outline a little lower, a few times over, wider and fainter.
  const SHADE = [[9, 0.05], [7, 0.07], [5.6, 0.1]];

  /** The outline: 0 the pointer with its tip at (0, 0), 1 a dot around it. @param {number} t */
  const outline = (t) => {
    const path = new Path2D();
    POINTER.forEach((c, i) => {
      const [a, b, d, e] = c.map((p, j) => [mix(p[0], ROUND[i][j][0], t), mix(p[1], ROUND[i][j][1], t)]);
      if (i) path.lineTo(a[0], a[1]); else path.moveTo(a[0], a[1]);
      path.bezierCurveTo(b[0], b[1], d[0], d[1], e[0], e[1]);
    });
    path.closePath();
    return path;
  };

  /** Draws it, with its shadow. @param {CanvasRenderingContext2D} g @param {Path2D} path @param {number} round */
  const paint = (g, path, round) => {
    g.lineJoin = 'round';
    g.translate(0, 2);
    for (const [width, dark] of SHADE) { g.strokeStyle = `rgba(6,12,40,${dark})`; g.lineWidth = width; g.stroke(path); }
    g.translate(0, -2);
    const { lit, body, deep, rim, line } = Pointer.look;
    g.strokeStyle = css(line, 0.42); g.lineWidth = 5.6; g.stroke(path);
    g.fillStyle = g.strokeStyle = css(rim); g.lineWidth = 4; g.stroke(path); g.fill(path);
    const smoke = g.createLinearGradient(-DOT * round, -DOT * round, mix(11, 1.3, round), mix(27.6, DOT, round));
    smoke.addColorStop(0, css(lit)); smoke.addColorStop(0.55, css(body)); smoke.addColorStop(1, css(deep));
    g.fillStyle = smoke; g.fill(path);
  };

  const Pointer = {
    MIDDLE, outline, paint, shades, css,
    look: shades(BLACK, 0.14),
    /** @param {string} [hex] none for its own black */
    dye(hex) { Pointer.look = shades(hex || BLACK, 0.14); },
    /** The colour of its streak: its own, but neither so dark nor so light that it would be lost on a window like it. */
    streak() {
      const { body } = Pointer.look, light = 0.299 * body[0] + 0.587 * body[1] + 0.114 * body[2];
      const grey = light < 80 ? 1 - light / 80 : light > 185 ? 0.6 * ((light - 185) / 70) : 0;
      return body.map((v, i) => Math.round(mix(v, [165, 171, 186][i], grey)));
    },
    /** Pixels of the page for one of its units. */
    unit: 24 * UNIT,
    /** As large as the user's own pointer. @param {number} px as GNOME counts it: 24 unless they chose another */
    like(px) { Pointer.unit = Math.max(16, Math.min(96, px)) * UNIT; },
  };
  /** @type {any} */ (window).Pointer = Pointer;
})();
