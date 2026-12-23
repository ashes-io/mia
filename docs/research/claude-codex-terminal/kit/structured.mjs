// The interfaces for programs, as mia's own chat view uses them: a Codex
// app-server over stdio or a Unix socket, and Claude Code in print mode.
import { spawn } from "node:child_process";
import crypto from "node:crypto";
import http from "node:http";
import readline from "node:readline";

// JSON-RPC over any line or frame transport. Notifications go to `rec` and to waiters.
function client(rec, name, write) {
  let next = 1; const calls = new Map(), waiters = new Set();
  const c = {
    seen: [], onRequest: () => {},
    receive(text) {
      const m = JSON.parse(text);
      if (m.method) { rec({ [name]: m.method, params: m.params, ...(m.id !== undefined && { id: m.id }) }); c.seen.push(m); if (m.id !== undefined) c.onRequest(m); for (const w of [...waiters]) w(m); }
      else calls.get(m.id)?.(m);
    },
    call(method, params = {}) {
      const id = next++;
      return new Promise((resolve) => { calls.set(id, (m) => { rec({ [name]: `reply to ${method}`, ...(m.error ? { error: m.error } : { result: brief(m.result) }) }); resolve(m.result ?? m); }); rec({ [name]: `call ${method}`, sent: params }); write(JSON.stringify({ id, method, params })); });
    },
    answer(id, result) { rec({ [name]: "answer", id, result }); write(JSON.stringify({ id, result })); },
    notify: (method) => write(JSON.stringify({ method })),
    wait: (method, ms = 20000, pred = () => true) => new Promise((resolve) => {
      const done = (m) => { waiters.delete(w); clearTimeout(timer); resolve(m); }, w = (m) => m.method === method && pred(m.params) && done(m);
      const timer = setTimeout(() => { console.log(`timeout: ${method}`); done(null); }, ms); waiters.add(w);
    }),
    async start() { await c.call("initialize", { clientInfo: { name: "mia", title: "mia", version: "0.0.0" }, capabilities: { experimentalApi: true, requestAttestation: false } }); c.notify("initialized"); return c; },
  };
  return c;
}
const brief = (r) => { const s = JSON.stringify(r); return s.length < 3000 ? r : { shortened: s.slice(0, 1500) }; };

export function appServer(rec, argv = [], env = {}) {
  const child = spawn("codex", ["app-server", ...argv], { cwd: "/work", env: { ...process.env, ...env }, stdio: ["pipe", "pipe", "ignore"] });
  rec({ launch: ["codex", "app-server", ...argv], name: "app-server" });
  const c = client(rec, "server", (s) => child.stdin.write(s + "\n"));
  readline.createInterface({ input: child.stdout }).on("line", c.receive);
  c.exited = new Promise((r) => child.once("exit", r)); c.child = child;
  c.close = () => { child.stdin.end(); return c.exited; };
  return c;
}

// WebSocket over a Unix socket, whole text frames only.
export const connect = (rec, socketPath, name = "server") => new Promise((resolve, reject) => {
  const req = http.request({ socketPath, path: "/", headers: { host: "localhost", connection: "Upgrade", upgrade: "websocket", "sec-websocket-version": "13", "sec-websocket-key": crypto.randomBytes(16).toString("base64") } });
  req.on("error", reject);
  req.on("response", (res) => reject(new Error(`no upgrade: ${res.statusCode}`)));
  req.on("upgrade", (_, socket, head) => {
    const frame = (op, data) => {
      const mask = crypto.randomBytes(4), n = data.length;
      const size = n < 126 ? [0x80 | n] : n < 65536 ? [0xfe, n >> 8, n & 255] : [0xff, 0, 0, 0, 0, n >>> 24, (n >> 16) & 255, (n >> 8) & 255, n & 255];
      socket.write(Buffer.concat([Buffer.from([0x80 | op, ...size]), mask, data.map((b, i) => b ^ mask[i & 3])]));
    };
    const c = client(rec, name, (s) => frame(1, Buffer.from(s)));
    let buf = head, text = [];
    const pump = () => {
      while (buf.length >= 2) {
        let n = buf[1] & 127, o = 2;
        if (n === 126) { if (buf.length < 4) return; n = buf.readUInt16BE(2); o = 4; } else if (n === 127) { if (buf.length < 10) return; n = Number(buf.readBigUInt64BE(2)); o = 10; }
        if (buf.length < o + n) return;
        const op = buf[0] & 15, last = buf[0] & 128, data = buf.subarray(o, o + n); buf = buf.subarray(o + n);
        if (op === 9) frame(10, data); else if (op < 2) { text.push(data); if (last) { const all = Buffer.concat(text).toString(); text = []; c.receive(all); } }
      }
    };
    socket.on("data", (d) => { buf = Buffer.concat([buf, d]); pump(); }); socket.on("close", () => rec({ [name]: "connection closed" })); socket.on("error", () => {});
    c.close = () => socket.end(); pump(); resolve(c);
  });
  req.end();
});

// One `claude -p` process that stays open, like the chat view keeps it.
export function claudePrint(rec, argv, env = {}) {
  rec({ launch: ["claude", "-p", ...argv], name: "structured" });
  const child = spawn("claude", ["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", ...argv], { cwd: "/work", env: { ...process.env, ...env }, stdio: ["pipe", "pipe", "pipe"] });
  const waiters = new Set(), p = { exited: new Promise((r) => child.once("exit", (code, signal) => { rec({ exit: `${code ?? signal}`, name: "structured" }); r(); })) };
  readline.createInterface({ input: child.stdout }).on("line", (line) => { const m = JSON.parse(line); if (["system", "result"].includes(m.type)) rec({ structured: m.type, subtype: m.subtype, message: m }); if (m.type === "system" && m.subtype === "init") p.init = m; for (const w of [...waiters]) w(m); });
  readline.createInterface({ input: child.stderr }).on("line", (line) => rec({ structured: "stderr", line }));
  p.turn = (text, ms = 30000) => new Promise((resolve) => {
    const w = (m) => { if (m.type === "result") { waiters.delete(w); clearTimeout(timer); resolve(m); } }, timer = setTimeout(() => { waiters.delete(w); console.log("timeout: result"); resolve(null); }, ms); waiters.add(w);
    child.stdin.write(JSON.stringify({ type: "user", message: { role: "user", content: text }, parent_tool_use_id: null }) + "\n");
  });
  p.close = () => { child.stdin.end(); return p.exited; };
  return p;
}
