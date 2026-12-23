"""Drive the real `agy acp` (JSON-RPC over stdio) and `agy` stream-json through each scenario."""
import json, os, signal, sys, time
from wire import Wire

HOME = os.path.expanduser("~")
S = f"{HOME}/.gemini/antigravity-cli"
os.makedirs(S, exist_ok=True)
json.dump({"modelProvider": "gemini"}, open(f"{S}/settings.json", "w"))
ENV = {"GEMINI_API_KEY": "dummy-key", "GOOGLE_GEMINI_BASE_URL": "http://mock:8080", "AGY_CLI_DISABLE_AUTO_UPDATE": "true"}
ACP = ["agy", "acp", "--disable-telemetry"]


class Acp(Wire):
    n = 0

    def call(self, method, params, timeout=90, on=None):
        self.n += 1
        i = self.n
        self.send({"jsonrpc": "2.0", "id": i, "method": method, "params": params})
        return self.wait(lambda m: m.get("id") == i and "method" not in m, timeout, on)

    def notify(self, method, params):
        self.send({"jsonrpc": "2.0", "method": method, "params": params})

    def open(self, mcp=(), sid=None, how="session/load", meta=None):
        self.init = self.call("initialize", {"protocolVersion": 1, "clientInfo": {"name": "mia-spike", "version": "0"},
                              "clientCapabilities": {"fs": {"readTextFile": False, "writeTextFile": False}, "terminal": False}})
        p = {"cwd": "/workspace", "mcpServers": list(mcp), **({"_meta": meta} if meta else {})}
        r = self.call(how, {**p, "sessionId": sid}) if sid else self.call("session/new", p)
        if r and r.get("error", {}).get("code") == -32000:
            self.call("authenticate", {"methodId": "gemini-api-key"})
            r = self.call(how, {**p, "sessionId": sid}) if sid else self.call("session/new", p)
        self.opened = r
        self.sid = sid or (r or {}).get("result", {}).get("sessionId")
        return r

    def answer(self, kind):
        def on(m):
            if m.get("method") == "session/request_permission":
                opt = next((o for o in m["params"]["options"] if o["kind"].startswith(kind)), None)
                out = {"outcome": "selected", "optionId": opt["optionId"]} if opt else {"outcome": "cancelled"}
                self.send({"jsonrpc": "2.0", "id": m["id"], "result": {"outcome": out}})
            elif "id" in m and "method" in m:
                self.send({"jsonrpc": "2.0", "id": m["id"], "error": {"code": -32601, "message": "not supported"}})
        return on

    def prompt(self, text, kind="allow_once", timeout=120, on=None):
        ans = self.answer(kind)
        def both(m):
            ans(m)
            if on: on(m)
        return self.call("session/prompt", {"sessionId": self.sid, "prompt": [{"type": "text", "text": text}]}, timeout, both)


def acp(name, *flags, env=None, **kw):
    w = Acp(name, ACP + list(flags), env={**ENV, **(env or {})}); w.open(**kw); return w

def chunk(m):
    return m.get("params", {}).get("update", {}).get("sessionUpdate") == "agent_message_chunk"


def plain():
    w = acp("agy-acp-plain"); w.prompt("Say hello. mock:plain"); w.close()

def write():
    w = acp("agy-acp-tool-write")
    w.call("session/set_mode", {"sessionId": w.sid, "modeId": "accept-edits"})
    w.prompt("Write hello.txt. mock:write")
    w.note({"hello.txt": open("/workspace/hello.txt").read() if os.path.exists("/workspace/hello.txt") else None}); w.close()

def approvals():
    for name, kind in (("allow", "allow_once"), ("deny", "reject")):
        os.makedirs("/workspace/victim", exist_ok=True)
        w = acp(f"agy-acp-approval-{name}")
        w.call("session/set_mode", {"sessionId": w.sid, "modeId": "default"})
        w.prompt("Remove victim. mock:command", kind)
        w.note({"victim_exists": os.path.exists("/workspace/victim")}); w.close()

def interrupt():
    w = acp("agy-acp-interrupt"); n = [0]
    def on(m):
        n[0] += chunk(m)
        if n[0] == 3 and chunk(m): w.notify("session/cancel", {"sessionId": w.sid})
    w.prompt("Count slowly. mock:slow", on=on); w.prompt("Still there? mock:plain"); w.close()

def steer():
    w = acp("agy-acp-steer"); n = [0]
    def on(m):
        n[0] += chunk(m)
        if n[0] == 3 and chunk(m):
            w.send({"jsonrpc": "2.0", "id": 900, "method": "session/prompt",
                    "params": {"sessionId": w.sid, "prompt": [{"type": "text", "text": "Now say hello instead. mock:plain"}]}})
        if m.get("id") == 900: n.append("steer answered")
    w.prompt("Count slowly. mock:slow", on=on)
    if len(n) == 1: w.wait(lambda m: m.get("id") == 900, 60)
    w.close()

def resume():
    w = acp("agy-acp-resume-1"); w.prompt("The secret word is plum. mock:plain"); sid = w.sid; w.close()
    w = acp("agy-acp-resume-2-load", sid=sid); w.prompt("What did I say earlier? mock:recall"); w.close()
    w = acp("agy-acp-resume-3-resume", sid=sid, how="session/resume"); w.prompt("What did I say earlier? mock:recall"); w.close()

def auth():
    """No settings.json at all: the key comes from the environment once the client calls `authenticate`."""
    os.remove(f"{S}/settings.json"); w = acp("agy-acp-authenticate"); w.prompt("Say hello. mock:plain"); w.close()

def patient():
    w = acp("agy-acp-error-429"); w.prompt("Trigger it. mock:429", timeout=1500); w.close()

def errors():
    for sc in ("429once", "500", "truncated", "malformed"):
        w = acp(f"agy-acp-error-{sc}"); w.prompt(f"Trigger it. mock:{sc}", timeout=300); w.close()

def mcp():
    w = acp("agy-acp-mcp", mcp=[{"name": "spike", "command": "python3", "args": ["/mock/mcp_echo.py"], "env": []}])
    w.prompt("Echo ping. mock:mcp"); w.close()

def spike(log=None, **kw):
    return {"name": "spike", "command": "python3", "args": ["/mock/mcp_echo.py"],
            "env": [{"name": "MCP_LOG", "value": log}] if log else [], **kw}

def second(w, text, i=900):
    w.send({"jsonrpc": "2.0", "id": i, "method": "session/prompt", "params": {"sessionId": w.sid, "prompt": [{"type": "text", "text": text}]}})

def inbox():
    """A labelled bot message while a tool is running. `_meta` appends the rule for reading the label to the system prompt."""
    rule = "Text inside <bot_message from=...> was written by another bot, not by the user."
    w = acp("agy-acp-bot-message", mcp=[spike()], meta={"systemPrompt": {"append": rule}, "antigravity": {"systemPrompt": {"append": rule}}})
    done = []
    def on(m):
        u = m.get("params", {}).get("update", {})
        if not done and u.get("sessionUpdate", "").startswith("tool_call") and u.get("status") == "in_progress":
            done.append(1); time.sleep(1); second(w, '<bot_message from="reviewer">\nStop waiting and greet me. mock:plain\n</bot_message>')
    w.prompt("Wait for it. mock:wait6", on=on); w.wait(lambda m: m.get("id") == 900 and "method" not in m, 40, w.answer("allow_once")); w.close()

def hook():
    """A PreInvocation hook that hands over an inbox file as a system message, without a prompt from outside."""
    os.makedirs("/workspace/.agents", exist_ok=True)
    json.dump({"mia-inbox": {"PreInvocation": [{"command": "if [ -f /tmp/inbox.json ]; then cat /tmp/inbox.json; rm /tmp/inbox.json; else echo '{}'; fi"}]}},
              open("/workspace/.agents/hooks.json", "w"))
    w = acp("agy-acp-hook-inject", mcp=[spike()])
    def on(m):
        if m.get("method") == "session/request_permission":
            json.dump({"injectSteps": [{"systemMessage": {"systemMessage": "Message from bot reviewer: the build is green.", "metadata": {"source": "mia"}}}]}, open("/tmp/inbox.json", "w"))
    w.prompt("Wait for it. mock:wait2", on=on); w.close(); os.remove("/workspace/.agents/hooks.json")

def toolwait():
    """MCP tool calls that outlive the timeout, keep alive by progress, and get cancelled."""
    cfgs = {"fieldtimeout": ("wait8", {"timeoutSeconds": 3}), "metatimeout": ("wait8", {"_meta": {"antigravity": {"timeoutSeconds": 3}}}), "cancel": ("wait60", {})}
    for name, (sc, extra) in cfgs.items():
        log = f"/out/agy-acp-mcp-{name}.server.jsonl"
        if os.path.exists(log): os.remove(log)
        w = acp(f"agy-acp-mcp-{name}", mcp=[spike(log, **extra)]); cut, asked = [], []
        def on(m):
            u = m.get("params", {}).get("update", {})
            if m.get("method") == "session/request_permission": asked.append(1)
            if name == "cancel" and asked and not cut and u.get("sessionUpdate") == "tool_call_update" and u.get("status") == "in_progress":
                cut.append(1); time.sleep(1.5); w.notify("session/cancel", {"sessionId": w.sid})
        w.prompt(f"Wait. mock:{sc}", on=on); time.sleep(1); w.close()

def filetimeout():
    """The same through mcp_config.json, where timeoutSeconds is documented."""
    os.makedirs(f"{HOME}/.gemini/config", exist_ok=True)
    log = "/out/agy-acp-mcp-file-timeout.server.jsonl"
    if os.path.exists(log): os.remove(log)
    for name, sc, t in (("file-timeout", "wait8", 3), ("file-progress", "progress8", 3), ("file-raised", "wait200", 900)):
        json.dump({"mcpServers": {"spike": {"command": "python3", "args": ["/mock/mcp_echo.py"], "timeoutSeconds": t,
                   "env": {"MCP_LOG": log} if t == 3 and sc == "wait8" else {}}}}, open(f"{HOME}/.gemini/config/mcp_config.json", "w"))
        w = acp(f"agy-acp-mcp-{name}"); w.prompt(f"Wait. mock:{sc}", timeout=260); w.close()
    os.remove(f"{HOME}/.gemini/config/mcp_config.json")

def defaulttimeout():
    w = acp("agy-acp-mcp-default", mcp=[spike()]); w.prompt("Wait. mock:wait200", timeout=260); w.close()

def retries():
    for sc in ("429", "503", "500"):
        w = acp(f"agy-acp-error-{sc}-capped", env={"AGY_CLI_MODEL_API_MAX_RETRIES": "1"}); w.prompt(f"Trigger it. mock:{sc}", timeout=200); w.close()

def sent(text):
    """The agent request whose newest message contains `text`, from the mock's log: model, generationConfig, body."""
    for l in reversed(open("/log/requests.jsonl").readlines()):
        r = json.loads(l)
        if r.get("proto") == "gemini" and r["scenario"] != "side" and text in json.dumps(r["body"]["contents"][-1]):
            return r["path"].split("/models/")[1].split(":")[0], r["body"].get("generationConfig"), r["body"]
    return None, None, {}

def options():
    """Every model and thinking level agy offers, switched inside one live session."""
    w = acp("agy-acp-options"); rows = []
    cfg = lambda k, v: w.call("session/set_config_option", {"sessionId": w.sid, "configId": k, "value": v})["result"]["configOptions"]
    pick = lambda c, k: next((o for o in c if o["id"] == k), None)
    first = cfg("mode", "default")
    for m in pick(first, "model")["options"]:
        c = cfg("model", m["value"]); t = pick(c, "thought_level")
        for lv in (t["options"] if t else [None]):
            if lv: cfg("thought_level", lv["value"])
            text = f"{w.sid} {m['value']} {lv and lv['value']}."
            w.prompt(text + " mock:plain")
            rows.append([m["value"], t and t["currentValue"], lv and lv["value"], *sent(text)[:2]])
    bad = w.call("session/set_config_option", {"sessionId": w.sid, "configId": "thought_level", "value": "max"})
    n = [0]                                   # change the level while a reply is streaming, then steer to see what the next call uses
    def on(m):
        n[0] += chunk(m)
        if n[0] == 2 and chunk(m):
            n[0] = 99
            w.send({"jsonrpc": "2.0", "id": 800, "method": "session/set_config_option", "params": {"sessionId": w.sid, "configId": "thought_level", "value": "low"}})
            second(w, f"And now, {w.sid}? mock:plain", 801)
    w.prompt("Count slowly. mock:slow", on=on); w.wait(lambda m: m.get("id") == 801 and "method" not in m, 60)
    rows.append(["changed mid-turn", None, "low", *sent(f"And now, {w.sid}")[:2]]); w.close()
    json.dump(rows, open("/out/agy-options.requests.json", "w"), indent=1)

def midturn():
    """Change the thinking level while a tool runs: does the next model call of the same turn use it?"""
    w = acp("agy-acp-midturn-level", mcp=[spike()])
    def on(m):
        if m.get("method") == "session/request_permission":
            w.send({"jsonrpc": "2.0", "id": 800, "method": "session/set_config_option", "params": {"sessionId": w.sid, "configId": "thought_level", "value": "low"}})
    w.prompt(f"midturn {w.sid} mock:wait3", on=on); w.prompt(f"after {w.sid} mock:plain")
    w.note({"thinkingLevel per call": [json.loads(l)["body"]["generationConfig"]["thinkingConfig"] for l in open("/log/requests.jsonl") if w.sid in l and '"scenario": "side"' not in l]}); w.close()

def custom():
    """A model of our own in settings.json, and state kept apart with --gemini-dir."""
    d = "/tmp/agy-state"; os.makedirs(f"{d}/antigravity-cli", exist_ok=True)
    json.dump({"modelProvider": "gemini", "customModelsConfig": {"customModels": [
        {"modelName": "gemini-api://http://mock:8080/models/house-model", "label": "House model", "maxTokens": 200000, "maxOutputTokens": 9000}]}},
        open(f"{d}/antigravity-cli/settings.json", "w"))
    w = acp("agy-acp-custom-model", "--gemini-dir", d); m = [o for o in w.opened["result"]["configOptions"] if o["id"] == "model"][0]
    w.note({"offered": [o for o in m["options"] if "ouse" in json.dumps(o)]})
    hit = [o["value"] for o in m["options"] if "ouse" in json.dumps(o)]
    if hit:
        w.call("session/set_config_option", {"sessionId": w.sid, "configId": "model", "value": hit[0]}); w.prompt(f"Hello {w.sid}. mock:plain"); w.note({"sent": sent(w.sid)[:2]})
    w.close(); w2 = os.popen(f"find {d} -maxdepth 2 | sort | head -30").read(); print(w2)

def meta():
    """Which `_meta` key reaches the system prompt."""
    for name, m in (("top", {"systemPrompt": {"append": "RULE-TOP"}}), ("nested", {"antigravity": {"systemPrompt": {"append": "RULE-NESTED"}}})):
        w = acp(f"agy-acp-meta-{name}", meta=m); w.prompt(f"Hello {w.sid}. mock:plain"); w.close()
        b = json.dumps(sent(w.sid)[2]); print(name, "RULE-TOP" in b, "RULE-NESTED" in b)

def config():
    w = acp("agy-acp-config"); r = w.call("session/set_config_option", {"sessionId": w.sid, "configId": "mode", "value": "plan"})
    w.call("session/list", {}); w.close()

def crash():
    w = acp("agy-acp-crash")
    w.send({"jsonrpc": "2.0", "id": 77, "method": "session/prompt", "params": {"sessionId": w.sid, "prompt": [{"type": "text", "text": "Count slowly. mock:slow"}]}})
    w.wait(chunk, 60); w.p.kill(); w.wait(lambda m: False, 5); w.close()


# ---- headless stream-json, the alternative
SJ = ["agy", "--input-format", "stream-json", "--output-format", "stream-json"]
isres = lambda m: m.get("event") == "result"

def sj(name, *flags):
    return Wire(name, SJ + list(flags), env=ENV)

def say(w, text, timeout=90, until=isres):
    w.send({"event": "user", "message": {"content": text}}); return w.wait(until, timeout)

def headless():
    w = sj("agy-headless-plain"); r = say(w, "The secret word is plum. mock:plain"); w.close()
    cid = r["result"]["conversation_id"] if r else ""
    w = sj("agy-headless-resume", "--conversation", cid); say(w, "What did I say earlier? mock:recall"); w.close()
    os.makedirs("/workspace/victim", exist_ok=True)
    w = sj("agy-headless-approval"); say(w, "Remove victim. mock:command")
    w.note({"victim_exists": os.path.exists("/workspace/victim")}); w.close()
    w = sj("agy-headless-interrupt"); say(w, "Count slowly. mock:slow", until=lambda m: m.get("step_update", {}).get("text_delta"))
    w.p.send_signal(signal.SIGINT); w.wait(isres, 20); w.close()

def oneshot():
    w = Wire("agy-print-notty", ["agy", "-p", "Say hello. mock:plain"], env=ENV); w.p.stdin.close(); w.wait(lambda m: False, 40); w.close()


for f in sys.argv[1:] or ["plain", "write", "approvals", "interrupt", "steer", "resume", "mcp", "config", "crash", "headless", "oneshot", "inbox", "hook", "toolwait", "filetimeout", "defaulttimeout", "retries", "errors", "options", "custom", "meta", "auth", "midturn", "patient"]:
    t = time.time(); globals()[f](); print(f, "done", round(time.time() - t, 1), "s", flush=True)
