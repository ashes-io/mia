"""Spawn a CLI on plain pipes and record both directions as JSONL."""
import json, os, queue, subprocess, threading, time


class Wire:
    def __init__(self, name, argv, cwd="/workspace", env=None, out="/out"):
        self.t0, self.f, self.q, self.name = time.time(), open(f"{out}/{name}.jsonl", "w"), queue.Queue(), name
        self.err = []
        self.note({"spawn": argv, "cwd": cwd, "env": {k: v for k, v in (env or {}).items()}})
        self.p = subprocess.Popen(argv, cwd=cwd, env={**os.environ, **(env or {})}, stdin=subprocess.PIPE,
                                  stdout=subprocess.PIPE, stderr=subprocess.PIPE, start_new_session=True)
        for fn in (self._out, self._err):
            threading.Thread(target=fn, daemon=True).start()

    def note(self, m, d="#"):
        self.f.write(json.dumps({"ms": int((time.time() - self.t0) * 1000), "dir": d, "msg": m}, ensure_ascii=False) + "\n"); self.f.flush()

    def _out(self):
        for line in self.p.stdout:
            try:
                m = json.loads(line)
            except ValueError:
                m = {"_non_json": line.decode("utf-8", "replace")[:2000]}
            self.note(m, "<"); self.q.put(m)
        self.q.put(None)

    def _err(self):
        for line in self.p.stderr:
            self.err.append(line); self.note(line.decode("utf-8", "replace").rstrip()[:2000], "!")

    def send(self, m):
        self.note(m, ">")
        self.p.stdin.write(json.dumps(m, ensure_ascii=False).encode() + b"\n"); self.p.stdin.flush()

    def wait(self, pred, timeout=60, on=None):
        """Read until pred(msg); `on` sees every message (used to answer requests)."""
        end = time.time() + timeout
        while True:
            try:
                m = self.q.get(timeout=max(0.01, end - time.time()))
            except queue.Empty:
                self.note(f"TIMEOUT after {timeout}s"); return None
            if m is None:
                self.note("stdout closed"); return None
            if on:
                on(m)
            if pred(m):
                return m

    def close(self, timeout=20):
        try:
            self.p.stdin.close()
        except OSError:
            pass
        try:
            rc = self.p.wait(timeout)
        except subprocess.TimeoutExpired:
            self.note("still running after stdin closed; killing"); os.killpg(self.p.pid, 9); rc = self.p.wait()
        time.sleep(0.2)
        self.note({"exit": rc}); self.f.close()
        return rc
