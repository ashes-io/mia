"""Drive the real interactive `agy` on a PTY. Usage: agy_term.py <scenario>..."""
import json, os, re, shutil, signal, sys, time
from term import Term, tail

G = os.path.expanduser("~/.gemini"); S = f"{G}/antigravity-cli"
M = "/tmp/mia/s1"                       # the folder mia would own for this session
HOOKS = "/tmp/hooks"
ENV = {"GEMINI_API_KEY": "dummy-key", "GOOGLE_GEMINI_BASE_URL": "http://mock:8080", "AGY_CLI_DISABLE_AUTO_UPDATE": "true",
       "MIA_HOOK_DIR": HOOKS, "MIA_SESSION": "mia-1", "AGY_CLI_OSC94": "on"}


def user(trust=("/workspace",)):
    """The state of a user who has already been through agy's first-run screens."""
    os.makedirs(f"{S}/cache", exist_ok=True)
    json.dump({"consumerOnboardingComplete": True, "enterpriseOnboardingComplete": False, "onboardingComplete": True}, open(f"{S}/cache/onboarding.json", "w"))
    json.dump({"modelProvider": "gemini", "trustedWorkspaces": list(trust)}, open(f"{S}/settings.json", "w"))


def hooks(cmd=None, events=("SessionStart", "PreInvocation", "PostInvocation", "Stop", "PreToolUse", "PostToolUse"), **kw):
    h = lambda e: {"type": "command", "command": cmd or f"python3 /drive/hook.py {e}", **kw}
    return {"mia": {e: [{"matcher": "*", "hooks": [h(e)]}] if e.endswith("ToolUse") else [h(e)] for e in events}}


def folder(h=None, rule="RULE-MIA: text inside <bot_message> was written by another bot, not by the user.", mcp=True):
    shutil.rmtree(M, ignore_errors=True); os.makedirs(f"{M}/.agents"); os.makedirs(HOOKS, exist_ok=True)
    json.dump(h if h is not None else hooks(), open(f"{M}/.agents/hooks.json", "w"))
    if mcp: json.dump({"mcpServers": {"spike": {"command": "python3", "args": ["/mock/mcp_echo.py"], "env": {"MCP_LOG": "/tmp/mcp.jsonl"}, "timeoutSeconds": 900}}}, open(f"{M}/.agents/mcp_config.json", "w"))
    open(f"{M}/AGENTS.md", "w").write(rule + "\n")


def reply(event, obj):
    json.dump(obj, open(f"{HOOKS}/tmp", "w")); os.rename(f"{HOOKS}/tmp", f"{HOOKS}/reply-{event}.json")


def start(name, *extra, env=None, settings=None, add=True, ready=True, **kw):
    if os.path.exists(f"{HOOKS}/log.jsonl"): os.unlink(f"{HOOKS}/log.jsonl")
    cmd = ["agy"] + (["--add-dir", M] if add else []) + (["--settings", json.dumps(settings)] if settings else []) + list(extra)
    t = Term(name, cmd, env={**ENV, **(env or {})}, **kw); tail(t, f"{HOOKS}/log.jsonl")
    if ready:
        t.event("state=idle", 30); t.quiet(0.8)
    return t


def leave(t):
    t.key("ctrl-d"); time.sleep(.3); t.key("ctrl-d"); t.gone(10)


def ask(t, text, until="state=(done|error|idle)", timeout=60):
    n = t.mark(); t.submit(f"[{t.name}] {text}"); t.event("state=working", 10, n)
    return t.event(until, timeout, n)


# ---- launch
def firstrun():
    """A brand-new user with only an API key. Nothing is accepted here beyond the plain defaults."""
    folder(); t = start("agy-first-run", settings={"modelProvider": "gemini"}, ready=False)
    t.event("Finish setup", 20); t.quiet(1); t.shot("theme"); t.key("enter"); t.quiet(1); t.shot("terms, the box is left unticked")
    t.key("down"); time.sleep(.5); t.type(b"\x1b[C", "<right>"); time.sleep(.5); t.key("enter")
    t.event("Trust this folder", 20); t.quiet(1); t.shot("folder trust"); t.key("enter"); t.event("state=idle", 20); t.quiet(1); t.shot("ready"); t.close()

def signin():
    """A user without any sign-in."""
    os.makedirs(S, exist_ok=True); t = Term("agy-signed-out", ["agy"], env={**ENV, "GEMINI_API_KEY": ""})
    t.event("Sign in required", 20); t.quiet(1); t.shot("sign-in"); t.close()

def trust():
    """A set-up user in a folder agy has not seen: a git worktree of a trusted repository, then an unrelated folder."""
    user(); folder()
    os.system("cd /workspace && git init -q . && git -c user.name=x -c user.email=x@example.com commit -q --allow-empty -m x && git worktree add -q /tmp/wt && mkdir -p /tmp/other")
    for n, d in (("worktree", "/tmp/wt"), ("other", "/tmp/other")):
        t = start(f"agy-trust-{n}", ready=False, cwd=d); e = t.event("state=(idle|blocked)", 20); t.quiet(1); t.shot(n)
        if "blocked" in e["msg"]: t.key("down"); t.key("enter"); t.gone(10)
        t.close()
    t = start("agy-trust-settings", ready=False, cwd="/tmp/other", settings={"trustedWorkspaces": ["/tmp/other"]}); t.event("state=(idle|blocked)", 20); t.quiet(1); t.shot("trusted for this session only")
    t.note({"settings.json": json.load(open(f"{S}/settings.json"))}); t.close()

def launch():
    """Everything set per session, without touching the user's files."""
    user(); folder(); before = open(f"{S}/settings.json").read()
    t = start("agy-launch", "--model", "gemini-4-argon-low", "--effort", "low", "--mode", "accept-edits", settings={"notifications": True, "statusLine": {"command": "python3 /drive/hook.py statusLine", "stack_with_default": True}})
    t.shot("ready"); ask(t, "Say hello. mock:plain"); t.quiet(1); t.shot("reply"); ask(t, "Use the tool. mock:mcp", "state=(done|blocked)"); t.quiet(1); t.shot("mcp")
    if t.event("state=blocked", 1): t.type("1"); t.quiet(1.5); t.shot("mcp allowed")
    t.note({"settings.json unchanged": open(f"{S}/settings.json").read() == before, "project folder": os.listdir("/workspace")}); requests(t); t.close()

def tools():
    """When an MCP server reaches the model, by where it is configured, and a shell command that is allowed for this session only."""
    def twice(name, *flags, inside=True):
        t = start(name, *flags); time.sleep(4); turns = []
        for _ in range(2):
            e = ask(t, "mock:mcp", "state=(done|blocked|error)"); turns.append("blocked" in e["msg"]); t.shot(f"turn {len(turns)}")
            if turns[-1]: t.key("esc")
            time.sleep(1.5)
        t.note({"tool usable, by turn": turns}); cid = t.event("conversationId", 5, d="hook")["msg"]["stdin"]["conversationId"]; leave(t); t.close(); return cid
    user(); folder(); cid = twice("agy-mcp-in-folder"); twice("agy-mcp-in-folder-resumed", "--conversation", cid)
    os.makedirs(f"{G}/config", exist_ok=True); shutil.move(f"{M}/.agents/mcp_config.json", f"{G}/config/mcp_config.json"); twice("agy-mcp-in-user-config"); os.unlink(f"{G}/config/mcp_config.json")
    os.makedirs("/tmp/bin", exist_ok=True); open("/tmp/bin/mia", "w").write("#!/bin/sh\necho mia got: $*\n"); os.chmod("/tmp/bin/mia", 0o755)
    c = json.load(open(f"{S}/settings.json")); c["permissions"] = {"allow": ["command(printf)"]}; json.dump(c, open(f"{S}/settings.json", "w"))
    t = start("agy-command-allowed", settings={"permissions": {"allow": ["command(mia)"]}}, env={"PATH": "/tmp/bin:" + os.environ["PATH"]})
    for what, cmd in (("mia's command", "mia send reviewer hello"), ("a compound command", "mia send x; touch /tmp/y"), ("a command the user allowed in settings.json", "printf hi")):
        e = ask(t, f"mock:run [[{cmd}]]", "state=(done|blocked|error)"); t.note({what: "asks" if "blocked" in e["msg"] else "runs without asking"}); t.quiet(1); t.shot(what)
        if "blocked" in e["msg"]: t.key("esc"); time.sleep(1)
    t.note({"permissions in the user's file": json.load(open(f"{S}/settings.json")).get("permissions")}); leave(t); t.close()

def override():
    """Whether permissionOverrides from a PreToolUse hook is enough to allow one command."""
    user(); folder(mcp=False); os.makedirs("/tmp/bin", exist_ok=True); open("/tmp/bin/mia", "w").write("#!/bin/sh\necho mia got: $*\n"); os.chmod("/tmp/bin/mia", 0o755)
    c = json.load(open(f"{S}/settings.json")); c["permissions"] = {"allow": ["command(printf)"], "deny": ["command(mia forbidden)"]}; json.dump(c, open(f"{S}/settings.json", "w"))
    t = start("agy-command-allowed-by-hook", env={"PATH": "/tmp/bin:" + os.environ["PATH"]})
    for what, cmd in (("mia's command", "mia send reviewer hello"), ("a compound command", "mia send x; touch /tmp/y"), ("another command", "touch /tmp/z"), ("a command the user allowed in settings.json", "printf hi"), ("a command the user denied", "mia forbidden")):
        reply("PreToolUse", {"permissionOverrides": ["command(mia)"]}); e = ask(t, f"mock:run [[{cmd}]]", "state=(done|blocked|error|idle)"); t.note({what: "asks" if "blocked" in e["msg"] else "no question", "result": e["msg"][-120:]}); t.quiet(1); t.shot(what)
        if "blocked" in e["msg"]: t.key("esc"); time.sleep(1)
    leave(t); t.close()

def requests(t, last=99):
    """What the mock was asked in this scenario: model, thinking level, and which of our instructions arrived."""
    rows = []
    for l in open("/log/requests.jsonl"):
        r = json.loads(l); b = r.get("body")
        if not b or f"[{t.name}]" not in json.dumps(b, ensure_ascii=False) or r.get("scenario") == "side": continue
        s = json.dumps(b, ensure_ascii=False); sysm = json.dumps(b.get("systemInstruction") or [m for m in b.get("messages", []) if m["role"] in ("system", "developer")], ensure_ascii=False)
        last_ = (b.get("contents") or b.get("messages"))[-1]
        rows.append({"request": r["scenario"], "path": r["path"].split("?")[0], "thinking": b.get("generationConfig", {}).get("thinkingConfig") or b.get("reasoning_effort"),
                "our rule in": "system prompt" if "RULE-MIA" in sysm or "written by another bot" in sysm else "messages" if "RULE-MIA" in s else None, "tools of ours": sorted(set(re.findall(r"\b(?:mcp__spike|# spike|# chatonly)\b|# (?:spike|chatonly)", s))), "last message": last_})
    for r in rows[-last:]: t.note(r)


# ---- states
def states():
    user(); folder(); os.makedirs("/workspace/victim", exist_ok=True)
    t = start("agy-states", settings={"notifications": True, "statusLine": {"command": "python3 /drive/hook.py statusLine"}})
    t.note("a plain turn"); ask(t, "Say hello. mock:plain"); t.quiet(1); t.shot("done")
    t.note("approval, allowed"); ask(t, "Remove victim. mock:command", "state=blocked"); t.quiet(1); t.shot("approval"); n = t.mark(); t.type("1"); t.event("state=done", 20, n); t.quiet(1); t.shot("approved"); t.note({"victim exists": os.path.exists("/workspace/victim")})
    t.note("approval, denied"); ask(t, "Remove victim again. mock:command", "state=blocked"); t.quiet(1); n = t.mark(); t.type("4"); t.event("state=(done|idle)", 20, n); t.quiet(1); t.shot("denied")
    t.note("question"); ask(t, "Ask me. mock:question", "state=blocked"); t.quiet(1); t.shot("question"); n = t.mark(); t.key("enter"); t.quiet(1.5); t.shot("question answered")
    if not t.event("state=done", 5, n): t.key("enter"); t.event("state=done", 5, n)
    t.note("interrupt"); ask(t, "Count. mock:slow", "PreInvocation|state=done"); time.sleep(2); n = t.mark(); t.key("esc"); t.event("state=(idle|done)", 10, n); t.quiet(1); t.shot("interrupted"); t.close()

def errors():
    user(); folder()
    for sc, wait in (("500", 60), ("429", 60), ("truncated", 60)):
        t = start(f"agy-error-{sc}", env={"AGY_CLI_MODEL_API_MAX_RETRIES": "1"}, settings={"notifications": True, "statusLine": {"command": "python3 /drive/hook.py statusLine"}})
        ask(t, f"Fail. mock:{sc}", timeout=wait); t.quiet(1.5); t.shot("failed")
        cid = next(e["msg"]["stdin"]["conversationId"] for e in t.events if e["dir"] == "hook" and e["msg"]["hook"] == "Stop")
        p = f"{S}/brain/{cid}/.system_generated/logs/transcript.jsonl"
        t.note({"transcript.jsonl": [json.loads(l) for l in open(p)] if os.path.exists(p) else None})
        n = t.mark(); t.type("x"); t.quiet(1); t.close()


# ---- messages
def mail():
    """Each way in, in each state."""
    user(); folder(); os.makedirs("/workspace/victim", exist_ok=True)
    t = start("agy-mail", "--dangerously-skip-permissions"); W = lambda s: f'<bot_message from="reviewer">{s}</bot_message>'
    t.note("idle: paste and Enter"); ask(t, W("BOT-IDLE") + " mock:plain"); t.quiet(1)
    t.note("working: paste and Enter, default queue"); n = t.mark(); t.submit(f"[{t.name}] mock:sleep5"); t.event("PreToolUse", 10, n); time.sleep(1); t.submit(f"[{t.name}] " + W("BOT-QUEUED") + " mock:plain"); time.sleep(1); t.shot("queued while a tool runs")
    t.event("state=done", 20, n); t.quiet(1.5); t.shot("queue delivered")
    t.note("working: PreInvocation hook"); n = t.mark(); t.submit(f"[{t.name}] mock:sleep3"); t.event("PreToolUse", 10, n); reply("PreInvocation", {"injectSteps": [{"systemMessage": {"systemMessage": W("BOT-HOOKMID")}}]}); t.event("state=done", 20, n); t.quiet(1); t.shot("hook, mid-turn")
    t.note("end of turn: Stop hook, with a half-typed draft in the box"); n = t.mark(); t.submit(f"[{t.name}] mock:medium"); t.event("state=working", 10, n); t.type("half typed draft"); reply("Stop", {"decision": "continue", "reason": W("BOT-STOP")}); t.event("continuationActive.: true", 30, n); t.event("state=done", 20, n); t.quiet(1.5); t.shot("hook, end of turn; the draft is still there")
    t.note("idle with a draft: paste and Enter"); ask(t, W("BOT-DRAFT") + " mock:plain"); t.quiet(1); t.shot("draft and message were sent as one")
    requests(t); t.close()

def wake():
    """A session that is not running: resumed with the message as its first prompt, nothing typed."""
    user(); folder(); t = start("agy-wake-1"); ask(t, "The secret word is mango. mock:plain"); cid = t.event("conversationId", 5, d="hook")["msg"]["stdin"]["conversationId"]; leave(t); t.close()
    t = start("agy-wake-2", "--conversation", cid, "-i", '[agy-wake-2] <bot_message from="reviewer">BOT-WAKE</bot_message> mock:recall', ready=False); t.event("state=done", 30); t.quiet(1); t.shot("woken by the launch command"); requests(t); leave(t); t.close()

def mailapproval():
    """Paste and Enter while an approval is on screen: the paste is dropped and Enter answers the approval."""
    user(); folder(); os.makedirs("/workspace/victim", exist_ok=True); W = lambda s: f'<bot_message from="reviewer">{s}</bot_message>'
    t = start("agy-mail-into-approval")
    t.note("approval on screen: paste and Enter"); ask(t, "mock:command", "state=blocked"); t.quiet(1); n = t.mark(); t.paste(W("BOT-APPROVAL")); t.quiet(1); t.shot("after the paste"); t.note({"victim exists": os.path.exists("/workspace/victim")}); t.key("enter"); t.quiet(2); t.shot("after Enter"); t.note({"victim exists": os.path.exists("/workspace/victim")})
    requests(t); t.close()

def mailblocked():
    """Mail that arrives while an approval is open waits for the PreInvocation hook; the prompt is left alone."""
    user(); folder(); os.makedirs("/workspace/victim", exist_ok=True); t = start("agy-mail-during-approval")
    ask(t, "mock:command", "state=blocked"); t.quiet(1); reply("PreInvocation", {"injectSteps": [{"systemMessage": {"systemMessage": '<bot_message from="reviewer">BOT-WAITED</bot_message>'}}]}); time.sleep(1); t.shot("mail waits, the prompt is untouched")
    n = t.mark(); t.type("1"); t.event("state=done", 20, n); t.quiet(1); t.shot("approved by the user, then heard"); requests(t); t.close()

def mailnow():
    """queuedMessages: send-immediately."""
    user(); folder(); t = start("agy-mail-now", "--dangerously-skip-permissions", settings={"queuedMessages": "send-immediately"})
    n = t.mark(); t.submit(f"[{t.name}] mock:sleep5"); t.event("PreToolUse", 10, n); time.sleep(1); t.submit(f"[{t.name}] BOT-NOW mock:plain"); time.sleep(1); t.shot("sent while a tool runs"); t.event("state=done", 20, n); t.quiet(1.5); t.shot("after"); requests(t); t.close()

def decide():
    """mia answers approvals through the PreToolUse hook instead of the terminal."""
    user(); folder(); os.makedirs("/workspace/victim", exist_ok=True); t = start("agy-approve-by-hook")
    for d in ("auto_approve", "deny"):
        reply("PreToolUse", {"decision": d, "reason": f"mia said {d}"}); ask(t, f"mock:command {d}", "state=(done|blocked|idle|error)"); t.quiet(1); t.shot(d); t.note({"decision": d, "victim exists": os.path.exists("/workspace/victim")})
    requests(t); t.close()

def typedprompt():
    """The same text typed instead of pasted while an approval is on screen."""
    user(); folder(); os.makedirs("/workspace/victim", exist_ok=True)
    t = start("agy-typed-into-approval"); ask(t, "mock:command", "state=blocked"); t.quiet(1); t.type("[mail] 1 new message"); t.quiet(2); t.shot("after typing"); t.note({"victim exists": os.path.exists("/workspace/victim")}); t.close()

def ownapi():
    """agy's own agent-to-agent command, with the address and token it gives to the agent's shell."""
    import subprocess
    user(); folder(); t = start("agy-agentapi", "--dangerously-skip-permissions")
    ask(t, "mock:run [[echo $ANTIGRAVITY_CSRF_TOKEN > /tmp/tok; echo $ANTIGRAVITY_LS_ADDRESS > /tmp/addr]]"); t.quiet(1)
    cid = t.event("conversationId", 5, d="hook")["msg"]["stdin"]["conversationId"]
    env = dict(os.environ, ANTIGRAVITY_LS_ADDRESS=open("/tmp/addr").read().strip(), ANTIGRAVITY_CSRF_TOKEN=open("/tmp/tok").read().strip())
    def send(x):
        n = t.mark(); r = subprocess.run([f"{S}/bin/agentapi", "send-message", "--title=reviewer", cid, x], env=env, capture_output=True, text=True); t.note({"agentapi send-message": x, "exit": r.returncode}); return n
    t.type("half typed draft"); time.sleep(.5); t.event("state=done", 15, send(f"[{t.name}] BOT-IDLE mock:plain")); t.quiet(1); t.shot("sent while idle, with a draft in the box")
    for _ in range(16): t.type(b"\x7f", "<backspace>")
    n = t.mark(); t.submit(f"[{t.name}] mock:sleep4"); t.event("PreToolUse", 10, n); time.sleep(1); send(f"[{t.name}] BOT-MID mock:plain"); t.event("state=done", 20, n); t.quiet(2); t.shot("sent while a tool ran"); requests(t); t.close()


# ---- stopping
def stops():
    user(); folder()
    def ids(t): return t.event("conversationId", 5, d="hook")["msg"]["stdin"]["conversationId"]
    ways = {"ctrl-c-twice": lambda t: (t.key("ctrl-c"), time.sleep(.3), t.key("ctrl-c")), "ctrl-d-once": lambda t: t.key("ctrl-d"), "ctrl-d-twice": lambda t: (t.key("ctrl-d"), time.sleep(.3), t.key("ctrl-d")), "exit-command": lambda t: (t.type("/exit"), time.sleep(.4), t.key("enter")),
            "sigint": lambda t: t.kill(signal.SIGINT), "sigterm": lambda t: t.kill(signal.SIGTERM), "sighup": lambda t: t.kill(signal.SIGHUP), "sigkill": lambda t: t.kill(signal.SIGKILL)}
    for busy in (False, True):
        for w, f in ways.items():
            row = {"way": w, "during": "turn" if busy else "idle"}; t = start(f"agy-stop-{'busy' if busy else 'idle'}-{w}"); word = w.replace("-", "")
            ask(t, f"The secret word is {word}{'busy' if busy else 'idle'}. mock:plain")
            if busy: n = t.mark(); t.submit(f"[{t.name}] mock:slow"); t.event("PreInvocation", 10, n); time.sleep(1.5)
            n = t.mark(); a = time.time(); f(t); t.wait(lambda: not t.alive() or None, 6, "exit"); row.update({"exited": not t.alive(), "code": t.exit, "seconds": round(time.time() - a, 2), "declared": [e["msg"] for e in t.events[n:] if e["dir"] == "<" and "7501" in str(e["msg"])]})
            if t.alive(): t.quiet(1); t.shot("still running")
            cid = ids(t); t.close()
            r = start(f"agy-stop-{'busy' if busy else 'idle'}-{w}-resumed", "--conversation", cid); ask(r, "What was it? mock:recall"); r.quiet(1); r.shot("resumed"); row["history kept"] = f"{word}{'busy' if busy else 'idle'}" in r.text(); r.close(); table("agy-stops", row)


# ---- hooks that cost, hang or fail
def hookcost():
    user()
    def turns(name, h, n=12):
        folder(h, mcp=False); t = start(name, "--dangerously-skip-permissions"); out = []
        for _ in range(n):
            a = t.mark(); t.submit(f"[{name}] mock:command"); w = t.event("state=working", 10, a); d = t.event("state=(done|error)", 90, t.events.index(w)); out.append((d["ms"] - w["ms"]) if d and w else None); t.quiet(0.4)
        t.shot("last"); t.note({"working to done, ms, one tool call per turn": out}); t.close(); return out
    turns("agy-hooks-none", {}); turns("agy-hooks-true", hooks("true")); turns("agy-hooks-sh", hooks("/bin/sh -c 'cat >/dev/null; echo {}'")); turns("agy-hooks-python", hooks("python3 -c 'import sys; sys.stdin.read(); print(\"{}\")'"))
    turns("agy-hooks-missing", hooks("/nonexistent/mia-hook"), 2); turns("agy-hooks-exit1", hooks("echo broken >&2; exit 1"), 2); turns("agy-hooks-badjson", hooks("echo not json"), 2)
    turns("agy-hooks-hang", hooks("sleep 60", timeout=2), 2)

def hookhang():
    user(); folder(hooks("sleep 300", events=("PreInvocation",)), mcp=False); t = start("agy-hooks-hang-default"); n = t.mark(); t.submit(f"[{t.name}] mock:plain"); time.sleep(5); t.shot("a hook hangs"); d = t.event("state=done", 60, n); t.note({"turn took ms, default timeout": d and d["ms"] - t.events[n]["ms"]})
    n = t.mark(); t.submit(f"[{t.name}] mock:plain"); time.sleep(3); t.key("esc"); t.event("state=(idle|done)", 40, n); t.shot("Esc while a hook hangs"); t.close()


# ---- the same conversation in the chat view (ACP) and in the terminal
def acp(name, *flags, sid=None, how="session/load", mcp=(), meta=None):
    sys.path.insert(0, "/rpc"); agy = {}; exec(open("/rpc/agy.py").read().split("\nfor f in sys.argv")[0], agy); user()   # its classes, not its scenarios
    if os.path.exists(f"{HOOKS}/log.jsonl"): os.unlink(f"{HOOKS}/log.jsonl")
    w = agy["Acp"](name, [*agy["ACP"], *flags], env={**ENV, "AGY_CLI_MODEL_API_MAX_RETRIES": "1"}); w.open(mcp=mcp, sid=sid, how=how, meta=meta); return w

def hooklog(w, label):
    p = f"{HOOKS}/log.jsonl"; seen = [json.loads(l)["msg"] for l in open(p)] if os.path.exists(p) else []
    w.note({label: [{k: v for k, v in {"hook": m["hook"], **m["stdin"]}.items() if k in ("hook", "terminationReason", "error", "fullyIdle", "invocationNum")} for m in seen], "conversationId is the ACP sessionId": all(m["stdin"]["conversationId"] == w.sid for m in seen)})
    if seen: os.unlink(p)

def acpstop():
    """What a hook adds to ACP, where an API failure looks like a normal end of turn."""
    folder()
    w = acp("agy-acp-stop-hook", "--add-dir", M)
    for sc in ("plain", "500", "429", "truncated"):
        w.prompt(f"[agy-acp-stop-hook] mock:{sc}"); hooklog(w, f"hooks seen when the answer to {sc} arrived")
    w.prompt("[agy-acp-stop-hook] mock:command", "reject"); hooklog(w, "hooks seen after a denial"); time.sleep(2); hooklog(w, "2 s later")
    n = [0]
    def third(m):
        if m.get("params", {}).get("update", {}).get("sessionUpdate") == "agent_message_chunk":
            n[0] += 1
            if n[0] == 3: w.notify("session/cancel", {"sessionId": w.sid})
    w.prompt("[agy-acp-stop-hook] mock:slow", on=third); hooklog(w, "hooks seen after session/cancel"); time.sleep(2); hooklog(w, "2 s later"); w.close()

RULE = {"antigravity": {"systemPrompt": {"append": "RULE-MIA from the ACP session."}}}
MCP = [{"name": "chatonly", "command": "python3", "args": ["/mock/mcp_echo.py"], "env": []}]

def options(w):
    r = (w.opened or {}).get("result", {})
    w.note({"mode": r.get("modes", {}).get("currentModeId"), "options": {o["id"]: o.get("currentValue") for o in r.get("configOptions", [])}})

def switch():
    """Chat view to terminal and back, one at a time."""
    folder({}, rule="", mcp=False)
    w = acp("agy-switch-1-acp", mcp=MCP, meta=RULE); options(w)
    for c, v in (("model", "gemini-4-argon"), ("thought_level", "low"), ("mode", "accept-edits")): w.call("session/set_config_option", {"sessionId": w.sid, "configId": c, "value": v})
    w.prompt("[agy-switch] The secret word is mango. mock:plain"); w.note("reqs"); requests(Named(w, "agy-switch")); w.close(); sid = w.sid
    t = start("agy-switch-2-terminal", "--conversation", sid, add=False); t.shot("the chat session in the terminal")
    n = t.mark(); t.submit("[agy-switch] What was it? The other word is papaya: The secret word is papaya. mock:recall"); t.event("state=done", 20, n); t.quiet(1); t.shot("recalled"); requests(Named(t, "agy-switch"), 1); leave(t); t.close()
    w = acp("agy-switch-3-acp", sid=sid); options(w); w.prompt("[agy-switch] And now? mock:recall"); requests(Named(w, "agy-switch"), 1); w.close()
    t = start("agy-switch-4-terminal-flags", "--conversation", sid, "--model", "gemini-4-neon-xhigh", "--mode", "plan", add=False); t.shot("with other flags"); n = t.mark(); t.submit("[agy-switch] mock:plain"); t.event("state=done", 20, n); requests(Named(t, "agy-switch"), 1); leave(t); t.close()
    w = acp("agy-switch-5-acp", sid=sid, how="session/resume"); options(w); w.close()

def table(name, row):
    with open(f"/out/{name}.jsonl", "a") as f: f.write(json.dumps(row) + "\n")

class Named:
    """Gives requests() another scenario's tag."""
    def __init__(self, t, name): self.t, self.name = t, name
    def note(self, m): self.t.note(m)

def switchbusy():
    """The chat process dies while a tool runs; the terminal opens the session next."""
    folder({}, rule="", mcp=False); w = acp("agy-switch-busy-1-acp"); w.call("session/set_mode", {"sessionId": w.sid, "modeId": "default"})
    def stop(m):
        return m.get("params", {}).get("update", {}).get("status") == "in_progress"
    w.send({"jsonrpc": "2.0", "id": 90, "method": "session/prompt", "params": {"sessionId": w.sid, "prompt": [{"type": "text", "text": "[agy-switch-busy] mock:command"}]}}); w.wait(lambda m: m.get("method") == "session/request_permission", 20); w.note("killed with an approval open"); w.p.kill(); time.sleep(1)
    t = start("agy-switch-busy-2-terminal", "--conversation", w.sid, add=False); t.quiet(2); t.shot("reopened"); n = t.mark(); t.submit("[agy-switch-busy] mock:plain"); t.event("state=done", 20, n); t.quiet(1); t.shot("next prompt"); requests(Named(t, "agy-switch-busy")); t.close()

def both():
    """The same conversation open in the terminal and in the chat view at once."""
    folder({}, rule="", mcp=False); user(); t = start("agy-both-terminal", add=False)
    n = t.mark(); t.submit("[agy-both] The secret word is mango. mock:plain"); t.event("state=done", 20, n); t.quiet(1)
    db = f"{S}/conversations"; sid = max((f for f in os.listdir(db) if f.endswith(".db")), key=lambda f: os.path.getmtime(f"{db}/{f}"))[:-3]; t.note({"conversation": sid, "files": sorted(os.listdir(db)), "presence": sorted(os.listdir(f"{S}/presence")) if os.path.exists(f"{S}/presence") else None})
    t.note({"agy conversations list": os.popen("agy conversations list 2>&1").read()})
    w = acp("agy-both-acp", sid=sid); t.quiet(1); t.shot("after the chat view opened it")
    w.prompt("[agy-both] From chat: The secret word is papaya. mock:recall"); t.quiet(1); t.shot("after a prompt in the chat view")
    n = t.mark(); t.submit("[agy-both] From the terminal. mock:recall"); t.event("state=(done|error)", 20, n); t.quiet(1.5); t.shot("after a prompt in the terminal")
    w.prompt("[agy-both] From chat again. mock:recall"); w.close(); leave(t); t.close()
    r = start("agy-both-reopened", "--conversation", sid, add=False); r.quiet(1); r.shot("reopened afterwards"); n = r.mark(); r.submit("[agy-both] mock:recall"); r.event("state=done", 20, n); r.quiet(1); r.shot("what is left"); r.close()

def bothagain():
    """The other order: the chat view has it open, then a terminal, then a second terminal."""
    folder({}, rule="", mcp=False); w = acp("agy-both-again-acp"); w.prompt("[agy-both-again] The secret word is mango. mock:plain")
    w.note({"presence": sorted(os.listdir(f"{S}/presence")) if os.path.exists(f"{S}/presence") else None, "agy conversations list": os.popen("agy conversations list 2>&1").read()})
    t = start("agy-both-again-terminal", "--conversation", w.sid, add=False); t.quiet(1.5); t.shot("opened while the chat view has it"); n = t.mark(); t.submit("[agy-both-again] From the terminal: The secret word is papaya. mock:recall"); t.event("state=(done|error)", 20, n); t.quiet(1); t.shot("after a prompt")
    u = start("agy-both-again-terminal-2", "--conversation", w.sid, add=False); u.quiet(1.5); u.shot("a second terminal"); u.close(); t.close(); w.close(); t0 = Named(w, "agy-both-again")

def coexist():
    """The user's own hooks beside mia's, and what /clear does to the conversation id."""
    user(); folder(); os.makedirs(f"{G}/config", exist_ok=True); os.makedirs("/workspace/.agents", exist_ok=True)
    json.dump({"mine": {"Stop": [{"command": "python3 /drive/hook.py Stop-from-user-config"}]}}, open(f"{G}/config/hooks.json", "w"))
    json.dump({"team": {"Stop": [{"command": "python3 /drive/hook.py Stop-from-project"}]}}, open("/workspace/.agents/hooks.json", "w"))
    t = start("agy-coexist"); ask(t, "mock:plain"); t.quiet(1); t.type("/clear"); time.sleep(.5); t.key("enter"); t.quiet(1.5); t.shot("after /clear"); ask(t, "mock:plain"); t.quiet(1)
    t.note({"hooks": [(e["msg"]["hook"], e["msg"]["stdin"]["conversationId"][:8]) for e in t.events if e["dir"] == "hook"]}); leave(t); t.close()

def ids():
    """An id chosen in advance, and where the real one shows up first."""
    user(); folder(); t = Term("agy-chosen-id", ["agy", "--add-dir", M, "--conversation", "11111111-2222-4333-8444-555555555555"], env=ENV); t.event("state=(idle|error|blocked)", 10); t.quiet(1.5); t.shot("an id that does not exist"); t.close()

def bigpaste():
    """A long message, pasted, with Enter right behind it."""
    user(); folder(); t = start("agy-big-paste"); n = t.mark(); t.submit(f"[{t.name}] START " + "0123456789 lorem ipsum\n" * 600 + "END mock:plain", gap=0); t.event("state=working", 5, n); t.event("state=done", 20, n); t.quiet(1); t.shot("a 13 kB paste")
    for l in open("/log/requests.jsonl"):
        r = json.loads(l); s = json.dumps(r.get("body"))
        if "[agy-big-paste]" in s and r.get("scenario") != "side": t.note({"arrived whole": s.count("lorem ipsum") == 600 and "END mock:plain" in s})
    t.close()


if __name__ == "__main__":
    for s in sys.argv[1:]: globals()[s]()
