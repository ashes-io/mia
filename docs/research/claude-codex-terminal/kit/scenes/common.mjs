// Steps shared by the scenes.
export const PERMISSIONS = { // so that the mock's shell command asks for approval
  claude: ["--permission-mode", "default"], codex: ["-a", "on-request", "-s", "workspace-write"],
};
export const FREE = { // so that it runs without asking
  claude: ["--permission-mode", "default", "--allowedTools", "Bash"], codex: ["-a", "never", "-s", "danger-full-access"],
};
export const FAST_RETRIES = { claude: { CLAUDE_CODE_MAX_RETRIES: "1" }, codex: {} };

// Starts the CLI for a user who has set it up, and waits for its prompt.
export async function open(ctx, { setUp, env, cwd, name, programStatus, wait = true, cols, rows, ...options } = {}) {
  const { agent, rec, Term, sleep } = ctx;
  if (setUp !== false) agent.setUp(setUp);
  const t = new Term(rec, await agent.argv(options), { env: { ...agent.env, ...env }, cwd, name, programStatus, cols, rows });
  if (wait) { await t.until(agent.ready); await sleep(1500); }
  return t;
}
// Resolves with the event that ends the running turn.
export const turnEnd = ({ hooks }, ms = 30000) => Promise.race(["Stop", "StopFailure", "Interrupt"].map((e) => hooks.wait(e, ms, undefined, true)));

export async function turn(ctx, t, text, ms) { const end = turnEnd(ctx, ms); await t.submit(text); const e = await end; await ctx.sleep(500); return e; }
export async function quit(ctx, t) { await t.submit(ctx.agent.quit, 600); await Promise.race([t.exited, ctx.sleep(8000)]); if (!t.exit) { await t.screen("still running after quit"); t.hangup(); await Promise.race([t.exited, ctx.sleep(5000)]); } }
