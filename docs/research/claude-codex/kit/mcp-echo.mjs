// Smallest possible stdio MCP server: `echo`, and `wait`, which blocks like a
// tool that waits for another agent. Every line in and out goes to MCP_LOG.
import readline from "node:readline";
import fs from "node:fs";
const t0 = Date.now();
const log = (dir, msg) => process.env.MCP_LOG && fs.appendFileSync(process.env.MCP_LOG, JSON.stringify({ ms: Date.now() - t0, dir, msg }) + "\n");
const write = (msg) => { log("out", msg); process.stdout.write(JSON.stringify({ jsonrpc: "2.0", ...msg }) + "\n"); };
const reply = (id, result) => write({ id, result });
const tool = (name, description, prop, type) => ({ name, description, inputSchema: { type: "object", properties: { [prop]: { type } }, required: [prop] } });
const experimental = process.env.MCP_CHANNEL ? { "claude/channel": {} } : {};
readline.createInterface({ input: process.stdin }).on("line", (line) => {
  const msg = JSON.parse(line), { id, method, params } = msg;
  log("in", msg);
  if (id === undefined) return;
  if (method === "initialize") reply(id, { protocolVersion: params.protocolVersion, capabilities: { tools: {}, experimental }, serverInfo: { name: "spike", version: "0" } });
  else if (method === "tools/list") reply(id, { tools: [tool("echo", "Echo text back", "text", "string"), tool("wait", "Wait, then answer", "seconds", "number")] });
  else if (method === "tools/call" && params.name === "wait") setTimeout(() => reply(id, { content: [{ type: "text", text: `waited ${params.arguments.seconds} s` }] }), params.arguments.seconds * 1000);
  else if (method === "tools/call") {
    reply(id, { content: [{ type: "text", text: `echo: ${params.arguments.text}` }] });
    if (process.env.MCP_CHANNEL) setTimeout(() => write({ method: "notifications/claude/channel", params: { content: "Pushed by the MCP server. MOCK:none", meta: { sender: "reviewer" } } }), 1500);
  } else write({ id, error: { code: -32601, message: "no such method" } });
}).on("close", () => process.exit(0));
