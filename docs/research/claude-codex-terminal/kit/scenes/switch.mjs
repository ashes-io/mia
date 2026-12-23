// One session, opened in turn (and at once) by the terminal interface and by
// the interface for programs that mia's own chat view uses.
import { open, turn, quit } from "./common.mjs";
import { claudePrint, appServer } from "../structured.mjs";
const FLAGS = {
  claude: ["--model", "claude-sonnet-5-6", "--effort", "high", "--permission-mode", "acceptEdits", "--append-system-prompt", "MARK-instructions"],
  codex: ["-m", "gpt-6-luna", "-a", "on-request", "-s", "read-only", "-c", "model_reasoning_effort=high", "-c", "developer_instructions=MARK-instructions"],
};
const START = { cwd: "/work", model: "gpt-6-luna", approvalPolicy: "on-request", sandbox: "read-only", developerInstructions: "MARK-instructions", config: { model_reasoning_effort: "high" } };
const said = (mark, more = "none") => `Prompt MARK-${mark} MOCK:${more}`;

// The chat view's side: opens the session, or a new one, and can play turns.
async function chat({ cli, rec, agent }, id, flags = false) {
  if (cli === "claude") {
    const p = claudePrint(rec, [...(id ? ["--resume", id] : ["--session-id", (id = crypto.randomUUID())]), ...(flags ? FLAGS.claude : [])], agent.env);
    return { id, turn: (text) => p.turn(text), close: () => p.close() };
  }
  const s = await appServer(rec, [], agent.env).start();
  const { thread, ...rest } = await s.call(...(id ? ["thread/resume", { threadId: id, excludeTurns: true }] : ["thread/start", flags ? START : { cwd: "/work" }]));
  const { model, reasoningEffort, approvalPolicy, sandbox } = rest; if (!thread) { s.close(); return null; }
  rec({ note: "the session as the server opened it", model, reasoningEffort, approvalPolicy, sandbox });
  return { id: thread.id, turn: async (text) => { const done = s.wait("turn/completed"); await s.call("turn/start", { threadId: thread.id, input: [{ type: "text", text }] }); return done; }, close: () => s.close() };
}
const idOf = ({ hooks }) => hooks.seen.findLast((h) => h.body.session_id).body.session_id;

export const scenes = {
  async switch(ctx) {
    const { cli, rec, sleep } = ctx;
    rec({ note: "=== starts in the terminal, all flags" });
    let t = await open(ctx, { mcp: true, extra: FLAGS[cli], name: "terminal" }); await turn(ctx, t, said("terminal-1", "text")); const id = idOf(ctx); await quit(ctx, t);
    rec({ note: "=== goes on in the chat view, no flags" });
    let c = await chat(ctx, id); await c.turn(said("chat-1")); await c.close();
    rec({ note: "=== back in the terminal, no flags" });
    t = await open(ctx, { setUp: false, resume: id, name: "terminal" }); await t.screen("history in the terminal"); await turn(ctx, t, said("terminal-2")); await quit(ctx, t);
    rec({ note: "=== a session that starts in the chat view, all flags" });
    c = await chat(ctx, null, true); await c.turn(said("chat-2", "text")); await c.close();
    rec({ note: "=== goes on in the terminal, no flags" });
    t = await open(ctx, { setUp: false, resume: c.id, name: "terminal" }); await t.screen("history in the terminal"); await turn(ctx, t, said("terminal-3")); await quit(ctx, t); await sleep(500);
  },
  // Both open on the same session, each with a process of its own.
  async both(ctx) {
    const { rec, sleep } = ctx;
    let t = await open(ctx, { name: "terminal" }); await turn(ctx, t, said("before", "text")); const id = idOf(ctx);
    rec({ note: "=== the chat view opens the session while the terminal has it open" });
    let c = await chat(ctx, id);
    if (!c) {
      rec({ note: "=== refused; the terminal closes and the chat view tries again" }); await quit(ctx, t); c = await chat(ctx, id); await c.turn(said("chat-1"));
      rec({ note: "=== the terminal opens the session while the chat view has it open" });
      t = await open(ctx, { setUp: false, resume: id, name: "terminal", wait: false }); await Promise.race([t.exited, sleep(5000)]); await t.screen("terminal, opened second"); if (!t.exit) t.hangup(); return c.close();
    }
    await c.turn(said("chat-1")); await sleep(1500); await t.screen("terminal after the chat view's turn");
    await turn(ctx, t, said("terminal-1")); await c.turn(said("chat-2")); await turn(ctx, t, said("terminal-2"));
    rec({ note: "=== both close, and the session is resumed" });
    await c.close(); await quit(ctx, t);
    t = await open(ctx, { setUp: false, resume: id, name: "terminal" }); await t.screen("history after both"); await turn(ctx, t, said("after")); await quit(ctx, t);
  },
};
