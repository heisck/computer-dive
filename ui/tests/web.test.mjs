// Page tests in Chromium (the WebKitGTK host is covered by host_test.py):  bun run test
// Checks motion limits, message handling and the widget sandbox, and writes screenshots to ui/tests/shots/.
import http from 'node:http';
import { readFile, mkdir, readdir } from 'node:fs/promises';
import { createRequire } from 'node:module';
import assert from 'node:assert/strict';
import path from 'node:path';
import os from 'node:os';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const web = path.join(here, '../web'), shots = path.join(here, 'shots');
const require = createRequire(path.join(here, '../../package.json'));
const { chromium } = require('playwright-core');
const { Flight, Courier, MAX_MS } = require(path.join(web, 'motion.js'));
await mkdir(shots, { recursive: true });

let passed = 0;
const test = async (name, fn) => { try { await fn(); passed++; } catch (e) { console.error('FAIL', name, '\n', /** @type {Error} */ (e).message); process.exitCode = 1; } };

await test('motion: any distance arrives within 300 ms, teleport is instant', () => {
  const f = new Flight(0, 0);
  f.to(4000, 2500, 999, 1000);
  f.step(1000 + MAX_MS);
  assert.deepEqual([f.x, f.y, f.active], [4000, 2500, false]);
  f.to(10, 10, 0, 2000);
  assert.deepEqual([f.x, f.y, f.active], [10, 10, false]);
});
await test('motion: retarget mid-flight has no jump', () => {
  const f = new Flight(0, 0);
  f.to(1000, 0, 180, 0);
  f.step(90);
  const before = [f.x, f.y], v = [f.vx, f.vy];
  f.to(0, 800, 180, 90);
  f.step(90.001);
  assert.ok(Math.hypot(f.x - before[0], f.y - before[1]) < 0.1, 'position jumped');
  assert.ok(Math.hypot(f.vx - v[0], f.vy - v[1]) < 0.5, `velocity jumped ${v} -> ${[f.vx, f.vy]}`);
});
await test('motion: 60 updates a second are tracked closely and smoothly', () => {
  const f = new Flight(0, 100);
  let prev = 0, maxStep = 0, maxLag = 0;
  for (let i = 1; i <= 60; i++) {
    const t = i * 16.7;
    f.step(t);
    maxStep = Math.max(maxStep, f.x - prev);
    assert.ok(f.x >= prev - 0.01, 'went backwards');
    prev = f.x;
    if (i > 6) maxLag = Math.max(maxLag, (i - 1) * 10 - f.x);
    f.to(i * 10, 100, 160, t);
  }
  assert.ok(maxStep < 25 && maxLag < 20, `step ${maxStep.toFixed(1)} lag ${maxLag.toFixed(1)}`);
});

await test('motion: every place is visited in order, faster when it falls behind, and only the oldest are skipped', () => {
  const run = (n) => {
    const seen = /** @type {number[]} */ ([]), c = new Courier((stop) => seen.push(stop.x));
    let t = 0;
    for (let i = 0; i < n; i++) c.visit({ x: 100 + i * 150, y: (i % 2) * 300, act: 'click' }, t);
    while (c.moving && t < 5000) c.step((t += 16.7));
    return { seen, t };
  };
  const three = run(3), many = run(20);
  assert.deepEqual(three.seen, [100, 250, 400]);
  assert.ok(three.t < 900, `${three.t} ms for three`);
  assert.ok(many.seen.length >= 6 && many.seen.at(-1) === 100 + 19 * 150 && many.t < 1500, JSON.stringify(many));
});

// ---- pages
const hits = [];
const server = http.createServer(async (req, res) => {
  const url = req.url ?? '';
  if (url.startsWith('/leak')) { hits.push(url); return res.end(); }
  const name = path.basename(url.split('?')[0]);
  try {
    const type = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.svg': 'image/svg+xml' }[path.extname(name)];
    const body = await readFile(path.join(web, name));
    res.writeHead(200, { 'content-type': type || 'text/plain' }).end(body);
  } catch { res.writeHead(404).end(); }
});
await new Promise((r) => server.listen(0, '127.0.0.1', () => r(undefined)));
const base = `http://127.0.0.1:${/** @type {import('node:net').AddressInfo} */ (server.address()).port}`;
// Whichever Chromium Playwright has put there last.
const root = path.join(os.homedir(), '.cache/ms-playwright');
const newest = (await readdir(root)).map((d) => +(/^chromium-(\d+)$/.exec(d)?.[1] ?? 0)).reduce((a, b) => Math.max(a, b), 0);
const browser = await chromium.launch({ executablePath: path.join(root, `chromium-${newest}/chrome-linux64/chrome`) });
const errors = [];
const open = async (name, width, height) => {
  const page = await browser.newPage({ viewport: { width, height } });
  page.on('pageerror', (e) => errors.push(`${name}: ${e.message}`));
  page.on('console', (m) => { if (m.type() === 'error' && !/Content Security Policy|Refused|violates|frame-src|connect-src|sandbox|404/.test(m.text())) errors.push(`${name}: ${m.text()}`); });
  await page.goto(`${base}/${name}`);
  await page.waitForFunction(() => /** @type {any} */ (window).dive.sent.some((m) => m.t === 'ready'));
  return page;
};
const send = (page, msg) => page.evaluate((m) => /** @type {any} */ (window).dive.recv(m), msg);
const sent = (page) => page.evaluate(() => /** @type {any} */ (window).dive.sent);

// A stand-in for whatever app is underneath: half light, half dark.
const backdrop = () => {
  const d = document.createElement('div');
  d.style.cssText = 'position:fixed;inset:0;z-index:-1;background:linear-gradient(90deg,#fafafa 0 55%,#1d1f24 55%)';
  d.innerHTML = Array.from({ length: 22 }, (_, i) => `<p style="font:14px system-ui;margin:14px 24px;color:${i % 2 ? '#9a9a9a' : '#666'}">The quick brown fox jumps over the lazy dog · Settings · Subscribe · Videos · Playlists<span style="position:absolute;left:58%;color:#c9ccd3">terminal $ cargo test --release</span></p>`).join('');
  document.body.prepend(d);
};

// Three parts that share no page, side by side: most of the time is waiting for things to move.
await Promise.all([(async () => {
const overlay = await open('overlay.html', 1280, 800);
const answer = await open('answer.html', 1280, 800);
await overlay.evaluate(backdrop);
await answer.evaluate(backdrop);
await test('overlay: every shape kind draws, then erases', async () => {
  await send(overlay, { t: 'draw', id: 'a', shapes: [
    { k: 'circle', x: 170, y: 190, r: 70, color: 'blue' }, { k: 'rect', x: 280, y: 130, w: 200, h: 90 },
    { k: 'arrow', x1: 520, y1: 330, x2: 420, y2: 232 }, { k: 'text', x: 500, y: 330, text: 'Hi there, click this one!', color: 'green', size: 34 },
    { k: 'highlight', x: 24, y: 394, w: 390, h: 28 }, { k: 'step', x: 280, y: 130, n: 1 }, { k: 'step', x: 100, y: 190, n: 2 },
    { k: 'path', d: 'M60 520 C120 460 180 580 240 520 S360 460 400 520', color: 'red' },
    { k: 'text', x: 80, y: 600, text: 'Callout: this setting turns on dark mode for every app.', fill: true },
    { k: 'text', x: 760, y: 100, text: 'On a dark window too: 12 × 4 = 48 → ok?', size: 30 },
    { k: 'circle', x: 930, y: 250, r: 55, color: 'white' }, { k: 'arrow', x1: 1150, y1: 330, x2: 1000, y2: 270, color: 'yellow' },
    { k: 'text', x: 760, y: 340, text: 'héllo wörld', size: 28 },
  ] });
  await overlay.waitForTimeout(2600);
  assert.ok(await overlay.locator('#ink path').count() > 80);
  assert.equal(await overlay.locator('.step').count(), 2);
  await send(overlay, { t: 'predict', box: [620, 640, 150, 40], label: 'Subscribe' });
  await overlay.waitForTimeout(500);
  await overlay.screenshot({ path: path.join(shots, 'web-overlay-ink.png') });
  await send(overlay, { t: 'erase', id: 'a' });
  await send(overlay, { t: 'predict', box: null });
  await overlay.waitForTimeout(300);
  assert.equal(await overlay.locator('#ink path').count(), 0);
});

const widgetHtml = `<div class="row between"><div><div class="big">$2,340</div><div class="muted">spent in June</div></div><span class="tag warn">+12% vs May</span></div>
<div class="bars"><div style="--v:100"><span>Rent</span><i></i><b>$1,200</b></div><div style="--v:42"><span>Food and drink</span><i></i><b>$506</b></div><div style="--v:19"><span>Travel</span><i></i><b>$230</b></div></div>
<div class="flow"><div class="node">Mic<small>audio</small></div><div class="node on">Core<small>plan</small></div><div class="node">Screen</div></div>
<div class="row"><button class="primary" id="go" onclick="dive.send({pick:'export'})">Export</button><div class="seg"><button class="on">Month</button><button>Year</button></div></div>`;
await test('widgets: sized to content, talk back, and close', async () => {
  await send(overlay, { t: 'widget', id: 'w1', title: 'Spending', html: widgetHtml });
  await overlay.waitForTimeout(400);
  const box = await overlay.locator('.widget iframe').boundingBox();
  assert.ok(box);
  assert.ok(box.height > 200 && box.height < 500, `height ${box.height}`);
  await overlay.frameLocator('.widget iframe').locator('#go').click();
  await overlay.waitForTimeout(100);
  const messages = await sent(overlay);
  assert.deepEqual(messages.find((m) => m.msg?.t === 'widget_event')?.msg, { t: 'widget_event', id: 'w1', data: { pick: 'export' } });
  assert.equal(messages.filter((m) => m.t === 'bounds').at(-1).rects.length, 1);
  await overlay.screenshot({ path: path.join(shots, 'web-overlay-widget.png') });
  await send(overlay, { t: 'widget_close', id: 'w1' });
  assert.equal(await overlay.locator('.widget').count(), 0);
});
await test('widgets: no network by any route', async () => {
  const url = `${base}/leak`;
  await send(overlay, { t: 'widget', id: 'evil', html: `<img src="${url}-img"><link rel="stylesheet" href="${url}-css"><script src="${url}-js"></script>
    <form action="${url}-form" id="f"></form><iframe src="${url}-frame"></iframe>
    <script>fetch('${url}-fetch').catch(()=>{}); try{new WebSocket('${url.replace('http', 'ws')}-ws')}catch{}; navigator.sendBeacon?.('${url}-beacon');
    try{f.submit()}catch{}; try{open('${url}-open')}catch{}; try{parent.location='${url}-parent'}catch{}; try{top.location='${url}-top'}catch{}
    dive.send('by itself');
    addEventListener('click', ()=>dive.send({rtc: typeof RTCPeerConnection, parent: (()=>{try{return parent.document.title}catch{return 'blocked'}})()}), {once:true});
    setTimeout(()=>{ location.href='${url}-nav'; }, 900);</script>` });
  await overlay.waitForTimeout(400);
  assert.ok(!(await sent(overlay)).some((m) => m.msg?.id === 'evil'), 'a widget nobody touched spoke');
  await overlay.locator('.widget iframe').click({ position: { x: 8, y: 8 } }); // its middle is the blocked frame
  await overlay.waitForTimeout(1000);
  assert.deepEqual(hits, []);
  const event = (await sent(overlay)).find((m) => m.msg?.id === 'evil');
  assert.deepEqual(event.msg.data, { rtc: 'undefined', parent: 'blocked' });
  await send(overlay, { t: 'widget_close', id: 'evil' });
});

await test('ink: a small shape is drawn within a quarter of a second', async () => {
  const longest = async (id, shapes) => {
    await send(overlay, { t: 'draw', id, shapes });
    const ms = await overlay.evaluate(() => Math.max(...document.getAnimations().map((a) => Number(a.effect?.getComputedTiming().endTime))));
    await send(overlay, { t: 'erase', id });
    await overlay.waitForTimeout(250);
    return ms;
  };
  const circle = await longest('o', [{ k: 'circle', x: 300, y: 300, r: 30 }]);
  const cross = await longest('x', [{ k: 'path', d: 'M270 270L330 330' }, { k: 'path', d: 'M330 270L270 330' }]);
  assert.ok(circle <= 250 && cross <= 250, `circle ${circle} ms, cross ${cross} ms`);
});

// ---- what the agent says, written by its cursor
const ANSWER = 'Your battery is at **82%**, about 5 hours left:\n\n- [Chrome](https://example.com), with `18` tabs\n- A *video call*\n\nClose it?';
const PLAIN = 'Your battery is at 82%, about 5 hours left:\nChrome, with 18 tabs\nA video call\nClose it?';
// What can be seen of it: all the words that have come are there, and those that are still to be written are marked see-through.
const written = () => answer.evaluate(() => {
  const note = /** @type {HTMLElement} */ (document.querySelector('.note')), veil = /** @type {any} */ (CSS).highlights.get('ahead');
  if (note.hidden || note.style.visibility === 'hidden') return '';
  const [ahead] = /** @type {Range[]} */ ([...veil]);
  return [...note.querySelectorAll('.lines > div')].map((line) => {
    let seen = '';
    const walk = document.createTreeWalker(line, NodeFilter.SHOW_TEXT);
    for (let n; (n = /** @type {Text | null} */ (walk.nextNode())); ) for (let i = 0; i < n.data.length; i++) if (!ahead?.isPointInRange(n, i)) seen += n.data[i];
    return seen;
  }).filter(Boolean).join('\n');
});
// Where the dot is, and where the letters to come begin: both at the same moment.
const pen = () => answer.evaluate(() => {
  const c = /** @type {HTMLElement} */ (document.querySelector('#cursor')), [r] = /** @type {any} */ (CSS).highlights.get('ahead');
  return [new DOMMatrix(getComputedStyle(c).transform).e, ...[...(r?.getClientRects() ?? [])].slice(0, 2).map((b) => b.left)];
});
const noteBox = () => answer.locator('.note .bubble').boundingBox();
const dot = () => answer.evaluate(() => { const c = /** @type {HTMLElement} */ (document.querySelector('#cursor')); const m = new DOMMatrix(getComputedStyle(c).transform); return c.hidden ? null : [m.e, m.f]; });
await test('answer: the cursor writes it where the core says, keeps up, and never shows markup', async () => {
  await send(answer, { t: 'host', bead: [614, 8, 52, 52] });
  await send(answer, { t: 'state', mode: 'thinking' });
  const sizes = [3, 11, 2, 19, 5, 7, 31, 4];
  for (let at = 0, i = 0; at < ANSWER.length; at += sizes[i % sizes.length], i++) {
    await send(answer, { t: 'say_delta', text: ANSWER.slice(at, at + sizes[i % sizes.length]), start: at === 0, at: [700, 420, 420] });
    await answer.waitForTimeout(25);
    assert.ok(!/[*`[\]]|https/.test(await written()), `markup showing: ${await written()}`);
  }
  const [x, ...next] = await pen();
  assert.ok(!next.length || next.some((end) => Math.abs(x - end) < 40), `the dot is at ${x}, the letters to come begin at ${next}`);
  await answer.screenshot({ path: path.join(shots, 'web-note-writing.png') });
  await answer.waitForTimeout(500);
  assert.ok((await written()).includes('Close'), `behind: ${await written()}`);
  await answer.locator('.note .lines > div').first().evaluate((e) => { e.dataset.mine = '1'; });
  await send(answer, { t: 'say', text: ANSWER, tone: 'done' });
  await answer.waitForTimeout(500);
  assert.equal((await written()).replace(/ +$/gm, ''), PLAIN);
  assert.equal(await answer.locator('.note .lines > div[data-mine]').count(), 1, 'the answer was redrawn');
  const box = await noteBox();
  assert.ok(box && Math.abs(box.x - 700) < 2 && Math.abs(box.y - 420) < 2 && box.width <= 420, JSON.stringify(box));
  await send(answer, { t: 'state', mode: 'idle' });
  await answer.waitForTimeout(1300);
  assert.equal(await dot(), null, 'the cursor did not go home');
});
await test('answer: the same words again change where they stand; the next thing done wipes them once they are read', async () => {
  const before = await noteBox();
  await send(answer, { t: 'state', mode: 'thinking' });
  await answer.waitForTimeout(400);
  assert.ok(await answer.locator('.note').isVisible(), 'the request may be about it');
  await send(answer, { t: 'say', text: ANSWER, tone: 'done', color: 'red', size: 22 });
  await answer.waitForTimeout(900);
  // On the dark bubble red is made light enough to read, and stays red.
  const [r, g, b] = (await answer.locator('.note .text').evaluate((e) => getComputedStyle(e).color)).match(/\d+/g)?.map(Number) ?? [];
  assert.ok(r === 255 && g === b && g > 60 && g < 120, `${[r, g, b]}`);
  const after = await noteBox();
  assert.ok(before && after && after.x === before.x && after.y === before.y && after.height > before.height);
  // The same as it really comes, piece by piece, and much bigger: still there, only wider.
  await send(answer, { t: 'say_delta', text: ANSWER.slice(0, 9), start: true, color: 'red', size: 34, at: [40, 500, 440] });
  await send(answer, { t: 'say_delta', text: ANSWER.slice(9) });
  await answer.waitForTimeout(100);
  assert.deepEqual(await noteBox(), after, 'it started over');
  await send(answer, { t: 'say', text: ANSWER, tone: 'done', color: 'red', size: 34 });
  await answer.waitForTimeout(900);
  const big = await noteBox();
  assert.ok(big && big.width > 600 && big.x <= after.x && big.x + big.width <= 1280 && Math.abs(big.y - after.y) < 200, JSON.stringify([after, big]));
  await send(answer, { t: 'state', mode: 'idle' });
  await send(answer, { t: 'state', mode: 'thinking' });
  await send(answer, { t: 'cursor', x: 300, y: 300, ms: 0, act: 'click' });
  await answer.waitForTimeout(600);
  assert.ok(await answer.locator('.note').isVisible(), 'gone before anyone could read it');
  await answer.waitForTimeout(6500);
  assert.ok(await answer.locator('.note').isHidden(), 'still there after it was read');
  await send(answer, { t: 'state', mode: 'idle' });
});
await test('answer: the next one waits until this one is read, whole or in pieces; what is taken back meanwhile is never seen', async () => {
  const shown = async () => (await written()).trim();
  await send(answer, { t: 'say', text: 'Six words that take a moment.', n: 11, at: [100, 300, 400] });
  await answer.waitForTimeout(700);
  await send(answer, { t: 'say_delta', text: 'Never', start: true, n: 12, at: [100, 300, 400] });
  await send(answer, { t: 'erase', id: 'say' });
  await send(answer, { t: 'say_delta', text: 'The sec', start: true, n: 13, at: [500, 300, 400] });
  await send(answer, { t: 'say_delta', text: 'ond one' });
  await send(answer, { t: 'say', text: 'The second one.', n: 13 });
  await answer.waitForTimeout(1000);
  assert.equal(await shown(), 'Six words that take a moment.');
  await answer.waitForTimeout(3000);
  assert.equal(await shown(), 'The second one.');
  const boxes = (await sent(answer)).map((m) => m.msg || m).filter((m) => m.t === 'note' && m.box);
  assert.deepEqual([boxes.at(-1).n, boxes.at(-1).box.slice(0, 2)], [13, [500, 300]]);
  assert.ok(!boxes.some((m) => m.n === 12));
  await send(answer, { t: 'erase' });
  await answer.waitForTimeout(400);
});
await test('overlay: text in a font asked for is set in type, as wide as asked or with the room it needs, and `none` fills nothing', async () => {
  const long = 'A long note in large red letters that needs some room to be read well';
  await send(overlay, { t: 'draw', id: 'w', shapes: [
    { k: 'text', text: long, x: 1100, y: 100, size: 44, w: 700, color: 'red', font: 'serif' },
    { k: 'text', text: long, x: 1150, y: 400, size: 44, font: 'Handy Name' },
    { k: 'text', text: 'Bare', x: 100, y: 600, font: 'mono', fill: 'none' },
  ] });
  await overlay.waitForTimeout(400);
  const boxes = await overlay.locator('.typed').evaluateAll((all) => all.map((e) => { const r = e.getBoundingClientRect(); return [r.x, r.y, r.width, r.right]; }));
  assert.equal(boxes.length, 3, 'not all set in type');
  assert.equal(await overlay.locator('.callout').count(), 0);
  const wide = await overlay.evaluate(() => innerWidth);
  assert.ok(boxes[0][2] > 600 && boxes[1][2] > 380 && boxes.every((b) => b[3] <= wide - 15), JSON.stringify(boxes));
  assert.equal(boxes[2][0], 100);
  await send(overlay, { t: 'erase', id: 'w' });
  await overlay.waitForTimeout(300);
});
await test('answer: a look that comes after the words widens the column for larger letters', async () => {
  const text = 'These words were already being written before their look was known to anyone at all';
  await send(answer, { t: 'say_delta', text, start: true, n: 51, at: [100, 300, 400] });
  await answer.waitForTimeout(900);
  await send(answer, { t: 'say', text, n: 51, tone: 'done', size: 44, color: 'red', at: [100, 300, 900] });
  await answer.waitForTimeout(1500);
  const box = await answer.locator('.note .text').boundingBox();
  assert.ok(box && box.width > 600 && Math.abs(box.x - 116) < 2, JSON.stringify(box));
  await send(answer, { t: 'erase' });
  await answer.waitForTimeout(400);
});
await test('answer: how long a text takes to read follows from all of it, as the core counts', async () => {
  const texts = ['Done.', 'word '.repeat(40), 'word '.repeat(200), 'Run `cargo build --release` in /home/me/project/core\nthen 4111222233334444', 'See [the page](https://a.org/very/long/address?x=1) **now**', '图书馆九点开门'];
  assert.deepEqual(await answer.evaluate((all) => all.map((t) => /** @type {any} */ (window).Note.reading(t)), texts), [2000, 13200, 61200, 5925, 2400, 2250]);
});
await test('answer: once a letter of it can be seen it stays there: what comes later changes only its ground, unless it is asked to move', async () => {
  const text = 'It begins short and then goes on for quite a bit longer than anyone expected it to';
  const first = () => answer.locator('.note .lines > div').first().boundingBox();
  // While not a letter can be seen yet, the place that suits all of it is taken.
  await send(answer, { t: 'say_delta', text: text.slice(0, 20), start: true, n: 21, at: [100, 300, 200], plain: true });
  await answer.waitForTimeout(240);
  assert.equal(await written(), '', 'the first letter did not wait for the rest');
  await send(answer, { t: 'say', text, n: 21, at: [600, 100, 420], plain: true });
  await answer.waitForFunction(() => /** @type {any} */ (window).CSS.highlights.get('ahead').size === 0, null, { timeout: 2000 });
  await answer.waitForTimeout(300);
  let at = await first();
  assert.ok(at && Math.abs(at.x - 616) < 2 && Math.abs(at.y - 111) < 2, JSON.stringify(at));
  // Another place for words that are seen is not taken, only its ground; and a slow one grows downwards from where it began.
  await send(answer, { t: 'say_move', plain: false });
  await answer.waitForTimeout(300);
  assert.ok(await answer.locator('.note .bubble').isVisible(), 'no bubble when something came up');
  assert.deepEqual(await first(), at, 'it moved');
  await send(answer, { t: 'erase' });
  await answer.waitForTimeout(400);
  await send(answer, { t: 'say_delta', text: 'Slow words ', start: true, n: 22, at: [100, 700, 300] });
  await answer.waitForTimeout(600);
  at = await first();
  for (let i = 0; i < 6; i++) await send(answer, { t: 'say_delta', text: 'and more of them come while it is read ', at: [600, 100, 420] });
  await send(answer, { t: 'say', text: 'Slow words ' + 'and more of them come while it is read '.repeat(6), n: 22, at: [600, 100, 420] });
  await answer.waitForTimeout(1500);
  const box = await answer.locator('.note .text').boundingBox();
  const now = await first(), scrolled = await answer.locator('.note .text').evaluate((e) => e.scrollTop);
  assert.ok(box && at && now && now.x === at.x && box.y === at.y && box.y + box.height <= 800, JSON.stringify({ at, now, box }));
  assert.ok(scrolled > 0, 'the newest words are below the screen');
  // "Move it there".
  await send(answer, { t: 'say', text: 'Slow words ' + 'and more of them come while it is read '.repeat(6), n: 23, at: [40, 100, 600], size: 17 });
  await answer.waitForTimeout(1200);
  at = await answer.locator('.note .text').boundingBox();
  assert.ok(at && Math.abs(at.x - 56) < 2 && Math.abs(at.y - 111) < 2, JSON.stringify(at));
  await send(answer, { t: 'erase' });
  await answer.waitForTimeout(400);
});
await test('answer: whole, plain, without a place: under the bead, then away by itself; a question stays', async () => {
  await send(answer, { t: 'say', text: 'Done.', tone: 'done', plain: true, dark: false });
  await answer.waitForTimeout(600);
  const box = await answer.locator('.note .text').boundingBox();
  assert.ok(box && box.y > 60 && box.y < 120 && box.x > 400 && box.x < 700, JSON.stringify(box));
  assert.ok(await answer.locator('.note .bubble').isHidden());
  await answer.waitForTimeout(6400);
  assert.ok(await answer.locator('.note').isHidden(), 'never went');
  await send(answer, { t: 'say', text: 'Send it? Say yes or no.', tone: 'ask' });
  await answer.waitForTimeout(6500);
  assert.ok(await answer.locator('.note').isVisible());
  await send(answer, { t: 'erase' });
  await answer.waitForTimeout(400);
  assert.ok(await answer.locator('.note').isHidden());
});
await test('answer: as wide as asked, without a bubble over anything, in another font, with no word left alone', async () => {
  await send(answer, { t: 'say', text: 'I am writing right across your whole screen in big red letters', n: 31, at: [40, 300, 1200], bare: true, plain: false, dark: false, color: '#ff2222', size: 36, font: 'serif' });
  await answer.waitForTimeout(1300);
  const text = answer.locator('.note .text'), box = await text.boundingBox();
  assert.ok(box && box.width > 900 && box.height < 60, JSON.stringify(box));
  assert.ok(await answer.locator('.note .bubble').isHidden());
  const style = await text.evaluate((e) => { const c = getComputedStyle(e); return { font: c.fontFamily, color: c.color, edge: parseFloat(c.webkitTextStrokeWidth) }; });
  assert.ok(/Serif/.test(style.font) && style.color === 'rgb(255, 34, 34)' && style.edge > 2, JSON.stringify(style));
  await send(answer, { t: 'erase' });
  await answer.waitForTimeout(400);
  await send(answer, { t: 'say', text: 'These are a few words that take two lines here, and no more', n: 32, at: [40, 300, 440] });
  await answer.waitForTimeout(1200);
  const lines = await answer.locator('.note .lines > div').evaluate((e) => {
    const r = document.createRange(), ends = new Map();
    r.selectNodeContents(e);
    for (const b of r.getClientRects()) ends.set(Math.round(b.top), Math.max(ends.get(Math.round(b.top)) ?? 0, b.width));
    return [...ends.values()];
  });
  assert.ok(lines.length === 2 && lines[1] > lines[0] * 0.7, JSON.stringify(lines));
  await send(answer, { t: 'erase' });
  await answer.waitForTimeout(400);
});
await test('answer: a very long one stays on the screen and can be scrolled', async () => {
  const long = 'Supercalifragilisticexpialidocious_'.repeat(8) + ' and then a very long answer that keeps going '.repeat(90);
  await send(answer, { t: 'say', text: long, tone: 'warn', at: [900, 600, 420] });
  await answer.waitForTimeout(1600);
  const box = await noteBox();
  assert.ok(box && box.y >= 0 && box.y + box.height <= 800 && box.x + box.width <= 1280, JSON.stringify(box));
  assert.equal((await sent(answer)).filter((m) => m.t === 'bounds').at(-1).rects.length, 1, 'it takes no clicks, so it can not be scrolled');
  await send(answer, { t: 'erase' });
  await answer.waitForTimeout(400);
});
await test('cursor: a real action always comes before the writing', async () => {
  await send(answer, { t: 'state', mode: 'acting' });
  await send(answer, { t: 'say_delta', text: 'Working on the first of them, and then on all of the others after that, one by one', start: true, at: [100, 500, 420] });
  await answer.waitForTimeout(350);
  await send(answer, { t: 'cursor', x: 1000, y: 200, act: 'click' });
  await answer.waitForFunction(() => { const m = new DOMMatrix(getComputedStyle(/** @type {Element} */ (document.querySelector('#cursor'))).transform); return Math.abs(m.e - 1000) < 2 && Math.abs(m.f - 200) < 2; }, null, { timeout: 1000 });
  await answer.waitForTimeout(120);
  await answer.screenshot({ path: path.join(shots, 'web-cursor.png'), clip: { x: 900, y: 100, width: 200, height: 200 } });
  await send(answer, { t: 'erase' });
  await send(answer, { t: 'state', mode: 'idle' });
});
await test('bead and cursor: what the host gets is what the page would show', async () => {
  // As in the host: finished pixels, blue first and as faint as they are see-through.
  const page = await browser.newPage();
  await page.addInitScript(() => { const w = /** @type {any} */ (window); w.out = []; w.__DIVE_HOST__ = (m) => w.out.push(JSON.parse(m)); });
  await page.goto(`${base}/answer.html`);
  await send(page, { t: 'host', density: 2, screen: [1536, 864], bead: [742, 40, 52, 52] });
  await send(page, { t: 'cursor', x: 500, y: 400, act: 'click' });
  await page.waitForTimeout(700);
  const last = await page.evaluate(() => {
    const m = /** @type {any} */ (window).out.filter((m) => m.t === 'sprite' && m.name === 'cursor' && m.px).at(-1), px = /** @type {any} */ (Uint8Array).fromBase64(m.px);
    const at = (x, y) => [...px.slice(((y - m.y) * 2 * m.w + (x - m.x) * 2) * 4).slice(0, 4)];
    return { w: m.w, h: m.h, n: px.length, body: at(504, 410), outside: at(m.x, m.y), rings: /** @type {any} */ (window).out.filter((m) => m.name === 'ring').map((m) => !!m.px) };
  });
  assert.deepEqual([last.w, last.h, last.n], [76, 76, 76 * 76 * 4]);
  assert.ok(last.body[3] === 255 && Math.max(...last.body.slice(0, 3)) < 100, `not its dark body: ${last.body}`);
  assert.deepEqual(last.outside, [0, 0, 0, 0]);
  assert.ok(last.rings.length > 5 && last.rings.at(-1) === false && last.rings[0], 'the rings of a click never came or never went');
  await page.close();
});

await test('cursor: no larger than the pointer of the user, its tip on the very spot, black at work and at rest', async () => {
  const page = await browser.newPage();
  await page.addInitScript(() => { const w = /** @type {any} */ (window); w.out = []; w.__DIVE_HOST__ = (m) => w.out.push(JSON.parse(m)); });
  await page.goto(`${base}/answer.html`);
  for (const density of [1, 1.25, 2]) {
    await send(page, { t: 'host', density });
    await send(page, { t: 'state', mode: 'acting' }); // it stays out
    await send(page, { t: 'cursor', x: 500, y: 400, act: 'click' });
    await page.waitForTimeout(900);
    const seen = await page.evaluate((density) => {
      const m = /** @type {any} */ (window).out.filter((m) => m.name === 'cursor' && m.px).at(-1), px = /** @type {any} */ (Uint8Array).fromBase64(m.px);
      let [left, top, right, bottom] = [1e9, 1e9, -1e9, -1e9], blue = 0;
      for (let i = 0; i < m.w * m.h; i++) {
        if (px[i * 4 + 3] < 128) continue;
        const x = m.x + (i % m.w) / density - 500, y = m.y + Math.floor(i / m.w) / density - 400;
        left = Math.min(left, x); top = Math.min(top, y); right = Math.max(right, x + 1 / density); bottom = Math.max(bottom, y + 1 / density);
        if (px[i * 4] > px[i * 4 + 2] + 40) blue++;
      }
      return { left, top, right, bottom, blue };
    }, density);
    // The rim lies around the tip, as thick as it is everywhere.
    assert.ok(Math.abs(seen.left + 1.5) <= 1 && Math.abs(seen.top + 1.5) <= 1, `its tip is off at ${density}: ${JSON.stringify(seen)}`);
    assert.ok(seen.right - seen.left <= 16 && seen.bottom - seen.top <= 22 && seen.bottom - seen.top >= 18, `not the size of a pointer at ${density}: ${JSON.stringify(seen)}`);
    assert.equal(seen.blue, 0);
  }
  await page.close();
});

await test('cursor: a fast flight leaves a streak along its way that fades, a short one none, nor any with reduced motion', async () => {
  const page = await browser.newPage();
  await page.addInitScript(() => { const w = /** @type {any} */ (window); w.out = []; w.__DIVE_HOST__ = (m) => w.out.push(JSON.parse(m)); });
  const fly = async (x, y) => {
    await page.evaluate(() => { /** @type {any} */ (window).out = []; });
    await send(page, { t: 'cursor', x, y, act: 'move' });
    await page.waitForTimeout(1000);
    return page.evaluate(() => /** @type {any} */ (window).out.filter((m) => m.t === 'streak'));
  };
  await page.goto(`${base}/answer.html`);
  await send(page, { t: 'state', mode: 'acting' });
  await fly(200, 600);
  const seen = await fly(1100, 600), ways = seen.slice(0, -1).map((m) => m.way);
  assert.ok(ways.length > 3 && ways.every((w) => w.length) && !seen.at(-1).way, `it never came or never went: ${seen.length}`);
  const most = Math.max(...ways.flat().map((p) => p[3])), all = ways.flat();
  assert.ok(most > 0.2 && most <= 0.55, `${most}`);
  assert.ok(all.every(([x, y]) => x > 180 && x < 1120 && y < 625 && y > 520), 'off the way it took');
  assert.ok(seen.slice(0, -1).every(({ at: [x, y, w, h], way }) => way.every((p) => p[0] - p[2] > x && p[0] + p[2] < x + w && p[1] - p[2] > y && p[1] + p[2] < y + h)), 'outside its window');
  const strong = async (x) => Math.max(0, ...(await fly(x, 600)).flatMap((m) => m.way ?? []).map((p) => p[3]));
  const [mid, near] = [await strong(700), await strong(640)];
  assert.ok(mid > 0 && mid < most, `not stronger the faster it goes: ${mid}, ${most}`);
  assert.equal(near, 0);
  await page.emulateMedia({ reducedMotion: 'reduce' });
  assert.equal((await fly(200, 300)).length, 0);
  await page.close();
});

await test('cursor: however many clicks, each frame is sent to the host once', async () => {
  const page = await browser.newPage();
  await page.addInitScript(() => { const w = /** @type {any} */ (window); w.out = []; w.__DIVE_HOST__ = (m) => w.out.push(JSON.parse(m)); });
  await page.goto(`${base}/answer.html`);
  await send(page, { t: 'state', mode: 'acting' });
  for (let i = 0; i < 6; i++) { await send(page, { t: 'cursor', x: 200 + 90 * i, y: 300, act: 'click' }); await page.waitForTimeout(250); }
  const [rings, frames] = await page.evaluate(() => new Promise((done) => {
    const w = /** @type {any} */ (window);
    w.out = [];
    let n = 0;
    const count = () => { if (++n < 12) return requestAnimationFrame(count); done([w.out.filter((m) => m.name === 'ring').length, n]); };
    requestAnimationFrame(count);
  }));
  assert.ok(rings > 0 && rings <= frames + 1, `${rings} pictures of the rings in ${frames} frames`);
  await page.close();
});

})(), (async () => {
// ---- answers that race each other, and what must stop by itself
const fresh = async () => {
  const page = await open('answer.html', 1280, 800);
  await page.evaluate(() => {
    const w = /** @type {any} */ (window), raf = window.requestAnimationFrame.bind(window);
    w.frames_asked = 0;
    window.requestAnimationFrame = (fn) => { w.frames_asked++; return raf(fn); };
  });
  return page;
};
const noted = async (page) => (await sent(page)).map((m) => m.msg || m).filter((m) => m.t === 'note' && m.box).map((m) => m.n);
const text = (page) => page.evaluate(() => {
  const note = /** @type {HTMLElement} */ (document.querySelector('.note'));
  return note.hidden || note.getAnimations().some((a) => a.playState === 'finished') ? '' : /** @type {HTMLElement} */ (note.querySelector('.text')).innerText.trim();
});
await test('answer: one that ends in a line break is finished too: the core hears where it is, and it leaves', async () => {
  const page = await fresh();
  await send(page, { t: 'say_delta', text: 'All done.\n', start: true, n: 41, at: [100, 300, 400] });
  await page.waitForTimeout(600);
  await send(page, { t: 'say', text: 'All done.', n: 41 });
  await page.waitForTimeout(600);
  assert.deepEqual(await noted(page), [41]);
  await page.waitForTimeout(6000);
  assert.equal(await text(page), '', 'it never went');
  await page.close();
});
await test('answer: one with nothing to show asks for no frames, and keeps nothing else waiting', async () => {
  const page = await fresh();
  await send(page, { t: 'say_delta', text: ' ', start: true, at: [100, 300, 400] });
  await page.waitForTimeout(600);
  const before = await page.evaluate(() => /** @type {any} */ (window).frames_asked);
  await page.waitForTimeout(500);
  assert.equal(await page.evaluate(() => /** @type {any} */ (window).frames_asked), before, 'frames are being requested');
  await page.waitForTimeout(7200); // the end never comes
  await send(page, { t: 'say', text: 'The next one.', at: [100, 300, 400] });
  await page.waitForTimeout(700);
  assert.equal(await text(page), 'The next one.');
  await page.close();
});
await test('answer: one said while the last is being wiped is shown, the same words too', async () => {
  const page = await fresh();
  await send(page, { t: 'say_delta', text: 'Let me have a look at that', start: true, n: 1, at: [100, 300, 400] });
  await page.waitForTimeout(600);
  await send(page, { t: 'erase', id: 'say' });
  await send(page, { t: 'say', text: 'Found it.', n: 2, at: [100, 300, 400] });
  await page.waitForTimeout(800);
  assert.equal(await text(page), 'Found it.');
  await send(page, { t: 'erase' });
  await send(page, { t: 'say', text: 'Found it.', n: 3, at: [100, 300, 400] });
  await page.waitForTimeout(1200);
  assert.equal(await text(page), 'Found it.');
  await page.close();
});
await test('answer: each one that waited gets its turn; taking back the newest keeps the ones before it', async () => {
  const page = await fresh(), at = [100, 300, 400];
  await send(page, { t: 'say', text: 'First.', n: 1, at });
  await send(page, { t: 'say', text: 'Second.', n: 2, at });
  await send(page, { t: 'say', text: 'Third.', n: 3, at });
  await send(page, { t: 'say_delta', text: 'Never', start: true, n: 4, at });
  await send(page, { t: 'erase', id: 'say' });
  await page.waitForTimeout(8000);
  assert.deepEqual(await noted(page), [1, 2, 3]);
  // The one before it came in pieces, the newest whole.
  await send(page, { t: 'say_delta', text: 'Fourth', start: true, n: 5, at });
  await send(page, { t: 'say', text: 'Fourth.', n: 5, at });
  await send(page, { t: 'say', text: 'Never.', n: 6, at });
  await send(page, { t: 'erase', id: 'say' });
  await page.waitForTimeout(3500);
  assert.deepEqual(await noted(page), [1, 2, 3, 5]);
  await page.close();
});
await test('answer: what answers the user, or asks them, does not wait for the last one; clearing drawings leaves words still to be read', async () => {
  const page = await fresh(), at = [100, 300, 400];
  const first = 'A first answer with enough words in it that reading it takes a while.';
  await send(page, { t: 'say', text: first, n: 1, at });
  await page.waitForTimeout(600);
  // The work clears its drawings.
  await send(page, { t: 'erase', keep: true });
  await send(page, { t: 'say', text: 'Second.', n: 2, at });
  await page.waitForTimeout(500);
  assert.equal(await text(page), first);
  // They have said something since: what still waited is out of date.
  await send(page, { t: 'say', text: 'Third.', n: 3, at, now: true });
  await page.waitForTimeout(600);
  assert.equal(await text(page), 'Third.');
  await page.waitForTimeout(3000);
  assert.deepEqual(await noted(page), [1, 3]);
  // Once it could be read, it may go like anything else.
  await send(page, { t: 'erase', keep: true });
  await page.waitForTimeout(400);
  assert.ok(await page.locator('.note').isHidden());
  await page.close();
});
await test('answer: one about to leave stays while its look is changed', async () => {
  const page = await fresh(), at = [100, 300, 400];
  await send(page, { t: 'say', text: 'Look at this.', at });
  await page.waitForTimeout(500);
  await page.evaluate(() => /** @type {any} */ (window).dive.recv({ t: 'cursor', x: 1, y: 1, act: 'idle' }));
  await page.waitForTimeout(5900 - 500); // it is due to leave at 6 s and a little
  await send(page, { t: 'say', text: 'Look at this.', color: 'red', at });
  await page.waitForTimeout(1500);
  assert.equal(await text(page), 'Look at this.', 'gone while it was being changed');
  await page.close();
});
await test('bead: with reduced motion it stays in the page, so nothing is left behind when the window moves', async () => {
  const page = await browser.newPage({ viewport: { width: 360, height: 132 } });
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.addInitScript(() => { const w = /** @type {any} */ (window); w.out = []; w.__DIVE_HOST__ = (m) => w.out.push(JSON.parse(m)); });
  await page.goto(`${base}/panel.html`);
  await page.waitForTimeout(700); // it has arrived
  await send(page, { t: 'state', mode: 'acting' });
  await page.waitForTimeout(400);
  assert.equal(await page.evaluate(() => /** @type {any} */ (window).out.filter((m) => m.name === 'bead' && m.px).length), 0);
  await page.close();
});

await test('cursor: standing still, it is drawn anew when the screen changes its scale', async () => {
  const page = await browser.newPage();
  await page.addInitScript(() => { const w = /** @type {any} */ (window); w.out = []; w.__DIVE_HOST__ = (m) => w.out.push(JSON.parse(m)); });
  await page.goto(`${base}/answer.html`);
  await send(page, { t: 'state', mode: 'acting' });
  await send(page, { t: 'cursor', x: 500, y: 400, act: 'move' });
  await page.waitForTimeout(700);
  await send(page, { t: 'host', density: 1.25 });
  await page.waitForTimeout(100);
  assert.equal(await page.evaluate(() => /** @type {any} */ (window).out.filter((m) => m.name === 'cursor' && m.px).at(-1).w), 48); // 38 of the page's
  // For a user with a larger pointer it is as much larger.
  await send(page, { t: 'host', density: 1.25, pointer: 48 });
  await page.waitForTimeout(100);
  assert.equal(await page.evaluate(() => /** @type {any} */ (window).out.filter((m) => m.name === 'cursor' && m.px).at(-1).w), 95);
  await page.close();
});

await test('cursor: sent somewhere while it is on its way home, it goes there and can be seen', async () => {
  const page = await fresh();
  const where = () => page.evaluate(() => { const c = /** @type {HTMLElement} */ (document.querySelector('#cursor')); const m = new DOMMatrix(getComputedStyle(c).transform); return c.hidden ? null : [Math.round(m.e), Math.round(m.f)]; });
  await send(page, { t: 'cursor', x: 1100, y: 700, act: 'move' });
  await page.waitForTimeout(500);
  await send(page, { t: 'cursor', act: 'idle' });
  await page.waitForFunction(() => { const m = new DOMMatrix(getComputedStyle(/** @type {Element} */ (document.querySelector('#cursor'))).transform); return m.e < 1090; }, null, { polling: 'raf' });
  await send(page, { t: 'cursor', x: 300, y: 600, act: 'move' });
  await page.waitForTimeout(700);
  assert.deepEqual(await where(), [300, 600]);
  await page.close();
});
})(), (async () => {
const panel = await open('panel.html', 360, 132);
await panel.evaluate(() => {
  document.documentElement.style.background = '#e9e6e3';
  const w = /** @type {any} */ (window), raf = window.requestAnimationFrame.bind(window);
  w.frames_asked = 0;
  window.requestAnimationFrame = (fn) => { w.frames_asked++; return raf(fn); };
});
const shot = async (name) => { await panel.waitForTimeout(400); await panel.screenshot({ path: path.join(shots, `web-panel-${name}.png`) }); };
const mode = () => panel.locator('#orb').getAttribute('data-mode');
const beadBox = async () => { await panel.waitForTimeout(450); return JSON.stringify(await panel.locator('#orb').boundingBox()); };
const picture = () => panel.locator('#bead').evaluate((c) => /** @type {HTMLCanvasElement} */ (c).toDataURL());
const animating = () => panel.evaluate(() => document.getAnimations().filter((a) => a.playState === 'running').length);
const frames = () => panel.evaluate(() => /** @type {any} */ (window).frames_asked);
const messages = async () => (await sent(panel)).map((m) => m.msg || m);

await test('bead: a circle that never moves or grows; its states show inside it, and nothing about the work', async () => {
  await send(panel, { t: 'host', connected: true });
  await panel.mouse.move(0, 131);
  const still = await beadBox(), resting = await picture();
  const { width, height } = JSON.parse(still);
  assert.deepEqual([width, height, await panel.locator('#orb').evaluate((e) => getComputedStyle(e).borderRadius)], [52, 52, '50%']);
  await send(panel, { t: 'state', mode: 'listening' });
  for (let i = 0; i < 12; i++) { await send(panel, { t: 'level', v: 0.75 }); await panel.waitForTimeout(30); }
  assert.equal(await mode(), 'listening');
  const talking = await picture();
  assert.notEqual(talking, resting, 'nothing moves with the voice');
  assert.equal(await beadBox(), still);
  await panel.screenshot({ path: path.join(shots, 'web-panel-listening.png') });
  for (const m of ['thinking', 'acting']) {
    await send(panel, { t: 'state', mode: m, task: 'SECRET TASK' });
    assert.equal(await mode(), 'working');
  }
  await send(panel, { t: 'transcript', text: 'SECRET WORDS', final: true });
  await panel.waitForTimeout(500);
  const one = await picture();
  await panel.waitForTimeout(120);
  assert.notEqual(await picture(), one, 'the work does not show');
  assert.equal(await beadBox(), still);
  assert.equal((await panel.locator('body').innerText()).trim(), '');
  await shot('working');
  await panel.locator('#orb').click();
  assert.ok((await messages()).some((m) => m.t === 'stop'));
  assert.ok(await panel.locator('#ask').isHidden());
  await send(panel, { t: 'state', mode: 'idle' });
  await shot('idle');
});
await test('bead: what it is after stands under it while it works, and moves nothing', async () => {
  const still = await beadBox();
  await send(panel, { t: 'state', mode: 'acting' });
  await send(panel, { t: 'goal', text: 'winning the game' });
  await shot('goal');
  const goal = panel.locator('#goal'), orb = JSON.parse(still), box = await goal.boundingBox();
  assert.equal(await goal.innerText(), 'winning the game');
  assert.ok(box && box.y >= orb.y + orb.height && Math.abs(box.x + box.width / 2 - orb.x - orb.width / 2) < 1.5, JSON.stringify({ box, orb }));
  assert.equal(await beadBox(), still);
  assert.ok((await sent(panel)).some((m) => m.t === 'bounds' && m.rects.length === 2), 'the window is not cut to it');
  await send(panel, { t: 'goal', text: 'x'.repeat(200) });
  assert.ok(((await goal.boundingBox())?.width ?? 999) <= 220);
  await send(panel, { t: 'goal', text: '' });
  assert.ok(await goal.isHidden());
  await send(panel, { t: 'state', mode: 'idle' });
});
await test('your own voice: its buttons are reported where they end up, not where they are while the panel unfolds', async () => {
  await send(panel, { t: 'clone', state: 'ready', text: 'Read me.', have: false });
  const told = (await sent(panel)).filter((m) => m.t === 'bounds').at(-1).controls.find((c) => c.id === 'clone-rec').rect;
  await panel.waitForTimeout(500);
  const box = await panel.locator('#clone-rec').boundingBox();
  assert.ok(box && Math.hypot(told[0] - box.x, told[1] - box.y) < 2 && Math.abs(told[2] - box.width) < 2, JSON.stringify({ told, box }));
  await send(panel, { t: 'clone', state: '' });
});
await test('bead: idle does nothing at all', async () => {
  await panel.mouse.move(0, 131);
  await panel.waitForTimeout(900);
  const before = await frames();
  await send(panel, { t: 'level', v: 0.9 });
  await panel.waitForTimeout(400);
  assert.equal(await animating(), 0);
  assert.equal(await frames(), before, 'frames are being requested');
});
await test('bead: the cursor in it is centred by its weight, and never turns blue before it has melted', async () => {
  const seen = await panel.evaluate(() => [1, 1.25, 2].map((ratio) => {
    const o = new (/** @type {any} */ (window).Orb)(document.createElement('canvas'), 52), of = (/** @type {CanvasRenderingContext2D} */ g) => g.getImageData(0, 0, o.canvas.width, o.canvas.width).data;
    o.scale(ratio);
    const n = o.canvas.width, a = of(o.arrow.getContext('2d'));
    let x = 0, y = 0, all = 0;
    for (let i = 0; i < n * n; i++) if (a[i * 4 + 3] > 200) { x += i % n + 0.5; y += Math.floor(i / n) + 0.5; all++; }
    // On its way into the liquid: how much of it is blue while it still looks like a cursor.
    const melting = [0, 0.1, 0.2, 0.3, 0.4].map((much) => { o.mode = 'listening'; o.talk = much; o.paint(); const d = of(o.ctx); let blue = 0; for (let i = 0; i < n * n; i++) if (d[i * 4 + 3] > 200 && d[i * 4 + 2] > d[i * 4] + 40) blue++; return blue; });
    return { x: x / all / n * 52 - 26, y: y / all / n * 52 - 26, melting };
  }));
  for (const { x, y, melting } of seen) {
    assert.ok(Math.hypot(x, y) < 0.6, `${x}, ${y} from the middle`);
    assert.deepEqual(melting, [0, 0, 0, 0, 0]);
  }
});
await test('bead and cursor: each part takes the colour it is given, and its own again', async () => {
  const count = () => panel.evaluate(() => {
    const seen = (mode) => {
      const o = new (/** @type {any} */ (window).Orb)(document.createElement('canvas'), 52), n = o.canvas.width;
      o.dress(/** @type {any} */ (window).worn); o.mode = mode; o[mode === 'working' ? 'work' : 'talk'] = mode === 'idle' ? 0 : 1; o.paint();
      const d = o.ctx.getImageData(0, 0, n, n).data, all = { red: 0, green: 0, blue: 0, black: 0 };
      for (let i = 0; i < d.length; i += 4) {
        if (d[i + 3] < 60) continue;
        const [r, g, b] = d.slice(i, i + 3);
        if (Math.max(r, g, b) < 60) { if (d[i + 3] > 200) all.black++; } else if (r > Math.max(g, b) + 40) all.red++; else if (g > Math.max(r, b) + 40) all.green++; else if (b > Math.max(r, g) + 40) all.blue++;
      }
      return all;
    };
    return { idle: seen('idle'), working: seen('working') };
  });
  const wear = async (/** @type {any} */ colors) => { await send(panel, { t: 'host', colors }); await panel.evaluate((c) => { /** @type {any} */ (window).worn = c; }, colors); return count(); };
  const own = await wear({});
  assert.ok(own.idle.black > 60 && own.idle.blue < 5 && own.idle.green < 5 && own.working.blue > 300, JSON.stringify(own));
  const dyed = await wear({ orb: '#18a058', cursor: '#e5484d' });
  assert.ok(dyed.idle.red > 60 && dyed.idle.green > 1000 && dyed.idle.black < 40 && dyed.working.blue > 300, JSON.stringify(dyed));
  const drink = await wear({ liquid: '#e5484d' });
  assert.ok(drink.idle.black > 60 && drink.idle.red < 5 && drink.working.red > 300 && drink.working.blue < 40, JSON.stringify(drink));
  assert.deepEqual(await wear({}), own);
});
await test('bead: at work a drop leaps out of a pool and dives back; with reduced motion the pool lies still', async () => {
  // Where the liquid is, `s` seconds into the work: how much of it in the upper half, the lower, and the whole picture.
  const at = (page, s) => page.evaluate((s) => {
    const o = new (/** @type {any} */ (window).Orb)(document.createElement('canvas'), 52);
    o.mode = 'working'; o.work = 1; o.from = 0; o.phase = s; o.paint();
    const n = o.canvas.width, d = o.ctx.getImageData(0, 0, n, n).data, wet = [0, 0];
    for (let i = 0; i < n * n; i++) if (d[i * 4 + 3] > 60 && d[i * 4 + 2] > 200 && d[i * 4] < 120) wet[i < (n * n) / 2 ? 0 : 1]++;
    return { up: wet[0], down: wet[1], picture: o.canvas.toDataURL() };
  }, s);
  const pool = await at(panel, 0), apex = await at(panel, 0.3 + 0.6), next = await at(panel, 0.3 + 1.65 + 0.6);
  assert.ok(pool.up === 0 && pool.down > 500, `no pool: ${pool.up} above, ${pool.down} below`);
  assert.ok(apex.up > 20 && next.up > 20, `no drop in the air: ${apex.up}, ${next.up}`);
  assert.notEqual(apex.picture, next.picture, 'one dive is just like the last');
  const still = await browser.newPage({ viewport: { width: 360, height: 132 } });
  await still.emulateMedia({ reducedMotion: 'reduce' });
  await still.goto(`${base}/panel.html`);
  await send(still, { t: 'state', mode: 'acting' });
  await still.waitForTimeout(300);
  const one = await still.locator('#bead').evaluate((c) => /** @type {HTMLCanvasElement} */ (c).toDataURL());
  await still.waitForTimeout(900);
  assert.equal(await still.locator('#bead').evaluate((c) => /** @type {HTMLCanvasElement} */ (c).toDataURL()), one);
  await still.close();
});
await test('bead: end of speech brings it to rest', async () => {
  await send(panel, { t: 'vad', speaking: true });
  await send(panel, { t: 'state', mode: 'listening' });
  await send(panel, { t: 'vad', speaking: false });
  await panel.waitForTimeout(800);
  assert.equal(await mode(), 'idle');
});
await test('bead: a click opens the field; microphone and quit are there', async () => {
  assert.ok(await panel.locator('#input').isHidden());
  await panel.locator('#orb').click();
  await panel.keyboard.type('draw a circle around the save button');
  await shot('typing');
  await panel.keyboard.press('Enter');
  assert.deepEqual((await messages()).find((m) => m.t === 'text'), { t: 'text', text: 'draw a circle around the save button' });
  assert.ok(await panel.locator('#input').isHidden());
  await panel.locator('#orb').click();
  await panel.locator('#mic').click();
  assert.ok((await messages()).some((m) => m.t === 'mic' && m.on === false));
  await shot('muted');
  await panel.keyboard.press('Escape');
  await panel.locator('#orb').click({ button: 'right' });
  assert.equal((await messages()).filter((m) => m.t === 'mic').at(-1).on, true);
  await panel.locator('#orb').click();
  await panel.locator('#quit').click();
  await panel.waitForTimeout(400);
  assert.ok((await messages()).some((m) => m.t === 'quit'));
});
})()]);

await test('no page errors', () => assert.deepEqual(errors, []));
await browser.close();
server.close();
console.log(`${passed} passed${process.exitCode ? ', some FAILED' : ''}`);
