// Every page tells the test server what happened to it, so checks and timings don't rely on the agent's own account.
const tell = (kind, what = "", extra = {}) => navigator.sendBeacon("/log", JSON.stringify({ page: location.pathname, kind, what, ...extra }));
const label = (e) => (e.dataset?.id || e.getAttribute?.("aria-label") || e.name || e.id || e.innerText || e.localName || "").trim().slice(0, 60);
tell("load", location.search);
addEventListener("click", (e) => tell("click", label(e.target)), true);
addEventListener("input", (e) => tell("input", label(e.target), { value: e.target.value ?? e.target.textContent }), true);
addEventListener("change", (e) => tell("change", label(e.target), { value: e.target.type === "checkbox" ? e.target.checked : e.target.value }), true);
let scrolled = 0; addEventListener("scroll", () => { clearTimeout(scrolled); scrolled = setTimeout(() => tell("scroll", "", { y: Math.round(scrollY) }), 80); });
addEventListener("resize", () => tell("resize", "", { width: innerWidth }));
// Where things are on the real screen, for checking drawings.
globalThis.where = (e) => { const r = e.getBoundingClientRect(), ox = screenX + (outerWidth - innerWidth) / 2, oy = screenY + (outerHeight - innerHeight) - (outerWidth - innerWidth) / 2; return [Math.round(r.x + ox), Math.round(r.y + oy), Math.round(r.width), Math.round(r.height)]; };
