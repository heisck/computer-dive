// Model-made HTML in a locked-down frame: opaque origin, no network, no popups, no navigation (the page's frame-src).
(() => {
  const CSP = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; " +
    "media-src data: blob:; connect-src 'none'; form-action 'none'; base-uri 'none'; frame-src 'none'; worker-src 'none'";
  // Runs before the model's markup. RTCPeerConnection is removed because CSP does not cover it everywhere.
  const PREAMBLE = `for (const k of ['RTCPeerConnection','webkitRTCPeerConnection']) { try { delete window[k]; window[k] = undefined; } catch {} }
    window.dive = { send(data) { parent.postMessage({ dive: 'event', data }, '*'); }, close() { parent.postMessage({ dive: 'close' }, '*'); } };
    // Buttons and figures written one after another are set out in a row or a grid, so the model need not lay them out.
    const tidy = () => {
      for (const box of [document.body, ...document.body.querySelectorAll('div, section, article, form')]) {
        if (box.matches('.row, .col, .grid, .seg, .flow, .bars, .cols, .legend') || /flex|grid/.test(getComputedStyle(box).display)) continue;
        for (const [kind, name] of [['button', 'row actions'], ['.stat', 'grid']]) {
          let run = [];
          const end = () => {
            if (run.length > 1) { const set = document.createElement('div'); set.className = name; run[0].before(set); set.append(...run); }
            run = [];
          };
          for (const node of [...box.childNodes]) {
            if (node.nodeType === 1 && node.matches(kind)) run.push(node);
            else if (node.nodeType === 1 || node.textContent.trim()) end();
          }
          end();
        }
      }
    };
    // Glass may come to lie under the card, or go, after it was made.
    addEventListener('message', (e) => { if (e.source === parent && e.data?.dive === 'glass') document.documentElement.toggleAttribute('data-glass', !!e.data.on); });
    addEventListener('DOMContentLoaded', () => {
      tidy();
      new MutationObserver(tidy).observe(document.body, { childList: true, subtree: true });
      const report = () => parent.postMessage({ dive: 'height', h: Math.ceil(document.body.getBoundingClientRect().height) }, '*');
      new ResizeObserver(report).observe(document.body); report();
      // The agent is told what there is to press here and where, so that it can press it by name.
      let told = '', due = 0;
      const controls = () => {
        due = 0;
        const list = [...document.querySelectorAll('button, a[href], input:not([type=hidden]), select, textarea, summary, [role=button], [onclick]')].slice(0, 60).map((el) => {
          const r = el.getBoundingClientRect();
          const name = (el.getAttribute('aria-label') || [...el.labels ?? []].map((l) => l.textContent).join(' ') || (el.matches('input, select, textarea') ? (el.matches('[type=button], [type=submit], [type=reset]') ? el.value : el.placeholder || el.title || el.name) : el.textContent || el.title) || '').replace(/\\s+/g, ' ').trim().slice(0, 60);
          const role = el.matches('input[type=checkbox]') ? 'checkbox' : el.matches('input[type=radio]') ? 'radio' : el.matches('input[type=range]') ? 'slider' : el.matches('select') ? 'combobox' : el.matches('input:not([type=button], [type=submit], [type=reset]), textarea') ? 'textbox' : el.matches('a') ? 'link' : 'button';
          return { role, name, state: el.disabled ? 'disabled' : el.checked ? 'checked' : '', rect: [r.x, r.y, r.width, r.height] };
        }).filter((c) => c.name && c.rect[2] && c.rect[3]);
        const now = JSON.stringify(list);
        if (now !== told) { told = now; parent.postMessage({ dive: 'controls', list }, '*'); }
      };
      const soon = () => { due ||= setTimeout(controls, 100); };
      new MutationObserver(soon).observe(document.body, { childList: true, subtree: true, attributes: true, characterData: true });
      addEventListener('change', soon); addEventListener('resize', soon); addEventListener('scroll', soon, true); soon();
    });`;

  class Widgets {
    /**
     * @param {Element} root @param {string} kit
     * @param {(id: string, data: unknown) => void} send @param {() => void} changed
     */
    constructor(root, kit, send, changed) {
      this.root = root;
      this.kit = kit;
      this.send = send;
      this.changed = changed;
      /** @type {Map<string, any>} */
      this.items = new Map();
      this.keepout = [0, 0, 0, 0];
      addEventListener('message', (event) => this.message(event));
    }

    open({ id, html, x, y, w, h, title, at }) {
      id = String(id);
      let item = this.items.get(id);
      if (!item) {
        const card = document.createElement('section');
        card.className = 'widget';
        card.dataset.glass = '';
        card.innerHTML = '<header><span></span><button type="button" aria-label="Close"><svg viewBox="0 0 12 12"><path d="M2.5 2.5l7 7M9.5 2.5l-7 7"/></svg></button></header>';
        const head = /** @type {HTMLElement} */ (card.firstElementChild);
        item = { card, head, frame: null, fixed: false, index: this.items.size };
        this.items.set(id, item);
        /** @type {HTMLButtonElement} */ (head.querySelector('button')).onclick = () => { this.close(id); this.send(id, { type: 'closed' }); };
        this.drag(item);
        this.root.append(card);
      }
      item.width = Math.max(180, Math.min(Number(w) || 380, innerWidth - 24));
      item.fixed = Number(h) > 0;
      /** @type {Element} */ (item.head.firstElementChild).textContent = title ? String(title).slice(0, 80) : '';
      const frame = document.createElement('iframe');
      frame.setAttribute('sandbox', 'allow-scripts');
      frame.setAttribute('referrerpolicy', 'no-referrer');
      frame.style.height = `${item.fixed ? Math.min(Number(h), innerHeight - 70) : item.frame?.offsetHeight || 120}px`;
      const { dataset, classList } = document.documentElement;
      frame.srcdoc = `<!doctype html><html data-theme="${dataset.theme === 'dark' ? 'dark' : 'light'}"${classList.contains('lensed') ? ' data-glass' : ''}><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${CSP}">` +
        `<style>${this.kit}</style><script>${PREAMBLE}</script></head><body>${String(html ?? '')}</body></html>`;
      item.controls = [];
      frame.onload = () => frame.contentWindow?.postMessage({ dive: 'glass', on: document.documentElement.classList.contains('lensed') }, '*');
      if (item.frame) item.frame.replaceWith(frame); else item.card.append(frame);
      item.frame = frame;
      const cascade = (item.index % 6) * 28;
      item.x = Number.isFinite(Number(x)) && x !== null ? Number(x) : item.x ?? at?.[0] ?? Math.max(12, (innerWidth - item.width) / 2 - 80 + cascade);
      item.y = Number.isFinite(Number(y)) && y !== null ? Number(y) : item.y ?? at?.[1] ?? Math.max(44, innerHeight * 0.14 + cascade);
      this.place(item);
    }

    /** Whether real glass lies under the cards. */
    glass(on) {
      this.lensed = !!on;
      for (const item of this.items.values()) item.frame.contentWindow?.postMessage({ dive: 'glass', on: this.lensed }, '*');
    }

    /** The panel's rectangle: widgets move (and narrow) to stay out of it. @param {number[]} rect */
    avoid(rect) {
      this.keepout = rect;
      for (const item of this.items.values()) this.place(item);
    }

    place(item) {
      const { card } = item;
      const [left, top, keepWidth, keepHeight] = this.keepout;
      // It goes to whichever side of the bead has more room, narrowing if it has to.
      const level = keepWidth > 0 && item.y < top + keepHeight + 8 && item.y + card.offsetHeight > top - 8;
      const before = left - 16, after = innerWidth - left - keepWidth - 16;
      const over = level && item.x < left + keepWidth + 8 && item.x + Math.min(item.width, innerWidth) > left - 8;
      const width = over ? Math.max(180, Math.min(item.width, Math.max(before, after))) : item.width;
      card.style.width = `${width}px`;
      if (over) item.x = before >= after ? left - 8 - width : left + keepWidth + 8;
      item.x = Math.max(8, Math.min(item.x, innerWidth - card.offsetWidth - 8));
      item.y = Math.max(8, Math.min(item.y, innerHeight - Math.min(card.offsetHeight, innerHeight - 16) - 8));
      card.style.left = `${item.x}px`;
      card.style.top = `${item.y}px`;
      this.changed();
    }

    drag(item) {
      item.head.addEventListener('pointerdown', (start) => {
        if (start.target.closest('button')) return;
        const dx = start.clientX - item.x, dy = start.clientY - item.y;
        item.head.setPointerCapture(start.pointerId);
        item.head.onpointermove = (e) => { item.x = e.clientX - dx; item.y = e.clientY - dy; this.place(item); };
        item.head.onpointerup = () => { item.head.onpointermove = null; };
      });
    }

    close(id) {
      const item = this.items.get(String(id));
      if (!item) return;
      this.items.delete(String(id));
      item.card.remove();
      this.changed();
    }

    message({ source, data }) {
      if (!data || typeof data !== 'object') return;
      for (const [id, item] of this.items) {
        if (item.frame.contentWindow !== source) continue;
        if (data.dive === 'height' && !item.fixed && data.h > 0) {
          item.frame.style.height = `${Math.min(data.h, innerHeight - 100)}px`;
          this.place(item);
        } else if (data.dive === 'controls' && Array.isArray(data.list)) {
          item.controls = data.list.slice(0, 60);
          this.changed();
        } else if (data.dive === 'close') { this.close(id); this.send(id, { type: 'closed' }); }
        else if (data.dive === 'event' && (item.frame.matches(':hover') || document.activeElement === item.frame)) { // by the user's hand, not by itself
          const text = JSON.stringify(data.data ?? null);
          if (text.length <= 16384) this.send(id, JSON.parse(text));
        }
      }
    }

    /** What there is to press, where it stands in this page. */
    controls() {
      return [...this.items].flatMap(([id, item]) => {
        const f = item.frame.getBoundingClientRect();
        return (item.controls ?? []).flatMap((c, i) => {
          const [x, y, w, h] = c.rect.map(Number);
          // Only what shows of the frame can be pressed.
          return x + w / 2 < 0 || y + h / 2 < 0 || x + w / 2 > f.width || y + h / 2 > f.height ? [] : [{ id: `${id}#${i}`, widget: id, panel: item.head.firstElementChild?.textContent || id, role: String(c.role), name: String(c.name).slice(0, 60), state: String(c.state), rect: [f.x + x, f.y + y, w, h] }];
        });
      });
    }

    rects() {
      return [...this.items.values()].map(({ card }) => {
        const r = card.getBoundingClientRect();
        return [Math.floor(r.x), Math.floor(r.y), Math.ceil(r.width), Math.ceil(r.height)];
      });
    }
  }
  window.Widgets = Widgets;
})();
