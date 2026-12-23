// What the hooks cost, and what a broken hook does to the session.
import { open, turn, turnEnd, quit, PERMISSIONS, FREE } from "./common.mjs";
const median = (a) => a.sort((x, y) => x - y)[a.length >> 1];
// Runs with every hook command replaced by `command`.
const broken = (command, timeout) => async (ctx) => {
  const { agent, rec, sleep } = ctx;
  const events = ["SessionStart", "UserPromptSubmit", "PreToolUse", "PermissionRequest", "PostToolUse", "Stop", "SessionEnd"];
  const handler = Object.fromEntries(events.map((e) => [e, { command, ...(timeout && { timeout }) }]));
  const t0 = Date.now(), t = await open(ctx, { handler, extra: PERMISSIONS[agent.name], wait: false });
  await t.status("idle", 60000); rec({ note: `prompt ready after ${Date.now() - t0} ms` }); await sleep(1500);
  const at = Date.now(), done = t.status("done", 90000), asked = t.status("blocked", 60000); await t.submit("MOCK:shell"); await asked; rec({ note: `approval shown after ${Date.now() - at} ms` });
  await t.screen("approval", 3000); t.type("\r"); await done; rec({ note: `turn done after ${Date.now() - at} ms` }); await t.screen("after the turn");
  const end = Date.now(); await quit(ctx, t); rec({ note: `quit after ${Date.now() - end} ms` });
};
export const scenes = {
  // A turn with one tool call, over and over, with all hooks and with none.
  async overhead(ctx) {
    const { agent, rec, sleep } = ctx;
    for (const hooks of [true, false, true, false]) {
      const t = await open(ctx, { hooks, extra: FREE[agent.name] }), times = [];
      for (let i = 0; i < 16; i++) { const done = t.status("done"), working = t.status("working"); await t.submit("MOCK:nap_0"); await working; const at = Date.now(); await done; if (i) times.push(Date.now() - at); await sleep(300); }
      rec({ note: `${hooks ? "all hooks" : "no hooks"}: median ${median(times)} ms from working to done, slowest ${times.at(-1)} ms, ${times.length} turns` });
      await quit(ctx, t);
    }
  },
  hook_hangs: broken("sleep 1000", 5),
  hook_fails: broken("echo broken >&2; exit 1"),
  hook_missing: broken("/no/such/mia-hook"),
  hook_server_gone: broken('curl -s -m 600 --data-binary @- http://127.0.0.1:1/'),
};
