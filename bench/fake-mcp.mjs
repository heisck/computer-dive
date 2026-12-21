// Minimal stdio MCP server with fake computer-use tools, for latency benchmarks only.
import { createInterface } from "node:readline";
const tools = [
  { name: "click", description: "Click at screen point", inputSchema: { type: "object", properties: { x: { type: "number" }, y: { type: "number" } }, required: ["x", "y"] } },
  { name: "type_text", description: "Type text", inputSchema: { type: "object", properties: { text: { type: "string" } }, required: ["text"] } },
  { name: "open_url", description: "Open a URL in the browser", inputSchema: { type: "object", properties: { url: { type: "string" } }, required: ["url"] } },
];
const rl = createInterface({ input: process.stdin });
const send = (m) => process.stdout.write(JSON.stringify(m) + "\n");
rl.on("line", (line) => {
  const msg = JSON.parse(line);
  if (msg.id === undefined) return;
  if (msg.method === "initialize") send({ jsonrpc: "2.0", id: msg.id, result: { protocolVersion: msg.params.protocolVersion, capabilities: { tools: {} }, serverInfo: { name: "fake", version: "0" } } });
  else if (msg.method === "tools/list") send({ jsonrpc: "2.0", id: msg.id, result: { tools } });
  else if (msg.method === "tools/call") send({ jsonrpc: "2.0", id: msg.id, result: { content: [{ type: "text", text: "ok" }] } });
  else send({ jsonrpc: "2.0", id: msg.id, result: {} });
});
