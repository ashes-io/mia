// Commands with which the user leaves the session mia started, without leaving the program.
import { open, turn, quit } from "./common.mjs";
export const scenes = {
  async new_session(ctx) {
    const { agent, rec, sleep } = ctx, t = await open(ctx);
    await turn(ctx, t, "First. MOCK:text");
    for (const command of { claude: ["/compact", "/clear", "/branch"], codex: ["/compact", "/clear", "/fork"] }[agent.name]) {
      rec({ note: `--- ${command}` }); await t.submit(command, 600); await sleep(3500); await t.screen(command); await turn(ctx, t, `After ${command}. MOCK:text`, 8000);
    }
    await quit(ctx, t);
  },
};
