// Ending a turn and ending the program, and what is left to resume.
import { execSync } from "node:child_process";
import { open, turn, PERMISSIONS, FREE, FAST_RETRIES } from "./common.mjs";
const alive = (what) => { try { return execSync(`pgrep -fc "^${what}"`).toString().trim(); } catch { return "0"; } };
const ctrl = (key, n) => async (t, sleep) => { for (let i = 0; i < n; i++) { t.type(key); await sleep(i + 1 < n ? 250 : 0); } };
const WAYS = {
  "Escape": ctrl("\x1b", 1), "Ctrl+C": ctrl("\x03", 1), "Ctrl+C twice": ctrl("\x03", 2), "Ctrl+D twice": ctrl("\x04", 2),
  "quit command": (t, sleep, agent) => t.submit(agent.quit, 600),
  "SIGINT": async (t) => t.signal("SIGINT"), "SIGTERM": async (t) => t.signal("SIGTERM"), "SIGHUP": async (t) => t.signal("SIGHUP"), "terminal closed": async (t) => t.hangup(),
};
// Each way is tried on a program of its own, in the state `begin` creates.
const tryAll = (begin) => async (ctx) => {
  const { agent, rec, sleep } = ctx;
  for (const [way, act] of Object.entries(WAYS)) {
    rec({ note: `=== ${way}` });
    const seconds = 60 + Object.keys(WAYS).indexOf(way), t = await open(ctx, { extra: FREE[agent.name], env: FAST_RETRIES[agent.name], name: way });
    await begin(ctx, t, seconds);
    const at = Date.now(); await act(t, sleep, agent);
    await Promise.race([t.exited, sleep(7000)]);
    if (!t.exit) await t.screen(`7 s after ${way}`, 0);
    rec({ note: `${way}: ${t.exit ? `ended with "${t.exit}" after ${Date.now() - at} ms` : "still running"}; its shell command: ${alive(`sleep ${seconds}`)} running` });
    if (!t.exit) { t.signal("SIGKILL"); await t.exited; }
    execSync(`pkill -f "^sleep ${seconds}" || true`);
  }
};
export const scenes = {
  stop_idle: tryAll((ctx, t) => turn(ctx, t, "MOCK:none")),
  stop_streaming: tryAll(async (ctx, t) => { await t.submit("MOCK:slow"); await ctx.sleep(2500); }),
  stop_tool: tryAll(async (ctx, t, seconds) => { await t.submit(`MOCK:nap_${seconds}`); await ctx.sleep(2500); }),
  // The turn is over, but a command it started is still running.
  stop_background: tryAll(async (ctx, t, seconds) => { await turn(ctx, t, `MOCK:bg_${seconds}`); await ctx.sleep(1000); }),
  // What the model sees when a cut-off session is resumed.
  async stop_resume(ctx) {
    const { agent, rec, hooks, sleep } = ctx;
    for (const [state, prompt, extra] of [["reply was streaming", "MOCK:slow", FREE], ["tool was running", "MOCK:nap_61", FREE], ["approval was open", "MOCK:shell", PERMISSIONS]])
      for (const [way, act] of [["terminal closed", (t) => t.hangup()], ["SIGTERM", (t) => t.signal("SIGTERM")], ["SIGKILL", (t) => t.signal("SIGKILL")]]) {
        rec({ note: `=== ${state}, ${way}` });
        const before = hooks.seen.length, t = await open(ctx, { extra: extra[agent.name], name: `${state}, ${way}` });
        await turn(ctx, t, "First. MOCK:text"); await t.submit(`Second. ${prompt}`); await sleep(2500);
        if (state.startsWith("reply")) { await t.submit("Queued message MARK-queued"); await sleep(500); }
        await act(t); await t.exited;
        const id = hooks.seen.slice(before).find((h) => h.body.session_id)?.body.session_id;
        const r = await open(ctx, { setUp: false, resume: id, extra: extra[agent.name], name: "resumed" }); await sleep(1500); await r.screen(`resumed: ${state}, ${way}`);
        await turn(ctx, r, `After resume MARK-after-${state.split(" ")[0]}-${way.split(" ")[0].toLowerCase()} MOCK:none`); r.hangup(); await r.exited;
      }
  },
};
