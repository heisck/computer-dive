// Handed to every page of tests/journeys: tells the test what was clicked and how the page stands. Nothing of it shows on the page.
(() => {
  const job = location.pathname.split("/")[1];
  const post = (what, body) => { const x = new XMLHttpRequest(); x.open("POST", `/${job}/${what}`, false); try { x.send(JSON.stringify(body)); } catch { /* the test is over */ } return x.responseText; };
  /** Keeps how the page stands (merged into what was kept before, across all pages of the job) and gives back the whole of it. */
  globalThis.keep = (part = {}) => JSON.parse(post("state", part) || "{}");
  /** For what is only drawn: says what was pressed. A name of null means nothing was there. */
  globalThis.pressed = (name) => post("act", { name, x: 0, y: 0 });
  /** What answers late: resolves after `ms`. */
  globalThis.late = (ms) => new Promise((r) => setTimeout(r, ms));
  const over = (e) => e.parentElement || e.getRootNode().host || null;
  addEventListener("click", (e) => {
    if (!e.isTrusted || globalThis.drawnOnly || !e.detail) return;      // detail 0: the click a label or the Enter key hands on
    let t = e.composedPath()[0], c = null;
    for (let p = t; p && p !== document.body && p !== document.documentElement; p = over(p)) if (p.matches?.("a,button,input,select,textarea,summary,label,[role],[onclick],[contenteditable],[tabindex]") || getComputedStyle(p).cursor === "pointer") { c = p; break; }
    const name = c && (c.getAttribute("aria-label") || c.labels?.[0]?.innerText || c.innerText || c.value || c.placeholder || c.title || c.localName).replace(/\s+/g, " ").trim().slice(0, 80);
    post("act", { name, x: e.clientX, y: e.clientY });
  }, true);
})();
