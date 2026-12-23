"""A small terminal: runs a CLI on a real PTY, answers its queries, renders its screen and records its escape sequences.

Transcript lines: `>` typed bytes, `<` an escape sequence worth following, `hook` / `ext` a report from a hook or the
Pi extension, `#` a note. Rendered screens go to <name>.screens.txt."""
import base64, fcntl, json, os, pty, re, signal, socket, struct, termios, threading, time
import pyte

OUT = os.environ.get("OUT", "/out")
TOKEN = re.compile(rb"\x1b\](?P<osc>[^\x07\x1b]*)(?:\x07|\x1b\\)|\x1b[P_^X](?P<dcs>.*?)\x1b\\|\x1b\[(?P<csi>[0-?]*[ -/]*[@-~])"
                   rb"|\x1b(?P<esc>[ -/]*[0-OQ-WYZ\\`-~=>])|(?P<bel>\x07)|(?P<text>[^\x1b\x07]+)", re.S)
QUIET_OSC = {"8", "10", "11", "4", "133", "104", "110", "111", "12", "112", "22"}


def decode(body):
    """OSC 7501 and 7577 bodies with their base64 fields made readable."""
    def b64(m):
        try:
            return m[1] + "=" + ",".join(base64.b64decode(p).decode() for p in m[2].split(","))
        except Exception:
            return m[0]
    if body.startswith("7501;"):
        return re.sub(r"\b(msg|title)=([A-Za-z0-9+/=]+)", b64, body)
    if body.startswith("7577;"):
        body = re.sub(r"\b(argv|cwd)=([A-Za-z0-9+/=,]+)", b64, body)
        return re.sub(r"mac=\w+", "mac=…", body)
    return body


class Term:
    def __init__(self, name, cmd, env=None, cwd="/workspace", cols=100, rows=32, status=True, kitty=True):
        self.name, self.cols, self.rows, self.status, self.kitty = name, cols, rows, status, kitty
        self.t0, self.cv, self.buf, self.events, self.flags = time.time(), threading.Condition(), b"", [], [0]
        self.main, self.alt = pyte.Screen(cols, rows), pyte.Screen(cols, rows)
        self.streams = {id(s): pyte.ByteStream(s) for s in (self.main, self.alt)}
        self.screen, self.raw, self.exit, self.last_out = self.main, 0, None, time.time()
        os.makedirs(OUT, exist_ok=True)
        self.log = open(f"{OUT}/{name}.jsonl", "w"); self.shots = open(f"{OUT}/{name}.screens.txt", "w")
        self.note({"argv": cmd, "env": env or {}})
        self.pid, self.fd = pty.fork()
        if self.pid == 0:
            os.chdir(cwd)
            e = {k: v for k, v in os.environ.items()}
            e.update({"TERM": "xterm-256color", "COLORTERM": "truecolor", **(env or {})})
            os.execvpe(cmd[0], cmd, e)
        fcntl.ioctl(self.fd, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, rows * 20, cols * 10))
        threading.Thread(target=self.read, daemon=True).start()

    # ---- recording
    def ms(self, t=None):
        return int(((t or time.time()) - self.t0) * 1000)

    def rec(self, d, msg, t=None):
        with self.cv:
            if self.log.closed: return
            e = {"ms": self.ms(t), "dir": d, "msg": msg}
            self.events.append(e); self.log.write(json.dumps(e, ensure_ascii=False) + "\n"); self.log.flush(); self.cv.notify_all()

    def note(self, msg):
        self.rec("#", msg)

    # ---- output side
    def read(self):
        while True:
            try:
                d = os.read(self.fd, 65536)
            except OSError:
                d = b""
            if not d:
                break
            self.raw += len(d); self.last_out = time.time()
            self.buf += d; pos = 0
            while pos < len(self.buf):
                m = TOKEN.match(self.buf, pos)
                if not m:
                    if self.buf[pos:pos + 1] == b"\x1b" and len(self.buf) - pos < 100000:
                        break                       # incomplete sequence, wait for the rest
                    pos += 1; continue
                self.token(m); pos = m.end()
            self.buf = self.buf[pos:]
            with self.cv:
                self.cv.notify_all()
        _, st = os.waitpid(self.pid, 0)
        self.exit = -os.WTERMSIG(st) if os.WIFSIGNALED(st) else os.WEXITSTATUS(st)
        self.rec("#", {"exit": self.exit})

    def token(self, m):
        k = m.lastgroup; v = (m[k] or b"").decode("utf-8", "replace") if k else ""
        if k == "osc":
            n = v.split(";", 1)[0]
            if v == "7501;?":
                self.rec("<", "OSC 7501;? (status query)")
                if self.status: self.reply(b"\x1b]7501;?\x1b\\")
            elif v.endswith("?") and n in ("10", "11", "4", "12"):
                self.reply(f"\x1b]{v[:-1]}rgb:{'d4d4' if n == '10' else '1e1e'}/{'d4d4' if n == '10' else '1e1e'}/{'d4d4' if n == '10' else '1e1e'}\x1b\\".encode())
            elif n not in QUIET_OSC:
                self.rec("<", "OSC " + decode(v))
        elif k == "bel":
            self.rec("<", "BEL")
        elif k == "csi":
            self.csi(v)
        elif k in ("text", "esc"):
            self.feed(m[0])

    def csi(self, v):
        r = None
        if v in ("c", "0c"): r = "\x1b[?62;22c"
        elif v in (">c", ">0c"): r = "\x1b[>0;10;1c"
        elif v in (">q", ">0q"): r = "\x1bP>|mia-spike 0\x1b\\"
        elif v == "5n": r = "\x1b[0n"
        elif v in ("6n", "?6n"): r = f"\x1b[{self.screen.cursor.y + 1};{self.screen.cursor.x + 1}R"
        elif v == "?u": r = f"\x1b[?{self.flags[-1]}u" if self.kitty else None
        elif v.endswith("$p"): r = f"\x1b[{v[:-2]};{2 if '2026' in v else 0}$y"
        elif v == "14t": r = f"\x1b[4;{self.rows * 20};{self.cols * 10}t"
        elif v == "16t": r = "\x1b[6;20;10t"
        elif v == "18t": r = f"\x1b[8;{self.rows};{self.cols}t"
        elif re.fullmatch(r">\d+u", v): self.flags.append(int(v[1:-1])); self.rec("<", f"kitty keyboard flags {v[1:-1]}")
        elif re.fullmatch(r"<\d*u", v): self.flags = self.flags[:-1] or [0]
        elif re.fullmatch(r"=\d+(;\d)?u", v): self.flags[-1] = int(re.findall(r"\d+", v)[0]); self.rec("<", f"kitty keyboard flags {self.flags[-1]}")
        elif v in ("?1049h", "?1049l", "?47h", "?47l"):
            self.screen = self.alt if v.endswith("h") else self.main; self.rec("<", f"CSI {v} (alternate screen {'on' if v.endswith('h') else 'off'})")
            if v.endswith("h"): self.alt.reset()
        elif v in ("?2004h", "?2004l"): self.rec("<", f"CSI {v} (bracketed paste {'on' if v.endswith('h') else 'off'})")
        elif v[:1] in "<=>" or v.endswith("m"): pass
        else: self.feed(b"\x1b[" + v.encode())
        if r: self.reply(r.encode())

    def feed(self, b):
        with self.cv:
            try: self.streams[id(self.screen)].feed(b)
            except Exception as e: self.events.append({"ms": self.ms(), "dir": "!", "msg": f"render: {type(e).__name__}"})

    # ---- input side
    def reply(self, b):
        try: os.write(self.fd, b)
        except OSError: pass

    def type(self, b, label=None):
        b = b.encode() if isinstance(b, str) else b
        self.rec(">", label or b.decode("utf-8", "replace")); self.reply(b)

    def key(self, name):
        kitty = self.flags[-1] & 1
        self.type({"enter": b"\r", "esc": b"\x1b[27u" if kitty else b"\x1b", "ctrl-c": b"\x1b[99;5u" if kitty else b"\x03",
                   "ctrl-d": b"\x1b[100;5u" if kitty else b"\x04", "up": b"\x1b[A", "down": b"\x1b[B", "tab": b"\t",
                   "alt-enter": b"\x1b[13;3u" if kitty else b"\x1b\r", "shift-tab": b"\x1b[Z", "ctrl-u": b"\x1b[117;5u" if kitty else b"\x15"}[name], f"<{name}>")

    def paste(self, text):
        self.type(b"\x1b[200~" + text.encode() + b"\x1b[201~", f"<paste>{text}</paste>")

    def submit(self, text, gap=0.15):
        self.paste(text); time.sleep(gap); self.key("enter")

    # ---- waiting
    def text(self):
        with self.cv:
            return "\n".join(l.rstrip() for l in self.screen.display).strip("\n")

    def wait(self, pred, timeout=30, what=""):
        end = time.time() + timeout
        with self.cv:
            while True:
                r = pred()
                if r: return r
                left = end - time.time()
                if left <= 0:
                    break
                self.cv.wait(min(left, 0.25))
        self.note(f"TIMEOUT after {timeout}s waiting for {what or pred}"); return None

    def see(self, rx, timeout=30):
        return self.wait(lambda: re.search(rx, self.text(), re.S), timeout, f"screen /{rx}/")

    def mark(self):
        return len(self.events)

    def event(self, rx, timeout=30, since=0, d=None):
        def f():
            for e in self.events[since:]:
                s = e["msg"] if isinstance(e["msg"], str) else json.dumps(e["msg"], ensure_ascii=False)
                if (d is None or e["dir"] == d) and e["dir"] not in "#>" and re.search(rx, s): return e
        return self.wait(f, timeout, f"event /{rx}/")

    def quiet(self, secs=1.0, timeout=3):
        end = time.time() + timeout        # spinners never go quiet
        while time.time() < end and time.time() - self.last_out < secs: time.sleep(0.05)

    def shot(self, label):
        self.shots.write(f"===== {self.ms()} ms: {label}\n{self.text()}\n\n"); self.shots.flush(); self.note(f"screen: {label}")

    def alive(self):
        return self.exit is None

    def gone(self, timeout=10):
        return self.wait(lambda: self.exit is not None, timeout, "exit")

    def kill(self, sig=signal.SIGTERM):
        self.note(f"kill {signal.Signals(sig).name}")
        try: os.kill(self.pid, sig)
        except ProcessLookupError: pass

    def close(self):
        if self.alive():
            self.kill(signal.SIGKILL); self.gone(5)
        self.log.close(); self.shots.close()


class Sock:
    """The mia end of the socket the Pi extension reports to."""
    def __init__(self, path, term=None):
        self.term, self.conn, self.early = term, None, []
        if os.path.exists(path): os.unlink(path)
        s = socket.socket(socket.AF_UNIX); s.bind(path); s.listen(4)
        def serve():
            while True:
                c, _ = s.accept(); self.conn = c
                threading.Thread(target=self.pump, args=(c,), daemon=True).start()
        threading.Thread(target=serve, daemon=True).start()

    def pump(self, c):
        for line in c.makefile():
            m = json.loads(line)
            while self.term is None: time.sleep(0.01)
            self.term.rec("ext", m)

    def send(self, m):
        self.term.rec(">", {"socket": m}); self.conn.sendall((json.dumps(m) + "\n").encode())


def tail(term, path):
    """Copies hook reports from a file into the transcript as they arrive."""
    def run():
        pos = 0
        while not term.log.closed:
            if os.path.exists(path):
                if os.path.getsize(path) < pos: pos = 0
                with open(path) as f:
                    f.seek(pos)
                    while (line := f.readline()).endswith("\n"):
                        pos = f.tell(); m = json.loads(line); term.rec("hook", m["msg"], m["t"])
            time.sleep(0.05)
    threading.Thread(target=run, daemon=True).start()
