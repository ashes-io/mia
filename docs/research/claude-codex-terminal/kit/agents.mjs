// How each CLI is started interactively. mia's settings travel on the command
// line and in the environment; the user's own files are never written.
import fs from "node:fs";
import readline from "node:readline";
import { spawn } from "node:child_process";
import { HOOK_COMMAND } from "./term.mjs";

const home = process.env.HOME;
const hook = (more = {}) => [{ hooks: [{ type: "command", command: HOOK_COMMAND, ...more }] }];
const MCP = { command: "node", args: ["/kit/mcp-mia.mjs"] };

export const claude = {
  name: "claude",
  env: { ANTHROPIC_BASE_URL: "http://mock:8080", ANTHROPIC_API_KEY: "sk-ant-dummy-key-for-the-mock-server", CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: "1", CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL: "1" },
  events: ["SessionStart", "UserPromptSubmit", "PreToolUse", "PermissionRequest", "PostToolUse", "PostToolUseFailure", "PermissionDenied", "Notification", "Elicitation", "Stop", "StopFailure", "Interrupt", "SubagentStart", "SubagentStop", "PreCompact", "PostCompact", "SessionEnd"],
  // What the first start leaves behind for a user who has set the CLI up.
  setUp({ trust = ["/work"], user = {}, mcpServers = {} } = {}) {
    fs.mkdirSync(`${home}/.claude`, { recursive: true });
    fs.writeFileSync(`${home}/.claude/settings.json`, JSON.stringify(user));
    fs.writeFileSync(`${home}/.claude.json`, JSON.stringify({ mcpServers, hasCompletedOnboarding: true, theme: "dark", customApiKeyResponses: { approved: [this.env.ANTHROPIC_API_KEY.slice(-20)], rejected: [] },
      projects: Object.fromEntries(trust.map((d) => [d, { hasTrustDialogAccepted: true }])) }));
  },
  settings(more = {}, handler = {}) {
    return JSON.stringify({ hooks: Object.fromEntries(this.events.map((e) => [e, hook(handler[e])])), ...more });
  },
  argv({ hooks = true, settings, handler, mcp = false, extra = [], resume, session, prompt } = {}) {
    return ["claude", ...(hooks || settings ? ["--settings", hooks ? this.settings(settings, handler) : JSON.stringify(settings)] : []),
      ...(mcp ? ["--mcp-config", JSON.stringify({ mcpServers: { mia: { type: "stdio", ...MCP } } })] : []),
      ...(session ? ["--session-id", session] : []), ...(resume ? ["--resume", resume] : []), ...extra, ...(prompt ? ["--", prompt] : [])]; // without "--", list flags such as --allowedTools swallow the prompt
  },
  quit: "/exit",
  ready: /❯/,
};

const PROVIDER = '{name="mock",base_url="http://mock:8080/v1",env_key="MOCK_API_KEY",wire_api="responses",supports_websockets=false,request_max_retries=1,stream_max_retries=1}';
export const toml = (v) => typeof v === "string" ? JSON.stringify(v) : Array.isArray(v) ? `[${v.map(toml).join(",")}]`
  : v && typeof v === "object" ? `{${Object.entries(v).map(([k, x]) => `${/^\w+$/.test(k) ? k : JSON.stringify(k)}=${toml(x)}`).join(",")}}` : String(v);

export const codex = {
  name: "codex",
  env: { MOCK_API_KEY: "dummy" },
  mcp: { ...MCP, default_tools_approval_mode: "approve" },
  events: ["SessionStart", "UserPromptSubmit", "PreToolUse", "PermissionRequest", "PostToolUse", "Stop", "Interrupt", "SubagentStart", "SubagentStop", "PreCompact", "PostCompact", "SessionEnd"],
  // The provider belongs to the user's own setup, like a sign-in would.
  setUp({ trust = ["/work"], extra = "" } = {}) {
    fs.mkdirSync(`${home}/.codex`, { recursive: true });
    fs.writeFileSync(`${home}/.codex/config.toml`, `model = "gpt-6.1-sol"\nmodel_provider = "mock"\ncheck_for_update_on_startup = false\nmodel_providers.mock = ${PROVIDER}\n${extra}\n[features]\nplugins = false\n[analytics]\nenabled = false\n[feedback]\nenabled = false\n`
      + trust.map((d) => `[projects.${JSON.stringify(d)}]\ntrust_level = "trusted"\n`).join(""));
  },
  // Hooks of the user's own, trusted the way the review screen does it.
  async userHooks(events, command) {
    fs.appendFileSync(`${home}/.codex/config.toml`, events.map((e) => `[[hooks.${e}]]\n[[hooks.${e}.hooks]]\ntype = "command"\ncommand = ${toml(command)}\n`).join(""));
    const own = (await this.listHooks([])).filter((h) => h.source === "user");
    fs.appendFileSync(`${home}/.codex/config.toml`, own.map((h) => `[hooks.state.${toml(h.key)}]\ntrusted_hash = "${h.currentHash}"\n`).join(""));
  },
  hookTable(handler = {}) { return Object.fromEntries(this.events.map((e) => [e, hook({ ...(e === "SessionEnd" || e === "Interrupt" ? { timeout: 3 } : {}), ...handler[e] })])); },
  // Codex skips hooks it does not trust. Trust is a hash per hook, which Codex
  // itself reports, and which can be passed along with the hook.
  async trusted(handler) {
    const table = this.hookTable(handler);
    const own = (await this.listHooks(["-c", `hooks=${toml(table)}`])).filter((h) => h.source === "sessionFlags");
    return { ...table, state: Object.fromEntries(own.map((h) => [h.key, { trusted_hash: h.currentHash }])) };
  },
  async listHooks(argv) {
    const child = spawn("codex", ["app-server", ...argv], { env: { ...process.env, ...this.env }, stdio: ["pipe", "pipe", "ignore"] });
    const send = (m) => child.stdin.write(JSON.stringify(m) + "\n");
    send({ id: 0, method: "initialize", params: { clientInfo: { name: "mia", title: "mia", version: "0.0.0" }, capabilities: { experimentalApi: true, requestAttestation: false } } });
    for await (const line of readline.createInterface({ input: child.stdout })) {
      const m = JSON.parse(line);
      if (m.id === 0) { send({ method: "initialized" }); send({ id: 1, method: "hooks/list", params: { cwds: ["/work"] } }); }
      if (m.id === 1) { child.kill(); return m.result.data[0].hooks; }
    }
  },
  async hooksValue(handler) { return toml(await this.trusted(handler)); },
  async argv({ hooks = true, trust = true, handler, mcp = false, extra = [], resume, prompt } = {}) {
    return ["codex", ...(resume ? ["resume", resume] : []),
      ...(hooks ? ["-c", `hooks=${trust ? await this.hooksValue(handler) : toml(this.hookTable(handler))}`] : []),
      ...(mcp ? ["-c", `mcp_servers.mia=${toml(this.mcp)}`] : []), ...extra, ...(prompt ? [prompt] : [])];
  },
  quit: "/quit",
  ready: /›/,
};
