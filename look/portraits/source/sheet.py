"""sheet.py <people|animals> <1|2>: writes the request for one sheet of twelve characters, four across and three down."""
import csv, sys
kind, part = sys.argv[1], int(sys.argv[2])
cast = [r for r in csv.reader(open("cast.tsv"), delimiter="\t") if r[0] == kind][12 * (part - 1):12 * part]
tone = {(r[0], r[1]): r[2] for r in csv.reader(open("tones.tsv"), delimiter="\t")}
who = [("1girl, old woman, elderly", "elderly woman"), ("1boy, old man, elderly", "elderly man"), ("1boy, muscular man, middle-aged", "muscular middle-aged man"),
       ("1girl, adult", "adult woman"), ("1boy, young man", "young man"), ("1boy, adult man", "adult man")]
def say(t):
    for a, b in who: t = t.replace(a, b)
    return t
panels = "\n".join(f"{i // 4 + 1}.{i % 4 + 1} (flat background {tone[kind, n]}): {say(t)}" for i, (_, n, _, t) in enumerate(cast))
subject = {"people": "twelve different original people. Every face is clearly its own: other age, face shape, eye shape, expression and slight turn of the head",
           "animals": "twelve different original animal characters, real animals (no human bodies, no human faces) with big expressive anime eyes, finely drawn fur, feathers or skin, and the accessory named"}[kind]
print(f"""Call your image generation tool exactly once, with the prompt between the lines passed on word for word, aspect ratio 4:3 and the highest resolution it offers. Do not generate a second image, do not edit the result, do not run any command. Then answer only with the absolute path of the image file.
---
A character sheet: a seamless grid of 12 equal square panels, exactly 4 columns and 3 rows, filling the whole picture edge to edge. No gaps, borders, frames, text, letters, numbers, logos or watermarks. Each panel is one completely flat, plain colour behind one character.
It shows {subject}. None of them resembles an existing character or a real person.
Style, the same in all panels: finished key visual of a top-tier modern Japanese anime film. Fine tapered line art in coloured lines, clean cel shading with soft gradients, luminous layered irises with crisp reflections, hair and fur in separate finely drawn strands with a ring of light, delicate rim light, rich but clean colours, careful details in cloth and accessories. Not chibi, not flat vector art, not 3D.
Framing, the same in all panels: head and shoulders, looking at the viewer, the head of the same size everywhere and about 55 percent of the panel's height, centred. Hair, hats, ears and accessories lie wholly inside the panel with some room above and at both sides; only the shoulders or chest run out at the bottom. Where a hat, hair, ears or horns are tall, that figure sits lower or is drawn a little smaller, so that the plain background is visible above its highest point. Nothing reaches into a neighbouring panel.
Panels as row.column:
{panels}
---""")
