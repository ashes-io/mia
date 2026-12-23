#!/usr/bin/env python3
"""Shorten recorded transcripts for the repository: long strings and long lists keep their start and say how much was cut."""
import json, sys


def cut(v, n=240):
    if isinstance(v, str):
        return v if len(v) <= n else f"{v[:n]}…[+{len(v) - n} chars]"
    if isinstance(v, list):
        out = [cut(x, n) for x in v[:8]]
        return out + [f"…[+{len(v) - 8} items]"] if len(v) > 8 else out
    if isinstance(v, dict):
        return {k: cut(x, 80 if k == "sections" else n) for k, x in v.items()}
    return v


for src, dst in zip(sys.argv[1::2], sys.argv[2::2]):
    with open(src) as f, open(dst, "w") as g:
        run = 0
        for line in f:
            m = json.loads(line); s = json.dumps(m["msg"], ensure_ascii=False) if "msg" in m else ""
            run = run + 1 if '"delta": "chunk ' in s or '"text": "chunk ' in s else 0
            if run == 9:
                g.write(json.dumps({"dir": "#", "msg": "…similar chunk lines cut here"}, ensure_ascii=False) + "\n")
            if run <= 8:
                g.write(json.dumps(cut(m), ensure_ascii=False) + "\n")
