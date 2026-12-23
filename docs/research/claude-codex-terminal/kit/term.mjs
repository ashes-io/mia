// One agent CLI on a pseudo-terminal, seen the way a terminal application sees
// it. Everything the program declares is recorded as JSON lines: escape
// sequences, hook calls and its exit. Keys typed and rendered screens are
// recorded too, as evidence only.
import { spawn } from "node:child_process";
import { createRequire } from "node:module";
import http from "node:http";
import fs from "node:fs";
const { Terminal } = createRequire("/opt/term/node_modules/")("@xterm/headless");

const t0 = Date.now();
export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
export function recorder(file) {
  fs.writeFileSync(file, "");
  return (o) => fs.appendFileSync(file, JSON.stringify({ ms: Date.now() - t0, ...o }) + "\n");
}

// Waits for something recorded after the wait began.
class Waiters {
  list = new Set();
  tell(value) { for (const w of [...this.list]) if (w.pred(value)) { this.list.delete(w); clearTimeout(w.timer); w.resolve(value); } }
  wait(pred, what, ms, quiet) {
    return new Promise((resolve) => {
      const w = { pred, resolve, timer: setTimeout(() => { this.list.delete(w); resolve(null); }, ms) };
      this.list.add(w);
    }).then((v) => { if (!v && !quiet) console.log(`timeout: ${what}`); return v; });
  }
}

// Receives every hook call. `answers[event]` may return the JSON the hook prints.
export function hookServer(rec, port = 7777) {
  const hooks = { answers: {}, seen: [], waiters: new Waiters() };
  http.createServer(async (req, res) => {
    let raw = ""; for await (const c of req) raw += c;
    let body; try { body = JSON.parse(raw); } catch { body = { raw }; }
    const event = body.hook_event_name ?? req.url; // "/mail" is a hook that waits for mail
    const inbox = { path: req.headers["x-inbox"], token: req.headers["x-inbox-token"] }; // where Claude Code listens for messages
    const seen = { event, body, inbox };
    hooks.seen.push(seen);
    const answer = await hooks.answers[event]?.(body);
    rec({ hook: event, body, ...(answer && { answer }), ...(event === "SessionStart" && inbox.path && { inbox: inbox.path }) });
    res.end(typeof answer === "string" ? answer : answer ? JSON.stringify(answer) : "");
    hooks.waiters.tell(seen);
  }).listen(port, "127.0.0.1");
  hooks.wait = (event, ms = 20000, pred = () => true, quiet = false) => hooks.waiters.wait((s) => s.event === event && pred(s.body), `hook ${event}`, ms, quiet);
  return hooks;
}

export const HOOK_COMMAND = 'curl -s -m 600 -H "x-inbox: $CLAUDE_CODE_MESSAGING_SOCKET" -H "x-inbox-token: $CLAUDE_CODE_MESSAGING_TOKEN" --data-binary @- "$MIA_HOOK_URL"';

export class Term {
  constructor(rec, argv, { env = {}, cwd = "/work", cols = 110, rows = 36, programStatus = true, name = "" } = {}) {
    Object.assign(this, { rec, name, programStatus, waiters: new Waiters(), statuses: [], pending: "" });
    this.xterm = new Terminal({ cols, rows, allowProposedApi: true, scrollback: 2000 });
    rec({ launch: argv, env, cwd, name });
    this.child = spawn("python3", ["-I", new URL("pty-bridge.py", import.meta.url).pathname, String(cols), String(rows), ...argv],
      { cwd, env: { ...process.env, TERM: "xterm-256color", COLORTERM: "truecolor", MIA_HOOK_URL: "http://127.0.0.1:7777/", ...env }, stdio: ["pipe", "pipe", "inherit", "pipe"] });
    this.exited = new Promise((resolve) => this.child.stdio[3].on("data", (d) => {
      for (const line of d.toString().trim().split("\n")) {
        const [what, n] = line.split(" ");
        if (what === "pid") this.pid = Number(n);
        else { rec({ exit: line, name }); this.exit = line; resolve(line); }
      }
    }));
    this.xterm.onData((d) => this.write(d)); // cursor position and device attribute replies
    this.xterm.onBell(() => rec({ bell: true, name }));
    this.child.stdin.on("error", () => {});
    this.child.stdout.on("data", (d) => { this.xterm.write(d); this.scan(d.toString("latin1")); });
  }
  scan(chunk) {
    this.pending += chunk;
    const osc = /\x1b\](\d+)(?:;([^\x07\x1b]*))?(?:\x07|\x1b\\)/g;
    let m, end = 0;
    while ((m = osc.exec(this.pending))) { end = osc.lastIndex; this.onOsc(m[1], Buffer.from(m[2] ?? "", "latin1").toString()); }
    this.pending = this.pending.slice(Math.max(end, this.pending.length - 6000));
  }
  onOsc(code, text) {
    if (code === "7501") {
      if (text.trim() === "?") { this.rec({ osc: 7501, query: true, answered: this.programStatus, name: this.name }); if (this.programStatus) this.write("\x1b]7501;?\x1b\\"); return; }
      const status = Object.fromEntries(text.split(":").map((p) => [p.slice(0, p.indexOf("=")).trim(), p.slice(p.indexOf("=") + 1).trim()]));
      for (const k of ["msg", "title"]) if (status[k]) status[k] = Buffer.from(status[k], "base64").toString();
      this.rec({ osc: 7501, status, name: this.name });
      this.statuses.push(status); this.waiters.tell(status);
    } else if (text === "?" && (code === "10" || code === "11")) this.write(`\x1b]${code};rgb:${code === "10" ? "ffff/ffff/ffff" : "0000/0000/0000"}\x1b\\`);
    else if (code === "0" || code === "2") { // an animated first glyph is not a new title
      const still = text.replace(/^([\u2800-\u28ff◐◑]|\[ [.!] \]) /, "~ ");
      if (still !== this.title) this.rec({ osc: Number(code), title: text, name: this.name });
      this.title = still;
    }
    else if (code !== "8") this.rec({ osc: Number(code), text: text.slice(0, 200), name: this.name });
  }
  write(data) { if (!this.exit) this.child.stdin.write(data); }
  type(keys, note) { this.rec({ typed: keys, ...(note && { note }), name: this.name }); this.write(keys); }
  paste(text) { this.type(`\x1b[200~${text}\x1b[201~`); }
  async submit(text, gap = 150) { this.paste(text); await sleep(gap); this.type("\r"); }
  hangup() { this.rec({ note: "terminal closed", name: this.name }); this.child.stdin.end(); }
  signal(sig) { this.rec({ note: `sent ${sig} to the program`, name: this.name }); process.kill(this.pid, sig); }
  status(state, ms = 20000, pred = () => true) { return this.waiters.wait((s) => s.state === state && !s.id && pred(s), `status ${state}`, ms); }
  text() {
    const b = this.xterm.buffer.active, lines = [];
    for (let y = b.viewportY; y < b.viewportY + this.xterm.rows; y++) lines.push(b.getLine(y)?.translateToString(true) ?? "");
    return lines.join("\n").replace(/\n+$/, "");
  }
  async screen(label, settle = 400) { await sleep(settle); const text = this.text(); this.rec({ screen: label, text, name: this.name }); return text; }
  // For steering the test only: waits until the rendered text matches.
  async until(pattern, ms = 20000) {
    for (const end = Date.now() + ms; Date.now() < end; await sleep(80)) if (pattern.test(this.text())) return true;
    console.log(`timeout: screen ${pattern}`); return false;
  }
}
