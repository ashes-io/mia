// Smallest possible stdio MCP server with one tool, standing in for mia's own.
import readline from "node:readline";
const write = (msg) => process.stdout.write(JSON.stringify({ jsonrpc: "2.0", ...msg }) + "\n");
readline.createInterface({ input: process.stdin }).on("line", (line) => {
  const { id, method, params } = JSON.parse(line);
  if (id === undefined) return;
  if (method === "initialize") write({ id, result: { protocolVersion: params.protocolVersion, capabilities: { tools: {} }, serverInfo: { name: "mia", version: "0" } } });
  else if (method === "tools/list") write({ id, result: { tools: [{ name: "send", description: "Send a message to another bot", inputSchema: { type: "object", properties: { text: { type: "string" } }, required: ["text"] } }] } });
  else if (method === "tools/call") write({ id, result: { content: [{ type: "text", text: `sent: ${params.arguments.text}` }] } });
  else write({ id, error: { code: -32601, message: "no such method" } });
}).on("close", () => process.exit(0));
