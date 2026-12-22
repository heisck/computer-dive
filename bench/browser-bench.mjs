// Measures browser-side costs for the YouTube task: page loads, text screen description vs screenshot, and the
// deterministic execution floor (no model) for: open MKBHD's channel -> latest video -> seek to most-replayed part.
import { chromium } from "playwright-core";
import { homedir } from "node:os";
import { mkdtempSync } from "node:fs";
import { join } from "node:path";

const exe = join(homedir(), ".cache/ms-playwright/chromium-1255/chrome-linux64/chrome");
const t = () => performance.now();
const ms = (a) => Math.round(t() - a);
const out = {};
let a = t();
const ctx = await chromium.launchPersistentContext(process.env.PROFILE ?? mkdtempSync(join(process.env.SCRATCH ?? "/tmp", "cd-prof-")), {
  executablePath: exe, headless: false, viewport: { width: 1280, height: 800 }, args: ["--ozone-platform=wayland"],
});
const page = ctx.pages()[0] ?? await ctx.newPage();
out.launchMs = ms(a);
const cdp = await ctx.newCDPSession(page);

// Compact text description of what is visible: role, name, box. This is the "describe the screen" idea for the web.
const describe = () => page.evaluate(() => {
  const sel = "a,button,input,textarea,select,[role=button],[role=link],[role=tab],[role=menuitem],[role=slider],[role=searchbox],h1,h2,h3,yt-formatted-string#video-title";
  const lines = []; const seen = new Set();
  for (const el of /** @type {NodeListOf<HTMLElement>} */ (document.querySelectorAll(sel))) {
    const r = el.getBoundingClientRect();
    if (r.width < 2 || r.height < 2 || r.bottom < 0 || r.top > innerHeight || r.right < 0 || r.left > innerWidth) continue;
    const name = (el.getAttribute("aria-label") || el.innerText || el.getAttribute("title") || el.getAttribute("placeholder") || "").trim().replace(/\s+/g, " ").slice(0, 70);
    if (!name && !["INPUT", "TEXTAREA"].includes(el.tagName)) continue;
    const key = `${name}@${Math.round(r.x)},${Math.round(r.y)}`; if (seen.has(key)) continue; seen.add(key);
    const role = el.getAttribute("role") || el.tagName.toLowerCase();
    lines.push(`${role} "${name}" ${Math.round(r.x)},${Math.round(r.y)},${Math.round(r.width)}x${Math.round(r.height)}`);
  }
  return lines.join("\n");
});

a = t(); await page.goto("https://www.youtube.com/@mkbhd/videos", { waitUntil: "domcontentloaded" }); out.channelDomContentLoadedMs = ms(a);
a = t(); await page.waitForSelector("ytd-rich-item-renderer a.ytLockupMetadataViewModelTitle", { timeout: 20000 }); out.channelFirstVideoVisibleMs = ms(a);

for (let i = 0; i < 2; i++) { a = t(); const d = await describe(); out[`describeMs_${i}`] = ms(a); out.describeChars = d.length; out.describeApproxTokens = Math.round(d.length / 4); out.describeSample = d.split("\n").slice(0, 25).join("\n"); }
a = t(); const ax = await cdp.send("Accessibility.getFullAXTree"); out.fullAXTreeMs = ms(a); out.fullAXTreeNodes = ax.nodes.length; out.fullAXTreeJsonChars = JSON.stringify(ax).length;
a = t(); const png = await page.screenshot({ type: "png" }); out.screenshotPngMs = ms(a); out.screenshotPngKB = Math.round(png.length / 1024);
a = t(); const jpg = await page.screenshot({ type: "jpeg", quality: 60 }); out.screenshotJpegMs = ms(a); out.screenshotJpegKB = Math.round(jpg.length / 1024);
out.claudeImageTokens1280x800 = Math.round(1280 * 800 / 750);

// Execution floor: latest video -> wait for player -> most replayed point from YouTube's heat map -> seek.
a = t();
const first = await page.$eval("ytd-rich-item-renderer a.ytLockupMetadataViewModelTitle", (node) => { const el = /** @type {HTMLAnchorElement} */ (node); return { href: el.href, title: el.getAttribute("title") || el.innerText }; });
await page.locator("ytd-rich-item-renderer a.ytLockupMetadataViewModelTitle").nth(Number(process.env.NTH ?? 0)).click();
await page.waitForSelector("video", { timeout: 20000 });
await page.waitForFunction(() => /** @type {HTMLVideoElement} */ (document.querySelector("video"))?.readyState >= 1 && isFinite(/** @type {HTMLVideoElement} */ (document.querySelector("video")).duration), null, { timeout: 20000 });
out.openLatestVideoMs = ms(a); out.latestVideo = first.title?.trim();
a = t();
await page.hover("#movie_player").catch(() => {}); await page.mouse.move(640, 300); await page.waitForTimeout(50);
await page.hover(".ytp-progress-bar").catch(() => {});
const heat = await page.waitForFunction(() => {
  const ps = [...document.querySelectorAll(".ytp-heat-map-path, .ytp-heat-map-container path, [class*=heat-map] path")];
  const d = ps.map((p) => p.getAttribute("d")).filter(Boolean).join(" ");
  return d || null;
}, null, { timeout: 8000 }).then((h) => h.jsonValue()).catch(() => null);
if (heat) {
  // Path points are "x,y"; smaller y = more replayed. x spans 0..1000 across the video.
  const pts = [...heat.matchAll(/(-?[\d.]+),(-?[\d.]+)/g)].map((m) => [Number(m[1]), Number(m[2])]);
  const maxX = Math.max(...pts.map((p) => p[0]));
  // The opening seconds are always replayed; YouTube's own "Most replayed" label skips them, so skip the first 3%.
  const best = pts.filter((p) => p[0] > maxX * 0.03).reduce((b, p) => (p[1] < b[1] ? p : b));
  const seekTo = await page.evaluate((frac) => { const v = /** @type {HTMLVideoElement} */ (document.querySelector("video")); v.currentTime = v.duration * frac; return v.currentTime; }, best[0] / maxX);
  out.mostReplayedSeekSec = Math.round(seekTo); out.heatMapPoints = pts.length;
} else out.mostReplayed = "heat map not found"; out.heatDebug = await page.evaluate(() => [...document.querySelectorAll("[class*=heat]")].map((e) => /** @type {any} */ (e.className).baseVal ?? e.className).slice(0, 8));
out.findAndSeekMostReplayedMs = ms(a);
console.log(JSON.stringify(out, null, 1));
await ctx.close();
