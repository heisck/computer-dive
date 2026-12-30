// The bead: resting, listening or working, all inside the circle. Click it to type (or to stop the work), right-click to
// turn the microphone off or on, drag it anywhere along the edges. Answers are written on the screen itself (note.js).
(() => {
  /** Every id used here is in this page's HTML. @returns {any} */
  const $ = (id) => document.getElementById(id);
  const dock = $('dock'), orb = $('orb'), goal = $('goal'), ask = $('ask'), clone = $('clone'), input = $('input'), mic = $('mic');
  const Dive = window.dive;
  const Sprite = /** @type {any} */ (window).Sprite;
  const Lens = /** @type {any} */ (window).Lens;
  const Pointer = /** @type {any} */ (window).Pointer;
  const s = { mode: 'idle', connected: true, mic: true, typing: false };
  // orb.js. The page shows it whenever the bead itself moves or changes size: as it comes and goes, under the pointer, while it is dragged.
  const bead = new (/** @type {any} */ (window).Orb)($('bead'), 52, Sprite.native ? {
    can: () => (s.mode === 'working' || s.mode === 'listening') && !s.typing && !orb.matches(':hover, :active, .dragging, .leave') && !orb.getAnimations().length,
    show: (px, side) => { if (px) Sprite.send('bead', dock.offsetLeft + orb.offsetLeft, dock.offsetTop + orb.offsetTop, side, side, px); else Sprite.clear('bead'); },
  } : undefined);
  let density = devicePixelRatio;

  function render() {
    const mode = s.connected ? s.mode : 'offline';
    orb.dataset.mode = mode;
    bead.set(mode === 'idle' && !s.mic ? 'muted' : mode);
    orb.setAttribute('aria-label', mode === 'offline' ? 'Offline' : mode === 'working' ? 'Working. Stop' : mode === 'listening' ? 'Listening' : 'Type a request');
    mic.setAttribute('aria-pressed', String(s.mic));
    mic.setAttribute('aria-label', s.mic ? 'Turn microphone off' : 'Turn microphone on');
    ask.hidden = !s.typing;
    goal.hidden = s.typing || !goal.textContent;
    bounds();
  }

  let quietVoice = 0;
  function setMode(mode) {
    clearTimeout(quietVoice);
    if (mode === s.mode) return;
    s.mode = mode;
    render();
  }

  // -- the core's states ---------------------------------------------------------------------------------------------
  Dive.on('state', (m) => setMode(m.mode === 'thinking' || m.mode === 'acting' ? 'working' : m.mode === 'listening' ? 'listening' : 'idle'));
  Dive.on('nod', () => { if (s.mode === 'working') bead.nod(); });
  // What it is after, in two or three words, for as long as it is at it.
  Dive.on('goal', (m) => { goal.textContent = String(m.text ?? '').trim(); render(); });
  // The core says when listening starts; the end of speech comes from the microphone itself.
  Dive.on('vad', (m) => {
    if (m.speaking) { if (s.mode === 'listening') clearTimeout(quietVoice); return; }
    if (s.mode === 'listening') { clearTimeout(quietVoice); quietVoice = setTimeout(() => setMode('idle'), 600); }
  });
  Dive.on('level', (m) => { if (s.mic && s.mode === 'listening') bead.level(Math.min(1, Math.max(0, +m.v || 0))); });

  // -- the controls --------------------------------------------------------------------------------------------------
  function setMic(on) {
    s.mic = on;
    Dive.core({ t: 'mic', on });
    if (!on && s.mode === 'listening') s.mode = 'idle';
    render();
  }
  orb.onclick = () => {
    if (s.mode === 'working') { Dive.core({ t: 'stop' }); return; }
    if (s.typing) closeInput(); else openInput();
  };
  orb.oncontextmenu = (e) => { e.preventDefault(); setMic(!s.mic); };
  mic.onclick = () => { setMic(!s.mic); input.focus(); };
  $('quit').onclick = () => {
    closeInput();
    orb.classList.add('leave');
    pose('leave');
    setTimeout(() => Dive.core({ t: 'quit' }), 260);
  };

  // The host gives the window the keyboard only while the user is typing, so the app being controlled keeps focus.
  let openedAt = 0;
  function openInput() {
    s.typing = true;
    openedAt = performance.now();
    render();
    Dive.host({ t: 'focus', on: true });
    Dive.core({ t: 'typing' }); // so that it has begun to look at the screen by the time the words are there
    input.focus();
  }
  function closeInput() {
    if (!s.typing) return;
    s.typing = false;
    input.value = '';
    input.blur();
    Dive.host({ t: 'focus', on: false });
    render();
  }
  input.onclick = () => Dive.host({ t: 'focus', on: true }); // the window may have given the keyboard back
  input.onblur = () => { if (performance.now() - openedAt > 400 && !input.value.trim() && !ask.matches(':hover')) closeInput(); };
  ask.onkeydown = (e) => { if (e.key === 'Escape') closeInput(); };
  ask.onsubmit = (e) => {
    e.preventDefault();
    const text = input.value.trim();
    if (!text) return;
    Dive.core({ t: 'text', text });
    closeInput();
  };

  // -- dragging: the host moves the window; a press that hasn't moved is still a click --------------------------------
  /** @type {{x: number, y: number, id: number} | null} */
  let press = null;
  let dragging = false, dragged = false, moving = 0;
  orb.addEventListener('pointerdown', (e) => {
    if (e.button !== 0) return;
    press = { x: e.clientX, y: e.clientY, id: e.pointerId };
    dragged = false;
  });
  // On the window: the pointer can leave the small bead before it has moved far enough to count as a drag.
  addEventListener('pointermove', (e) => {
    if (!press || !(e.buttons & 1)) return;
    if (!dragging) {
      if (Math.hypot(e.clientX - press.x, e.clientY - press.y) < 5) return;
      dragging = dragged = true;
      orb.setPointerCapture(press.id);
      orb.classList.add('dragging');
      pose('drag');
      closeInput();
      Dive.host({ t: 'drag', phase: 'start', x: press.x, y: press.y });
    }
    if (!moving) moving = requestAnimationFrame(() => { moving = 0; if (dragging) Dive.host({ t: 'drag', phase: 'move' }); });
  });
  const release = () => {
    press = null;
    if (!dragging) return;
    dragging = false;
    orb.classList.remove('dragging');
    rest();
    Dive.host({ t: 'drag', phase: 'end' });
  };
  addEventListener('pointerup', release);
  addEventListener('pointercancel', release);
  orb.addEventListener('click', (e) => { if (dragged) { e.stopImmediatePropagation(); e.preventDefault(); dragged = false; } }, true);

  // -- the host ------------------------------------------------------------------------------------------------------
  // What the page does to the bead by its styles, the glass under it is told to do too.
  const pose = (/** @type {string} */ what) => Dive.host({ t: 'pose', pose: what });
  const rest = () => pose(dragging ? 'drag' : orb.matches(':hover') ? 'hover' : 'rest');
  orb.addEventListener('pointerenter', rest);
  orb.addEventListener('pointerleave', () => setTimeout(rest));
  orb.addEventListener('pointerdown', (e) => { if (e.button === 0) pose('press'); });
  addEventListener('pointerup', () => setTimeout(rest));
  const arrive = () => { orb.classList.remove('arrive', 'leave'); void orb.offsetWidth; orb.classList.add('arrive'); pose('arrive'); };
  Dive.on('host', (m) => {
    if ('dark' in m) document.documentElement.dataset.theme = m.dark ? 'dark' : 'light';
    // The compositor draws the glass, or it doesn't and the bead draws its own.
    if ('glass' in m) { Lens.lensed(!!m.glass); bead.lens(!!m.glass); }
    if (m.anchor) {
      const moved = dock.dataset.h !== m.anchor.h || dock.dataset.v !== m.anchor.v;
      dock.dataset.h = m.anchor.h;
      dock.dataset.v = m.anchor.v;
      if (m.anchor.settle || moved) arrive();
    }
    if (m.pointer) Pointer.like(m.pointer);
    if (m.colors) { Pointer.dye(m.colors.cursor); bead.dress(m.colors); }
    if (m.density) { density = m.density; bead.scale(density, m.grain); }
    if ('measure' in m) { measure = !!m.measure; if (measure) report(); }
    // The window was just swapped for one that can (or can no longer) take keys.
    if ('typing' in m) { if (m.typing) input.focus(); else if (!input.value.trim()) closeInput(); }
    if ('connected' in m) {
      if (m.connected && !s.connected) arrive();
      s.connected = !!m.connected;
      if (!s.connected) { goal.textContent = ''; setMode('idle'); }
      else if (!s.mic) Dive.core({ t: 'mic', on: false }); // the core restarted: it must not listen again on its own
    }
    render();
  });
  matchMedia(`(resolution: ${devicePixelRatio}dppx)`).addEventListener('change', () => { density = devicePixelRatio; bead.scale(density); });

  // The host limits its window to what is really there, so clicks around the bead reach the app beneath.
  let sent = '';
  // offset* ignores the animations' transforms, so the rect is right from the first frame
  const rect = (/** @type {HTMLElement} */ el) => {
    let x = 0, y = 0;
    for (let e = /** @type {Element | null} */ (el); e instanceof HTMLElement; e = e.offsetParent) { x += e.offsetLeft; y += e.offsetTop; }
    return [x, y, el.offsetWidth, el.offsetHeight];
  };
  function bounds() {
    bead.scale(density);
    const rects = [orb, goal, ask, clone].filter((el) => !el.hidden).map(rect);
    // The buttons of the recording panel, which the agent can press by name.
    const controls = clone.hidden ? [] : [...clone.querySelectorAll('button')].filter((el) => el.offsetWidth).map((el) => {
      return { id: el.id, panel: 'Your own voice', role: 'button', name: el.getAttribute('aria-label') || (el.textContent ?? '').replace(/\s+/g, ' ').trim(), state: el.disabled ? 'disabled' : '', rect: rect(el) };
    });
    const key = JSON.stringify([rects, controls]);
    if (key === sent) return;
    sent = key;
    Dive.host({ t: 'bounds', rects, controls });
    if (measure) report();
  }
  // Test runs only: where the controls ended up, so a real pointer can click them.
  let measure = false, reporting = 0;
  function report() {
    clearTimeout(reporting);
    reporting = setTimeout(() => {
      const at = {};
      for (const id of ['orb', 'mic', 'input', 'quit', 'clone-rec', 'clone-listen', 'clone-use', 'clone-delete', 'clone-close']) {
        const [x, y, w, h] = rect($(id));
        if (w) at[id] = [x + w / 2, y + h / 2];
      }
      Dive.host({ t: 'layout', at });
    }, 200);
  }
  const watch = new ResizeObserver(bounds);
  // A button's word or whether it can be pressed changes without its size doing so.
  new MutationObserver(bounds).observe(clone, { childList: true, subtree: true, attributes: true, characterData: true });
  for (const el of [orb, goal, ask, clone, dock]) watch.observe(el);
  addEventListener('resize', bounds);
  arrive();
  render();
  Dive.host({ t: 'ready', page: 'panel' });
})();
