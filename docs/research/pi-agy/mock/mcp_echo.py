#!/usr/bin/env python3
"""Minimal stdio MCP server: `echo`, and `wait`, which blocks like a call to another bot would.

Everything it receives is logged to $MCP_LOG, which shows what a cancelled turn sends."""
import json, os, sys, threading, time
LOCK, CANCELLED, T0 = threading.Lock(), set(), time.time()


def log(d, m):
    if p := os.environ.get("MCP_LOG"):
        with LOCK, open(p, "a") as f:
            f.write(json.dumps({"ms": int((time.time() - T0) * 1000), "dir": d, "msg": m}) + "\n")


def out(m):
    log("<", m)
    with LOCK:
        print(json.dumps({"jsonrpc": "2.0", **m}), flush=True)


def call(m):
    p = m["params"]; a = p.get("arguments") or {}
    if p["name"] == "echo":
        text = "mcp echo: " + a["text"]
    else:
        end, n, token = time.time() + a["seconds"], 0, (p.get("_meta") or {}).get("progressToken")
        while time.time() < end and m["id"] not in CANCELLED:
            time.sleep(0.5); n += 1
            if a.get("progress") and token is not None and n % 4 == 0:
                out({"method": "notifications/progress", "params": {"progressToken": token, "progress": n}})
        if m["id"] in CANCELLED:
            return
        text = f"waited {a['seconds']}s; the other bot says: looks good"
    out({"id": m["id"], "result": {"content": [{"type": "text", "text": text}]}})


TOOLS = [{"name": "echo", "description": "Echo text back", "inputSchema": {"type": "object",
          "properties": {"text": {"type": "string"}}, "required": ["text"]}},
         {"name": "wait", "description": "Ask another bot and wait for its answer", "inputSchema": {"type": "object",
          "properties": {"seconds": {"type": "integer"}, "progress": {"type": "boolean"}}, "required": ["seconds"]}}]
for line in sys.stdin:
    m = json.loads(line); log(">", m); k = m.get("method")
    if k == "notifications/cancelled":
        CANCELLED.add(m["params"]["requestId"])
    if "id" not in m or k is None:
        continue
    if k == "initialize":
        out({"id": m["id"], "result": {"protocolVersion": m["params"]["protocolVersion"], "capabilities": {"tools": {}},
                                       "serverInfo": {"name": "spike", "version": "0"}}})
    elif k == "tools/list":
        out({"id": m["id"], "result": {"tools": TOOLS}})
    elif k == "tools/call":
        threading.Thread(target=call, args=(m,), daemon=True).start()
    elif k == "ping":
        out({"id": m["id"], "result": {}})
    else:
        out({"id": m["id"], "error": {"code": -32601, "message": "no such method"}})
log("#", "stdin closed")
