// What the launch flags set, what a resume brings back, and whether the
// user's own hooks and MCP servers go on working beside mia's.
import { execSync } from "node:child_process";
import { open, turn, quit } from "./common.mjs";
const OWN = 'curl -s --data-binary @- "$MIA_HOOK_URL"user-hook'; // stands for a hook of the user's own
const ID = "11111111-2222-4333-8444-555555555555";
const files = (rec) => rec({ files: execSync("cd && find .claude .codex -name '*.jsonl' -o -name '*.sqlite' 2>/dev/null | sort || true").toString().trim().split("\n") });
const RUNS = {
  claude: [
    ["all flags, first prompt on the command line", { session: ID, mcp: true, prompt: "First. MOCK:none", extra: ["--name", "review", "--model", "claude-sonnet-5-6", "--effort", "high", "--permission-mode", "acceptEdits", "--append-system-prompt", "MARK-first-instructions", "--allowedTools", "mcp__mia"] }],
    ["resume, no flags", { resume: ID }],
    ["resume, other flags", { resume: ID, mcp: true, extra: ["--model", "claude-opus-5-6", "--effort", "low", "--permission-mode", "plan", "--append-system-prompt", "MARK-second-instructions"] }],
    ["resume, other instructions, no snapshot", { resume: ID, extra: ["--append-system-prompt", "MARK-third-instructions", "--system-prompt-snapshot", "off"] }],
    ["fork with an id chosen in advance", { resume: ID, session: ID.replace(/^1+/, "22222222"), extra: ["--fork-session"] }],
    ["the same id for a new session", { session: ID }],
    ["approvals by hand", { session: ID.replace(/^1+/, "33333333"), extra: ["--permission-mode", "default"] }],
    ["approvals by hand, resumed without flags", { resume: ID.replace(/^1+/, "33333333") }],
    ["resume an unknown id", { resume: ID.replace(/^1+/, "99999999") }],
  ],
  codex: [
    ["all flags, first prompt on the command line", { mcp: true, prompt: "First. MOCK:none", extra: ["-m", "gpt-6-luna", "-a", "on-request", "-s", "read-only", "-c", "model_reasoning_effort=high", "-c", "model_verbosity=low", "-c", "developer_instructions=MARK-first-instructions"] }],
    ["resume, no flags", { resume: true }],
    ["resume, other flags", { resume: true, mcp: true, extra: ["-m", "gpt-6.1-sol", "-a", "never", "-s", "workspace-write", "-c", "model_reasoning_effort=low", "-c", "developer_instructions=MARK-second-instructions"] }],
    ["resume an unknown id", { resume: "01a00000-0000-7000-8000-000000000000" }],
  ],
};
export const scenes = {
  async launch(ctx) {
    const { cli, agent, rec, hooks, sleep } = ctx, user = { command: "node", args: ["/kit/mcp-mia.mjs"] };
    agent.setUp(cli === "claude" ? { user: { hooks: Object.fromEntries(["SessionStart", "Stop"].map((e) => [e, [{ hooks: [{ type: "command", command: OWN }] }]])) }, mcpServers: { own: { type: "stdio", ...user } } }
      : { extra: `mcp_servers.own = { command = "node", args = ["/kit/mcp-mia.mjs"] }` });
    if (cli === "codex") await agent.userHooks(["SessionStart", "Stop"], OWN);
    let id;
    for (const [what, options] of RUNS[cli]) {
      rec({ note: `=== ${what}` });
      const t = await open(ctx, { setUp: false, ...options, ...(options.resume === true && { resume: id }), wait: false, name: what });
      await Promise.race([sleep(6000), t.exited]); await t.screen(what); if (t.exit) continue;
      await turn(ctx, t, "Next. MOCK:mia"); id = hooks.seen.findLast((h) => h.body.session_id).body.session_id; files(rec); await quit(ctx, t);
    }
  },
};
