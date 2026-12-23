// Turns raw recordings (../out) into publishable ones (../transcripts): hides
// host details and shortens long lists that say nothing about the protocol.
// Usage: node scrub.mjs
import fs from "node:fs";
const root = new URL("..", import.meta.url).pathname, files = [];
fs.mkdirSync(root + "transcripts", { recursive: true });
const LISTS = new Set(["commands", "slash_commands", "skills", "terminal_slash_commands"]);
const shorten = (key, value) => (LISTS.has(key) && Array.isArray(value) && value.length > 2 ? `(${value.length} entries removed)` : value);
for (const name of fs.readdirSync(root + "out").sort()) {
  const text = fs.readFileSync(`${root}out/${name}`, "utf8");
  if (name.endsWith(".files.txt")) {
    const made = text.split("\n").slice(3).map((l) => l.split(/\s+/).at(-1)).filter(Boolean);
    files.push(`${name.replace(".files.txt", "")}: ${made.join(" ") || "-"}`);
  } else if (name.endsWith(".jsonl")) {
    const lines = text.split("\n").filter(Boolean).map((l) => JSON.stringify(JSON.parse(l, shorten))
      .replace(/OS Version: .*?(?=\\)/g, "OS Version: (removed)")
      .replace(/"(serverName|installationId)":"[^"]*"/g, '"$1":"(removed)"'));
    fs.writeFileSync(`${root}transcripts/${name}`, lines.join("\n") + "\n");
  } else fs.writeFileSync(`${root}transcripts/${name}`, text);
}
fs.writeFileSync(root + "transcripts/workdir-files.txt", files.join("\n") + "\n");
