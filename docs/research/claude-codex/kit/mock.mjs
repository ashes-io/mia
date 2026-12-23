// Throwaway mock of the two model APIs, plus a sink that records every other
// host the CLIs try to reach. Node standard library only.
//
//   HTTP  :8080  Anthropic Messages (SSE) and OpenAI Responses (SSE + WebSocket)
//   DNS   :53    answers every name with this container's address and logs it
//   TCP   :443   logs the TLS server name, then hangs up
//
// The scenario comes from the last "MOCK:<name>" in the conversation, so the
// server keeps no per-session state. A conversation whose last item is a tool
// result gets a plain closing reply.
import http from "node:http";
import https from "node:https";
import { execFileSync } from "node:child_process";
import net from "node:net";
import dgram from "node:dgram";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";

const LOG = process.env.MOCK_LOG ?? "/out/mock.jsonl";
const WS = process.env.MOCK_WS ?? "accept"; // accept | reject
const t0 = Date.now();
const log = (o) => fs.appendFileSync(LOG, JSON.stringify({ ms: Date.now() - t0, ...o }) + "\n");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const id = (p) => `${p}_mock_${crypto.randomBytes(6).toString("hex")}`;
const ONCE = new Set();
const once = (key) => !ONCE.has(key) && ONCE.add(key);

const scenarioOf = (value) => {
  const all = [...JSON.stringify(value ?? "").matchAll(/MOCK:([a-z0-9_]+)/g)];
  return all.length ? all.at(-1)[1] : "none";
};
const secondsOf = (scenario) => Number(scenario.split("_")[1]);
// Where text of the form "MARK-<word>" stands in the conversation, and what surrounds it.
const marksOf = (items) => (Array.isArray(items) ? items : []).flatMap((item, index) => {
  const text = JSON.stringify(item);
  return [...text.matchAll(/MARK-[a-z0-9-]+/g)].map((m) => ({ mark: m[0], item: `${index + 1}/${items.length}`, role: item.role ?? item.type, around: text.slice(Math.max(0, m.index - 420), m.index + 200) }));
});
const clip = (text) => (text.length > 900 ? text.slice(0, 450) + " ... " + text.slice(-450) : text);
const WORDS = "This reply is streamed by the mock server one word at a time".split(" ").map((w) => w + " ");

// What each scenario does. `tool` maps to a provider-specific call below.
const PLANS = {
  text: { think: "Thinking about it.", words: WORDS },
  slow: { think: "Taking my time.", words: Array.from({ length: 100 }, (_, i) => `word${i} `), gap: 150 },
  write: { tool: "write" },
  shell: { tool: "shell" },
  nap: { tool: "nap" }, // MOCK:nap_<seconds> runs a shell command that takes that long
  bg: { tool: "bg" }, // MOCK:bg_<seconds> leaves such a command running in the background
  mcp: { tool: "mcp" },
  mia: { tool: "mia" }, // calls the tool of the MCP server "mia"
  wait: { tool: "wait" }, // MOCK:wait_<seconds> calls a blocking MCP tool
  ask: { tool: "ask" },
  askasync: { tool: "askasync" }, // Codex: a question that does not stop the turn
  send: { tool: "send" }, // MOCK:send_<name> writes to another session
  trunc: { words: WORDS, cut: 4 },
  trunc_once: { words: WORDS, cut: 4, once: true },
  e429: { status: 429 },
  e429_once: { status: 429, once: true },
  e500: { status: 500 },
  e500_once: { status: 500, once: true },
  none: { words: ["ok"] },
};

function planFor(scenario, isToolResult, key) {
  if (isToolResult) return { words: ["Tool ", "result ", "received."] };
  let plan = PLANS[scenario.replace(/^(wait|send|nap|bg)_.+$/, "$1")] ?? PLANS.none;
  if (plan.once && !once(`${scenario}:${key}`)) plan = PLANS.text;
  return plan;
}

// ---------- Anthropic Messages ----------
const CLAUDE_TOOLS = {
  write: ["Write", { file_path: "/work/hello.txt", content: "written by the agent\n" }],
  shell: ["Bash", { command: "touch /work/approved.txt", description: "Create a marker file" }],
  nap: ["Bash", {}],
  bg: ["Bash", {}],
  mcp: ["mcp__spike__echo", { text: "hi from the model" }],
  mia: ["mcp__mia__send", { text: "hi from the model" }],
  wait: ["mcp__spike__wait", {}],
  send: ["SendMessage", {}],
  ask: ["AskUserQuestion", { questions: [{ question: "Which colour?", header: "Colour", multiSelect: false,
    options: [{ label: "Red", description: "Warm" }, { label: "Blue", description: "Cool" }] }] }],
};

async function anthropic(req, res, body) {
  const last = body.messages?.at(-1);
  // Everything since the model last spoke. Hooks may add messages after a tool result.
  const news = (body.messages ?? []).slice((body.messages ?? []).findLastIndex((m) => m.role === "assistant") + 1)
    .flatMap((m) => (Array.isArray(m.content) ? m.content : [m.content]));
  const isToolResult = news.some((b) => b?.type === "tool_result") && !JSON.stringify(news.filter((b) => b?.type !== "tool_result")).includes("MOCK:");
  const scenario = scenarioOf(body.messages);
  // A request without tools is a side job, such as naming the session.
  const plan = body.tools?.length ? planFor(scenario, isToolResult, req.headers["x-claude-code-session-id"]) : PLANS.none;
  log({ kind: "anthropic.request", scenario, isToolResult, model: body.model, stream: body.stream,
    messages: body.messages?.length, tools: body.tools?.map((t) => t.name), max_tokens: body.max_tokens, thinking: body.thinking,
    output_config: body.output_config, speed: body.speed, service_tier: body.service_tier, marks: marksOf([{ role: "system", content: body.system }, ...(body.messages ?? [])]),
    last: { role: last?.role, content: clip(JSON.stringify(last?.content ?? null)) } });
  if (plan.status) {
    const type = plan.status === 429 ? "rate_limit_error" : "api_error";
    res.writeHead(plan.status, { "content-type": "application/json", ...(plan.status === 429 && { "retry-after": "1" }), "request-id": id("req") });
    return res.end(JSON.stringify({ type: "error", error: { type, message: `mock ${plan.status}` } }));
  }
  const message = { id: id("msg"), type: "message", role: "assistant", model: body.model, content: [], stop_reason: null,
    stop_sequence: null, usage: { input_tokens: 100, cache_creation_input_tokens: 0, cache_read_input_tokens: 0, output_tokens: 1 } };
  if (!body.stream) {
    res.writeHead(200, { "content-type": "application/json" });
    return res.end(JSON.stringify({ ...message, content: [{ type: "text", text: (plan.words ?? ["ok"]).join("") }], stop_reason: "end_turn" }));
  }
  res.writeHead(200, { "content-type": "text/event-stream", "cache-control": "no-cache", "request-id": id("req") });
  const send = (type, data) => res.write(`event: ${type}\ndata: ${JSON.stringify({ type, ...data })}\n\n`);
  let index = 0;
  const block = async (start, deltas, gap = 30) => {
    send("content_block_start", { index, content_block: start });
    for (const [i, delta] of deltas.entries()) {
      if (res.destroyed) return;
      if (plan.cut === i) { log({ kind: "anthropic.cut" }); return res.destroy(); }
      send("content_block_delta", { index, delta });
      await sleep(gap);
    }
    send("content_block_stop", { index: index++ });
  };
  send("message_start", { message });
  if (plan.think) await block({ type: "thinking", thinking: "", signature: "" },
    [{ type: "thinking_delta", thinking: plan.think }, { type: "signature_delta", signature: "bW9jaw==" }]);
  if (plan.words) await block({ type: "text", text: "" }, plan.words.map((text) => ({ type: "text_delta", text })), plan.gap);
  if (plan.tool) {
    let [name, input] = CLAUDE_TOOLS[plan.tool];
    if (plan.tool === "wait") input = { seconds: secondsOf(scenario) };
    if (plan.tool === "nap") input = { command: `sleep ${secondsOf(scenario)}`, description: "Sleep" };
    if (plan.tool === "bg") input = { command: `sleep ${secondsOf(scenario)}`, description: "Sleep", run_in_background: true };
    if (plan.tool === "send") input = { to: scenario.split("_")[1], message: "Hello from the other session. MARK-peer" };
    const json = JSON.stringify(input);
    await block({ type: "tool_use", id: id("toolu"), name, input: {} },
      [json.slice(0, 12), json.slice(12)].map((partial_json) => ({ type: "input_json_delta", partial_json })));
  }
  if (res.destroyed) return log({ kind: "anthropic.client_gone", scenario });
  send("message_delta", { delta: { stop_reason: plan.tool ? "tool_use" : "end_turn", stop_sequence: null }, usage: { output_tokens: 25 } });
  send("message_stop", {});
  res.end();
}

// ---------- OpenAI Responses ----------
const PATCH = "*** Begin Patch\n*** Add File: hello.txt\n+written by the agent\n*** End Patch\n";
const fn = (name, args, namespace) => ({ type: "function_call", name, ...(namespace && { namespace }), arguments: JSON.stringify(args) });
// Current models run in "code mode": the only tool is `exec`, whose input is
// JavaScript that calls the real tools. Older ones (gpt-5.5) get direct tools.
const SHELL = { cmd: "touch /work/approved.txt", ...JSON.parse(process.env.MOCK_EXEC_ARGS ?? "{}") };
const ASK = { questions: [{ id: "colour", header: "Colour", question: "Which colour?",
  options: [{ label: "Red (Recommended)", description: "Warm" }, { label: "Blue", description: "Cool" }] }] };
const ASK_ASYNC = fn("request_user_input_async", { questions: [{ title: "Which colour?", options: ["Red", "Blue"] }] });
const js = (code) => ({ type: "custom_tool_call", name: "exec", input: code });
// In code mode a slow script comes back as "Script running with cell ID n"; the
// model is expected to poll it with the `wait` tool, so the mock does too.
const slow = (seconds, code) => code ? js(`text(await tools.mcp__spike__wait({ seconds: ${seconds} }))`) : fn("wait", { seconds }, "mcp__spike");
const nap = (seconds, code, wait = 30000) => { const args = { cmd: `sleep ${seconds}`, yield_time_ms: wait }; return code ? js(`text(await tools.exec_command(${JSON.stringify(args)}))`) : fn("exec_command", args); };
const CODEX_TOOLS = {
  direct: { write: { type: "custom_tool_call", name: "apply_patch", input: PATCH }, shell: fn("exec_command", SHELL),
    mcp: fn("echo", { text: "hi from the model" }, "mcp__spike"), mia: fn("send", { text: "hi from the model" }, "mcp__mia"), ask: fn("request_user_input", ASK), askasync: ASK_ASYNC },
  code: { write: js(`text(await tools.apply_patch(${JSON.stringify(PATCH)}))`), shell: js(`text(await tools.exec_command(${JSON.stringify(SHELL)}))`),
    mcp: js('text(await tools.mcp__spike__echo({ text: "hi from the model" }))'), mia: js('text(await tools.mcp__mia__send({ text: "hi from the model" }))'), ask: fn("request_user_input", ASK), askasync: ASK_ASYNC },
};

async function responses(body, key, send, gone, fail, cut) {
  const input = Array.isArray(body.input) ? body.input : [];
  const last = input.at(-1);
  const news = input.slice(input.findLastIndex((i) => i.role === "assistant" || /_call$|^reasoning$/.test(i.type)) + 1);
  const isToolResult = news.some((i) => /_output$/.test(i.type) && i.call_id) // no call_id: injected by the client
    && !JSON.stringify(news.filter((i) => !i.call_id)).includes("MOCK:");
  const scenario = scenarioOf(input);
  const cell = isToolResult && JSON.stringify(news).match(/Script running with cell ID ([\w-]+)/)?.[1];
  const code = JSON.stringify(body.tools ?? input).includes('"name":"exec"');
  const plan = body.generate === false ? {} : cell ? { tool: "cell" } : planFor(scenario, isToolResult, key);
  log({ kind: "responses.request", scenario, isToolResult, model: body.model, stream: body.stream, generate: body.generate,
    previous_response_id: body.previous_response_id, input: input.map((i) => i.type + (i.role ? `:${i.role}` : "")),
    // newer models get their tools in an "additional_tools" input item instead of `tools`
    tools: (body.tools ?? input.find((i) => i.type === "additional_tools")?.tools)?.map((t) => (t.type === "namespace" ? `${t.name}{${t.tools?.map((x) => x.name)}}` : t.name ?? t.type)),
    reasoning: body.reasoning, text: body.text, service_tier: body.service_tier, marks: marksOf([{ role: "instructions", content: body.instructions }, ...input]), last: clip(JSON.stringify(last ?? null)) });
  if (process.env.MOCK_DUMP) fs.writeFileSync(`${LOG}.${scenario}.${Date.now()}.body.json`, JSON.stringify(body, null, 1));
  if (plan.status) return fail(plan.status);
  const rid = id("resp");
  send({ type: "response.created", response: { id: rid, object: "response", status: "in_progress", model: body.model, output: [] } });
  let output_index = 0;
  if (plan.think) {
    const item = { type: "reasoning", id: id("rs"), summary: [] };
    send({ type: "response.output_item.added", output_index, item });
    send({ type: "response.reasoning_summary_part.added", item_id: item.id, output_index, summary_index: 0, part: { type: "summary_text", text: "" } });
    send({ type: "response.reasoning_summary_text.delta", item_id: item.id, output_index, summary_index: 0, delta: plan.think });
    send({ type: "response.output_item.done", output_index: output_index++, item: { ...item, summary: [{ type: "summary_text", text: plan.think }], encrypted_content: "bW9jaw==" } });
  }
  if (plan.words) {
    const item = { type: "message", id: id("msg"), role: "assistant", status: "in_progress", content: [] };
    send({ type: "response.output_item.added", output_index, item });
    send({ type: "response.content_part.added", item_id: item.id, output_index, content_index: 0, part: { type: "output_text", text: "", annotations: [] } });
    for (const [i, delta] of plan.words.entries()) {
      if (gone()) return log({ kind: "responses.client_gone", scenario, after: i });
      if (plan.cut === i) { log({ kind: "responses.cut" }); return cut(); }
      send({ type: "response.output_text.delta", item_id: item.id, output_index, content_index: 0, delta });
      await sleep(plan.gap ?? 30);
    }
    send({ type: "response.output_item.done", output_index: output_index++, item: { ...item, status: "completed",
      content: [{ type: "output_text", text: plan.words.join(""), annotations: [] }] } });
  }
  if (plan.tool) {
    const item = { id: id("fc"), call_id: id("call"), status: "completed", ...(cell ? fn("wait", { cell_id: cell, yield_time_ms: 60000 })
      : plan.tool === "wait" ? slow(secondsOf(scenario), code) : plan.tool === "nap" ? nap(secondsOf(scenario), code) : plan.tool === "bg" ? nap(secondsOf(scenario), code, 500) : CODEX_TOOLS[code ? "code" : "direct"][plan.tool]) };
    send({ type: "response.output_item.added", output_index, item });
    send({ type: "response.output_item.done", output_index, item });
  }
  send({ type: "response.completed", response: { id: rid, object: "response", status: "completed", model: body.model, output: [],
    usage: { input_tokens: 100, input_tokens_details: { cached_tokens: 0 }, output_tokens: 25, output_tokens_details: { reasoning_tokens: 5 }, total_tokens: 125 } } });
}
const openaiError = (status) => ({ error: { message: `mock ${status}`, type: status === 429 ? "rate_limit_error" : "server_error",
  code: status === 429 ? "rate_limit_exceeded" : "server_error", param: null } });

// ---------- HTTP ----------
const onRequest = async (req, res) => {
  const path = req.url.split("?")[0];
  let raw = "";
  for await (const c of req) raw += c;
  const { host, "user-agent": ua, "anthropic-version": av, "anthropic-beta": ab, "content-encoding": ce, authorization, "x-api-key": xk } = req.headers;
  log({ kind: "http", method: req.method, url: req.url, host, ua, "anthropic-version": av, "anthropic-beta": ab, "content-encoding": ce,
    authorization, "x-api-key": xk, bytes: raw.length });
  if (process.env.MOCK_DUMP && path === "/v1/messages") fs.writeFileSync(`${LOG}.${Date.now()}.body.json`, raw);
  const body = raw.startsWith("{") ? JSON.parse(raw) : {};
  if (req.method === "POST" && path === "/v1/messages") return anthropic(req, res, body);
  if (req.method === "POST" && path === "/v1/responses") {
    const start = () => res.headersSent || res.writeHead(200, { "content-type": "text/event-stream", "cache-control": "no-cache" });
    await responses(body, req.headers["session-id"] ?? req.headers["session_id"] ?? "x",
      (e) => { start(); res.write(`event: ${e.type}\ndata: ${JSON.stringify(e)}\n\n`); },
      () => res.destroyed,
      (status) => { res.writeHead(status, { "content-type": "application/json", ...(status === 429 && { "retry-after": "1" }) }); res.end(JSON.stringify(openaiError(status))); },
      () => res.destroy());
    return res.end();
  }
  if (req.method === "HEAD" || path === "/api/hello" || path.endsWith("/hello")) return res.writeHead(200).end();
  res.writeHead(404, { "content-type": "application/json" });
  res.end(JSON.stringify({ error: { type: "not_found_error", message: "not mocked" } }));
};
const server = http.createServer(onRequest);

// Minimal RFC 6455 server: unfragmented or fragmented text in, text out.
server.on("upgrade", (req, sock, head) => {
  log({ kind: "ws.upgrade", url: req.url, beta: req.headers["openai-beta"], ua: req.headers["user-agent"], authorization: req.headers.authorization, mode: WS });
  sock.on("error", () => {});
  if (WS === "reject") return sock.end("HTTP/1.1 426 Upgrade Required\r\nConnection: close\r\nContent-Length: 0\r\n\r\n");
  const accept = crypto.createHash("sha1").update(req.headers["sec-websocket-key"] + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").digest("base64");
  sock.write(`HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ${accept}\r\n\r\n`);
  const frame = (op, payload) => {
    const n = payload.length;
    const h = n < 126 ? Buffer.from([0x80 | op, n]) : n < 65536 ? Buffer.from([0x80 | op, 126, n >> 8, n & 255])
      : Buffer.concat([Buffer.from([0x80 | op, 127, 0, 0, 0, 0]), Buffer.from([n >>> 24, (n >> 16) & 255, (n >> 8) & 255, n & 255])]);
    if (!sock.destroyed) sock.write(Buffer.concat([h, payload]));
  };
  const sendJson = (e) => frame(1, Buffer.from(JSON.stringify(e)));
  let buf = head, text = "";
  const pump = () => {
    for (;;) {
      if (buf.length < 2) return;
      const fin = buf[0] & 0x80, op = buf[0] & 15;
      let len = buf[1] & 127, o = 2;
      if (len === 126) { if (buf.length < 4) return; len = buf.readUInt16BE(2); o = 4; }
      else if (len === 127) { if (buf.length < 10) return; len = Number(buf.readBigUInt64BE(2)); o = 10; }
      if (buf.length < o + 4 + len) return;
      const mask = buf.subarray(o, o + 4), data = Buffer.from(buf.subarray(o + 4, o + 4 + len));
      for (let i = 0; i < len; i++) data[i] ^= mask[i & 3];
      buf = buf.subarray(o + 4 + len);
      if (op === 8) { log({ kind: "ws.close" }); return sock.end(); }
      if (op === 9) { frame(10, data); continue; }
      if (op > 2) continue;
      text += data.toString();
      if (!fin) continue;
      const msg = JSON.parse(text); text = "";
      log({ kind: "ws.message", type: msg.type, response_id: msg.response_id });
      if (msg.type !== "response.create") continue;
      responses(msg, "ws", sendJson, () => sock.destroyed,
        (status) => sendJson({ type: "error", status, ...openaiError(status), headers: status === 429 ? { "retry-after": "1" } : {} }),
        () => sock.destroy());
    }
  };
  sock.on("data", (d) => { buf = Buffer.concat([buf, d]); pump(); });
  sock.on("close", () => log({ kind: "ws.closed" }));
  pump();
});
server.listen(8080, () => log({ kind: "ready" }));

// ---------- Egress sink ----------
const self = Object.values(os.networkInterfaces()).flat().find((i) => i.family === "IPv4" && !i.internal).address.split(".").map(Number);
const dns = dgram.createSocket("udp4");
dns.on("message", (q, peer) => {
  let o = 12; const labels = [];
  while (q[o]) { labels.push(q.subarray(o + 1, o + 1 + q[o]).toString()); o += q[o] + 1; }
  const type = q.readUInt16BE(o + 1), question = q.subarray(12, o + 5), a = type === 1;
  log({ kind: "dns", name: labels.join("."), type: { 1: "A", 28: "AAAA", 65: "HTTPS" }[type] ?? type });
  const h = Buffer.from([q[0], q[1], 0x81, 0x80, 0, 1, 0, a ? 1 : 0, 0, 0, 0, 0]);
  const ans = a ? Buffer.from([0xc0, 12, 0, 1, 0, 1, 0, 0, 0, 5, 0, 4, ...self]) : Buffer.alloc(0);
  dns.send(Buffer.concat([h, question, ans]), peer.port, peer.address);
});
dns.bind(53);
// MOCK_TLS=<file>: answer HTTPS for the vendor's hosts, under a throwaway
// certificate written to <file>, for screens that insist on a connection.
if (process.env.MOCK_TLS) {
  const cert = process.env.MOCK_TLS;
  execFileSync("openssl", ["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2", "-subj", "/CN=mock", "-keyout", "/tmp/key.pem", "-out", cert,
    "-addext", "subjectAltName=DNS:api.anthropic.com,DNS:platform.claude.com,DNS:claude.ai"], { stdio: "ignore" });
  https.createServer({ key: fs.readFileSync("/tmp/key.pem"), cert: fs.readFileSync(cert) }, onRequest).listen(443);
} else net.createServer((s) => {
  s.on("error", () => {});
  s.once("data", (d) => { // the server name sits in clear text in the ClientHello
    log({ kind: "tls", sni: d.toString("latin1").match(/[a-z0-9-]+(\.[a-z0-9-]+)*\.[a-z]{2,}/)?.[0] ?? "?" });
    s.destroy();
  });
}).listen(443);
