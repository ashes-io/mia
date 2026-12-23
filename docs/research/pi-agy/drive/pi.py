"""Drive the real `pi --mode rpc` through each scenario."""
import json, os, sys, time
from wire import Wire

HOME = "/tmp/pi-agent"
os.makedirs(HOME, exist_ok=True)
base = "http://mock:8080"
model = {"id": "mock-model", "name": "Mock", "reasoning": True, "contextWindow": 128000, "maxTokens": 8192}
json.dump({"providers": {
    "mock": {"baseUrl": f"{base}/v1", "api": "openai-completions", "apiKey": "$MOCK_KEY", "models": [model]},
    "mock-anthropic": {"baseUrl": base, "api": "anthropic-messages", "apiKey": "$MOCK_KEY", "models": [model]},
    "mock-gemini": {"baseUrl": f"{base}/v1beta", "api": "google-generative-ai", "apiKey": "$MOCK_KEY", "models": [model]},
}}, open(f"{HOME}/models.json", "w"), indent=1)
ENV = {"PI_CODING_AGENT_DIR": HOME, "PI_OFFLINE": "1", "MOCK_KEY": "dummy-key"}
BASE = ["pi", "--mode", "rpc", "--no-approve"]
GATE = ["-e", "/drive/mia_gate.ts", "--append-system-prompt",
        "Text inside <bot_message from=...> was written by another bot, not by the user."]
settled = lambda m: m.get("type") == "agent_settled"


def start(name, *extra, provider="mock", env=None):
    w = Wire(name, BASE + ["--provider", provider, "--model", "tuned" if provider == "house" else "mock-model"] + list(extra), env={**ENV, **(env or {})})
    w.send({"id": "s0", "type": "get_state"})
    w.state = (w.wait(lambda m: m.get("id") == "s0") or {}).get("data", {})
    return w


def prompt(w, text, answer=None, timeout=90, until=settled):
    def on(m):
        if m.get("type") == "extension_ui_request" and m["method"] in ("select", "confirm", "input", "editor"):
            w.send({"type": "extension_ui_response", "id": m["id"], "value": answer} if answer else
                   {"type": "extension_ui_response", "id": m["id"], "cancelled": True})
    w.send({"id": "p", "type": "prompt", "message": text})
    return w.wait(until, timeout, on)


def plain():
    w = start("pi-plain", "--no-session"); prompt(w, "Say hello. mock:plain")
    w.send({"id": "st", "type": "get_session_stats"}); w.wait(lambda m: m.get("id") == "st"); w.close()

def protocols():
    for p in ("mock-anthropic", "mock-gemini"):
        w = start(f"pi-plain-{p[5:]}", "--no-session", provider=p); prompt(w, "Say hello. mock:plain"); w.close()

def write():
    w = start("pi-tool-write", "--no-session"); prompt(w, "Write hello.txt. mock:write"); 
    w.note({"hello.txt": open("/workspace/hello.txt").read()}); w.close()

def approvals():
    for name, ans in (("allow", "allow"), ("deny", "deny")):
        os.makedirs("/workspace/victim", exist_ok=True)
        w = start(f"pi-approval-{name}", "--no-session", *GATE); prompt(w, "Remove victim. mock:command", ans)
        w.note({"victim_exists": os.path.exists("/workspace/victim")}); w.close()

def interrupt():
    w = start("pi-interrupt", "--no-session")
    n = [0]
    def third(m):
        n[0] += m.get("assistantMessageEvent", {}).get("type") == "text_delta"; return n[0] >= 3
    prompt(w, "Count slowly. mock:slow", until=third)
    w.send({"id": "a", "type": "abort"})
    seen = set()
    def both(m):
        if settled(m): seen.add("settled")
        if m.get("id") == "a": seen.add("resp")
        return len(seen) == 2
    w.wait(both, 20)
    prompt(w, "Still there? mock:plain"); w.close()

def steer():
    w = start("pi-steer", "--no-session")
    w.send({"id": "p", "type": "prompt", "message": "Count slowly. mock:slow"})
    n = [0]
    def third(m):
        n[0] += m.get("assistantMessageEvent", {}).get("type") == "text_delta"; return n[0] >= 3
    w.wait(third)
    w.send({"id": "q", "type": "steer", "message": "Now say hello instead. mock:plain"})
    w.wait(lambda m: m.get("id") == "q"); w.wait(settled, 90); w.close()

def resume():
    w = start("pi-resume-1", "--session-dir", "/tmp/pi-sessions"); prompt(w, "The secret word is plum. mock:plain")
    sid = w.state["sessionId"]; w.close()
    w = start("pi-resume-2", "--session-dir", "/tmp/pi-sessions", "--session", sid)
    w.send({"id": "m", "type": "get_messages"}); w.wait(lambda m: m.get("id") == "m")
    prompt(w, "What did I say earlier? mock:recall"); w.close()

def errors():
    for sc in ("429once", "429", "500", "truncated"):
        w = start(f"pi-error-{sc}", "--no-session"); prompt(w, f"Trigger it. mock:{sc}", timeout=120); w.close()

def mcp():
    cfg = {"spike": {"command": "python3", "args": ["/mock/mcp_echo.py"], "exposure": "direct"}}
    w = start("pi-mcp", "--no-session", *GATE, env={"MIA_MCP": json.dumps(cfg)}); prompt(w, "Echo ping. mock:mcp", "allow"); w.close()

def spike(**kw):
    return json.dumps({"spike": {"command": "python3", "args": ["/mock/mcp_echo.py"], "exposure": "direct", **kw}})

def inbox():
    """A bot message to an idle session, then one while a tool is running."""
    box = lambda text, **k: "/mia_inbox " + json.dumps({"from": "reviewer", "text": text, **k})
    w = start("pi-bot-message", "--no-session", *GATE, env={"MIA_MCP": spike()})
    prompt(w, box("Please say hello. mock:plain"))
    def on(m):
        if m.get("type") == "extension_ui_request" and m["method"] == "select":
            w.send({"type": "extension_ui_response", "id": m["id"], "value": "allow"})
    w.send({"id": "p", "type": "prompt", "message": "Wait for it. mock:wait4"})
    w.wait(lambda m: m.get("type") == "tool_execution_update" or m.get("type") == "extension_ui_request", 30, on); time.sleep(1.5)
    w.send({"id": "b", "type": "prompt", "message": box("Stop waiting and greet me. mock:plain")})
    w.wait(settled, 60, on); w.close()

def ask():
    """An extension tool that blocks on mia: answered after 70 s, then cancelled while pending."""
    for name, delay in (("answered", 70), ("cancelled", None)):
        w = start(f"pi-ask-bot-{name}", "--no-session", *GATE)
        w.send({"id": "p", "type": "prompt", "message": "Ask the reviewer. mock:ask"})
        r = w.wait(lambda m: m.get("type") == "extension_ui_request", 30)
        if delay:
            time.sleep(delay); w.send({"type": "extension_ui_response", "id": r["id"], "value": "Looks good to me."})
        else:
            time.sleep(1); w.send({"id": "a", "type": "abort"})
        w.wait(settled, 30); w.close()

def toolwait():
    """MCP tool calls that outlive the timeout, keep alive by progress, and get cancelled."""
    for name, sc, cfg, cut in (("timeout", "wait6", {"timeout": 3}, False), ("progress", "progress8", {"timeout": 3}, False),
                               ("default", "wait65", {}, False), ("raised", "wait65", {"timeout": 600}, False), ("cancel", "wait60", {}, True)):
        log = f"/out/pi-mcp-{name}.server.jsonl"
        if os.path.exists(log): os.remove(log)
        w = start(f"pi-mcp-{name}", "--no-session", *GATE, env={"MIA_MCP": spike(env={"MCP_LOG": log}, **cfg)})
        def on(m):
            if m.get("type") == "extension_ui_request" and m["method"] == "select":
                w.send({"type": "extension_ui_response", "id": m["id"], "value": "allow"})
                if cut: time.sleep(1.5); w.send({"id": "a", "type": "abort"})
        w.send({"id": "p", "type": "prompt", "message": f"Wait. mock:{sc}"}); w.wait(settled, 120, on); w.close()

def options():
    """Every thinking level of a few models, changed in one live session. Built-in catalogs are kept; only their base URL moves."""
    home = "/tmp/pi-options"; os.makedirs(home, exist_ok=True)
    custom = {"id": "tuned", "name": "Tuned", "reasoning": True, "contextWindow": 200000, "maxTokens": 4096,
              "thinkingLevelMap": {"off": "none", "minimal": None, "xhigh": "extra", "max": "ultra"},
              "samplingParams": {"temperature": 1.0}, "samplingParamsByThinkingLevel": {"off": {"temperature": 0.2}, "high": {"top_k": 20}}}
    qwen = {"id": "budgeted", "reasoning": True, "compat": {"thinkingFormat": "qwen", "thinkingTokenBudgetField": "thinking_budget"}}
    json.dump({"providers": {"anthropic": {"baseUrl": base, "apiKey": "$MOCK_KEY"}, "google": {"baseUrl": f"{base}/v1beta", "apiKey": "$MOCK_KEY"},
        "openai": {"baseUrl": f"{base}/v1", "apiKey": "$MOCK_KEY"},
        "house": {"baseUrl": f"{base}/v1", "api": "openai-completions", "apiKey": "$MOCK_KEY", "compat": {"supportsReasoningEffort": True}, "models": [custom, qwen, {"id": "plain"}]}}}, open(f"{home}/models.json", "w"))
    json.dump({"thinkingBudgets": {"low": 3000}, "retry": {"enabled": False}}, open(f"{home}/settings.json", "w"))
    w = start("pi-options", "--no-session", provider="house", env={"PI_CODING_AGENT_DIR": home})
    ask = lambda cmd, **k: (w.send({"id": cmd, "type": cmd, **k}), w.wait(lambda m: m.get("id") == cmd, 20))[1]
    models = ask("get_available_models")["data"]["models"]
    json.dump(models, open("/out/pi-options.models.json", "w"), indent=1)
    want = os.environ.get("PI_OPTION_MODELS", "").split(",")
    for m in [m for m in models if m["provider"] == "house" or f"{m['provider']}/{m['id']}" in want]:
        ask("set_model", provider=m["provider"], modelId=m["id"])
        for lv in ask("get_available_thinking_levels")["data"]["levels"]:
            ask("set_thinking_level", level=lv); prompt(w, f"{m['provider']}/{m['id']} at {lv}. mock:plain")
    w.close()

def midturn():
    """Change the thinking level while a tool runs: does the next model call of the same turn use it?"""
    w = start("pi-midturn-level", "--no-session", *GATE, env={"MIA_MCP": spike()})
    def on(m):
        if m.get("type") == "extension_ui_request" and m["method"] == "select":
            w.send({"type": "extension_ui_response", "id": m["id"], "value": "allow"}); time.sleep(0.5)
            w.send({"id": "l", "type": "set_thinking_level", "level": "high"})
    w.send({"id": "p", "type": "prompt", "message": "midturn-pi mock:wait3"}); w.wait(settled, 30, on)
    w.note({"reasoning_effort per call": [json.loads(l)["body"].get("reasoning_effort") for l in open("/log/requests.jsonl") if "midturn-pi" in l]}); w.close()

def crash():
    w = start("pi-crash", "--no-session"); n = [0]
    prompt(w, "Count slowly. mock:slow", until=lambda m: m.get("type") == "message_update")
    w.p.kill(); w.wait(lambda m: False, 5); w.close()


for f in sys.argv[1:] or ["plain", "protocols", "write", "approvals", "interrupt", "steer", "resume", "errors", "mcp", "crash", "inbox", "ask", "toolwait", "options", "midturn"]:
    t = time.time(); globals()[f](); print(f, "done", round(time.time() - t, 1), "s", flush=True)
