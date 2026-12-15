#!/usr/bin/env python3
"""Measure what bench-audit.py kept: per picture, from its .json (the screen's state) and its .png.

    python3 dist/qemu/bench-audit-measure.py AUDIT_DIR [--out measures.json]

For every DIR/<size>/<look>-<text>/<page>-<tab>.png with its .json it records
  * buttons: how many, the smallest height and width, those under 24 (pointer minimum of the SDK, MIN_POINTER) and under 44 (touch, MIN_TOUCH), those without a name;
  * cut: texts the screen says end with an ellipsis (cut: the full text is not on screen) and the mark "Too little room";
  * contrast: for each text line of the state a window under it is read from the picture, the background taken as the commonest colour and the text colour as the colour
    farthest from it; the WCAG ratio is the lowest of the lines. The window is a guess (the state has no size of a text), so this is a measurement of the picture, not of the
    theme: lines where the window met two backgrounds can read low; the worst five are listed with their text so a person can look.
Pillow is needed. Standard library otherwise.
"""
import json, os, re, sys
from collections import Counter

MIN_POINTER, MIN_TOUCH = 24, 44


def lum(c):
    def f(v):
        v /= 255.0
        return v / 12.92 if v <= 0.03928 else ((v + 0.055) / 1.055) ** 2.4
    return 0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])


def ratio(a, b):
    la, lb = lum(a), lum(b)
    hi, lo = max(la, lb), min(la, lb)
    return (hi + 0.05) / (lo + 0.05)


def contrast_of(im, lines, scale):
    from PIL import Image  # noqa: F401
    W, H = im.size
    px = im.convert("RGB")
    worst = []
    for x, y, t in lines:
        if len(t.strip()) < 3 or y < 50:
            continue
        w = min(int(len(t) * 7.2 * scale), W - x - 1)
        h = int(14 * scale)
        if w < 12 or y + h > H:
            continue
        crop = px.crop((x, y, x + w, y + h))
        cols = list(crop.get_flattened_data()) if hasattr(crop, "get_flattened_data") else list(crop.getdata())
        bg = Counter(cols).most_common(1)[0][0]
        fg = max(cols, key=lambda c: ratio(c, bg))
        r = ratio(fg, bg)
        worst.append((round(r, 2), t[:60], x, y))
    worst.sort()
    return worst


def main():
    if len(sys.argv) < 2:
        print(__doc__); return 2
    root = sys.argv[1]
    outp = sys.argv[sys.argv.index("--out") + 1] if "--out" in sys.argv else os.path.join(root, "measures.json")
    from PIL import Image
    res = {}
    for dp, _d, fs in os.walk(root):
        for f in sorted(fs):
            if not f.endswith(".json") or f in ("summary.json", "measures.json", "results.json"):
                continue
            j = os.path.join(dp, f)
            png = j[:-5] + ".png"
            if not os.path.exists(png):
                continue
            try:
                st = json.load(open(j))
            except Exception:  # noqa: BLE001
                continue
            if "buttons" not in st:
                continue
            rel = os.path.relpath(j[:-5], root)
            # the sample is the part under the Try it / Steps / Log tabs and above the event strip; to its left (wide panes) is the bench's list. Only the sample is judged.
            tabs = [b for b in st["buttons"] if b[0] == "Try it"]
            top = (tabs[0][2] + tabs[0][4] + 4) if tabs else 120
            strip = [b for b in st["buttons"] if b[0] == "Event log strip"]
            bottom = strip[0][2] if strip else st["screen"][1] - 4
            left = 0 if st["screen"][0] <= 700 else (tabs[0][1] - 4 if tabs else 340)
            inside = lambda x, y: x >= left and top <= y <= bottom
            btn = [b for b in st["buttons"] if b[3] > 0 and b[4] > 0 and inside(b[1], b[2]) and b[0] not in ("Behind the dialog",)]
            small = [b[0] for b in btn if b[4] < MIN_POINTER or b[3] < MIN_POINTER]
            under44 = [b[0] for b in btn if b[4] < MIN_TOUCH or b[3] < MIN_TOUCH]
            noname = [b for b in btn if not b[0].strip()]
            texts = [t for _x, _y, t in st["lines"]]
            cut = [t for t in texts if t.endswith("…") or t.endswith("...")]
            scale = 3.0 if "-3x" in rel.split(os.sep)[1] else 1.0
            im = Image.open(png)
            c = contrast_of(im, [l for l in st["lines"] if inside(l[0], l[1])], scale)
            res[rel] = {"screen": st["screen"], "buttons": len(btn), "min_h": min([b[4] for b in btn], default=0), "min_w": min([b[3] for b in btn], default=0),
                        "under_pointer_min": small[:8], "under_touch_min": len(under44), "unnamed": len(noname), "cut": cut[:6], "cut_n": len(cut),
                        "too_little_room": any("Too little room" in t for t in texts), "min_contrast": c[0][0] if c else None, "worst_contrast": c[:5],
                        "text_lines": len(texts)}
    json.dump(res, open(outp, "w"), indent=1)
    print("%d pictures measured -> %s" % (len(res), outp))
    return 0


if __name__ == "__main__":
    sys.exit(main())
