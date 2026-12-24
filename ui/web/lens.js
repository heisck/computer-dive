// Real glass lies under a page only where the compositor draws it, which the GNOME Shell extension does (shell-extension/
// glass.js). This tells it where: every element marked data-glass, as often as one of them comes, goes or changes size. While
// it does, the page is marked `lensed` and those elements leave their own background out. Without it they keep theirs.
(() => {
  const Dive = window.dive;
  const root = document.documentElement;
  /** An element's own box in the page, untouched by the transforms of its animations. */
  const box = (/** @type {any} */ el) => {
    let x = 0, y = 0;
    for (let at = el; at; at = at.offsetParent) { x += at.offsetLeft; y += at.offsetTop; }
    return [x, y, el.offsetWidth, el.offsetHeight];
  };
  let sent = '', queued = 0, ids = 0;
  function tell() {
    queued = 0;
    const theme = root.dataset.theme === 'dark' ? 'dark' : 'light';
    const lenses = [];
    for (const el of /** @type {any} */ (document.querySelectorAll('[data-glass]'))) {
      const style = getComputedStyle(el);
      if (!el.offsetWidth || style.visibility === 'hidden' || el.closest('[hidden]')) continue;
      // It may know better where it stands than the layout does, as a bubble that grows by being stretched.
      const [x, y, w, h] = el.lensBox?.() ?? box(el);
      if (!w || !h) continue;
      const corner = style.borderTopLeftRadius, radius = parseFloat(corner) * (corner.endsWith('%') ? Math.min(w, h) / 100 : 1) || 0;
      el.lensId ??= el.id || `g${++ids}`;
      lenses.push([el.lensId, x, y, w, h, radius, el.dataset.glass || theme]);
    }
    const key = JSON.stringify([innerWidth, lenses]);
    if (key === sent) return;
    sent = key;
    Dive.host({ t: 'glass', width: innerWidth, lenses });
  }
  const later = () => { queued ||= requestAnimationFrame(tell); };
  new MutationObserver(later).observe(root, { subtree: true, childList: true, attributes: true, attributeFilter: ['hidden', 'style', 'class', 'data-theme'] });
  const sizes = new ResizeObserver(later);
  sizes.observe(root);
  addEventListener('resize', later);
  addEventListener('animationend', later);
  addEventListener('transitionend', later);
  /** @type {any} */ (window).Lens = {
    later,
    /** An element whose size can change by itself. */
    watch: (/** @type {Element} */ el) => { sizes.observe(el); later(); },
    lensed: (/** @type {boolean} */ on) => root.classList.toggle('lensed', on),
  };
  later();
})();
