// The remaining places a state could be read from: transcript files and
// notifications to the terminal or to a program.
import fs from "node:fs";
import { open, turn, turnEnd, quit, PERMISSIONS, FAST_RETRIES } from "./common.mjs";
// Records the type of every line as it is appended to the transcript.
function follow(rec, path) {
  let at = 0;
  const label = (o) => [o.type, o.subtype, o.payload?.type, o.payload?.role ?? o.message?.role, o.payload?.reason, o.message?.stop_reason, o.isApiErrorMessage && "isApiErrorMessage", o.interruptedMessageId && "interruptedMessageId"].filter(Boolean).join(" ");
  const timer = setInterval(() => { try { const text = fs.readFileSync(path, "utf8").slice(at), end = text.lastIndexOf("\n") + 1; if (!end) return; at += end; rec({ transcript: text.slice(0, end).trim().split("\n").map((l) => label(JSON.parse(l))) }); } catch {} }, 50);
  return () => clearInterval(timer);
}
export const scenes = {
  async transcript(ctx) {
    const { cli, agent, rec, hooks, sleep } = ctx, codex = cli === "codex";
    const started = hooks.wait("SessionStart", 60000), t = await open(ctx, { env: FAST_RETRIES[cli], extra: PERMISSIONS[cli] });
    if (codex) t.submit("MOCK:none");
    const { body } = await started; rec({ transcript_path: body.transcript_path, exists: fs.existsSync(body.transcript_path) });
    const stop = follow(rec, body.transcript_path); await sleep(1500);
    const step = async (note, text, during) => { rec({ note: `--- ${note}` }); const end = turnEnd(ctx, 6000); await t.submit(text); await during?.(); await end; await sleep(1500); };
    await step("plain reply", "MOCK:text");
    await step("approval open for 5 s", "MOCK:shell", async () => { await hooks.wait("PermissionRequest"); await sleep(5000); rec({ note: "now allowed" }); t.type("\r"); });
    await step("interrupted", "MOCK:slow", async () => { await sleep(2500); t.type("\x1b"); });
    await step("API error", "MOCK:e500");
    rec({ note: "--- quit" }); await quit(ctx, t); await sleep(300); stop();
  },
  // Every notification the program can send, switched on for this session only.
  async notify(ctx) {
    const { cli, rec, hooks, sleep } = ctx, codex = cli === "codex";
    const t = await open(ctx, codex ? { extra: [...PERMISSIONS.codex, "-c", "features.default_mode_request_user_input=true", "-c", 'notify=["sh","-c","curl -s --data-binary \\"$1\\" \\"${MIA_HOOK_URL}notify\\"","notify"]', "-c", 'tui.notifications=true', "-c", 'tui.notification_method="osc9"', "-c", 'tui.notification_condition="always"'] }
      : { extra: PERMISSIONS.claude, settings: { preferredNotifChannel: "ghostty" }, programStatus: false });
    const step = async (note, text, during) => { rec({ note: `--- ${note}` }); const end = turnEnd(ctx, 9000); await t.submit(text); await during?.(); await end; await sleep(1000); };
    await step("plain reply", "MOCK:none"); if (!codex) await sleep(66000);
    await step("approval", "MOCK:shell", async () => { await hooks.wait("PermissionRequest"); await sleep(8000); t.type("\r"); });
    await step("question", "MOCK:ask", async () => { await sleep(9000); t.type("\r"); });
    await step("interrupted", "MOCK:slow", async () => { await sleep(2500); t.type("\x1b"); });
    if (codex) await step("API error", "MOCK:e500");
    await quit(ctx, t);
  },
};
