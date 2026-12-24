"""Completes what a sheet cut off at the top of a panel: the figure moves down, and each piece cut open is closed with a dome or a tip."""
from PIL import Image, ImageDraw
import numpy as np
K = 8
def bez(a, b, c, e, n=60): return [tuple(K * ((1-t)**3*a[i] + 3*(1-t)**2*t*b[i] + 3*(1-t)*t*t*c[i] + t**3*e[i]) for i in (0, 1)) for t in np.linspace(0, 1, n)]
def close(sheet, box, name, d, tip):
    p = Image.open(f"{sheet}.webp").convert("RGB").crop(box); w, h = p.size; px = np.asarray(p).astype(int)
    bg = np.median(px[2:40, 2:20].reshape(-1, 3), 0); on = np.abs(px[1] - bg).sum(1) > 60
    x = np.flatnonzero(np.diff(np.r_[0, on.astype(int), 0])); runs = [(l, r - 1) for l, r in zip(x[::2], x[1::2]) if r - l > 3]
    q = Image.new("RGB", (w, h), tuple(int(v) for v in bg)); q.paste(p, (0, d)); big = q.resize((w * K, h * K), Image.LANCZOS)
    up = q.copy(); up.paste(p.crop((0, 3, w, 4)).resize((w, d + 3)), (0, 0)); up = up.resize(big.size, Image.LANCZOS)  # the colours at the cut, carried on upwards
    for l, r in runs:
        m, s, y = (l + r) / 2, r - l, d + 2
        if tip: a = (m + (m - w / 2) * .06, y - min(d, s * .95)); path = bez((l + .5, y), (l + .2 * s, y - .35 * s), a, a) + bez(a, a, (r - .1 * s, y - .3 * s), (r - .5, y))
        else: a = (m, y - d * .72); path = bez((l + .5, y), (l + .12 * s, a[1] + 3), (l + .28 * s, a[1]), a) + bez(a, (r - .28 * s, a[1]), (r - .12 * s, a[1] + 3), (r - .5, y))
        mask = Image.new("L", big.size); ImageDraw.Draw(mask).polygon(path + [(K * (r - 1), K * (y + 1)), (K * (l + 1), K * (y + 1))], fill=255)
        big.paste(up, (0, 0), mask); ImageDraw.Draw(big).line(path, fill=tuple(int(v) for v in np.minimum(px[1, l + 1], px[1, r - 1]) * .8), width=round(1.5 * K), joint="curve")
    big.resize((w, h), Image.LANCZOS).save(f"out/people-{name}.png"); print(name, "closed", runs)
close("people-1", (866, 578, 1149, 860), "chef", 17, False)
close("people-2", (578, 3, 861, 285), "witch", 14, False)
close("people-2", (578, 580, 861, 861), "mohawk", 13, True)
