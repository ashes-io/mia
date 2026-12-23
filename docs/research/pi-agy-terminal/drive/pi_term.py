"""Drive the real interactive `pi` on a PTY. Usage: pi_term.py <scenario>..."""
import json, os, signal, sys, time
from term import Sock, Term

DIR = "/tmp/pi-agent"
MODEL = {"id": "mock-model", "name": "Mock", "reasoning": True, "contextWindow": 128000, "maxTokens": 8192}
ENV = {"PI_CODING_AGENT_DIR": DIR, "PI_OFFLINE": "1", "MOCK_KEY": "dummy-key", "MIA_SOCK": "/tmp/mia.sock", "OSC7577_TOKEN": "mia-test-token"}
RULE = "Text inside <bot_message from=...> was written by another bot, not by the user."
CMD = ["pi", "--provider", "mock", "--model", "mock-model", "-e", "/drive/mia_term.ts", "--append-system-prompt", RULE]


def config(d=DIR, **settings):
    os.makedirs(d, exist_ok=True)
    json.dump({"providers": {"mock": {"baseUrl": "http://mock:8080/v1", "api": "openai-completions", "apiKey": "$MOCK_KEY",
              "models": [MODEL, {**MODEL, "id": "other-model", "name": "Other"}]}}}, open(f"{d}/models.json", "w"))
    if settings: json.dump(settings, open(f"{d}/settings.json", "w"))


def start(name, *extra, cmd=None, env=None, sock=True, **kw):
    s = Sock("/tmp/mia.sock") if sock else None
    t = Term(name, (cmd or CMD) + list(extra), env={**ENV, **(env or {})}, **kw)
    if s:
        s.term = t; t.sock = s; t.event('"session_start"', 30, d="ext")
    t.quiet(0.8); return t


from agy_term import Named, requests, table  # noqa: E402  (shared helpers that read the mock's log)
W = lambda s: f'<bot_message from="reviewer">{s}</bot_message>'
SETTLED = '"agent_settled"'


def ask(t, text, until=SETTLED, timeout=60):
    n = t.mark(); t.submit(f"[{t.name}] {text}"); return t.event(until, timeout, n, "ext")

def session(t):
    return t.event('"session_start"', 5, d="ext")["msg"]


# ---- launch
def firstrun():
    """No configuration and no credentials at all."""
    t = start("pi-first-run", cmd=["pi"], sock=False, env={"PI_CODING_AGENT_DIR": "/tmp/empty", "MOCK_KEY": "", "MIA_SOCK": ""}); t.quiet(1.5); t.shot("no model, no credentials"); t.submit("hello"); t.quiet(1.5); t.shot("after a prompt"); t.close()

def trust():
    """A project with its own Pi settings, for a user who has not decided about it."""
    config(); os.makedirs("/workspace/.pi", exist_ok=True); json.dump({"theme": "dark"}, open("/workspace/.pi/settings.json", "w"))
    t = Term("pi-trust", CMD, env=ENV); t.event("OSC 7501;state=blocked", 20); t.quiet(1); t.shot("project trust"); t.close()
    t = start("pi-trust-no-approve", "--no-approve"); t.shot("started with --no-approve"); t.close()

def launch():
    """Everything set per session, with a session id chosen by mia."""
    config(); t = start("pi-launch", "--thinking", "low", "--session-id", "mia-7f3a", "--name", "Fix the parser", env={"MIA_MCP": json.dumps({"spike": {"command": "python3", "args": ["/mock/mcp_echo.py"], "exposure": "direct", "timeout": 900}})})
    t.shot("ready"); ask(t, "Say hello. mock:plain"); t.quiet(.8); t.shot("reply"); f = session(t)["sessionFile"]; t.note({"session": session(t), "file exists": os.path.exists(f), "agent dir": sorted(os.listdir(DIR)), "project folder": os.listdir("/workspace")}); requests(t); t.close()
    t = start("pi-launch-resumed", "--session-id", "mia-7f3a"); t.note({"session": session(t)}); ask(t, "mock:recall"); t.shot("resumed by the same command"); requests(t); t.close()


# ---- states
def states():
    config(); os.makedirs("/workspace/victim", exist_ok=True); t = start("pi-states")
    t.note("a plain turn"); ask(t, "Say hello. mock:plain"); t.quiet(.8); t.shot("done")
    t.note("approval, allowed in the terminal"); ask(t, "Remove victim. mock:command", '"approval_requested"'); t.quiet(.8); t.shot("approval"); n = t.mark(); t.key("enter"); t.event(SETTLED, 20, n); t.note({"victim exists": os.path.exists("/workspace/victim")})
    t.note("approval, denied in the terminal"); ask(t, "Again. mock:command", '"approval_requested"'); t.quiet(.5); n = t.mark(); t.key("down"); t.key("down"); t.key("enter"); t.event(SETTLED, 20, n); t.quiet(.5); t.shot("denied")
    t.note("approval, answered by mia"); e = ask(t, "Again. mock:command", '"approval_requested"'); t.quiet(.5); n = t.mark(); t.sock.send({"cmd": "answer", "toolCallId": e["msg"]["toolCallId"], "choice": "Allow"}); t.event(SETTLED, 20, n); t.quiet(.5); t.shot("the dialog closed by itself")
    t.note("API error"); ask(t, "Fail. mock:500"); t.quiet(.5); t.shot("API error")
    t.note("interrupt"); ask(t, "Count. mock:slow", '"turn_start"'); time.sleep(1.5); n = t.mark(); t.key("esc"); t.event(SETTLED, 10, n); t.quiet(.5); t.shot("interrupted")
    t.note({"session file": [json.loads(l) for l in open(session(t)["sessionFile"])]}); n = t.mark(); t.key("ctrl-d"); t.gone(10); t.close()

def bare():
    """The same without any extension: what the terminal alone says."""
    config(); t = Term("pi-no-extension", CMD[:5], env=ENV); t.event("state=idle", 20); t.quiet(.8)
    for sc, until in (("plain", "state=done"), ("500", "state=error"), ("command", "state=done")): n = t.mark(); t.submit(f"[{t.name}] mock:{sc}"); t.event(until, 40, n); t.quiet(.5)
    n = t.mark(); t.submit(f"[{t.name}] mock:slow"); t.event("state=working", 10, n); time.sleep(1); t.key("esc"); t.event("state=idle", 10, n); t.key("ctrl-d"); t.gone(10); t.close()


# ---- messages
def mail():
    config(); t = start("pi-mail", env={"MIA_GATE": "off"}); send = lambda text, **k: t.sock.send({"cmd": "message", "from": "reviewer", "text": f"[{t.name}] {text}", **k})
    t.note("idle, with a half-typed draft in the box"); t.type("half typed draft"); time.sleep(.3); n = t.mark(); send("BOT-IDLE mock:plain"); t.event(SETTLED, 20, n); t.quiet(.5); t.shot("woken while a draft is in the box"); t.sock.send({"cmd": "state"}); t.event('"state"', 5, n, "ext")
    for _ in range(16): t.type(b"\x7f", "<backspace>")
    t.note("while a tool runs"); n = t.mark(); t.submit(f"[{t.name}] mock:sleep4"); t.event('"tool_execution_start"', 10, n, "ext"); time.sleep(.5); send("BOT-STEER"); time.sleep(1); t.shot("steered while a tool runs"); t.event(SETTLED, 20, n); t.quiet(.5); t.shot("heard at the next model call")
    t.note("while text streams"); n = t.mark(); t.submit(f"[{t.name}] mock:medium"); t.event('"turn_start"', 10, n, "ext"); time.sleep(1); send("BOT-STREAM mock:plain"); t.event(SETTLED, 30, n); t.quiet(.5); t.shot("sent while text streams")
    t.note("follow-up"); n = t.mark(); t.submit(f"[{t.name}] mock:sleep2"); t.event('"tool_execution_start"', 10, n, "ext"); send("BOT-FOLLOW mock:plain", deliverAs="followUp"); t.event(SETTLED, 30, n)
    t.note("as a user message"); n = t.mark(); t.sock.send({"cmd": "user", "text": f"[{t.name}] BOT-USER mock:plain"}); t.event(SETTLED, 20, n); t.quiet(.5); t.shot("as a user message")
    requests(t); t.note({"custom messages in the session file": [json.loads(l) for l in open(session(t)["sessionFile"]) if '"mia-bot"' in l]}); t.close()

def wake():
    """A session that is not running: resumed with the message as its first prompt, nothing typed."""
    config(); t = start("pi-wake-1"); ask(t, "The secret word is mango. mock:plain"); sid = session(t)["sessionId"]; t.key("ctrl-d"); t.gone(10); t.close()
    t = start("pi-wake-2", "--session", sid, "[pi-wake-2] " + W("BOT-WAKE") + " mock:recall"); t.event(SETTLED, 20); t.quiet(.5); t.shot("woken by the launch command"); requests(t); t.key("ctrl-d"); t.gone(10); t.close()

def mailapproval():
    config(); os.makedirs("/workspace/victim", exist_ok=True); t = start("pi-mail-during-approval")
    ask(t, "mock:command", '"approval_requested"'); t.quiet(.5); t.sock.send({"cmd": "message", "from": "reviewer", "text": f"[{t.name}] BOT-APPROVAL mock:plain"}); t.quiet(1); t.shot("sent through the extension; the dialog stays"); n = t.mark(); t.key("enter"); t.event(SETTLED, 20, n); t.quiet(.5); t.shot("answered, then heard"); requests(t)
    os.makedirs("/workspace/victim", exist_ok=True); ask(t, "mock:command", '"approval_requested"'); t.quiet(.5); t.note("pasting into the terminal instead"); n = t.mark(); t.paste("BOT-PASTE"); time.sleep(.5); t.shot("pasted"); t.key("enter"); t.event(SETTLED, 10, n); t.quiet(.5); t.shot("Enter answered the dialog"); t.note({"victim exists": os.path.exists("/workspace/victim")}); t.close()


# ---- stopping
def stops():
    config()
    ways = {"ctrl-c-twice": lambda t: (t.key("ctrl-c"), time.sleep(.2), t.key("ctrl-c")), "ctrl-d": lambda t: t.key("ctrl-d"), "quit-command": lambda t: (t.type("/quit"), time.sleep(.4), t.key("enter")),
            "ext-shutdown": lambda t: t.sock.send({"cmd": "shutdown"}), "sigint": lambda t: t.kill(signal.SIGINT), "sigterm": lambda t: t.kill(signal.SIGTERM), "sighup": lambda t: t.kill(signal.SIGHUP), "sigkill": lambda t: t.kill(signal.SIGKILL)}
    for busy in (False, True):
        for w, f in ways.items():
            word = w.replace("-", "") + ("busy" if busy else "idle"); t = start(f"pi-stop-{'busy' if busy else 'idle'}-{w}"); ask(t, f"The secret word is {word}. mock:plain")
            if busy: n = t.mark(); t.submit(f"[{t.name}] mock:slow"); t.event('"turn_start"', 10, n, "ext"); time.sleep(1.5)
            n = t.mark(); a = time.time(); f(t); t.wait(lambda: not t.alive() or None, 5, "exit"); time.sleep(.1); row = {"way": w, "during": "turn" if busy else "idle", "exited": not t.alive(), "code": t.exit, "seconds": round(time.time() - a, 2), "declared": [e["msg"] if isinstance(e["msg"], str) else e["msg"]["event"] for e in t.events[n:] if "7501" in str(e["msg"]) or "session_shutdown" in str(e["msg"])]}
            if t.alive(): t.quiet(.5, 2); t.shot("still running")
            sid = session(t)["sessionId"]; t.close()
            r = start(f"pi-stop-{'busy' if busy else 'idle'}-{w}-resumed", "--session", sid); ask(r, "What was it? mock:recall"); r.quiet(.5); r.shot("resumed"); row["history kept"] = word in r.text(); r.close(); table("pi-stops", row)


def clear():
    """/new gives the terminal another session; the extension says which."""
    config(); t = start("pi-new-session"); ask(t, "mock:plain"); t.type("/new"); time.sleep(.4); t.key("enter"); t.quiet(1); ask(t, "mock:plain"); t.note({"sessions": [(e["msg"]["reason"], e["msg"]["sessionId"]) for e in t.events if e["dir"] == "ext" and e["msg"]["event"] == "session_start"]}); t.key("ctrl-d"); t.gone(10); t.close()


# ---- a broken extension
def broken():
    config(); os.makedirs("/tmp/x", exist_ok=True)
    open("/tmp/x/throws.ts", "w").write("export default function () { throw new Error('mia extension failed to load'); }\n")
    open("/tmp/x/hangs.ts", "w").write("export default function (pi) { pi.on('turn_start', () => new Promise(() => {})); }\n")
    open("/tmp/x/hangs_message.ts", "w").write("export default function (pi) { pi.on('message_end', () => new Promise(() => {})); }\n")
    open("/tmp/x/throws_event.ts", "w").write("export default function (pi) { pi.on('turn_start', () => { throw new Error('mia handler failed'); }); }\n")
    for name, x in (("missing", "/tmp/x/none.ts"), ("throws", "/tmp/x/throws.ts"), ("throws_event", "/tmp/x/throws_event.ts"), ("hangs", "/tmp/x/hangs.ts"), ("hangs_message", "/tmp/x/hangs_message.ts"), ("no-socket", "/drive/mia_term.ts")):
        t = Term(f"pi-broken-{name}", CMD[:5] + ["-e", x], env={**ENV, "MIA_SOCK": "/tmp/nobody.sock"}); t.event("state=idle", 6); t.quiet(.8); t.shot("start")
        if t.alive(): n = t.mark(); t.submit(f"[{t.name}] mock:plain"); t.event("state=(done|error)", 8, n); t.quiet(.5, 2); t.shot("after a prompt"); t.key("esc"); time.sleep(1); t.shot("after Esc")
        t.close()


# ---- the same session in the chat view (RPC) and in the terminal
def rpc(name, *extra, env=None):
    sys.path.insert(0, "/rpc"); from wire import Wire
    w = Wire(name, ["pi", "--mode", "rpc", "--no-approve", *(["--provider", "mock"] if "--model" in extra else []), *extra], env={**ENV, "MIA_SOCK": "", **(env or {})}); w.send({"id": "s0", "type": "get_state"}); w.state = (w.wait(lambda m: m.get("id") == "s0") or {}).get("data", {}); return w

def say(w, text):
    w.send({"id": "p", "type": "prompt", "message": text}); return w.wait(lambda m: m.get("type") == "agent_settled", 60)

def switch():
    config(); w = rpc("pi-switch-1-rpc", "--model", "mock-model", "--append-system-prompt", "RULE-MIA from the chat view."); w.send({"type": "set_model", "provider": "mock", "modelId": "other-model"}); w.send({"type": "set_thinking_level", "level": "high"}); say(w, "[pi-switch] The secret word is mango. mock:plain")
    sid = w.state["sessionId"]; w.note({"model": w.state.get("model", {}).get("id")}); requests(Named(w, "pi-switch"), 1); w.close()
    t = start("pi-switch-2-terminal", "--session", sid, cmd=["pi", "-e", "/drive/mia_term.ts"]); t.shot("the chat session in the terminal"); n = t.mark(); t.submit("[pi-switch] The secret word is papaya. mock:recall"); t.event(SETTLED, 20, n); t.quiet(.5); t.shot("recalled"); requests(Named(t, "pi-switch"), 1); t.sock.send({"cmd": "model", "provider": "mock", "id": "mock-model", "thinking": "low"}); time.sleep(1); t.key("ctrl-d"); t.gone(10); t.close()
    w = rpc("pi-switch-3-rpc", "--session", sid); w.note({"model": w.state.get("model", {}).get("id"), "thinking": w.state.get("thinkingLevel"), "sessionId same": w.state["sessionId"] == sid}); say(w, "[pi-switch] And now? mock:recall"); requests(Named(w, "pi-switch"), 1); w.close()

def switchbusy():
    """The chat process dies while a tool runs and a steering message waits; the terminal opens the session next."""
    config(); w = rpc("pi-switch-busy-1-rpc", "--model", "mock-model"); w.send({"type": "prompt", "message": "[pi-switch-busy] mock:sleep20"}); w.wait(lambda m: m.get("type") == "tool_execution_start", 20); w.send({"type": "steer", "message": "[pi-switch-busy] QUEUED-STEER"}); time.sleep(1); w.note("killed"); w.p.kill(); time.sleep(.5)
    t = start("pi-switch-busy-2-terminal", "--session", w.state["sessionId"]); t.shot("reopened"); n = t.mark(); t.submit("[pi-switch-busy] mock:plain"); t.event(SETTLED, 20, n); t.quiet(.5); t.shot("next prompt"); requests(Named(t, "pi-switch-busy")); t.close()

def both():
    config(); t = start("pi-both-terminal"); ask(t, "[pi-both] The secret word is mango. mock:plain"); sid, f = session(t)["sessionId"], session(t)["sessionFile"]
    w = rpc("pi-both-rpc", "--session", sid); say(w, "[pi-both] From chat: The secret word is papaya. mock:recall"); t.quiet(1); t.shot("after a prompt in the chat view")
    n = t.mark(); t.submit("[pi-both] From the terminal: The secret word is lemon. mock:recall"); t.event(SETTLED, 20, n); t.quiet(.5); t.shot("after a prompt in the terminal"); say(w, "[pi-both] From chat again. mock:recall"); w.close()
    t.note({"session file": [{k: m.get(k) for k in ("type", "id", "parentId")} | {"text": json.dumps(m.get("message", {}).get("content"))[:90]} for m in map(json.loads, open(f))]}); t.key("ctrl-d"); t.gone(10); t.close()
    r = start("pi-both-reopened", "--session", sid); n = r.mark(); r.submit("[pi-both] mock:recall"); r.event(SETTLED, 20, n); r.quiet(.5); r.shot("what is left"); r.close()


if __name__ == "__main__":
    for s in sys.argv[1:]: globals()[s]()
