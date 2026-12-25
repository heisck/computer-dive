// The only file that knows which host shows the page: our WebKitGTK host, Tauri, or a plain browser (tests).
(() => {
  const handlers = {};
  const native = window.__DIVE_HOST__; // set by ui/host/dive_ui.py
  const tauri = window.__TAURI__;
  const sent = [];
  // The fonts a text can be asked for in: by one of these words, or by a font's own name; '' for the usual one.
  const FONTS = { sans: '', serif: '"Noto Serif", Georgia, serif', mono: 'ui-monospace, "Adwaita Mono", monospace', hand: '"Z003", "Segoe Print", "Bradley Hand", cursive', round: 'ui-rounded, Nunito, "Varela Round", Comfortaa, sans-serif' };
  const dive = (window.dive = {
    sent, // browser tests read what the page sent
    on(type, fn) { handlers[type] = fn; },
    recv(msg) {
      if (Array.isArray(msg)) return msg.forEach(dive.recv);
      const fn = msg && handlers[msg.t];
      if (!fn) return; // unknown types are ignored, per the protocol
      try { fn(msg); } catch (error) { console.error('dive', msg.t, error); }
    },
    host(msg) { // to the window host
      if (native) native(JSON.stringify(msg));
      else if (tauri) tauri.event.emit('dive-host', msg);
      else { sent.push(msg); if (sent.length > 500) sent.shift(); }
    },
    core(msg) { dive.host({ t: 'core', msg }); }, // to the core, over its socket
    font(/** @type {any} */ name) {
      if (typeof name !== 'string' || !name.trim()) return '';
      const known = name.trim().toLowerCase().replace(/^(sans)[- ]serif$/, '$1').replace(/^(mono)space$|^(hand)(writing|written)$|^cursive$/, (m, a, b) => a ?? b ?? 'hand');
      return FONTS[known] ?? `"${name.replace(/["\\\n]/g, '')}", var(--font)`;
    },
    // A family asked for by name may come in two kinds of file, one of which can't be drawn, and that one is what a weight between
    // regular and bold, or a narrow family at the usual width, gets. So it is asked for at the plain weight, and as narrow as its name says.
    face(/** @type {HTMLElement} */ el, /** @type {any} */ name) {
      const family = dive.font(name), named = family.endsWith(', var(--font)');
      Object.assign(el.style, { fontFamily: family, fontWeight: named ? '400' : '', fontStretch: named && /\b(narrow|condensed)\b/i.test(name) ? 'semi-condensed' : '' });
    },
  });
  tauri?.event.listen('dive', (event) => dive.recv(event.payload));
})();
