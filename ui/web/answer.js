// What the agent says, and its cursor. In the host this page's window is only as large as the answer and moves with it, so
// writing one is quick on any screen; the cursor has a small window of its own. All places are desktop coordinates.
(() => {
  /** Every id used here is in this page's HTML. @returns {any} */
  const $ = (id) => document.getElementById(id);
  const Dive = window.dive, native = /** @type {any} */ (window).Sprite.native;
  let screen = [innerWidth, innerHeight], bead = [innerWidth / 2 - 26, 40, 52, 52];
  let measure = false, homing = 0, working = false;

  const drop = new (/** @type {any} */ (window).Drop)($('cursor'), $('ripple'), () => {});
  const note = new (/** @type {any} */ (window).Note)($('answers'), drop, {
    changed: () => changed(), bead: () => bead, screen: () => screen, done: () => home(520),
    put: native ? (at) => Dive.host({ t: 'place', at }) : undefined,
  });
  // It stays out a little after its last move, in case there is another.
  const home = (ms) => {
    clearTimeout(homing);
    homing = setTimeout(() => {
      // As long as there is work it stays where it last did something, so it can always be seen.
      if (note.writing || working) { home(400); return; }
      drop.goHome();
      if (measure && drop.frames?.length > 2) Dive.host({ t: 'stats', frames: drop.frames.slice(1).map((t, i) => t - drop.frames[i]) });
      drop.frames = measure ? [] : null;
    }, ms);
  };
  const changed = () => {
    Dive.host({ t: 'bounds', rects: note.rects() });
    Dive.core({ t: 'note', n: note.n, box: note.box() });
  };

  Dive.on('host', (m) => {
    if (m.screen) screen = m.screen;
    if (m.pointer) /** @type {any} */ (window).Pointer.like(m.pointer);
    if (m.density) drop.scale(m.density);
    if (m.colors) { /** @type {any} */ (window).Pointer.dye(m.colors.cursor); drop.again(); }
    if (m.bead) { bead = m.bead; drop.home = [bead[0] + bead[2] / 2, bead[1] + bead[3] / 2]; }
    if ('dark' in m) document.documentElement.dataset.theme = m.dark ? 'dark' : 'light';
    if ('glass' in m) /** @type {any} */ (window).Lens.lensed(!!m.glass);
    if ('measure' in m) { measure = !!m.measure; drop.frames = measure ? [] : null; }
  });

  // What is on the screen is read before anything else takes its place: the next answer waits here until then. One that answers
  // what they have said since, or asks them something, is marked `now` and waits for nothing: what still waited is out of date.
  /** @type {any[]} */
  let waiting = [];
  let turnOver = 0;
  const blocked = (m) => note.unread() > 0 && note.other(m);
  const speakNext = () => {
    clearTimeout(turnOver);
    while (waiting.length && !blocked(waiting[0])) hear(waiting.shift());
    if (waiting.length) turnOver = setTimeout(speakNext, note.unread() + 20);
  };
  const hear = (m) => { if (m.t === 'say_delta') note.push(m); else if (m.t === 'say_move') note.move(m); else note.say(m); };
  const queue = (m) => {
    if (m.now) waiting = [];
    if (m.now || (!waiting.length && !blocked(m))) return hear(m);
    waiting.push(m);
    speakNext();
  };
  let stale = false;
  Dive.on('say_delta', (m) => { stale = false; queue(m); });
  Dive.on('say', (m) => { stale = false; queue(m); });
  Dive.on('say_move', (m) => queue(m));
  Dive.on('vad', (m) => note.spoken(!!m.speaking));
  Dive.on('erase', (m) => {
    if (m.id != null && m.id !== 'say') return;
    // Drawings are being cleared by the work itself: words still to be read stay.
    if (m.keep && (waiting.length || note.unread() > 0)) return;
    // Only the newest is taken back. Before anyone saw it, what they are reading and what waits before it stay.
    if (waiting.length && m.id === 'say') {
      let from = waiting.findLastIndex((w) => w.t !== 'say_move');
      // Back to where it began: its first piece, or right after the answer before it.
      while (from > 0 && !waiting[from].start && waiting[from - 1].t !== 'say') from--;
      waiting.splice(Math.max(0, from));
      return;
    }
    waiting = [];
    note.erase();
  });

  Dive.on('cursor', (m) => {
    if (m.act === 'idle' && m.x === undefined) { if (!working) home(500); return; }
    const x = +m.x, y = +m.y;
    if (!Number.isFinite(x + y)) return;
    if (stale) { stale = false; note.rest(note.unread()); }
    drop.visit({ x, y, act: ['click', 'type', 'scroll', 'drag'].includes(m.act) ? m.act : 'move' });
    home(900);
  });
  // It draws the ink too (ink.js, in the page below), unless it is busy with something real right now.
  Dive.on('pen', (m) => {
    if (m.x === undefined) { home(450); return; }
    if (!drop.free()) return;
    clearTimeout(homing);
    drop.pen(m.x, m.y);
  });
  Dive.on('state', (m) => {
    const was = working;
    working = m.mode === 'thinking' || m.mode === 'acting';
    // A new request may be about the answer ("make it red"), so it stays until something else is done or said.
    if (working && !was) stale = note.final;
    if (working) return;
    stale = false;
    home(500);
  });
  Dive.host({ t: 'ready', page: 'answer' });
})();
