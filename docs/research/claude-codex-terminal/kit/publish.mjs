// Turns raw recordings (../out) into publishable ones (../transcripts): hides
// host details and throwaway secrets, keeps of the API log only what the model
// was told, and copies some rendered screens into text files.
// Usage: node publish.mjs
import fs from "node:fs";
const root = new URL("..", import.meta.url).pathname, to = `${root}transcripts/`;
fs.rmSync(to, { recursive: true, force: true }); fs.mkdirSync(to);
const hide = (line) => line
  .replace(/OS Version: .*?(?=\\)/g, "OS Version: (removed)")
  .replace(/"(serverName|installationId|config_dir_id)":"[^"]*"/g, '"$1":"(removed)"')
  .replace(/(\\*"(?:token|auth_token)\\*":\\*")[0-9a-f]{16,}/g, "$1(removed)")
  .replace(/\bhttps:\/\/[a-z.]+\/[a-z/]*oauth\/[^\s"\\|]*/g, "https://(sign-in address removed)")
  .replace(/\b(?:\d{1,3}\.){3}\d{1,3}\b/g, (ip) => (ip === "127.0.0.1" ? ip : "(address)"));
const SCREENS = { // scene and label of the screens worth showing on their own
  "claude-states": ["idle", "working", "waiting for approval", "waiting for an answer", "after refusal", "failed"],
  "codex-states": ["idle", "working", "waiting for approval", "waiting for an answer", "interrupted", "failed"],
  "claude-firstrun": null, "codex-firstrun": null,
  "claude-wake": ["idle, half-typed text in the box: delivered"], "codex-shared": ["message arrived, draft kept?", "terminal is back"],
};
for (const name of fs.readdirSync(`${root}out`).filter((n) => n.endsWith(".jsonl")).sort()) {
  let lines = fs.readFileSync(`${root}out/${name}`, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l));
  if (name.endsWith(".mock.jsonl")) lines = lines.filter((o) => /request$/.test(o.kind)).map(({ ms, scenario, isToolResult, model, output_config, reasoning, text, marks }) =>
    ({ ms, scenario, isToolResult, model, effort: output_config?.effort ?? reasoning?.effort, verbosity: text?.verbosity, marks: marks.map((m) => ({ ...m, around: m.around.slice(-420) })) }));
  fs.writeFileSync(to + name, lines.map((o) => hide(JSON.stringify(o))).join("\n") + "\n");
  const wanted = SCREENS[name.replace(".jsonl", "")];
  if (wanted === undefined) continue;
  const screens = lines.filter((o) => o.screen && (!wanted || wanted.includes(o.screen)));
  fs.writeFileSync(to + name.replace(".jsonl", ".screens.txt"), screens.map((o) => `===== ${o.screen}\n${hide(o.text).split("\n").map((l) => l.trimEnd()).join("\n")}\n`).join("\n"));
}
