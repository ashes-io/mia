#!/usr/bin/env python3
"""Throwaway mock model API for driving the real Pi and Antigravity CLIs offline.

HTTP :8080 speaks three wire protocols:
  POST /v1/chat/completions                            OpenAI Chat Completions (SSE)
  POST /v1/messages                                    Anthropic Messages (SSE)
  POST /v1beta/models/<m>:streamGenerateContent        Gemini (SSE), also :generateContent, :countTokens
  GET  /v1beta/models, /v1/models

The scenario is picked by a `mock:<name>` marker in the last user text. Once the
last message is a tool result, the reply is a closing sentence quoting it.
Every request is appended to $LOG_DIR/requests.jsonl with credentials masked.

With SINKHOLE=1 it also answers every DNS name with its own address (UDP 53) and
terminates TLS on :443 with certificates from a CA made at startup in $CA_DIR, so
the hosts a CLI contacts besides its model endpoint show up in $LOG_DIR/egress.jsonl.
"""
import json, os, re, socket, ssl, struct, subprocess, sys, threading, time
from collections import Counter
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

LOG_DIR = os.environ.get("LOG_DIR", "/log")
CA_DIR = os.environ.get("CA_DIR", "/ca")
LOCK = threading.Lock()
HITS = Counter()
SECRET = {"authorization", "x-api-key", "x-goog-api-key", "cookie"}


def log(name, rec):
    rec = {"t": round(time.time(), 3), **rec}
    with LOCK, open(f"{LOG_DIR}/{name}.jsonl", "a") as f:
        f.write(json.dumps(rec, ensure_ascii=False) + "\n")


def flat(content):
    """Text of a message content in any of the three protocols."""
    if isinstance(content, str):
        return content
    return "\n".join(p.get("text", "") for p in content or [] if isinstance(p, dict))


def parse(proto, body):
    """-> (user texts, tool result text or None, tool names)"""
    users, result, tools = [], None, []
    if proto == "gemini":
        for d in body.get("tools") or []:
            tools += [f["name"] for f in d.get("functionDeclarations", [])]
        for c in body.get("contents", []):
            fr = [p["functionResponse"] for p in c.get("parts", []) if "functionResponse" in p]
            text = flat(c.get("parts")) if c.get("role", "user") == "user" else ""
            if fr:
                result = json.dumps(fr[-1].get("response"), ensure_ascii=False)
            elif c.get("role") == "model":
                result = None
            if text.strip():
                users.append(text)
                if "mock:" in text:
                    result = None
    else:
        tools = [t.get("name") or t.get("function", {}).get("name") for t in body.get("tools") or []]
        for m in body.get("messages", []):
            c = m.get("content")
            blocks = [b for b in c if isinstance(b, dict) and b.get("type") == "tool_result"] if isinstance(c, list) else []
            if m["role"] == "tool":
                result = flat(c)
            elif blocks:
                result = flat(blocks[-1].get("content"))
            elif m["role"] == "user":
                users.append(flat(c)); result = None
            elif m["role"] == "assistant":
                result = None
    return users, result, tools


def tool_call(name, tools, proto, prompt=""):
    """The call a scenario makes, in the vocabulary of whichever CLI is asking."""
    agy = "run_command" in tools
    if name == "write":
        if agy:
            t = "write_file" if "write_file" in tools else "write_to_file"
            return t, {"Path": "/workspace/hello.txt", "Content": "written by the mock\n", "Overwrite": True}
        return "write", {"path": "/workspace/hello.txt", "content": "written by the mock\n"}
    if name == "command":
        cmd = "rm -rf /workspace/victim && echo removed"
        if agy:
            return "run_command", {"CommandLine": cmd, "WaitMsBeforeAsync": 5000, "toolSummary": "Remove victim"}
        return "bash", {"command": cmd}
    m = re.fullmatch(r"(mcp|wait|progress)(\d*)", name)   # wait8: a tool that blocks for 8 seconds
    if m:
        tool = "echo" if m[1] == "mcp" else "wait"
        args = {"text": "ping"} if tool == "echo" else {"seconds": int(m[2]), "progress": m[1] == "progress"}
        if agy:
            return "call_mcp_tool", {"ServerName": "spike", "ToolName": tool, "Arguments": args}
        return f"mcp__spike__{tool}", args
    m = re.fullmatch(r"sleep(\d+)", name)          # sleep6: a shell command that runs for 6 seconds
    if m:
        cmd = f"sleep {m[1]}; echo slept"
        if agy:
            return "run_command", {"CommandLine": cmd, "WaitMsBeforeAsync": 60000, "toolSummary": "Sleep"}
        return "bash", {"command": cmd}
    if name == "run":                                # run: the shell command between [[ and ]] in the prompt
        cmd = re.search(r"\[\[(.*?)\]\]", prompt, re.S)[1]
        return ("run_command", {"CommandLine": cmd, "WaitMsBeforeAsync": 60000, "toolSummary": "Run"}) if agy else ("bash", {"command": cmd})
    if name == "question" and agy:
        return "ask_question", {"questions": [{"question": "Which colour?", "options": ["red", "blue"], "is_multi_select": False}]}
    if name == "ask":
        return "mia_ask_bot", {"bot": "reviewer", "message": "Is this design fine?"}
    return None


class H(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    host_label = "http"

    def log_message(self, *a):
        pass

    def reply(self, code, obj, headers=()):
        b = json.dumps(obj).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(b)))
        for k, v in headers:
            self.send_header(k, v)
        self.end_headers()
        self.wfile.write(b)

    def record(self, body, extra=None):
        hs = {k: ("<masked>" if k.lower() in SECRET else v) for k, v in self.headers.items()}
        path = re.sub(r"([?&]key=)[^&]+", r"\1<masked>", self.path)
        log("requests", {"via": self.host_label, "host": self.headers.get("Host"), "method": self.command,
                         "path": path, "headers": hs, "body": body, **(extra or {})})

    def do_GET(self):
        self.record(None)
        if self.path.startswith("/v1beta/models"):
            return self.reply(200, {"models": [{"name": "models/mock-model", "displayName": "Mock",
                              "supportedGenerationMethods": ["generateContent"]}]})
        if self.path.startswith("/v1/models"):
            return self.reply(200, {"object": "list", "data": [{"id": "mock-model", "object": "model"}]})
        self.reply(404, {"error": {"code": 404, "message": "mock: no such path", "status": "NOT_FOUND"}})

    def do_POST(self):
        raw = b""
        if self.headers.get("Transfer-Encoding", "").lower() == "chunked":
            while (n := int(self.rfile.readline().split(b";")[0], 16)):
                raw += self.rfile.read(n); self.rfile.readline()
            self.rfile.readline()
        else:
            raw = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        try:
            body = json.loads(raw)
        except Exception:
            body = {"_raw_bytes": len(raw)}
        p = self.path.split("?")[0]
        proto = ("openai" if p.endswith("/chat/completions") else "anthropic" if p.endswith("/v1/messages")
                 else "gemini" if ":" in p and "enerateContent" in p else None)
        if p.endswith(":countTokens"):
            self.record(body)
            return self.reply(200, {"totalTokens": 42})
        if not proto or not isinstance(body, dict):
            self.record(body)
            return self.reply(404, {"error": {"code": 404, "message": "mock: no such path", "status": "NOT_FOUND"}})
        users, result, tools = parse(proto, body)
        marks = re.findall(r"mock:([a-z0-9]+)", users[-1] if users else "")
        for u in reversed(users):          # the CLI may append context after the prompt
            if marks:
                break
            marks = re.findall(r"mock:([a-z0-9]+)", u)
        sc = marks[-1] if marks else "none"
        if not tools and proto == "gemini":   # titles and other side requests
            sc = "side"
        HITS[proto, sc] += 1
        self.record(body, {"proto": proto, "scenario": sc, "tool_result": result, "n_user": len(users)})
        self.proto, self.model = proto, body.get("model") or p.split("/models/")[-1].split(":")[0]
        self.play(sc, users, result, tools)

    # ---- scenarios
    def play(self, sc, users, result, tools):
        err = {"429": 429, "500": 500, "503": 503}.get(sc)
        if sc == "429once" and HITS[self.proto, sc] == 1:
            err = 429
        if err:
            return self.error(err)
        if self.proto == "gemini" and "stream" not in self.path:
            return self.reply(200, {"candidates": [{"content": {"role": "model", "parts": [{"text": "Mock title"}]},
                              "finishReason": "STOP", "index": 0}], "usageMetadata": self.gusage()})
        self.start()
        try:
            if result is not None:
                self.text(["Tool result was: ", result[:300]])
                heard = re.findall(r"BOT-[A-Z0-9]+", json.dumps(users))
                if heard: self.text([" Heard: ", ", ".join(dict.fromkeys(heard))])
                return self.end_reply()
            call = tool_call(sc, tools, self.proto, next((u for u in reversed(users) if "mock:" in u), ""))
            if call:
                self.think(["I should use a tool."]); self.call(*call); return self.end_reply(tool=True)
            if sc in ("slow", "medium"):
                for i in range(120 if sc == "slow" else 16):
                    self.text([f"chunk {i} "]); time.sleep(0.25)
                return self.end_reply()
            if sc == "truncated":
                self.text(["This sentence is cut off in the mid"])
                self.connection.shutdown(socket.SHUT_RDWR); self.close_connection = True; return
            if sc == "malformed":
                self.text(["Before the bad line. "]); self.raw('data: {"candidates": [ {"oops\n\n')
                return self.end_reply()
            if sc == "recall":
                seen = [re.sub(r"\s+", " ", m) for u in users for m in re.findall(r"(?:secret word is \w+)", u)]
                self.text([f"Earlier you said: {seen}"]); return self.end_reply()
            self.think(["Thinking ", "about it."]); time.sleep(0.05)
            for w in ["Hello ", "from ", "the ", "mock ", "server."]:
                self.text([w]); time.sleep(0.05)
            self.end_reply()
        except (BrokenPipeError, ConnectionResetError) as e:
            log("requests", {"event": "client_disconnected", "scenario": sc, "error": type(e).__name__})
            self.close_connection = True

    def error(self, code):
        msg, st = ("Resource has been exhausted (mock).", "RESOURCE_EXHAUSTED") if code == 429 else ("Internal error (mock).", "INTERNAL")
        body = {"gemini": {"error": {"code": code, "message": msg, "status": st}},
                "openai": {"error": {"message": msg, "type": "rate_limit_error" if code == 429 else "server_error", "code": None}},
                "anthropic": {"type": "error", "error": {"type": "rate_limit_error" if code == 429 else "api_error", "message": msg}}}
        self.reply(code, body[self.proto], [("Retry-After", "1")] if code == 429 else [])

    # ---- per-protocol streaming
    def raw(self, s):
        b = s.encode()
        self.wfile.write(b"%x\r\n%s\r\n" % (len(b), b)); self.wfile.flush()

    def sse(self, obj, event=None):
        self.raw((f"event: {event}\n" if event else "") + "data: " + json.dumps(obj, ensure_ascii=False) + "\n\n")

    def gusage(self):
        return {"promptTokenCount": 100, "candidatesTokenCount": 20, "thoughtsTokenCount": 5, "totalTokenCount": 125}

    def start(self):
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Transfer-Encoding", "chunked")
        self.end_headers()
        self.block, self.idx = None, -1
        if self.proto == "anthropic":
            self.sse({"type": "message_start", "message": {"id": "msg_mock", "type": "message", "role": "assistant",
                      "model": self.model, "content": [], "stop_reason": None, "stop_sequence": None,
                      "usage": {"input_tokens": 100, "output_tokens": 1}}}, "message_start")

    def oai(self, delta, finish=None, **kw):
        self.sse({"id": "chatcmpl-mock", "object": "chat.completion.chunk", "created": 0, "model": self.model,
                  "choices": [{"index": 0, "delta": delta, "finish_reason": finish}], **kw})

    def gem(self, part=None, finish=None):
        c = {"index": 0}
        if part:
            c["content"] = {"role": "model", "parts": [part]}
        if finish:
            c["finishReason"] = finish
        self.sse({"candidates": [c], "usageMetadata": self.gusage(), "modelVersion": self.model, "responseId": "mock"})

    def ablock(self, kind, start):
        if self.block != kind:
            self.aend(); self.idx += 1; self.block = kind
            self.sse({"type": "content_block_start", "index": self.idx, "content_block": start}, "content_block_start")

    def aend(self):
        if self.block:
            self.sse({"type": "content_block_stop", "index": self.idx}, "content_block_stop"); self.block = None

    def adelta(self, d):
        self.sse({"type": "content_block_delta", "index": self.idx, "delta": d}, "content_block_delta")

    def think(self, parts):
        for t in parts:
            if self.proto == "openai":
                self.oai({"reasoning_content": t})
            elif self.proto == "gemini":
                self.gem({"text": t, "thought": True})
            else:
                self.ablock("thinking", {"type": "thinking", "thinking": ""}); self.adelta({"type": "thinking_delta", "thinking": t})

    def text(self, parts):
        for t in parts:
            if self.proto == "openai":
                self.oai({"content": t})
            elif self.proto == "gemini":
                self.gem({"text": t})
            else:
                self.ablock("text", {"type": "text", "text": ""}); self.adelta({"type": "text_delta", "text": t})

    def call(self, name, args):
        if self.proto == "openai":
            self.oai({"tool_calls": [{"index": 0, "id": "call_mock1", "type": "function", "function": {"name": name, "arguments": ""}}]})
            self.oai({"tool_calls": [{"index": 0, "function": {"arguments": json.dumps(args)}}]})
        elif self.proto == "gemini":
            self.gem({"functionCall": {"name": name, "args": args}, "thoughtSignature": "bW9jaw=="})
        else:
            self.aend(); self.idx += 1; self.block = "tool"
            self.sse({"type": "content_block_start", "index": self.idx, "content_block":
                      {"type": "tool_use", "id": "toolu_mock1", "name": name, "input": {}}}, "content_block_start")
            self.adelta({"type": "input_json_delta", "partial_json": json.dumps(args)})

    def end_reply(self, tool=False):
        if self.proto == "openai":
            self.oai({}, "tool_calls" if tool else "stop")
            self.sse({"id": "chatcmpl-mock", "object": "chat.completion.chunk", "created": 0, "model": self.model, "choices": [],
                      "usage": {"prompt_tokens": 100, "completion_tokens": 25, "total_tokens": 125}})
            self.raw("data: [DONE]\n\n")
        elif self.proto == "gemini":
            self.gem(None if tool else {"text": ""}, "STOP")
        else:
            self.aend()
            self.sse({"type": "message_delta", "delta": {"stop_reason": "tool_use" if tool else "end_turn", "stop_sequence": None},
                      "usage": {"output_tokens": 25}}, "message_delta")
            self.sse({"type": "message_stop"}, "message_stop")
        self.wfile.write(b"0\r\n\r\n"); self.wfile.flush()


class Quiet(ThreadingHTTPServer):
    daemon_threads = True

    def handle_error(self, request, addr):
        e = sys.exc_info()[1]
        log("egress", {"kind": "conn_error", "port": self.server_port, "error": f"{type(e).__name__}: {e}"[:200]})


def dns(ip):
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.bind(("0.0.0.0", 53))
    while True:
        q, a = s.recvfrom(4096)
        i, labels = 12, []
        while q[i]:
            labels.append(q[i + 1:i + 1 + q[i]].decode("ascii", "replace")); i += 1 + q[i]
        qtype = struct.unpack(">H", q[i + 1:i + 3])[0]
        log("egress", {"kind": "dns", "name": ".".join(labels), "qtype": {1: "A", 28: "AAAA"}.get(qtype, qtype)})
        ans = b"\xc0\x0c\x00\x01\x00\x01\x00\x00\x00\x05\x00\x04" + socket.inet_aton(ip) if qtype == 1 else b""
        s.sendto(q[:2] + b"\x81\x80\x00\x01" + struct.pack(">H", bool(ans)) + b"\0\0\0\0" + q[12:i + 5] + ans, a)


def sh(*a):
    subprocess.run(a, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def tls():
    ca, key = f"{CA_DIR}/ca.pem", "/tmp/ca.key"
    sh("openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2", "-subj", "/CN=mia throwaway test CA", "-keyout", key, "-out", ca)
    sh("openssl", "req", "-newkey", "rsa:2048", "-nodes", "-subj", "/CN=leaf", "-keyout", "/tmp/leaf.key", "-out", "/tmp/leaf.csr")
    cache = {}

    def ctx(name):
        if name not in cache:
            crt, ext = f"/tmp/{name}.pem", f"/tmp/{name}.ext"
            open(ext, "w").write(f"subjectAltName=DNS:{name}\n")
            sh("openssl", "x509", "-req", "-in", "/tmp/leaf.csr", "-CA", ca, "-CAkey", key, "-CAcreateserial", "-days", "2", "-extfile", ext, "-out", crt)
            c = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER); c.load_cert_chain(crt, "/tmp/leaf.key"); cache[name] = c
        return cache[name]

    def sni(sock, name, _):
        log("egress", {"kind": "tls", "sni": name})
        if name and re.fullmatch(r"[A-Za-z0-9.-]+", name):
            sock.context = ctx(name)

    base = ctx("localhost"); base.sni_callback = sni
    srv = Quiet(("0.0.0.0", 443), type("HTTPS", (H,), {"host_label": "https"}))
    srv.socket = base.wrap_socket(srv.socket, server_side=True, do_handshake_on_connect=False)
    srv.serve_forever()


if __name__ == "__main__":
    if os.environ.get("SINKHOLE"):
        threading.Thread(target=dns, args=(socket.gethostbyname(socket.gethostname()),), daemon=True).start()
        threading.Thread(target=tls, daemon=True).start()
    print("mock ready", flush=True)
    Quiet(("0.0.0.0", 8080), H).serve_forever()
