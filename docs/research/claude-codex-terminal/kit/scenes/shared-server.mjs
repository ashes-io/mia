// Codex only: the terminal interface and mia as two clients of one app-server.
import fs from "node:fs";
import { execSync, spawn } from "node:child_process";
import { connect } from "../structured.mjs";
import { toml } from "../agents.mjs";
const SOCKET = "/tmp/mia/codex.sock", REMOTE = ["--remote", `unix://${SOCKET}`];
const QUESTIONS = ["-c", "features.default_mode_request_user_input=true"];
const NEW = { cwd: "/work", approvalPolicy: "on-request", sandbox: "workspace-write", developerInstructions: "MARK-instructions Be brief." };
const bot = (mark, more = "none") => ({ name: "bot_message", namespace: "mia", kind: "delegation", output: `From: reviewer bot (not the user)\nPlease check the tests. MARK-${mark} MOCK:${more}` });

async function start(ctx, argv = [], setUp) {
  const { agent, rec, sleep } = ctx;
  agent.setUp(setUp); fs.mkdirSync("/tmp/mia", { recursive: true });
  rec({ launch: ["codex", "app-server", "--listen", `unix://${SOCKET}`, ...argv], name: "app-server" });
  ctx.server = spawn("codex", ["app-server", "--listen", `unix://${SOCKET}`, ...argv], { cwd: "/work", env: { ...process.env, ...agent.env, MIA_HOOK_URL: "http://127.0.0.1:7777/" }, stdio: "ignore" });
  ctx.server.once("exit", (code, signal) => rec({ note: `the server ended: ${code ?? signal}` }));
  for (let i = 0; !fs.existsSync(SOCKET) && i < 100; i++) await sleep(100);
  return (await connect(rec, SOCKET, "mia")).start();
}
const tui = async (ctx, argv, options = {}) => { const { Term, rec, agent, sleep } = ctx; const t = new Term(rec, ["codex", ...argv, ...REMOTE], { env: agent.env, name: "terminal", ...options }); await t.until(agent.ready); await sleep(1500); return t; };
const turnDone = (mia, ms = 30000) => mia.wait("turn/completed", ms);
const say = async (mia, threadId, text) => { const done = turnDone(mia); await mia.call("turn/start", { threadId, input: [{ type: "text", text }] }); await done; };

export const scenes = {
  // mia creates the session, the terminal joins it, and mia keeps following and writing.
  async shared(ctx) {
    const { rec, sleep, agent } = ctx, mia = await start(ctx, [...QUESTIONS, "-c", `hooks=${await agent.hooksValue()}`]);
    const { thread } = await mia.call("thread/start", NEW), threadId = thread.id;
    rec({ note: "--- the terminal opens a session that has no turn yet" });
    let t = await tui(ctx, ["resume", threadId]); await t.screen("terminal joined an empty session");
    if (t.exit) { await say(mia, threadId, "First, from mia. MOCK:text"); t = await tui(ctx, ["resume", threadId]); await t.screen("terminal joined after one turn"); }
    rec({ note: "--- the user types in the terminal" }); let done = turnDone(mia); await t.submit("Typed by the user. MOCK:text"); await done; await sleep(500);
    rec({ note: "--- mia writes while idle, with half-typed text in the terminal" }); t.type("half a thought "); await sleep(1200);
    done = turnDone(mia); await mia.call("turn/start", { threadId, input: [], toolOutput: bot("idle") }); await done; await t.screen("message arrived, draft kept?"); t.type("\x15"); await sleep(300);
    rec({ note: "--- mia writes while a tool runs" }); done = turnDone(mia); await t.submit("MOCK:shell"); await mia.wait("item/commandExecution/requestApproval"); await sleep(1500); await t.screen("approval in the terminal");
    await mia.call("turn/start", { threadId, input: [], toolOutput: bot("approval") }); await sleep(2000); await t.screen("approval still open after mia wrote"); t.type("\r"); await done; await sleep(500); await t.screen("answered in the terminal");
    rec({ note: "--- mia answers the approval" }); mia.onRequest = (m) => { if (m.method === "item/commandExecution/requestApproval") setTimeout(() => mia.answer(m.id, { decision: "accept" }), 2500); };
    done = turnDone(mia); await t.submit("Again. MOCK:shell"); await done; await sleep(500); await t.screen("answered by mia"); mia.onRequest = () => {};
    rec({ note: "--- question" }); done = turnDone(mia); await t.submit("MOCK:ask"); await sleep(2500); await t.screen("question in the terminal");
    await mia.call("turn/start", { threadId, input: [], toolOutput: bot("question") }); await sleep(2000); await t.screen("question still open after mia wrote"); t.type("\r"); await done; await sleep(500);
    rec({ note: "--- mia writes while text streams" }); done = turnDone(mia); await t.submit("MOCK:slow"); await sleep(2500); await mia.call("turn/start", { threadId, input: [], toolOutput: bot("streaming") }); await done; await sleep(500); await t.screen("written while streaming");
    rec({ note: "--- mia interrupts" }); done = turnDone(mia); await t.submit("MOCK:slow"); await sleep(2500); await mia.call("turn/interrupt", { threadId, turnId: mia.seen.findLast((m) => m.method === "turn/started").params.turn.id }); await done; await t.screen("interrupted by mia");
    rec({ note: "--- the API fails" }); done = turnDone(mia); await t.submit("MOCK:e500"); await done; await sleep(500); await t.screen("API error");
    rec({ note: "--- mia writes after the failed turn" }); done = turnDone(mia); await mia.call("turn/start", { threadId, input: [], toolOutput: bot("failed") }); await done; await sleep(500);
    rec({ note: "--- the terminal closes while a turn runs" }); done = turnDone(mia); await t.submit("MOCK:slow"); await sleep(2500); t.hangup(); await t.exited; await done;
    rec({ note: "--- mia goes on without a terminal" }); await say(mia, threadId, "No terminal is open. MARK-alone MOCK:text");
    rec({ note: "--- the terminal comes back" }); t = await tui(ctx, ["resume", threadId]); await t.screen("terminal is back");
    await t.submit("/quit", 600); await t.exited; await sleep(1000); await mia.call("thread/read", { threadId, includeTurns: false });
    ctx.server.kill("SIGTERM"); await sleep(1500);
  },
  // The terminal creates the session; mia learns its id from the server and follows it from the start.
  async shared_new(ctx) {
    const { rec, sleep, agent } = ctx, mia = await start(ctx, ["-c", `hooks=${await agent.hooksValue()}`, "-c", `mcp_servers.mia=${toml(agent.mcp)}`, "-c", "developer_instructions=MARK-server-instructions Be brief."]);
    const started = mia.wait("thread/started");
    const t = await tui(ctx, ["-m", "gpt-6-luna", "-a", "on-request", "-s", "workspace-write", "-c", "model_reasoning_effort=low", "-c", "developer_instructions=MARK-terminal-instructions"]); await t.screen("terminal with a new session");
    const { thread } = (await started).params, threadId = thread.id;
    rec({ note: "--- mia subscribes before the first prompt" }); await mia.call("thread/resume", { threadId, excludeTurns: true });
    let done;
    rec({ note: "--- mia subscribes as soon as the first turn is running" });
    const running = mia.wait("thread/status/changed", 8000, (p) => p.threadId === threadId); done = turnDone(mia); await t.submit("Typed by the user. MOCK:slow"); await running;
    for (let i = 0; i < 20 && (await mia.call("thread/resume", { threadId, excludeTurns: true })).code; i++) await sleep(100);
    await done; await sleep(500);
    done = turnDone(mia, 8000); await t.submit("Second. MOCK:mia"); await done; await sleep(500);
    rec({ note: "--- the user starts over with /clear" }); const again = mia.wait("thread/started"); await t.submit("/clear", 600); await again; await t.submit("After clear. MOCK:none"); await sleep(3000); await t.screen("after /clear");
    rec({ note: "--- mia writes the first message of a new session" });
    const second = mia.wait("thread/started"), t2 = await tui(ctx, [], { name: "terminal 2" }), id2 = (await second).params.thread.id;
    done = mia.wait("thread/status/changed", 8000, (p) => p.threadId === id2 && p.status.type === "idle"); await mia.call("turn/start", { threadId: id2, input: [{ type: "text", text: "From mia. MARK-first MOCK:text" }] }); await done; await sleep(1000); await t2.screen("second terminal, first message from mia");
    rec({ note: "--- the server is killed" }); ctx.server.kill("SIGKILL"); await sleep(4000); await t.screen("server gone"); await t2.screen("server gone, second terminal"); rec({ note: `terminals ended: ${t.exit ?? "no"}, ${t2.exit ?? "no"}` });
    t.hangup(); t2.hangup(); await t.exited; await t2.exited;
  },
  // Two things that neither the hooks nor the terminal reports: a command that
  // outlives its turn, and a question that does not stop the turn.
  async shared_background(ctx) {
    const { rec, sleep } = ctx, mia = await start(ctx, QUESTIONS);
    const { thread } = await mia.call("thread/start", { ...NEW, approvalPolicy: "never", sandbox: "danger-full-access" }), threadId = thread.id;
    rec({ note: "--- a command that goes on after the turn" }); await say(mia, threadId, "MOCK:bg_8"); await mia.call("thread/backgroundTerminals/list", { threadId }); await sleep(9000);
    await mia.call("thread/backgroundTerminals/list", { threadId });
    rec({ note: "--- a question that does not stop the turn" }); await say(mia, threadId, "MOCK:askasync"); await sleep(1500);
    ctx.server.kill("SIGTERM"); await sleep(500);
  },
  // A folder with agent settings of its own that the user has never opened.
  async shared_trust(ctx) {
    const { sleep, rec } = ctx, mia = await start(ctx, [], { trust: [] });
    execSync("git init -q /tmp/repo && mkdir -p /tmp/repo/.codex && echo 'model_verbosity = \"low\"' > /tmp/repo/.codex/config.toml");
    const t = await tui(ctx, ["-C", "/tmp/repo"], { cwd: "/tmp/repo" }); await t.screen("terminal in a new repository");
    t.hangup(); await t.exited; await sleep(500);
    rec({ note: "--- the same folder, opened by mia first" }); const { thread } = await mia.call("thread/start", { ...NEW, cwd: "/tmp/repo" }); await say(mia, thread.id, "MOCK:none");
    const t2 = await tui(ctx, ["resume", thread.id], { cwd: "/tmp/repo" }); await t2.screen("terminal joins"); t2.hangup(); await t2.exited; ctx.server.kill("SIGTERM"); await sleep(500);
  },
  // The documented command for a message to a running session.
  async queue(ctx) {
    const { rec, sleep, agent } = ctx, mia = await start(ctx);
    const { thread } = await mia.call("thread/start", NEW); await say(mia, thread.id, "First. MOCK:text");
    const t = await tui(ctx, ["resume", thread.id]);
    const queue = (mark) => new Promise((resolve) => { const argv = ["queue", "--thread", thread.id, "--message", `From: reviewer bot (not the user). MARK-${mark} MOCK:none`, ...REMOTE]; rec({ launch: ["codex", ...argv], name: "queue" });
      const c = spawn("codex", argv, { cwd: "/work", env: { ...process.env, ...agent.env } }); let out = ""; for (const s of [c.stdout, c.stderr]) s.on("data", (d) => out += d); c.once("exit", (code) => { rec({ note: `codex queue: exit ${code}, ${out.trim()}` }); resolve(); }); });
    rec({ note: "--- idle" }); await queue("queued-idle"); await sleep(3000); await t.screen("queued while idle");
    rec({ note: "--- working" }); const done = turnDone(mia); await t.submit("MOCK:slow"); await sleep(2000); await queue("queued-working"); await t.screen("queued while working"); await done; await sleep(4000); await t.screen("later");
    t.hangup(); await t.exited; ctx.server.kill("SIGTERM"); await sleep(500);
  },
};
