// Measures Claude Code CLI latency: process start, warm-turn first token, first tool call, turn end.
// Usage: bun bench/cli-latency.mjs <model> <turns>
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";
import { writeFileSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const model = process.argv[2] ?? "haiku";
const turns = Number(process.argv[3] ?? 3);
const effort = process.argv[4] ?? "low";
const mcpPath = join(here, ".fake-mcp.json");
writeFileSync(mcpPath, JSON.stringify({ mcpServers: { cu: { command: process.execPath, args: [join(here, "fake-mcp.mjs")] } } }));

const prompts = [
  "Open youtube.com.",
  "Click the search box at 640,120 and type MKBHD.",
  "Open https://www.youtube.com/@mkbhd/videos.",
  "Click the first video at 300,400.",
];
const t = () => performance.now();
const start = t();
const child = spawn("claude", [
  "--print", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--include-partial-messages",
  "--model", model, "--effort", effort,
  "--mcp-config", mcpPath, "--strict-mcp-config", "--setting-sources", "",
  "--allowedTools", "mcp__cu__*", "--disallowedTools", "Bash", "Edit", "Write", "Read", "Glob", "Grep", "WebSearch", "WebFetch", "Task", "NotebookEdit", "TodoWrite",
  "--system-prompt", "You control a computer through the cu tools. Act immediately with tool calls. Never explain. Reply with at most 3 words after acting.",
], { env: { ...process.env, ENABLE_TOOL_SEARCH: "false" }, stdio: ["pipe", "pipe", "pipe"] });
let stderr = ""; child.stderr.on("data", (d) => (stderr += d));
const rl = createInterface({ input: child.stdout });
let turn = -1, sent = 0, marks = {}, results = [];
let initAt = /** @type {number | null} */ (null);
function sendTurn() {
  turn++; marks = {}; sent = t();
  child.stdin.write(JSON.stringify({ type: "user", message: { role: "user", content: prompts[turn % prompts.length] } }) + "\n");
}
rl.on("line", (line) => {
  let m; try { m = JSON.parse(line); } catch { return; }
  if (m.type === "system" && m.subtype === "init" && initAt === null) initAt = t() - start;
  if (turn < 0) return;
  const ev = m.event;
  if (m.type === "stream_event" && ev) {
    if (ev.type === "message_start" && marks.firstEvent === undefined) marks.firstEvent = t() - sent;
    if (ev.type === "content_block_start" && ev.content_block?.type === "tool_use" && marks.toolStart === undefined) marks.toolStart = t() - sent;
    if (ev.type === "content_block_start" && ev.content_block?.type === "thinking" && marks.thinkStart === undefined) marks.thinkStart = t() - sent;
    if (ev.type === "content_block_delta" && ev.delta?.type === "text_delta" && marks.firstText === undefined) marks.firstText = t() - sent;
  }
  if (m.type === "assistant" && m.message?.content?.some((c) => c.type === "tool_use") && marks.toolComplete === undefined) marks.toolComplete = t() - sent;
  if (m.type === "user" && marks.toolResult === undefined) marks.toolResult = t() - sent;
  if (m.type === "result") {
    marks.done = t() - sent; marks.apiMs = m.duration_api_ms; marks.turns = m.num_turns;
    results.push(Object.fromEntries(Object.entries(marks).map(([k, v]) => [k, typeof v === "number" ? Math.round(v) : v])));
    if (turn + 1 < turns) sendTurn(); else { child.stdin.end(); }
  }
});
child.on("exit", () => {
  console.log(JSON.stringify({ model, effort, processToInitMs: initAt && Math.round(initAt), turns: results }, null, 1));
  if (!results.length) console.error(stderr.slice(-2000));
});
// Send the first turn right away: the CLI queues stdin until it is ready, so this measures cold-start cost too.
sendTurn();
