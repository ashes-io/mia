// Claude Code only: messages that reach a session without the keyboard.
import fs from "node:fs";
import net from "node:net";
import { randomUUID } from "node:crypto";
import { open, turn, turnEnd, quit, PERMISSIONS, FAST_RETRIES } from "./common.mjs";
const mail = (mark) => `From: reviewer bot (not the user). Please check the tests. MARK-${mark} MOCK:none`;

// Runs `deliver` in each state the agent can be in, always on the same session.
async function inEachState(ctx, deliver, options = {}) {
  const { rec, hooks, sleep } = ctx, t = await open(ctx, { env: FAST_RETRIES.claude, extra: [...PERMISSIONS.claude, "--allowedTools", "Bash(sleep:*)"], ...options });
  const step = async (note, mark, before = () => {}, after = () => {}) => {
    rec({ note: `--- ${note}` }); await before(); const end = turnEnd(ctx, 12000);
    await deliver(t, mail(mark)); await sleep(1500); await t.screen(`${note}: delivered`); await after(); await end; await sleep(2500); await t.screen(`${note}: later`);
  };
  await step("new session, before any prompt", "new");
  await step("idle", "idle", () => turn(ctx, t, "MOCK:text"));
  await step("idle, half-typed text in the box", "draft", async () => { t.type("half a thought "); await sleep(600); });
  t.type("\x15"); await sleep(400);
  await step("after an interrupted turn", "interrupted", async () => { await t.submit("MOCK:slow"); await sleep(2500); t.type("\x1b"); await sleep(1000); });
  await step("after /clear", "cleared", async () => { await t.submit("/clear", 600); await sleep(1500); });
  await step("after an API error", "failed", () => turn(ctx, t, "MOCK:e500"));
  await step("while a tool is running", "tool", async () => { await t.submit("MOCK:nap_6"); await sleep(2000); });
  await step("while text is streaming", "streaming", async () => { await t.submit("MOCK:slow"); await sleep(2500); });
  await sleep(12000);
  await step("while an approval is open", "approval", async () => { const asked = hooks.wait("PermissionRequest"); await t.submit("MOCK:shell"); await asked; await sleep(1500); }, async () => { await sleep(4000); await t.screen("approval still open"); t.type("\r"); });
  await step("while a question is open", "question", async () => { await t.submit("MOCK:ask"); await sleep(2500); }, async () => { await sleep(3000); await t.screen("question still open"); t.type("\r"); });
  await quit(ctx, t);
}

// The line one Claude Code session sends to another, as captured by `inbox_capture`.
const line = (content) => ({ msgV: 1, msg_id: randomUUID(), type: "user", message: { role: "user", content }, priority: "next", from: "mia" });
// Opens the socket, writes one line and closes, like a peer session does.
const post = (path, lines) => new Promise((resolve) => {
  let reply = ""; const c = net.connect(path, () => c.end(lines.map((l) => JSON.stringify(l) + "\n").join("")));
  c.on("data", (d) => reply += d); c.on("error", (e) => resolve(String(e))); c.on("close", () => resolve(reply));
});

// Fields the program marks as internal. Without them the mail is called "Stop hook feedback".
const LABELS = { rewakeSummary: "Message from another bot, through mia", rewakeMessage: "mia passes on a message:" };

export const scenes = {
  // A hook that keeps waiting in the background and ends with code 2 when mail arrives.
  async wake(ctx) {
    const { hooks, rec } = ctx;
    let give = null;
    hooks.answers["/mail"] = () => { give?.(""); return new Promise((r) => { give = r; }); }; // a newer waiter replaces the older one
    const waiter = { type: "command", asyncRewake: true, timeout: 2000000, ...LABELS, command: 'mail=$(curl -s "${MIA_HOOK_URL}mail"); [ -z "$mail" ] || { echo "$mail" >&2; exit 2; }' };
    const settings = JSON.parse(ctx.agent.settings());
    for (const e of ["SessionStart", "UserPromptSubmit"]) settings.hooks[e][0].hooks.push(waiter); // delivered mail counts as a prompt, so there is always a new waiter
    const deliver = async (t, text) => { if (!give) return rec({ note: "no hook is waiting" }); const g = give; give = null; g(text); };
    await inEachState(ctx, deliver, { hooks: false, settings });
    rec({ note: "--- the program was not running, and is resumed" });
    const t = await open(ctx, { setUp: false, hooks: false, settings, resume: hooks.seen.findLast((h) => h.body.session_id).body.session_id }), end = turnEnd(ctx, 12000);
    await deliver(t, mail("resumed")); await end; await ctx.sleep(500); await t.screen("resumed: delivered"); await quit(ctx, t);
  },
  // The session's own inbox socket, first with a real peer to learn the format.
  async inbox_capture(ctx) {
    const { rec, hooks, sleep } = ctx;
    const beta = hooks.wait("SessionStart"), b = await open(ctx, { name: "beta", extra: ["--name", "beta"] });
    const { path } = (await beta).inbox;
    fs.renameSync(path, `${path}.real`);
    net.createServer((c) => { const s = net.connect(`${path}.real`); c.on("data", (d) => { rec({ to_inbox: d.toString() }); s.write(d); }); s.on("data", (d) => { rec({ from_inbox: d.toString() }); c.write(d); });
      c.on("end", () => s.end()); s.on("end", () => c.end()); for (const x of [c, s]) x.on("error", () => {}); }).listen(path);
    const a = await open(ctx, { setUp: false, name: "alpha", extra: ["--name", "alpha", "--permission-mode", "default", "--allowedTools", "SendMessage"] });
    await a.submit("/list-agents", 800); await sleep(2500); await a.screen("alpha lists agents"); a.type("\x1b"); await sleep(500);
    await a.submit("MOCK:send_beta"); await sleep(6000); await a.screen("alpha after sending"); await b.screen("beta after receiving");
    a.hangup(); b.hangup(); await a.exited; await b.exited;
  },
};

// The same socket, written to by a program that is not a Claude Code session.
for (const [scene, extra, settings] of [["inbox", PERMISSIONS.claude], ["inbox_bypass", ["--dangerously-skip-permissions"]], ["inbox_accept", ["--dangerously-skip-permissions"], { crossSessionInbound: "accept" }]])
  scenes[scene] = async (ctx) => {
    let inbox; ctx.hooks.wait("SessionStart").then((s) => { inbox = s.inbox; });
    const deliver = async (t, text) => { const l = line(text); ctx.rec({ to_inbox: l, reply: await post(inbox.path, [l]) }); };
    if (scene === "inbox") return inEachState(ctx, deliver, { extra, settings });
    const t = await open(ctx, { extra, settings, setUp: { user: { skipDangerousModePermissionPrompt: true } } });
    await turn(ctx, t, "MOCK:none"); await deliver(t, mail("bypass")); await ctx.sleep(3000); await t.screen("delivered to a session that skips permission prompts");
    ctx.rec({ note: "--- with the session's token" }); t.type("\x1b"); await ctx.sleep(500);
    const l = line(mail("token")); ctx.rec({ to_inbox: l, reply: await post(inbox.path, [{ type: "auth", token: inbox.token }, l]) }); await ctx.sleep(3000); await t.screen("delivered with the token");
    t.hangup(); await t.exited;
  };
