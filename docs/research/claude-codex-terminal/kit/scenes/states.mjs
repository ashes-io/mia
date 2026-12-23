// What the program declares in each state of a session.
import { open, turn, turnEnd, quit, PERMISSIONS, FAST_RETRIES } from "./common.mjs";
export const scenes = {
  async states(ctx, { programStatus = true } = {}) {
    const { agent, rec, hooks, sleep } = ctx, codex = agent.name === "codex";
    const t = await open(ctx, { programStatus, env: FAST_RETRIES[agent.name], extra: [...PERMISSIONS[agent.name], ...(codex ? ["-c", "features.default_mode_request_user_input=true"] : [])] });
    await t.screen("idle");
    rec({ note: "--- plain reply" });
    let end = turnEnd(ctx); await t.submit("Say something. MOCK:slow"); await sleep(2500); await t.screen("working"); await end; await sleep(800); await t.screen("done");
    rec({ note: "--- approval, allowed after 9 s" });
    let asked = hooks.wait("PermissionRequest"); end = turnEnd(ctx); await t.submit("MOCK:shell"); await asked; await sleep(9000); await t.screen("waiting for approval"); t.type("\r"); await end; await sleep(800);
    rec({ note: "--- approval, refused with Escape" });
    asked = hooks.wait("PermissionRequest"); end = turnEnd(ctx); await t.submit("Again. MOCK:shell"); await asked; await sleep(1500); await t.screen("waiting for approval 2"); t.type("\x1b"); await end; await sleep(1200); await t.screen("after refusal");
    rec({ note: "--- question" });
    end = turnEnd(ctx); await t.submit("MOCK:ask"); await sleep(9000); await t.screen("waiting for an answer"); t.type("\r"); await end; await sleep(1200); await t.screen("after the answer");
    if (codex) {
      rec({ note: "--- question that does not stop the turn" });
      end = turnEnd(ctx); await t.submit("MOCK:askasync"); await end; await sleep(2500); await t.screen("open question after the turn"); t.type("\x1b"); await sleep(800); await t.screen("after Escape");
    }
    rec({ note: "--- interrupted with Escape" });
    end = turnEnd(ctx); await t.submit("MOCK:slow"); await sleep(2500); t.type("\x1b"); await end; await sleep(1200); await t.screen("interrupted");
    rec({ note: "--- API error 500" });
    if (codex) { t.type("\x15"); await sleep(300); }
    end = turnEnd(ctx, 15000); await t.submit("MOCK:e500"); await end; await sleep(1500); await t.screen("failed");
    rec({ note: "--- works again" });
    await turn(ctx, t, "MOCK:none");
    rec({ note: "--- quit" });
    await quit(ctx, t);
  },
  async states_plain(ctx) { return scenes.states(ctx, { programStatus: false }); },
  // How long the reminders about an unattended session take.
  async reminders(ctx) {
    const { agent, hooks, sleep } = ctx;
    const t = await open(ctx, { extra: PERMISSIONS[agent.name] });
    await turn(ctx, t, "MOCK:none"); await sleep(70000);
    const asked = hooks.wait("PermissionRequest"); await t.submit("MOCK:shell"); await asked; await sleep(20000);
    t.type("\x1b"); await sleep(1500); await quit(ctx, t);
  },
};
