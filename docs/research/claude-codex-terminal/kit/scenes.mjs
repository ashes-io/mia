// Plays one scene with one real interactive CLI and records what it declares.
// Usage: node scenes.mjs <claude|codex> <scene> <output path without extension>
import fs from "node:fs";
import { recorder, hookServer, Term, sleep } from "./term.mjs";
import * as agents from "./agents.mjs";

const [cli, scene, out] = process.argv.slice(2);
const rec = recorder(`${out}.jsonl`);
const hooks = hookServer(rec);
const agent = agents[cli];
const ctx = { cli, agent, rec, hooks, out, sleep, Term };
let play;
for (const file of fs.readdirSync(new URL("scenes", import.meta.url))) play ??= (await import(`./scenes/${file}`)).scenes?.[scene];
try { await play(ctx); console.log(`${cli} ${scene}: done`); }
catch (e) { rec({ driver_error: String(e?.stack ?? e) }); console.log(`${cli} ${scene}: ${e?.stack ?? e}`); }
process.exit(0);
