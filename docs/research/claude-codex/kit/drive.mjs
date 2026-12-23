// Drives one real CLI through one scenario over stdio and records every line in
// both directions. Usage: node drive.mjs <claude|codex> <scenario> [out-file]
import { spawn } from "node:child_process";
import readline from "node:readline";
import fs from "node:fs";
import crypto from "node:crypto";

const [cli, name, out = `/out/${cli}-${name}.jsonl`] = process.argv.slice(2);
fs.writeFileSync(out, "");
const t0 = Date.now();
const rec = (o) => fs.appendFileSync(out, JSON.stringify({ ms: Date.now() - t0, ...o }) + "\n");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// A child process speaking newline-delimited JSON, with "wait for" on messages.
function launch(argv, env = {}) {
  rec({ launch: argv, env, cwd: "/work" });
  const child = spawn(argv[0], argv.slice(1), { cwd: "/work", env: { ...process.env, ...env } });
  const waiters = new Set(), seen = [];
  const p = {
    child, seen, onMessage: () => {},
    send(msg) { rec({ dir: "in", msg }); child.stdin.write(JSON.stringify(msg) + "\n"); },
    wait(pred, what, ms = 90000) {
      return new Promise((resolve, reject) => {
        const w = (m) => { if (pred(m)) { waiters.delete(w); clearTimeout(timer); resolve(m); } };
        const timer = setTimeout(() => { waiters.delete(w); reject(new Error(`timeout waiting for ${what}`)); }, ms);
        waiters.add(w);
      });
    },
    async close() {
      const exited = new Promise((r) => child.once("exit", (code, signal) => r({ code, signal })));
      child.stdin.end();
      const timer = setTimeout(() => { rec({ note: "still running 10 s after stdin closed, sending SIGTERM" }); child.kill("SIGTERM"); }, 10000);
      const status = await exited; clearTimeout(timer); rec({ exit: status });
    },
  };
  readline.createInterface({ input: child.stdout }).on("line", (line) => {
    let msg; try { msg = JSON.parse(line); } catch { return rec({ dir: "out", raw: line }); }
    rec({ dir: "out", msg }); seen.push(msg); p.onMessage(msg); for (const w of [...waiters]) w(msg);
  });
  readline.createInterface({ input: child.stderr }).on("line", (line) => rec({ dir: "stderr", raw: line }));
  return p;
}

// ---------- Claude Code ----------
const MCP = { command: "node", args: ["/kit/mcp-echo.mjs"], env: { MCP_LOG: out.replace(".jsonl", ".mcp.jsonl") } };
async function claude() {
  const start = (extra = [], env = {}) => {
    const p = launch(["claude", "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose",
      "--include-partial-messages", "--permission-prompt-tool", "stdio", ...extra], env);
    p.control = (request) => {
      const request_id = crypto.randomUUID();
      const done = p.wait((m) => m.type === "control_response" && m.response.request_id === request_id, `reply to ${request.subtype}`);
      p.send({ type: "control_request", request_id, request });
      return done;
    };
    p.prompt = (text, more = {}) => p.send({ type: "user", message: { role: "user", content: text }, parent_tool_use_id: null, uuid: crypto.randomUUID(), ...more });
    p.result = () => p.wait((m) => m.type === "result", "result", 240000);
    p.answer = (request, response) => p.send({ type: "control_response", response: { subtype: "success", request_id: request.request_id, response } });
    p.asked = () => p.wait((m) => m.type === "control_request" && m.request.subtype === "can_use_tool", "can_use_tool");
    p.text = () => p.wait((m) => m.type === "stream_event" && m.event.delta?.type === "text_delta", "first text delta");
    return p;
  };
  const turn = async (p, text, more) => { const r = p.result(); p.prompt(text, more); return r; };
  const withMcp = (more = {}, server = {}) => ["--mcp-config", JSON.stringify({ mcpServers: { spike: { type: "stdio", ...MCP, env: { ...MCP.env, ...more }, ...server } } }), "--strict-mcp-config", "--allowedTools", "mcp__spike"];
  const RELAY = { isSynthetic: true, client_composed: true }; // the documented way to pass on another agent's text
  const PEER = { kind: "peer", from: "mia:reviewer", name: "Reviewer bot" };

  if (name === "resume") {
    const session = crypto.randomUUID();
    let p = start(["--session-id", session]);
    await p.control({ subtype: "initialize" }); await turn(p, "Remember the word pelican. MOCK:text"); await p.close();
    p = start(["--resume", session]);
    await p.control({ subtype: "initialize" }); await turn(p, "Second process. MOCK:text"); return p.close();
  }
  if (name === "nologin") { // no key, no onboarding state
    const p = start([], { ANTHROPIC_API_KEY: "" });
    await p.control({ subtype: "initialize" }); await turn(p, "MOCK:text"); return p.close();
  }
  const extra = {
    write: ["--permission-mode", "acceptEdits"],
    mcp: withMcp(),
    ...Object.fromEntries(["block", "block_cancel", "block_peer", "block_now", "block_now_human"].map((k) => [k, withMcp()])),
    block_timeout: withMcp({}, { timeout: 5000 }),
    channel: [...withMcp({ MCP_CHANNEL: "1" }), "--dangerously-load-development-channels", "server:spike"],
    effort: ["--effort", "low"],
    oldmodel: ["--model", "claude-haiku-4-5", "--max-thinking-tokens", "2048"],
    fast: ["--model", "claude-opus-5-5", "--settings", '{"fastMode":true}'],
    options: ["--model", "claude-sonnet-5-6", "--permission-mode", "plan"],
  }[name] ?? [];
  const p = start(extra, { ...(/^(e429|e500|trunc)$/.test(name) && { CLAUDE_CODE_MAX_RETRIES: "2" }),
    ...(name === "trunc_strict" && { CLAUDE_CODE_MAX_RETRIES: "2", CLAUDE_CODE_DISABLE_NONSTREAMING_FALLBACK: "1" }) });
  await p.control({ subtype: "initialize" });

  if (name === "allow" || name === "deny" || name === "ask") {
    const done = p.result(), asked = p.asked();
    p.prompt(name === "ask" ? "MOCK:ask" : "MOCK:shell");
    const req = await asked, input = req.request.input;
    if (name === "allow") p.answer(req, { behavior: "allow", updatedInput: input });
    if (name === "deny") p.answer(req, { behavior: "deny", message: "The user said no." });
    if (name === "ask") p.answer(req, { behavior: "allow", updatedInput: { ...input, answers: { "Which colour?": "Blue" } } });
    await done;
  } else if (name === "interrupt") {
    const done = p.result(), text = p.text();
    p.prompt("MOCK:slow"); await text; await sleep(600);
    await p.control({ subtype: "interrupt" }); await done;
    await turn(p, "Still there? MOCK:text"); // the session survives
  } else if (name === "steer") { // a second message while a tool turn is running
    const done = p.result(), asked = p.asked();
    p.prompt("MOCK:shell"); const req = await asked;
    p.prompt("Also do this. MOCK:text", { priority: "next" }); await sleep(300);
    p.answer(req, { behavior: "allow", updatedInput: req.request.input }); await done;
  } else if (name === "queue") { // a second message while text is streaming
    const text = p.text(); const first = p.result();
    p.prompt("MOCK:text first"); await text;
    const second = first.then(() => p.result());
    p.prompt("MOCK:text second"); await second;
  } else if (name === "origins") { // how each declared sender looks to the model
    await turn(p, "typed by the user, no origin");
    await turn(p, "typed by the user", { origin: { kind: "human" } });
    await turn(p, "from another bot, relayed", RELAY);
    await turn(p, "from another bot, origin peer", { origin: PEER });
    await turn(p, "from a channel", { origin: { kind: "channel", server: "mia" } });
    await turn(p, "from a coordinator", { origin: { kind: "coordinator" } });
    await turn(p, "a finished task", { origin: { kind: "task-notification" } });
  } else if (/^(relay_mid|peer_mid|later)$/.test(name)) { // another bot writes while a tool call is open
    const done = p.result(), asked = p.asked();
    p.prompt("MOCK:shell"); const req = await asked;
    p.prompt("Reviewer here: also check the tests. MOCK:none", { ...(name === "peer_mid" ? { origin: PEER } : RELAY), ...(name === "later" && { priority: "later" }) }); await sleep(300);
    const next = name === "later" ? done.then(() => p.result()) : done;
    p.answer(req, { behavior: "allow", updatedInput: req.request.input }); await next;
  } else if (name === "now") { // the same while text is streaming, but urgent
    const text = p.text(), first = p.result();
    p.prompt("MOCK:slow"); await text; await sleep(500);
    const second = first.then(() => p.result());
    p.prompt("Reviewer here: stop, wrong branch. MOCK:none", { ...RELAY, priority: "now" }); await second;
  } else if (name === "block") await turn(p, "MOCK:wait_150");
  else if (name === "block_timeout") await turn(p, "MOCK:wait_30");
  else if (/^block_/.test(name)) { // act on a turn whose MCP call is still running
    const called = p.wait((m) => m.type === "assistant" && m.message.content[0]?.type === "tool_use", "tool_use"), done = p.result();
    p.prompt(name === "block_cancel" ? "MOCK:wait_600" : "MOCK:wait_12"); await called; await sleep(2000);
    if (name === "block_cancel") { await p.control({ subtype: "interrupt" }); await done; await turn(p, "MOCK:none"); }
    if (name === "block_peer") { p.prompt("Reviewer here. MOCK:none", RELAY); await done; }
    if (name === "block_now") { const second = done.then(() => p.result()); p.prompt("Reviewer here, urgent. MOCK:none", { ...RELAY, priority: "now" }); await second; }
    if (name === "block_now_human") { p.prompt("User here, urgent. MOCK:none", { origin: { kind: "human" }, priority: "now" }); await done; await sleep(14000); }
  } else if (name === "channel") {
    const second = p.result(); await turn(p, "MOCK:mcp"); await second.then(() => Promise.race([p.result(), sleep(6000)]));
  } else if (name === "effort") {
    await p.control({ subtype: "list_models" });
    await turn(p, "MOCK:none");
    await p.control({ subtype: "apply_flag_settings", settings: { effortLevel: "max" } }); await turn(p, "MOCK:none");
    await p.control({ subtype: "set_max_thinking_tokens", max_thinking_tokens: 0 }); await turn(p, "MOCK:none");
    await p.control({ subtype: "set_model", model: "claude-opus-4-6" });
    await p.control({ subtype: "apply_flag_settings", settings: { effortLevel: "xhigh" } }); await turn(p, "MOCK:none");
  } else if (name === "oldmodel" || name === "fast") {
    await turn(p, "MOCK:none");
  } else if (name === "options") {
    await turn(p, "MOCK:text");
    await p.control({ subtype: "set_model", model: "claude-opus-5-6" });
    await p.control({ subtype: "set_permission_mode", mode: "acceptEdits" });
    await turn(p, "MOCK:write");
  } else await turn(p, `Say something. MOCK:${{ trunc_strict: "trunc", noisy: "text" }[name] ?? name}`);
  await p.close();
}

// ---------- Codex ----------
async function codex() {
  const start = async (extra = [], env = {}) => {
    const p = launch(["codex", "app-server", ...extra], env);
    let next = 0;
    p.call = async (method, params) => {
      const id = next++;
      const done = p.wait((m) => m.id === id && !m.method, `reply to ${method}`);
      p.send({ id, method, params });
      const m = await done;
      if (m.error) throw new Error(`${method}: ${JSON.stringify(m.error)}`);
      return m.result;
    };
    p.done = (ms) => p.wait((m) => m.method === "turn/completed", "turn/completed", ms);
    p.asked = () => p.wait((m) => m.method && m.id !== undefined, "server request");
    p.delta = () => p.wait((m) => m.method === "item/agentMessage/delta", "first text delta");
    await p.call("initialize", { clientInfo: { name: "mia", title: "mia", version: "0.0.0" }, capabilities: { experimentalApi: true, requestAttestation: false } });
    p.send({ method: "initialized" });
    return p;
  };
  const input = (text) => [{ type: "text", text, text_elements: [] }];
  const turn = async (p, threadId, text, more = {}, ms = undefined) => { const d = p.done(ms); await p.call("turn/start", { threadId, input: input(text), ...more }); return d; };
  const base = { cwd: "/work", approvalPolicy: "never", sandbox: "danger-full-access" };

  if (name === "resume") {
    let p = await start();
    const { thread } = await p.call("thread/start", base);
    await turn(p, thread.id, "Remember the word pelican. MOCK:text"); await p.close();
    p = await start();
    await p.call("thread/resume", { threadId: thread.id, ...base }); await turn(p, thread.id, "Second process. MOCK:text"); return p.close();
  }
  if (name === "exec") { // the one-shot interface, for comparison
    const p = launch(["codex", "exec", "--json", "--skip-git-repo-check", "--dangerously-bypass-approvals-and-sandbox", "MOCK:shell"]);
    return p.close();
  }
  const p = await start(name === "builtin" ? ["-c", 'model_provider="openai"', "-c", 'openai_base_url="http://mock:8080/v1"'] : []);
  if (name === "builtin") await p.call("account/login/start", { type: "apiKey", apiKey: "sk-dummy" });
  const spike = (more = {}) => ({ config: { "mcp_servers.spike": { ...MCP, default_tools_approval_mode: "approve", ...more } } });
  const DIRECT = { model: "gpt-5.5" }; // the one current model that is not in code mode
  const over = {
    ask: { config: { "features.default_mode_request_user_input": true } },
    block: spike(), block_direct: { ...spike(), ...DIRECT }, block_default: { ...spike(), ...DIRECT }, block_raised: { ...spike({ tool_timeout_sec: 3600 }), ...DIRECT },
    block_timeout: { ...spike({ tool_timeout_sec: 5 }), ...DIRECT }, block_cancel: spike(), block_cancel_direct: { ...spike(), ...DIRECT },
    block_steer: spike(), block_steer_direct: { ...spike(), ...DIRECT }, peer_mid: { ...spike(), ...DIRECT },
    direct: { ...DIRECT, approvalPolicy: "untrusted" }, verbosity: { config: { model_verbosity: "high" } },
    allow: { approvalPolicy: "untrusted" }, deny: { approvalPolicy: "untrusted" }, steer: { approvalPolicy: "untrusted" },
    sandbox: { approvalPolicy: "on-request", sandbox: "workspace-write" },
    mcp: spike(),
  }[name] ?? {};
  const { thread } = await p.call("thread/start", { ...base, ...over });

  if (name === "allow" || name === "deny" || name === "ask") {
    const done = p.done(), asked = p.asked();
    await p.call("turn/start", { threadId: thread.id, input: input(name === "ask" ? "MOCK:ask" : "MOCK:shell") });
    const req = await asked;
    p.send({ id: req.id, result: name === "ask" ? { answers: { colour: { answers: ["Blue"] } } } : { decision: name === "allow" ? "accept" : "decline" } });
    await done;
  } else if (name === "interrupt") {
    const done = p.done(), delta = p.delta();
    const { turn: t } = await p.call("turn/start", { threadId: thread.id, input: input("MOCK:slow") });
    await delta; await sleep(600);
    await p.call("turn/interrupt", { threadId: thread.id, turnId: t.id }); await done;
    await turn(p, thread.id, "Still there? MOCK:text");
  } else if (name === "steer") {
    const done = p.done(), asked = p.asked();
    const { turn: t } = await p.call("turn/start", { threadId: thread.id, input: input("MOCK:shell") });
    const req = await asked;
    await p.call("turn/steer", { threadId: thread.id, expectedTurnId: t.id, input: input("Also do this. MOCK:text") });
    p.send({ id: req.id, result: { decision: "accept" } }); await done;
  } else if (name === "direct") { // approval of a file change, with direct tools
    const done = p.done(), asked = p.asked();
    await p.call("turn/start", { threadId: thread.id, input: input("MOCK:write"), sandboxPolicy: { type: "readOnly" } });
    p.send({ id: (await asked).id, result: { decision: "accept" } }); await done;
  } else if (/^block_(cancel|steer)/.test(name) || name === "peer_mid") { // act on a turn whose MCP call is still running
    const done = p.done(), called = p.wait((m) => m.method === "item/started" && m.params.item.type === "mcpToolCall", "mcpToolCall");
    const { turn: t } = await p.call("turn/start", { threadId: thread.id, input: input(name.startsWith("block_cancel") ? "MOCK:wait_600" : "MOCK:wait_12") });
    await called; await sleep(2000);
    if (name.startsWith("block_cancel")) { await p.call("turn/interrupt", { threadId: thread.id, turnId: t.id }); await done; await turn(p, thread.id, "MOCK:none"); await sleep(1000); }
    else if (name.startsWith("block_steer")) { await p.call("turn/steer", { threadId: thread.id, expectedTurnId: t.id, input: input("Also do this. MOCK:none") }); await done; await sleep(1000); }
    else { await p.call("turn/start", { threadId: thread.id, input: [], toolOutput: { name: "bot_message", namespace: "mia", kind: "delegation", output: "From: reviewer bot (not the user)\nAlso check the tests. MOCK:none" } }); await done; await sleep(1000); }
  } else if (name === "origins") { // four ways to hand over a message that is not from the user
    await turn(p, thread.id, "typed by the user");
    let done = p.done();
    await p.call("turn/start", { threadId: thread.id, input: [], toolOutput: { name: "bot_message", namespace: "mia", kind: "delegation", output: "From: reviewer bot (not the user)\nPlease check the tests." } }); await done;
    await p.call("thread/inject_items", { threadId: thread.id, items: [{ type: "agent_message", author: "/reviewer", recipient: "/root", content: [{ type: "input_text", text: "Message Type: MESSAGE\nTask name: /root\nSender: /reviewer\nPayload:\nThe tests pass now." }] }] });
    await sleep(1500); // injecting alone must not start a turn
    await turn(p, thread.id, "next user prompt");
    await turn(p, thread.id, "prompt with context", { additionalContext: { "mia-reviewer": { value: "Reviewer bot says: use the main branch.", kind: "untrusted", name: "bot_message" } } });
  } else if (name === "effort") {
    for (const more of [{ effort: "low" }, { effort: "max", summary: "detailed" }, { effort: "ultra" }, { serviceTier: "priority" }, { serviceTier: null, model: "gpt-5.5", effort: "xhigh" }, { effort: "max" }, { model: "gpt-6.3-astra", effort: "persistent" }])
      await turn(p, thread.id, "MOCK:none", more);
  } else if (name === "verbosity") await turn(p, thread.id, "MOCK:none");
  else if (/^block/.test(name)) await turn(p, thread.id, { block: "MOCK:wait_90", block_direct: "MOCK:wait_90", block_timeout: "MOCK:wait_30" }[name] ?? "MOCK:wait_330", {}, 420000);
  else if (name === "options") {
    await p.call("model/list", {});
    await turn(p, thread.id, "MOCK:text", { model: "gpt-6-luna", effort: "low", approvalPolicy: "on-request" });
  } else await turn(p, thread.id, `Say something. MOCK:${{ builtin: "text", quiet: "text", sandbox: "shell" }[name] ?? name}`);
  await p.close();
}

try { await { claude, codex }[cli](); console.log(`${cli} ${name}: done`); process.exit(0); }
catch (e) { rec({ driver_error: String(e) }); console.log(`${cli} ${name}: ${e}`); process.exit(1); }
