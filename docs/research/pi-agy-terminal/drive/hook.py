#!/usr/bin/env python3
"""agy hook command: `hook.py <event>`. Records its input and prints a prepared reply once, if there is one."""
import json, os, sys, time
t = time.time(); event = sys.argv[1]; d = os.environ.get("MIA_HOOK_DIR", "/tmp/hooks")
raw = sys.stdin.read()
try: msg = json.loads(raw)
except ValueError: msg = {"raw": raw}
os.makedirs(d, exist_ok=True)
reply, f = "", f"{d}/reply-{event}.json"
if os.path.exists(f):
    reply = open(f).read(); os.unlink(f)
with open(f"{d}/log.jsonl", "a") as o:
    o.write(json.dumps({"t": t, "msg": {"hook": event, "env": {k: v for k, v in os.environ.items() if k.startswith(("MIA_S", "ANTIGRAVITY", "AGY_", "PLUGIN"))}, "stdin": msg, **({"stdout": json.loads(reply)} if reply else {})}}) + "\n")
print(reply or ({"PreToolUse": "", "Stop": "{\"decision\":\"\"}", "statusLine": "mia"}.get(event, "{}")))
