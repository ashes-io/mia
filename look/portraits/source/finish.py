"""Cuts the drawings out of their ground and sets them on the ground of the character, in the three roles.

crops.tsv, where the whole panel is not right: name, centre x, top and side of the portrait in parts of the panel.
"""
import csv, os, sys
import numpy as np, onnxruntime as rt
from PIL import Image, ImageDraw, ImageFilter

SIDE = {"portrait": 288, "small": 128, "bust": 288}
cutter = rt.InferenceSession("model/isnetis.onnx", providers=["CPUExecutionProvider"])
tones = {(r[0], r[1]): r for r in csv.reader(open("tones.tsv"), delimiter="\t") if r[0] != "set"}

def cut(img):
    x = np.asarray(img.resize((1024, 1024), Image.LANCZOS), np.float32).transpose(2, 0, 1)[None] / 255
    a = cutter.run(None, {"img": x})[0][0, 0].clip(0, 1)
    a = ((a - .06) / .88).clip(0, 1)
    return Image.fromarray((a * 255).astype(np.uint8)).resize(img.size, Image.LANCZOS)

def ground(c, dots, n):
    """The character's own ground: light from the upper left, printed dots fading towards the lower left."""
    c, dots = (np.array([int(h[i:i + 2], 16) for i in (1, 3, 5)], np.float32) for h in (c, dots))
    y, x = np.mgrid[0:n, 0:n] / n
    light = (1 - np.hypot(x - .2, y - .1) / 1.1).clip(0, 1)[..., None] * .55
    img = Image.fromarray((c * (1 - light) + 255 * light).astype(np.uint8)).resize((4 * n, 4 * n))
    d, step = ImageDraw.Draw(img), 4 * n / 17
    for i in range(18):
        for j in range(18):
            px, py = (i + .5 * (j % 2)) * step, j * step * .866
            r = step * .34 * max(0, min(1, (px - py) / (4 * n) * 1.5 - .1))
            if r > 1: d.ellipse((px - r, py - r, px + r, py + r), fill=tuple(int(v) for v in dots * .75 + 255 * .25 * (c / 255)))
    return img.resize((n, n), Image.LANCZOS)

def save(img, path):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    img.save(path, "WEBP", quality=90, alpha_quality=95, method=6)

want = sys.argv[1:]
crops = {r[0]: [float(v) for v in r[1:]] for r in csv.reader(open("crops.tsv"), delimiter="\t")} if os.path.exists("crops.tsv") else {}
for (kind, name), t in tones.items():
    src = f"out/{kind}-{name}.png"
    if want and name not in want or not os.path.exists(src): continue
    img = Image.open(src).convert("RGB").resize((1152, 1152), Image.LANCZOS)
    m = cut(img).filter(ImageFilter.MinFilter(5)).filter(ImageFilter.GaussianBlur(1)); al = np.asarray(m, np.float32)[..., None] / 255
    px = np.asarray(img, np.float32); bg = np.median(np.r_[px[8:200, 8:60].reshape(-1, 3), px[8:200, -60:-8].reshape(-1, 3)], 0)
    fig = Image.fromarray(((px - (1 - al) * bg) / al.clip(.15)).clip(0, 255).astype(np.uint8)); fig.putalpha(m)  # the drawn ground taken out of the colours at the edge
    a = np.asarray(fig.getchannel("A")) > 128; top = int(a.any(1).argmax()) / 1152
    y = min(max(top - .06, 0), .18); cx, y, side = crops.get(name, (.5, y, 1 - y))  # everybody's head begins at the same height
    def crop(x, y, s, n): return fig.crop([round(v * 1152) for v in (x - s / 2, y, x + s / 2, y + s)]).resize((n, n), Image.LANCZOS)
    for role, box in (("portrait", (cx, y, side)), ("small", (cx, y + side * .04, side * .78))):
        n = SIDE[role]; g = ground(t[2], t[3], n) if role == "portrait" else ground(t[2], t[2], n)
        f = crop(*box, n); g.paste(f, (0, 0), f); save(g, f"done/{kind}/{role}/{name}.webp")
    save(crop(cx, y, side, SIDE["bust"]), f"done/{kind}/bust/{name}.webp")
    print(kind, name, f"top {top:.3f}", [round(os.path.getsize(f"done/{kind}/{r}/{name}.webp") / 1024) for r in SIDE], "KB", flush=True)
