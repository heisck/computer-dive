// The agent's cursor in motion (its look is pointer.js). It comes out of the bead to work, touches what it presses like a
// drop touching water, rounds into a dot to write, and goes home. Fast, it leaves a faint streak along its way, which the host
// draws (Streak in ui/host/dive_ui.py): as finished pixels it would be far too much to send. All places are desktop coordinates; it is shown by sprite.js.
(() => {
  const { Courier, glide } = window.Motion;
  const Sprite = /** @type {any} */ (window).Sprite;
  const Pointer = /** @type {any} */ (window).Pointer;
  const { outline, MIDDLE } = Pointer;
  const LEAN = Math.atan2(7.5, 18.6); // from straight down to the way its body lies

  const RING = 68;
  const calm = matchMedia('(prefers-reduced-motion: reduce)');
  // The streak: how long it takes to fade (ms), how often the way is looked at (ms), the speeds at which it begins and is at its
  // strongest, in pixels in the time of the flight, so that it goes by how far it flies however quickly; and how much of it shows then.
  const FADES = 260, EVERY = 8, SLOW = 260, FAST = 1370, MOST = 0.55;
  const SOFT = 14; // its newest end is fainter for so many ms: the screen may show the cursor a frame ahead of it
  const side = () => 2 * Math.ceil(30 * Pointer.unit); // how large the cursor's sprite is, with room for it to turn and stretch
  const RIPPLES = [{ after: 0, lasts: 420, r: 21, wide: 2 }, { after: 70, lasts: 510, r: 30, wide: 1.25 }];

  class Drop {
    /** @param {HTMLElement} el @param {HTMLElement} ripple @param {(stop: any) => void} arrived */
    constructor(el, ripple, arrived) {
      this.el = el;
      this.sprite = new Sprite('cursor', el, side(), side());
      this.ripple = new Sprite('ring', ripple, RING, RING);
      this.act = '';        // what it is doing where it is: scroll
      this.touched = 0; this.at = [0, 0]; // when the click was whose rings still spread, and where
      this.out = false;     // out of the bead
      this.size = 0; this.sizeTo = 0;
      this.home = [innerWidth / 2, 70];
      this.raf = 0;
      this.path = outline(0); this.drawn = 0;
      this.streaked = false; // there is a streak on the screen
      /** Where the middle of its body was, when, and how strong the streak is there. @type {number[][]} */
      this.way = [];
      this.room = [0, 0, 0, 0]; // the part of the desktop the streak is in until it has faded: left, top, right, bottom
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
      this.way.length = 0;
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
      this.sprite.width = this.sprite.height = side();
      this.sprite.scale(density); this.ripple.scale(density);
      this.again();
    }
    /** Its look has changed: standing still, nothing else would draw it anew. */
    again() { if (this.out && !this.raf) this.draw(); }

    wake() {
      if (this.raf) return;
      this.courier.last = this.last = performance.now();
      this.draw(); // no frame is lost before the first one
      if (this.moves) this.raf = requestAnimationFrame((t) => this.tick(t));
    }
    get moves() { return this.touched > 0 || this.streaked || (this.out && (!this.courier.settled || this.size !== this.sizeTo)); }
    tick(now) {
      // `raf` stays set until the next frame is asked for: a click that lands in here would start a second loop with `wake`,
      // one more for every click, each sending the host every picture again.
      this.frames?.push(now);
      const dt = Math.min(50, Math.max(0, now - this.last)) / 1000;
      this.last = now;
      const still = this.courier.settled && this.size === this.sizeTo; // only its streak or its rings go on
      // The way between two frames too, so that the streak bends where the cursor did.
      if (!calm.matches) for (let t = now - dt * 1000 + EVERY; t < now; t += EVERY) { this.courier.step(t); this.mark(t); }
      this.courier.step(now);
      this.mark(now);
      this.streak(now);
      this.size = glide(this.size, this.sizeTo, dt, this.sizeTo ? 18 : 26);
      this.spread(now);
      if (!this.sizeTo && this.size < 0.05) {
        if (this.out) this.sprite.hide();
        this.out = false; this.size = 0; this.el.hidden = true;
      } else if (!still) this.draw();
      this.raf = this.moves ? requestAnimationFrame((t) => this.tick(t)) : 0;
    }

    /** Notes where it is, if it is fast enough to leave a streak there. */
    mark(now) {
      const { x, y, flight, round } = this.courier, much = calm.matches ? 0 : Math.min(1, Math.max(0, (Math.hypot(flight.vx, flight.vy) * (flight.seg?.T ?? 0) - SLOW) / (FAST - SLOW))) * (1 - round);
      if (!much && !this.way.at(-1)?.[3]) return;
      const [a, b] = this.middle(1, 1), s = flight.seg, room = 60; // for its arc, and how wide it is
      const box = [Math.min(x, s?.x1 ?? x) - room, Math.min(y, s?.y1 ?? y) - room, Math.max(x, s?.x1 ?? x) + room, Math.max(y, s?.y1 ?? y) + room];
      this.room = this.way.length ? box.map((v, i) => (i < 2 ? Math.min : Math.max)(v, this.room[i])) : box;
      this.way.push([x + a, y + b, now, much]);
    }
    /** The streak as it is now: along the way it took, thinner and fainter the longer ago. */
    streak(now) {
      while (this.way.length && now - this.way[0][2] > FADES) this.way.shift();
      if (!this.way.length && !this.streaked) return;
      this.streaked = this.way.length > 0;
      const [left, top, right, bottom] = this.room.map(Math.round), short = (v) => Math.round(v * 100) / 100;
      window.dive.host(this.streaked ? { t: 'streak', at: [left, top, right - left, bottom - top], color: Pointer.streak(), way: this.way.map(([x, y, t, much]) => {
        const left = 1 - (now - t) / FADES;
        return [short(x), short(y), short(Pointer.unit * (1.5 + 7 * left)), short(MOST * much * left ** 1.5 * Math.min(1, 0.3 + (0.7 * (now - t)) / SOFT))];
      }) } : { t: 'streak' });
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
        for (const [colour, width] of [[Pointer.look.rim, (wide + 3) * size], [Pointer.look.body, wide * size]]) {
          g.beginPath();
          g.arc(0, 0, ring - (wide * size) / 2, 0, Math.PI * 2);
          g.strokeStyle = Pointer.css(colour); g.lineWidth = /** @type {number} */ (width);
          g.stroke();
        }
      }
      g.globalAlpha = 1;
      this.ripple.show(left, top);
    }

    /** The middle of its body from its tip, which is on the very spot, drawn as wide and as long as this. */
    middle(wide, long) {
      const { round, angle } = this.courier, turn = angle - LEAN, [mx, my] = MIDDLE.map((v) => v * (1 - round) * Pointer.unit);
      const a = (mx * Math.cos(LEAN) - my * Math.sin(LEAN)) * wide, b = (mx * Math.sin(LEAN) + my * Math.cos(LEAN)) * long;
      return [a * Math.cos(turn) - b * Math.sin(turn), a * Math.sin(turn) + b * Math.cos(turn)];
    }

    draw() {
      const c = this.courier;
      if (this.drawn !== c.round) { this.path = outline(c.round); this.drawn = c.round; }
      const long = 1 + c.stretch * 0.22 * (1 - c.round), wide = 1 / long, press = 1 - c.squash * 0.24, turn = c.angle - LEAN;
      const kx = this.size * wide * press, ky = this.size * long * press, half = this.sprite.width / 2;
      // The middle of its body goes to the middle of the canvas; the tip lands on the very spot, down to parts of a pixel.
      const [a, b] = this.middle(kx, ky), left = Math.floor(c.x + a - half), top = Math.floor(c.y + b - half);
      const g = this.sprite.clean(c.x - left, c.y - top);
      g.save();
      g.rotate(turn); g.scale(kx * Pointer.unit, ky * Pointer.unit); g.rotate(LEAN); // it stretches along its own length, which leans
      Pointer.paint(g, this.path, c.round);
      g.restore();
      if (!c.flight.active && !c.round) this.sign(g);
      if (Sprite.native) this.sprite.show(left, top); else this.sprite.show(left - c.x, top - c.y);
      if (!Sprite.native) this.el.style.transform = `translate(${c.x}px,${c.y}px)`;
    }

    /** Arrows while it scrolls. Nothing for typing: a line that blinks beside it looks like a text cursor gone astray. */
    sign(g) {
      if (this.act === 'scroll') {
        g.scale(Pointer.unit, Pointer.unit);
        for (const [tip, base] of [[-4, 2.1], [12, 5.9]]) {
          g.beginPath(); g.moveTo(30.5, tip); g.lineTo(35, base); g.lineTo(26, base); g.closePath();
          g.strokeStyle = Pointer.css(Pointer.look.rim, 0.9); g.lineWidth = 1.6; g.stroke();
          g.fillStyle = Pointer.css(Pointer.look.body); g.fill();
        }
      }
    }
  }
  /** @type {any} */ (window).Drop = Drop;
})();
