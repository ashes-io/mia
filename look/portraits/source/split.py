"""split.py <sheet> <people|animals> <1|2>: cuts a sheet into its twelve panels, at the edges found nearest to an even grid."""
import csv, os, sys
import numpy as np
from PIL import Image
sheet, kind, part = Image.open(sys.argv[1]).convert("RGB"), sys.argv[2], int(sys.argv[3])
names = [r[1] for r in csv.reader(open("cast.tsv"), delimiter="\t") if r[0] == kind][12 * (part - 1):12 * part]
px = np.asarray(sheet, np.float32)
def edges(a, n):
    """The n - 1 inner edges along the first axis: where most of the line changes colour, within a tenth of a panel of the even grid."""
    step = np.abs(a[2:] - a[:-2]).sum(-1); share = (step > 24).mean(1); size, out = len(a) / n, [0]
    for i in range(1, n):
        lo = int(size * (i - .1)); w = share[lo:int(size * (i + .1))]; out.append(lo + int(w.argmax()) + 1)
        print(f"edge {i}: {out[-1]} of even {size * i:.0f}, seen on {w.max():.0%} of the line")
    return out + [len(a)]
ys, xs = edges(px, 3), edges(px.transpose(1, 0, 2), 4)
os.makedirs("out", exist_ok=True)
for i, n in enumerate(names):
    r, c = divmod(i, 4); m = 3
    p = sheet.crop((xs[c] + m, ys[r] + m, xs[c + 1] - m, ys[r + 1] - m)); p.save(f"out/{kind}-{n}.png"); print(n, p.size, end="  ")
print()
