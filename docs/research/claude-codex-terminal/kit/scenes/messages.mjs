// How a message from mia reaches the agent in each state.
import { open, turn, turnEnd, quit, PERMISSIONS, FREE } from "./common.mjs";
const mail = (mark, then = "none") => `From: reviewer bot (not the user). Please check the tests. MARK-${mark} MOCK:${then}`;

export const scenes = {
  // Typed into the terminal as a paste followed by Enter.
  async paste_idle(ctx) {
    const { rec } = ctx, t = await open(ctx);
    rec({ note: "--- paste, 150 ms, Enter" }); await turn(ctx, t, mail("gap"));
    rec({ note: "--- paste and Enter in one write" }); let end = turnEnd(ctx, 8000); t.type(`\x1b[200~${mail("onewrite")}\x1b[201~\r`); await end; await t.screen("one write");
    rec({ note: "--- three lines" }); end = turnEnd(ctx, 8000); await t.submit(`line one MARK-line1\nline two MARK-line2\n${mail("line3")}`); await end; await t.screen("three lines");
    rec({ note: "--- long text" }); end = turnEnd(ctx, 8000); await t.submit("x".repeat(30) + "\n" + "long text ".repeat(600) + mail("long")); await end; await t.screen("long text");
    await quit(ctx, t);
  },
  async paste_streaming(ctx) {
    const { rec, sleep } = ctx, t = await open(ctx);
    const end = turnEnd(ctx); await t.submit("MOCK:slow"); await sleep(3000);
    rec({ note: "--- message while text is streaming" }); await t.submit(mail("streaming")); await t.screen("queued"); await end; await sleep(4000); await t.screen("later");
    await quit(ctx, t);
  },
  async paste_tool(ctx) {
    const { agent, rec, sleep } = ctx, t = await open(ctx, { extra: FREE[agent.name] });
    const end = turnEnd(ctx); await t.submit("MOCK:nap_8"); await sleep(3000);
    rec({ note: "--- message while a tool is running" }); await t.submit(mail("tool")); await t.screen("queued"); await end; await sleep(4000); await t.screen("later");
    await quit(ctx, t);
  },
  async paste_approval(ctx) {
    const { agent, rec, hooks, sleep } = ctx, t = await open(ctx, { extra: PERMISSIONS[agent.name] });
    const asked = hooks.wait("PermissionRequest"), end = turnEnd(ctx, 12000); await t.submit("MOCK:shell"); await asked; await sleep(2000);
    rec({ note: "--- message while an approval is open" }); t.paste(mail("approval")); await t.screen("pasted"); t.type("\r"); await t.screen("Enter"); await end; await sleep(4000); await t.screen("later");
    t.hangup(); await t.exited;
  },
  async paste_question(ctx) {
    const { agent, rec, sleep } = ctx, t = await open(ctx, { extra: agent.name === "codex" ? ["-c", "features.default_mode_request_user_input=true"] : [] });
    const end = turnEnd(ctx, 12000); await t.submit("MOCK:ask"); await sleep(2500);
    rec({ note: "--- message while a question is open" }); t.paste(mail("question")); await t.screen("pasted"); t.type("\r"); await t.screen("Enter"); await end; await sleep(4000); await t.screen("later");
    t.hangup(); await t.exited;
  },
  async paste_draft(ctx) {
    const { rec, sleep } = ctx, t = await open(ctx);
    t.type("half a thought "); await sleep(500); await t.screen("draft");
    rec({ note: "--- message while the user's text is in the box" }); const end = turnEnd(ctx, 8000); await t.submit(mail("draft")); await end; await t.screen("sent");
    await quit(ctx, t);
  },
  // Handed over by hooks.
  async hook_stop(ctx) {
    const { agent, rec, hooks, sleep } = ctx, t = await open(ctx);
    let box = [mail("stop-reason")];
    hooks.answers.Stop = () => box.length ? { decision: "block", reason: box.shift() } : null;
    rec({ note: "--- Stop hook hands over waiting mail" }); await t.submit("MOCK:text"); await sleep(5000); await t.screen("after mail");
    if (agent.name === "claude") {
      box = [mail("stop-context")];
      hooks.answers.Stop = () => box.length ? { hookSpecificOutput: { hookEventName: "Stop", additionalContext: box.shift() } } : null;
      rec({ note: "--- the same as additionalContext" }); await t.submit("Next. MOCK:text"); await sleep(5000); await t.screen("after mail as context");
    }
    rec({ note: "--- a Stop hook that asks to continue 20 times" });
    let n = 0; hooks.answers.Stop = () => (n < 20 ? { decision: "block", reason: `again ${++n} MARK-loop-${n} MOCK:none` } : null);
    await t.submit("MOCK:none"); await sleep(9000); rec({ note: `the agent was continued ${n} times` }); hooks.answers.Stop = null;
    await sleep(2000); t.type("\x1b"); await sleep(1000); await quit(ctx, t);
  },
  async hook_context(ctx) {
    const { agent, hooks, sleep } = ctx;
    for (const e of ["SessionStart", "UserPromptSubmit", "PreToolUse", "PostToolUse"])
      hooks.answers[e] = () => ({ hookSpecificOutput: { hookEventName: e, additionalContext: `From: reviewer bot. MARK-${e.toLowerCase()}` } });
    const t = await open(ctx, { extra: FREE[agent.name] });
    await turn(ctx, t, "MOCK:nap_1"); await sleep(500); await t.screen("after"); await quit(ctx, t);
  },
};

// An approval is announced to its hook before it is shown. mia can hold the
// hook until its own typing has gone through.
scenes.paste_lock = async (ctx) => {
  const { agent, rec, hooks, sleep } = ctx, t = await open(ctx, { extra: PERMISSIONS[agent.name] });
  hooks.answers.PermissionRequest = async () => { rec({ note: "approval announced; mia is still typing" }); await t.submit(mail("locked")); await sleep(300); rec({ note: "mia lets the approval through" }); return null; };
  const end = turnEnd(ctx, 15000); await t.submit("MOCK:shell"); await sleep(5000); await t.screen("approval, untouched"); t.type("\r"); await end; await sleep(1500); await t.screen("after the approval");
  t.hangup(); await t.exited;
};
