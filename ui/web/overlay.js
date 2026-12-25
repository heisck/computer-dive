// Full-screen, click-through layer: the agent's guess at the next target, ink and widgets. Its cursor and answers are in answer.js.
(() => {
  /** Every id used here is in this page's HTML. @returns {any} */
  const $ = (id) => document.getElementById(id);
  const ghost = $('ghost');
  // origin: desktop coordinates of this window's top-left.
  let origin = [0, 0];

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
    if (m.keepout) keepOut(m.keepout);
    if (m.avoid) { keepout = m.avoid; widgets?.avoid(keepout); }
    if ('dark' in m) document.documentElement.dataset.theme = m.dark ? 'dark' : 'light';
    if ('glass' in m) { /** @type {any} */ (window).Lens.lensed(!!m.glass); widgets?.glass(m.glass); }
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

  // The cursor draws the ink: its page hears where it is.
  const ink = new Ink($('ink'), $('notes'), (p) => Dive.host(p ? { t: 'pen', x: p.x + origin[0], y: p.y + origin[1] } : { t: 'pen' }));
  // Shapes use desktop coordinates, so the ink layers shift by the window's origin.
  const shift = () => {
    $('ink').setAttribute('viewBox', `${origin[0]} ${origin[1]} ${innerWidth} ${innerHeight}`);
    $('notes').style.transform = `translate(${-origin[0]}px, ${-origin[1]}px)`;
  };
  Dive.on('draw', (m) => { shift(); ink.draw(m.id ?? 'default', m.shapes, m.ttl); });
  Dive.on('erase', (m) => ink.erase(m.id));

  const changed = () => Dive.host({ t: 'bounds', rects: widgets?.rects() ?? [], controls: widgets?.controls() ?? [] });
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

  Dive.on('state', (m) => { if (m.mode !== 'thinking' && m.mode !== 'acting') ghost.classList.add('off'); });
})();
