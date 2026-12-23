// Full-screen, click-through layer: the agent's cursor, its guess at the next target, ink and widgets.
(() => {
  /** Every id used here is in this page's HTML. @returns {any} */
  const $ = (id) => document.getElementById(id);
  const cursor = $('cursor'), tag = cursor.querySelector('.tag');
  const ghost = $('ghost');
  // origin: desktop coordinates of this window's top-left.
  let origin = [0, 0], measure = false, homing = 0, working = false;
  let bead = [innerWidth / 2 - 26, 40, 52, 52];

  const drop = new (/** @type {any} */ (window).Drop)(cursor, (stop) => {
    if (stop.act === 'pen') return;
    cursor.className = stop.act;
    tag.textContent = stop.label ? stop.label.slice(0, 60) : '';
    tag.hidden = !stop.label;
  });
  const note = new (/** @type {any} */ (window).Note)($('answers'), drop, () => changed(), () => bead, () => home(520));
  // It stays out a little after its last move, in case there is another.
  const home = (ms) => {
    clearTimeout(homing);
    homing = setTimeout(() => {
      // As long as there is work it stays where it last did something, so it can always be seen.
      if (note.writing || working) { home(400); return; }
      cursor.className = '';
      tag.hidden = true;
      drop.goHome();
      if (measure && drop.frames?.length > 2) Dive.host({ t: 'stats', frames: drop.frames.slice(1).map((t, i) => t - drop.frames[i]) });
      drop.frames = measure ? [] : null;
    }, ms);
  };

  const Dive = window.dive;
  // Nothing model-made may be painted over the bead or the text field: it would let a widget or a callout pose as
  // Computer Dive. The host also takes those rectangles out of our input region.
  const keepOut = (rects) => {
    // The stage, minus a rounded hole for each rectangle (the bead and the text field are both round).
    const holes = rects.filter(([, , w, h]) => w && h).map(([x, y, w, h]) => {
      const r = Math.min(w, h) / 2, arc = `A${r} ${r} 0 0 1`;
      return `M${x + r} ${y}H${x + w - r}${arc} ${x + w} ${y + r}V${y + h - r}${arc} ${x + w - r} ${y + h}H${x + r}${arc} ${x} ${y + h - r}V${y + r}${arc} ${x + r} ${y}Z`;
    });
    $('stage').style.clipPath = holes.length ? `path(evenodd, "M0 0H${innerWidth}V${innerHeight}H0Z${holes.join('')}")` : '';
  };
  Dive.on('host', (m) => {
    if (m.origin) origin = m.origin;
    if (m.keepout) {
      keepOut(m.keepout);
      if (m.keepout[0]) { bead = m.keepout[0]; drop.home = [bead[0] + bead[2] / 2, bead[1] + bead[3] / 2]; }
    }
    if (m.avoid) { keepout = m.avoid; widgets?.avoid(keepout); }
    if ('dark' in m) document.documentElement.dataset.theme = m.dark ? 'dark' : 'light';
    if ('measure' in m) { measure = !!m.measure; drop.frames = measure ? [] : null; }
  });
  // What is on the screen is read before anything else takes its place: the next answer waits here until then.
  /** @type {any[]} */
  let waiting = [];
  let turnOver = 0;
  const speakNext = () => {
    clearTimeout(turnOver);
    if (note.unread() > 0) { turnOver = setTimeout(speakNext, note.unread() + 20); return; }
    for (const m of waiting.splice(0)) hear(m);
  };
  const hear = (m) => { if (m.t === 'say_delta') note.push(m); else if (m.t === 'say_move') note.move(m); else note.say(m); };
  const queue = (m) => {
    if (!waiting.length && !(note.unread() > 0 && note.other(m))) return hear(m);
    waiting.push(m);
    speakNext();
  };
  let stale = false;
  Dive.on('cursor', (m) => {
    if (m.act === 'idle' && m.x === undefined) { if (!working) home(500); return; }
    const x = +m.x - origin[0], y = +m.y - origin[1];
    if (!Number.isFinite(x + y)) return;
    if (stale) { stale = false; note.rest(note.unread()); }
    drop.visit({ x, y, act: ['click', 'type', 'scroll', 'drag'].includes(m.act) ? m.act : 'move', label: m.label ? String(m.label) : '' });
    home(900);
  });
  Dive.on('predict', (m) => {
    if (!Array.isArray(m.box)) { ghost.classList.add('off'); return; }
    const [x, y, w, h] = m.box.map(Number);
    if (![x, y, w, h].every(Number.isFinite)) return;
    const fresh = ghost.hidden || ghost.classList.contains('off');
    ghost.style.transition = fresh ? 'opacity .12s' : '';
    ghost.hidden = false;
    ghost.style.transform = `translate(${x - origin[0] - 4}px, ${y - origin[1] - 4}px)`;
    ghost.style.width = `${w + 8}px`;
    ghost.style.height = `${h + 8}px`;
    ghost.classList.toggle('below', y - origin[1] < 40);
    ghost.firstChild.textContent = m.label ? String(m.label).slice(0, 80) : '';
    ghost.classList.remove('off');
  });

  // The cursor writes the ink, unless the agent is using it for a real action right now.
  const ink = new Ink($('ink'), $('notes'), (p) => {
    if (!p) { home(450); return; }
    if (!drop.free()) return;
    clearTimeout(homing);
    cursor.className = '';
    tag.hidden = true;
    drop.pen(p.x, p.y);
  });
  // Shapes use desktop coordinates, so the ink layers shift by the window's origin.
  const shift = () => {
    $('ink').setAttribute('viewBox', `${origin[0]} ${origin[1]} ${innerWidth} ${innerHeight}`);
    $('notes').style.transform = `translate(${-origin[0]}px, ${-origin[1]}px)`;
  };
  Dive.on('draw', (m) => { shift(); ink.draw(m.id ?? 'default', m.shapes, m.ttl); });
  Dive.on('erase', (m) => {
    ink.erase(m.id);
    if (m.id != null && m.id !== 'say') return;
    // Taken back before anyone saw it; what they are still reading stays.
    if (waiting.length && m.id === 'say') { waiting = []; return; }
    waiting = [];
    note.erase();
  });
  Dive.on('vad', (m) => note.spoken(!!m.speaking));

  // What the agent says. The core sends desktop coordinates here too.
  const local = (m) => {
    cursor.className = '';
    tag.hidden = true;
    return Array.isArray(m.at) ? { ...m, at: [m.at[0] - origin[0], m.at[1] - origin[1], m.at[2]] } : m;
  };
  Dive.on('say_delta', (m) => { stale = false; queue(local(m)); });
  Dive.on('say', (m) => { stale = false; queue(local(m)); });

  Dive.on('say_move', (m) => queue(local(m)));

  const changed = () => {
    Dive.host({ t: 'bounds', rects: [...(widgets?.rects() ?? []), ...note.rects()] });
    const box = note.box();
    Dive.core({ t: 'note', n: note.n, box: box && [box[0] + origin[0], box[1] + origin[1], box[2], box[3]] });
  };
  /** @type {any} */
  let widgets = null;
  let keepout = [0, 0, 0, 0];
  /** @type {any[]} */
  const queued = [];
  const openWidget = (m) => widgets.open({ ...m, x: m.x == null ? null : m.x - origin[0], y: m.y == null ? null : m.y - origin[1], at: m.at?.map((v, i) => v - origin[i]) });
  Dive.on('widget', (m) => (widgets ? openWidget(m) : queued.push(m)));
  Dive.on('widget_close', (m) => { queued.splice(0, queued.length, ...queued.filter((q) => String(q.id) !== String(m.id))); widgets?.close(m.id); });
  fetch('kit.css').then((r) => r.text()).catch(() => '').then((kit) => {
    widgets = new Widgets($('widgets'), kit, (id, data) => Dive.core({ t: 'widget_event', id, data }), changed);
    widgets.avoid(keepout);
    queued.splice(0).forEach(openWidget);
    Dive.host({ t: 'ready', page: 'overlay' });
  });

  Dive.on('state', (m) => {
    const was = working;
    working = m.mode === 'thinking' || m.mode === 'acting';
    // A new request may be about the answer ("make it red"), so it stays until something else is done or said.
    if (working && !was) stale = note.final;
    if (working) return;
    stale = false;
    ghost.classList.add('off');
    home(500);
  });
})();
