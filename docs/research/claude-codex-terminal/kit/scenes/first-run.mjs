// Which screens a person meets before the prompt, on a new machine and later.
import { execSync } from "node:child_process";
export const scenes = {
  async firstrun({ agent, rec, hooks, sleep, Term }) {
    const argv = await agent.argv({ hooks: agent.name === "claude" });
    const walk = async (name, cwd, keys = 9) => {
      rec({ note: name });
      const t = new Term(rec, argv, { env: agent.env, cwd, name });
      await sleep(5000);
      let before = "";
      for (let i = 1; i <= keys; i++) {
        const text = await t.screen(`${name} ${i}`);
        if (text === before || hooks.seen.some((h) => h.event === "SessionStart" && h.name !== "used" && (h.name = "used"))) break;
        before = text;
        // The API key question and the trust question start on "No".
        t.type(/Yes\s+❯ No/.test(text) ? "\x1b[A\r" : /❯ No, exit/.test(text) ? "\x1b[B\r" : "\r"); await sleep(2500);
      }
      await t.screen(`${name} end`);
      t.hangup(); await t.exited;
    };
    if (agent.name === "codex") agent.setUp({ trust: [] });
    await walk("new user", "/work");
    await walk("same user, same folder", "/work");
    execSync("mkdir /tmp/plain && git init -q /tmp/repo && mkdir -p /tmp/repo/.claude /tmp/repo/.codex && echo '{}' > /tmp/repo/.claude/settings.json && echo 'model_verbosity = \"low\"' > /tmp/repo/.codex/config.toml");
    if (agent.name === "claude") {
      rec({ note: "only Enter at the trust question" });
      const t = new Term(rec, argv, { env: agent.env, cwd: "/tmp/plain", name: "only Enter" }); await sleep(4000); t.type("\r"); await t.exited;
    }
    await walk("same user, new folder", "/tmp/plain");
    await walk("same user, new repository with agent settings", "/tmp/repo");
  },
};
