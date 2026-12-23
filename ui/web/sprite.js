// Small things that move all the time: the bead at work, the cursor, the ring of a click. Each is drawn on its own canvas, and
// the host shows its pixels in a small window of their own (Sprite in ui/host/dive_ui.py). Through a page's window every frame
// costs a copy of all of that window, to the GPU and back. A plain browser has no such windows, so there the canvas itself shows.
(() => {
  const native = !!window.__DIVE_HOST__;

  class Sprite {
    /** @param {string} name @param {HTMLElement} el what it hangs on in a plain browser @param {number} width @param {number} height */
    constructor(name, el, width, height) {
      this.name = name;
      this.el = el;
      this.width = width;
      this.height = height;
      this.canvas = document.createElement('canvas');
      this.ctx = /** @type {CanvasRenderingContext2D} */ (this.canvas.getContext('2d', { willReadFrequently: true }));
      if (!native) el.append(this.canvas);
      this.density = 1;
      this.scale(devicePixelRatio || 1);
    }

    /** @param {number} density the screen's pixels for each of ours */
    scale(density) {
      this.density = density;
      this.canvas.width = Math.round(this.width * density);
      this.canvas.height = Math.round(this.height * density);
      this.canvas.style.cssText = `position:absolute;left:0;top:0;width:${this.width}px;height:${this.height}px`;
    }

    /** An empty canvas whose origin is (x, y) from its corner. */
    clean(x, y) {
      const g = this.ctx, k = this.density;
      g.setTransform(1, 0, 0, 1, 0, 0);
      g.clearRect(0, 0, this.canvas.width, this.canvas.height);
      g.setTransform(k, 0, 0, k, x * k, y * k);
      return g;
    }

    /** What is on the canvas, with its corner at (x, y) of the desktop. */
    show(x, y) {
      if (!native) { this.el.hidden = false; this.canvas.style.translate = `${x}px ${y}px`; return; }
      const { width: w, height: h } = this.canvas, px = new Uint32Array(this.ctx.getImageData(0, 0, w, h).data.buffer);
      for (let i = 0; i < px.length; i++) {
        const p = px[i], a = p >>> 24;
        if (a) px[i] = Sprite.pixel(p & 255, (p >>> 8) & 255, (p >>> 16) & 255, a);
      }
      Sprite.send(this.name, x, y, w, h, px);
    }

    hide() { if (native) Sprite.clear(this.name); else this.el.hidden = true; }
  }
  /** A pixel as the host's windows take it: blue first, and already as faint as it is see-through. */
  Sprite.pixel = (r, g, b, a) => ((a << 24) | (((r * a + 127) / 255) << 16) | (((g * a + 127) / 255) << 8) | ((b * a + 127) / 255)) >>> 0;
  /** @param {string} name @param {number} x @param {number} y @param {number} w @param {number} h @param {Uint32Array} px */
  Sprite.send = (name, x, y, w, h, px) => window.dive.host({ t: 'sprite', name, x, y, w, h, px: /** @type {any} */ (new Uint8Array(px.buffer)).toBase64() });
  Sprite.clear = (/** @type {string} */ name) => window.dive.host({ t: 'sprite', name });
  Sprite.native = native;
  /** @type {any} */ (window).Sprite = Sprite;
})();
