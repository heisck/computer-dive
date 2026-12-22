// Does a user message written to stream-json stdin DURING a running turn get picked up mid-turn, or only after it ends?
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";
import { writeFileSync } from "node:fs";
import { join, dirname } from "node:path"; import { fileURLToPath } from "node:url";
const here = dirname(fileURLToPath(import.meta.url));
const mcpPath = join(here, ".fake-mcp.json");
writeFileSync(mcpPath, JSON.stringify({ mcpServers: { cu: { command: process.execPath, args: [join(here, "fake-mcp.mjs")] } } }));
const child = spawn("claude", ["--print", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--include-partial-messages",
  "--model", process.argv[2] ?? "haiku", "--effort", "low", "--mcp-config", mcpPath, "--strict-mcp-config", "--setting-sources", "",
  "--allowedTools", "mcp__cu__*", "--disallowedTools", "Bash", "Edit", "Write", "Read", "Glob", "Grep", "WebSearch", "WebFetch", "Task", "TodoWrite",
  "--system-prompt", "You control a computer through the cu tools. Act with tool calls, one action per call, in order. Never explain."],
  { env: { ...process.env, ENABLE_TOOL_SEARCH: "false" } });
const rl = createInterface({ input: child.stdout });
const t0 = performance.now(); const t = () => Math.round(performance.now() - t0);
const send = (text) => { console.log(`${t()} SEND ${text}`); child.stdin.write(JSON.stringify({ type: "user", message: { role: "user", content: text } }) + "\n"); };
let results = 0, warm = false;
rl.on("line", (line) => {
  const m = JSON.parse(line);
  if (m.type === "assistant") for (const c of m.message.content) if (c.type === "tool_use") console.log(`${t()} TOOL ${c.name} ${JSON.stringify(c.input)}`);
  if (m.type === "result") {
    console.log(`${t()} RESULT turns=${m.num_turns}`); results++;
    if (!warm) { warm = true; send("Open these one by one: https://a.example, https://b.example, https://c.example, https://d.example, https://e.example, https://f.example"); setTimeout(() => send("Also type the text HELLO."), 900); return; }
    if (results >= 3) child.stdin.end();
  }
});
send("Say ok."); // warm-up turn
