#!/usr/bin/env python3
"""Draw the pictures of the Look backgrounds (docs/legal/BACKGROUNDS.md).

A development tool, never shipped and never run by the image build. It is our own generative-art code: no AI model, no third-party image,
no download. Every picture is computed from integer-seeded noise (value noise, domain warping, layered ridgelines, silk-fold shading,
bokeh discs, line art, paper fibres, grain), so the same code and the same Look palettes give the same pixels. The eight files
`dist/brand/backgrounds/<look key>.jpg` are committed.

Needs python3 with numpy (BSD) and Pillow (HPND); both are development tools here, not part of any image:

    python3 -m venv --system-site-packages ~/iyakki-work/venv-art      # or pip install numpy pillow into it
    ~/iyakki-work/venv-art/bin/python dist/brand/make-look-backgrounds.py all
    ~/iyakki-work/venv-art/bin/python dist/brand/make-look-backgrounds.py make calm      # one Look
    ~/iyakki-work/venv-art/bin/python dist/brand/make-look-backgrounds.py sheet          # contact sheet only

  make KEY...   draw the Looks (3840 x 2400 master), write dist/brand/backgrounds/KEY.jpg (2560 x 1600, baseline JPEG) and, in the work
                folder, KEY-3840.jpg and KEY.png (a 1280 x 800 preview)
  all           make every Look, then the contact sheet
  sheet         WORKDIR/contact-sheet.png of the previews
  palette KEY   print the palette read from the Look file

WORKDIR is $BG_WORKDIR or ~/iyakki-work/backgrounds/art.

Colours come from the Look: the generator reads `crates/iyakki-uikit/skins/KEY.look` (and the base theme in `theme.rs`, `ui.rs`, `fx.rs` for
what the file does not set), so a palette change regenerates the art in the new colours. Each picture is drawn inside the luminance range in which
the Look's text, muted, dim and accent colours keep their contrast (`tone()`, the same rule as `iyakki_uikit::lookbg::render_from_master`);
the final fit only soft-clips, so the shell has next to nothing left to clamp. No picture holds a letter, a logo or a person.
"""
import math
import os
import re
import sys

import numpy as np
from PIL import Image, ImageDraw

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
SKINS = os.path.join(ROOT, "crates", "iyakki-uikit", "skins")
SRC = os.path.join(ROOT, "crates", "iyakki-uikit", "src")
OUT = os.path.join(HERE, "backgrounds")
WORK = os.environ.get("BG_WORKDIR") or os.path.expanduser("~/iyakki-work/backgrounds/art")
KEYS = ["material-light", "material-dark", "material-green", "material-gold", "blueprint", "calm", "glass-night", "paper"]
W, H = 3840, 2400          # the master
FW, FH = 1920, 1200        # smooth fields are computed at half size and enlarged
FINAL = (2560, 1600)
JPEG_Q = 88

# ------------------------------------------------------------------------------------------------------------------ palette


def _consts(fname):
    txt = open(os.path.join(SRC, fname), encoding="utf-8").read()
    return {m.group(1): (int(m.group(2)), int(m.group(3)), int(m.group(4))) for m in re.finditer(r"pub const (\w+): \[u8; 4\] = rgb\((\d+), (\d+), (\d+)\)", txt)}


def _hex(s):
    s = s.strip().lstrip("#")
    return (int(s[0:2], 16), int(s[2:4], 16), int(s[4:6], 16))


def base_theme(which):
    """The colours of the DARK or LIGHT theme of theme.rs, resolved through ui.rs and fx.rs."""
    ui, fx = _consts("ui.rs"), _consts("fx.rs")
    txt = open(os.path.join(SRC, "theme.rs"), encoding="utf-8").read()
    block = re.search(r"pub const %s: Theme = Theme \{(.*?)\n\};" % which, txt, re.S).group(1)
    out = {}
    for m in re.finditer(r"^\s*(\w+): (.+),$", block, re.M):
        name, expr = m.group(1), m.group(2).strip()
        r = re.match(r"rgb\((\d+), (\d+), (\d+)\)", expr)
        if r:
            out[name] = tuple(int(r.group(i)) for i in (1, 2, 3))
        elif expr.startswith("ui::"):
            out[name] = ui[expr[4:]]
        elif expr.startswith("crate::fx::"):
            out[name] = fx[expr[11:]]
    return out


def palette(key):
    """The Look's colours as floats 0..1 (name -> array of 3), and what kind of ground it is."""
    path = os.path.join(SKINS, key + ".look")
    sect, kv = "", {}
    for line in open(path, encoding="utf-8"):
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        if line.startswith("["):
            sect = line.strip("[]")
        elif "=" in line and sect == "colours":
            k, v = [x.strip() for x in line.split("=", 1)]
            kv[k] = v
    base = kv.get("base", "dark")
    cols = base_theme("DARK" if base == "dark" else "LIGHT")
    for k, v in kv.items():
        if k != "base" and v.startswith("#"):
            cols[k] = _hex(v)
    return {k: np.array(v, np.float32) / 255.0 for k, v in cols.items()}, base


def mix(a, b, t):
    return a + (b - a) * t


def lift(c, t):
    """Towards white."""
    return mix(c, np.ones(3, np.float32), t)


def hue_shift(c, deg):
    """The same colour with its hue turned (HSV), to get neighbours of a palette colour."""
    import colorsys
    h, s, v = colorsys.rgb_to_hsv(*[float(x) for x in c])
    return np.array(colorsys.hsv_to_rgb((h + deg / 360.0) % 1.0, s, v), np.float32)


# --------------------------------------------------------------------------------------------------------------------- noise


def up(a, w, h):
    return np.asarray(Image.fromarray(np.ascontiguousarray(a, np.float32), "F").resize((w, h), Image.BICUBIC))


def vnoise(rng, w, h, cells):
    """Smooth value noise, about `cells` features across."""
    cx = max(2, int(cells))
    cy = max(2, int(round(cells * h / w)))
    return up(rng.random((cy + 1, cx + 1), dtype=np.float32), w, h)


def fbm(rng, w, h, cells, octaves=5, gain=0.5, lac=2.0):
    tot, amp, acc, c = 0.0, 1.0, np.zeros((h, w), np.float32), float(cells)
    for _ in range(octaves):
        acc += amp * vnoise(rng, w, h, c)
        tot += amp
        amp *= gain
        c *= lac
    acc /= tot
    lo, hi = np.percentile(acc[::4, ::4], [0.5, 99.5])
    return np.clip((acc - lo) / max(hi - lo, 1e-6), 0, 1)


def grid(w, h):
    y, x = np.mgrid[0:h, 0:w].astype(np.float32)
    return x, y


def sample(a, xs, ys):
    """Bilinear lookup of a (h, w) array at pixel coordinates."""
    h, w = a.shape
    xs = np.abs(((xs + (w - 1)) % (2 * (w - 1))) - (w - 1))        # mirrored at the edges: no streaks
    ys = np.abs(((ys + (h - 1)) % (2 * (h - 1))) - (h - 1))
    xs = np.clip(xs, 0, w - 1.001)
    ys = np.clip(ys, 0, h - 1.001)
    x0, y0 = xs.astype(np.int32), ys.astype(np.int32)
    fx, fy = xs - x0, ys - y0
    return (a[y0, x0] * (1 - fx) + a[y0, x0 + 1] * fx) * (1 - fy) + (a[y0 + 1, x0] * (1 - fx) + a[y0 + 1, x0 + 1] * fx) * fy


def warped(rng, w, h, cells, octaves, amount, warp_cells=1.8, depth=2):
    """fbm looked up through a domain warp (the warp itself warped `depth` times): flowing, organic shapes."""
    x, y = grid(w, h)
    base = fbm(rng, w, h, cells, octaves)
    for _ in range(depth):
        dx = (fbm(rng, w, h, warp_cells, 3) - 0.5) * amount * w
        dy = (fbm(rng, w, h, warp_cells, 3) - 0.5) * amount * w
        x, y = x + dx, y + dy
    return sample(base, x, y)


def ramp(t, stops):
    """Colour for scalar field t from [(position, colour), ...]."""
    pos = [p for p, _ in stops]
    out = np.empty(t.shape + (3,), np.float32)
    for c in range(3):
        out[..., c] = np.interp(t, pos, [col[c] for _, col in stops])
    return out


def smooth(e0, e1, x):
    t = np.clip((x - e0) / (e1 - e0), 0, 1)
    return t * t * (3 - 2 * t)


def blur(img, radius_frac):
    """A wide soft blur by shrinking and enlarging (cheap, good enough for glows and a quiet centre)."""
    h, w = img.shape[:2]
    sw, sh = max(8, int(w * radius_frac)), max(8, int(h * radius_frac))
    ch = [up(up(img[..., c], sw, sh), w, h) for c in range(img.shape[2])]
    return np.stack(ch, -1)


def to_full(a):
    return up(a, W, H)


def to_full3(a):
    return np.stack([up(a[..., c], W, H) for c in range(3)], -1)


def screen(base, add, k=1.0):
    return 1 - (1 - base) * (1 - np.clip(add * k, 0, 1))


def vgrad(top, bottom, h=H, w=W):
    t = np.linspace(0, 1, h, dtype=np.float32)[:, None, None]
    return np.broadcast_to(top * (1 - t) + bottom * t, (h, w, 3)).copy()


def quiet(img, strength, cx=0.5, cy=0.5, rx=0.30, ry=0.26):
    """Calm the middle of the picture so text and icons sit on a quiet ground."""
    x, y = grid(img.shape[1], img.shape[0])
    m = np.exp(-(((x / img.shape[1] - cx) / rx) ** 2 + ((y / img.shape[0] - cy) / ry) ** 2)).astype(np.float32)[..., None] * strength
    return img * (1 - m) + blur(img, 0.04) * m



# -------------------------------------------------------------------------------------------------------------- colour helpers


def sat(c, k):
    """Push a colour away from its grey (k > 1: more colour)."""
    c = np.asarray(c, np.float32)
    m = float(np.mean(c))
    return np.clip(m + (c - m) * k, 0, 1)


def to_lin(c):
    c = np.clip(c, 0, 1)
    return np.where(c <= 0.04045, c / 12.92, ((c + 0.055) / 1.055) ** 2.4).astype(np.float32)


def to_srgb(c):
    c = np.clip(c, 0, 1)
    return np.where(c <= 0.0031308, c * 12.92, 1.055 * c ** (1 / 2.4) - 0.055).astype(np.float32)


def lum(c):
    return 0.2126 * c[..., 0] + 0.7152 * c[..., 1] + 0.0722 * c[..., 2]


def tone(c, L):
    """The colour direction `c` (a colour or a field of colours) at the linear luminance `L` (a number or a field). Where that leaves the
    gamut it is pulled towards the grey of the same luminance. This is how every picture is drawn inside the range its Look's ink needs."""
    lin = to_lin(np.asarray(c, np.float32))
    l0 = np.maximum(lum(lin), 1e-5)
    L = np.asarray(L, np.float32)
    out = lin * (L / l0)[..., None]
    mx = out.max(-1)
    tt = np.clip((mx - 1.0) / np.maximum(mx - L, 1e-6), 0, 1)
    out = out + (L[..., None] - out) * tt[..., None]
    return to_srgb(out)


def point_dust(img, rng, density, col, count, strength=1.0, size=1):
    """Fine dust: `count` single-pixel specks (a little blurred, a few brighter) placed where `density` is high. Vectorised, so tens of thousands are cheap."""
    n = count * 3
    ys = rng.integers(0, H, n)
    xs = rng.integers(0, W, n)
    keep = rng.random(n) < density[ys, xs]
    ys, xs = ys[keep][:count], xs[keep][:count]
    b = rng.random(len(xs)).astype(np.float32) ** 2.2
    layer = np.zeros((H, W), np.float32)
    np.add.at(layer, (ys, xs), 0.4 + 0.9 * b)
    for _ in range(size):                                   # a speck two pixels wide
        layer = layer + 0.6 * (np.roll(layer, 1, 0) + np.roll(layer, 1, 1) + np.roll(layer, -1, 0) + np.roll(layer, -1, 1)) * 0.5
    return screen(img, layer[..., None] * col, strength)


# -------------------------------------------------------------------------------------------------------------- the eight Looks


def aurora(P, seed):
    """material-light: an aurora of colour ribbons with bright rims, fine striation, glints and soft rays, drawn light but with real colour."""
    rng = np.random.default_rng(seed)
    x, y = grid(FW, FH)
    u, v = x / FW, y / FH
    lav, pink, peach, sky, mint = sat(P["accent"], 2.6), sat(P["magenta"], 1.0), sat(P["amber"], 1.5), sat(P["cyan"], 0.8), None
    white = np.ones(3, np.float32)
    mint = mix(sat(P["ok"], 1.2), white, 0.45)
    img = vgrad(tone(lav, 0.91), tone(peach, 0.92), FH, FW)
    # a marbled colour field under everything
    t = warped(rng, FW, FH, 1.5, 4, 0.40, 1.3, 2)
    hue = ramp(t, [(0.0, lav), (0.25, pink), (0.5, peach), (0.75, sky), (1.0, lav)])
    depth = fbm(rng, FW, FH, 2.0, 4)
    field = tone(hue, 0.67 + 0.24 * (1 - smooth(0.15, 0.8, depth)) ** 1.3)
    img = mix(img, field, (0.45 + 0.55 * smooth(0.2, 0.7, depth))[..., None])
    # ribbons
    wy = (fbm(rng, FW, FH, 1.6, 4) - 0.5) * 0.50
    wx = (fbm(rng, FW, FH, 1.6, 4) - 0.5) * 0.26
    uu, vv = u + wx, v + wy
    streak = up(rng.random((3, 260)).astype(np.float32), FW, FH)
    acc = np.zeros((FH, FW), np.float32)
    ribbons = [(0.26, 0.22, 0.075, lav, 0.95, 0.18), (0.40, -0.12, 0.085, pink, 0.95, 0.30), (0.55, 0.30, 0.07, peach, 0.92, 0.05),
               (0.70, -0.22, 0.06, sky, 0.85, 0.20), (0.18, 0.55, 0.10, pink, 0.60, 0.08), (0.86, 0.10, 0.07, mint, 0.80, 0.42), (0.62, -0.35, 0.05, lav, 0.70, 0.65)]
    for yc, tilt, wd, col, amp, ph in ribbons:
        centre = yc + tilt * (uu - 0.5) + 0.07 * np.sin(2 * math.pi * (uu * 1.3 + ph))
        d = (vv - centre) / wd
        s = sample(streak, uu * FW, y)
        sw = 0.55 + 0.45 * np.sin(2 * math.pi * (uu * 0.9 + ph * 2)) ** 2
        a = np.exp(-np.where(d > 0, d * 0.75, d * 1.9) ** 2) * amp * sw * (0.55 + 0.45 * s)
        a = np.clip(a, 0, 1)
        core = tone(col, 0.662 + 0.07 * (1 - a))
        img = mix(img, core, np.clip(a * 1.25, 0, 1)[..., None])
        rim = np.exp(-((d + 1.15) / 0.10) ** 2) * amp * sw * (0.4 + 0.6 * s)
        img = mix(img, white, np.clip(rim, 0, 1)[..., None] * 0.50)
        acc = np.maximum(acc, a)
    # rays from above the top right
    ang = np.arctan2(v + 0.25, 1.15 - u)
    ray_n = np.interp(ang, np.linspace(-1.5, 2.5, 90), rng.random(90)) * 0.7 + np.interp(ang, np.linspace(-1.5, 2.5, 25), rng.random(25)) * 0.3
    ray_n = np.clip((ray_n - 0.40) * 2.6, 0, 1)
    rays = ray_n * np.exp(-np.hypot((1.15 - u) * 1.1, (v + 0.25)) * 1.1)
    img = screen(img, mix(white, tone(peach, 0.97), 0.5) * rays[..., None], 0.95)
    img = quiet(to_full3(img), 0.45, 0.5, 0.5)
    dens = np.clip(to_full(acc), 0, 1) ** 1.2
    img = sparkle(img, rng, dens ** 3, white, 700, 1.0)
    img = point_dust(img, rng, dens ** 2, white, 60000, 0.8)
    return img


def silk(P, seed, dark):
    """material-dark: deep indigo and violet silk, bright luminous fold edges and a few stars. material-gold: calm golden silk with fine dust."""
    rng = np.random.default_rng(seed)
    x, y = grid(FW, FH)
    f = warped(rng, FW, FH, 1.7, 3, 0.22, 1.3, 2)
    f2 = fbm(rng, FW, FH, 2.4, 3)
    phase = f * 2.6 + (x / FW * 1.6 + y / FH * 1.1) * 1.0
    hgt = np.sin(2 * math.pi * phase) + 0.25 * np.sin(2 * math.pi * phase * 2.1 + 1.3)
    gy, gx = np.gradient(hgt.astype(np.float32))
    k = 40.0
    nx, ny, nz = -gx * k, -gy * k, np.ones_like(gx)
    nl = np.sqrt(nx * nx + ny * ny + nz * nz)
    nx, ny, nz = nx / nl, ny / nl, nz / nl
    lx, ly, lz = -0.55, -0.45, 0.70
    ln = math.sqrt(lx * lx + ly * ly + lz * lz)
    lx, ly, lz = lx / ln, ly / ln, lz / ln
    diff = np.clip(nx * lx + ny * ly + nz * lz, 0, 1)
    hx, hy, hz = lx, ly, lz + 1
    hn = math.sqrt(hx * hx + hy * hy + hz * hz)
    hdot = np.clip((nx * hx + ny * hy + nz * hz) / hn, 0, 1)
    sheen = np.clip(1 - nz, 0, 1)
    tt = np.clip(diff * 0.85 + 0.25 * (f - 0.5), 0, 1)
    white = np.ones(3, np.float32)
    if dark:
        indigo, violet, blue, teal = np.array([0.20, 0.22, 0.95], np.float32), np.array([0.55, 0.20, 0.90], np.float32), sat(P["accent"], 1.7), np.array([0.10, 0.60, 0.80], np.float32)
        hue = ramp(f2, [(0.0, indigo), (0.45, violet), (0.75, indigo), (1.0, teal)])
        L = 0.0012 + 0.036 * tt ** 1.7
        img = tone(hue, L)
        edge = (np.clip(hdot, 0, 1) ** 450) * 1.0 + np.clip(sheen * 3.0 - 1.2, 0, 1) ** 2 * diff * 0.6
        spill = to_full3(np.clip(edge[..., None] * mix(sat(P["accent"], 1.5), white, 0.30) * 0.9, 0, 1))
        img = to_full3(img)
        dens = to_full(np.clip(edge * 2.0, 0, 1))
        stars = np.zeros((H, W, 3), np.float32)
        stars = sparkle(stars, rng, np.clip(dens * 0.8 + 0.05, 0, 1), mix(sky_white(P), white, 0.4), 260, 1.0)
        stars = np.clip(stars, 0, 1)
        return quiet(img, 0.30), quiet(np.clip(spill * 0.9 + stars, 0, 1), 0.30)
    gold, cream = np.array([1.0, 0.76, 0.32], np.float32), np.array([1.0, 0.94, 0.76], np.float32)
    rose = np.array([1.0, 0.85, 0.52], np.float32)
    hue = ramp(f2, [(0.0, gold), (0.5, rose), (1.0, cream)])
    L = 0.705 + 0.27 * smooth(0.0, 1.0, tt) ** 1.7
    img = tone(hue, L)
    spec = hdot ** 36
    img = screen(img, (spec * 0.5)[..., None] * white, 1.0)
    img = to_full3(np.clip(img, 0, 1))
    dens = np.clip(to_full(np.clip(spec * 3 + diff * 0.9 + sheen * 1.5, 0, 1)), 0, 1) ** 1.2
    dust = np.clip(0.25 + dens, 0, 1)
    img = point_dust(img, rng, dust, white, 110000, 0.9, 1)
    img = sparkle(img, rng, dens, white, 7500, 1.0)
    return quiet(img, 0.30)


def sky_white(P):
    return mix(sat(P["accent"], 1.2), sat(P["cyan"], 1.0), 0.4)


def sparkle(img, rng, density, col, count, strength=1.0):
    """Small bright dots placed where `density` is high, a few with a four-point glint."""
    ys = rng.integers(0, H, count * 3)
    xs = rng.integers(0, W, count * 3)
    keep = rng.random(count * 3) < density[ys, xs]
    ys, xs = ys[keep][:count], xs[keep][:count]
    layer = np.zeros((H, W), np.float32)
    for i, (px, py) in enumerate(zip(xs, ys)):
        r = float(rng.choice([1.4, 1.8, 2.4, 3.2, 5.0, 7.5], p=[0.35, 0.28, 0.2, 0.1, 0.05, 0.02]))
        b = float(rng.uniform(0.4, 1.0))
        R = int(r * 3) + 1
        if r >= 3.2:
            R = int(r * 9)
        x0, x1, y0, y1 = max(px - R, 0), min(px + R + 1, W), max(py - R, 0), min(py + R + 1, H)
        yy, xx = np.mgrid[y0:y1, x0:x1].astype(np.float32)
        d2 = (xx - px) ** 2 + (yy - py) ** 2
        layer[y0:y1, x0:x1] += b * np.exp(-d2 / (r * r))
        if r >= 3.2:                                        # glint
            L = r * 7
            a = (np.exp(-((xx - px) ** 2) / (0.5 * r) ** 2 * 0.5) * np.exp(-np.abs(yy - py) / L)) + (np.exp(-((yy - py) ** 2) / (0.5 * r) ** 2 * 0.5) * np.exp(-np.abs(xx - px) / L))
            layer[y0:y1, x0:x1] += 0.7 * b * a
    return screen(img, layer[..., None] * col, strength)


def forest(P, seed):
    """material-green: a dawn valley, nine ridgelines stepping from warm haze to green, mist between them, a sun with rays, pines and ground fog."""
    rng = np.random.default_rng(seed)
    x, y = grid(W, H)
    u, v = x / W, y / H
    white = np.ones(3, np.float32)
    sun = (0.68, 0.36)
    green, lime, warm, mint = np.array([0.58, 0.86, 0.36], np.float32), np.array([0.74, 0.92, 0.38], np.float32), np.array([1.0, 0.86, 0.62], np.float32), np.array([0.70, 0.96, 0.84], np.float32)
    sky = ramp(v, [(0.0, tone(sky_blue(P), 0.84)), (0.28, tone(mint, 0.90)), (0.46, tone(warm, 0.96)), (1.0, tone(warm, 0.96))])
    g = np.exp(-(((u - sun[0]) * 1.5) ** 2 + (v - sun[1]) ** 2) / 0.06)[..., None]
    img = mix(sky, tone(warm, 0.99), g * 0.8)
    g2 = np.exp(-(((u - sun[0]) * 1.5) ** 2 + (v - sun[1]) ** 2) / 0.004)[..., None]
    img = mix(img, white, g2 * 0.95)
    # rays
    ang = np.arctan2(v - sun[1], (u - sun[0]) * 1.5)
    rn = np.interp(ang, np.linspace(-3.2, 3.2, 70), rng.random(70))
    rays = np.clip((rn - 0.45) * 2.2, 0, 1) * np.exp(-np.hypot((u - sun[0]) * 1.5, v - sun[1]) * 1.4) * (v < 0.6)
    img = screen(img, white * rays[..., None], 0.55)
    # clouds
    cl = to_full(fbm(rng, FW, FH, 3.2, 5)) * np.exp(-((v - 0.2) / 0.16) ** 2)
    img = mix(img, tone(warm, 0.99), np.clip((cl - 0.5) * 1.6, 0, 1)[..., None] * 0.45)
    xs = np.arange(W, dtype=np.float32)
    layers = 9
    cool_far = np.array([0.80, 0.93, 0.96], np.float32)
    tex = fbm(rng, FW, FH, 14, 4)
    texF = to_full(tex)
    for i in range(layers):
        k = i / (layers - 1)
        k_shape = (1,)
        base = 0.41 + 0.50 * (k ** 1.2)
        amp = 0.030 + 0.035 * k
        ridge = np.zeros(W, np.float32)
        for o in range(5):
            f = (1.4 + i * 0.35) * 2 ** o
            pos = xs / W * f + rng.uniform(0, 100)
            tab = rng.random(4000)
            i0 = pos.astype(np.int32)
            fr = pos - i0
            fr = fr * fr * (3 - 2 * fr)
            ridge += (tab[i0] * (1 - fr) + tab[i0 + 1] * fr - 0.5) * amp / (1.9 ** o) * 2.2
        if i >= 5:                                          # pines
            pines = np.zeros(W, np.float32)
            for _ in range(int(90 + 80 * (i - 5))):
                xc, hh, ww = rng.uniform(0, W), rng.uniform(40, 80 + 40 * (i - 5)), rng.uniform(14, 28) * (1 + 0.30 * (i - 5))
                lo_, hi_ = max(int(xc - ww), 0), min(int(xc + ww) + 1, W)
                pines[lo_:hi_] = np.maximum(pines[lo_:hi_], hh * np.clip(1 - np.abs(xs[lo_:hi_] - xc) / ww, 0, 1) ** 1.3)
            ridge -= pines / H * 0.8
        ry = (base + ridge) * H
        cov = np.clip((y - ry[None, :]) / 1.6 + 0.5, 0, 1)[..., None]
        # the layer: hue from warm haze (far) to green (near), luminance stepping down, lit on the sun side and the top of each ridge
        hue = ramp(np.full(k_shape, k, np.float32), [(0.0, cool_far), (0.35, mix(warm, lime, 0.6)), (0.7, lime), (1.0, green)])
        top_l = 0.95 - 0.255 * k ** 0.9
        dep = np.clip((y - ry[None, :]) / (0.16 * H), 0, 1)
        lit = np.exp(-((u - sun[0]) / 0.45) ** 2) * (0.25 - 0.18 * k)
        Lc = top_l - (0.06 + 0.02 * k) * dep + lit * 0.5 + (texF - 0.5) * 0.08 * (0.4 + k)
        Lc = np.clip(Lc, 0.685, 0.99)
        col = tone(hue, Lc)
        img = mix(img, col, cov)
        fog = np.exp(-np.clip(y - ry[None, :], -400, 4000) / (0.040 * H)) * (y >= ry[None, :] - 140)
        fogc = tone(mix(warm, mint, 0.35), 0.985)
        img = mix(img, fogc, np.clip(fog, 0, 1)[..., None] * (0.34 - 0.20 * k))
    # ground fog at the foot, so the bottom is not one flat green
    gf = smooth(0.78, 1.0, v) * (0.55 + 0.45 * to_full(fbm(rng, FW, FH, 4, 4)))
    img = mix(img, tone(mix(warm, mint, 0.5), 0.97), (gf * 0.62)[..., None])
    return quiet(img.astype(np.float32), 0.35)


def sky_blue(P):
    return sat(P["cyan"], 1.0)


def blueprint(P, seed):
    """blueprint: a technical sheet. Deep blue ground with a drafting grid, a double frame with zone marks, title-block rectangles, isometric
    parts, a section circle, a gear, dimension lines and leaders, no text. The bright cyan ink is the part that may pass the clamp (a few percent of the pixels)."""
    rng = np.random.default_rng(seed)
    x, y = grid(FW, FH)
    u, v = x / FW, y / FH
    blue = np.array([0.10, 0.35, 0.95], np.float32)
    cyan = np.array([0.20, 0.80, 1.0], np.float32)
    ground = ramp(np.clip(v * 0.8 + (1 - u) * 0.2, 0, 1), [(0.0, tone(blue, 0.020)), (1.0, tone(blue * np.array([0.7, 0.8, 1.0], np.float32), 0.0045))])
    glow = np.exp(-(((u - 0.5) * 1.1) ** 2 + (v - 0.42) ** 2) / 0.30)[..., None]
    ground = mix(ground, tone(cyan, 0.030), glow * 0.50)
    ground = mix(ground, tone(blue, 0.036), (fbm(rng, FW, FH, 2.5, 4)[..., None] ** 2) * 0.30)
    img = to_full3(ground)
    S = 2                                                   # supersample for the line art
    L = Image.new("L", (W * S, H * S), 0)                   # bright ink (may pass the clamp)
    Q = Image.new("L", (W * S, H * S), 0)                   # structure lines (inside the range)
    d = ImageDraw.Draw(L)
    dq = ImageDraw.Draw(Q)

    def line(p, q, val, wd=2, f=False):
        (dq if f else d).line([p[0] * S, p[1] * S, q[0] * S, q[1] * S], fill=int(val), width=max(1, int(wd * S)))

    def poly(pts, val, wd=2, close=False, f=False):
        pts = [(a * S, b * S) for a, b in pts]
        (dq if f else d).line(pts + ([pts[0]] if close else []), fill=int(val), width=max(1, int(wd * S)), joint="curve")

    def circle(cx, cy, r, val, wd=2, f=False):
        (dq if f else d).ellipse([(cx - r) * S, (cy - r) * S, (cx + r) * S, (cy + r) * S], outline=int(val), width=max(1, int(wd * S)))

    def dashed(p, q, val, dash=22, gap=10, wd=2, f=False):
        n = math.hypot(q[0] - p[0], q[1] - p[1])
        for i in range(int(n // (dash + gap)) + 1):
            a = i * (dash + gap) / n
            b = min((i * (dash + gap) + dash) / n, 1)
            if a < 1:
                line((p[0] + (q[0] - p[0]) * a, p[1] + (q[1] - p[1]) * a), (p[0] + (q[0] - p[0]) * b, p[1] + (q[1] - p[1]) * b), val, wd, f)

    # frame: double border, zone marks, centring marks (structure)
    for off, wd in [(70, 3), (100, 2)]:
        poly([(off, off), (W - off, off), (W - off, H - off), (off, H - off)], 255, wd, True, True)
    for i in range(1, 12):
        gx = 100 + (W - 200) * i / 12
        line((gx, 70), (gx, 100), 255, 2, True)
        line((gx, H - 100), (gx, H - 70), 255, 2, True)
    for i in range(1, 8):
        gy = 100 + (H - 200) * i / 8
        line((70, gy), (100, gy), 255, 2, True)
        line((W - 100, gy), (W - 70, gy), 255, 2, True)
    # title block, revision table and a notes box: rectangles only
    tx0, ty0, tx1, ty1 = W - 1120, H - 400, W - 100, H - 100
    poly([(tx0, ty0), (tx1, ty0), (tx1, ty1), (tx0, ty1)], 255, 3, True, True)
    for r in (0.34, 0.62):
        line((tx0, ty0 + (ty1 - ty0) * r), (tx1, ty0 + (ty1 - ty0) * r), 255, 2, True)
    for c in (0.28, 0.55, 0.78):
        line((tx0 + (tx1 - tx0) * c, ty0), (tx0 + (tx1 - tx0) * c, ty1), 255, 2, True)
    line((tx0 + (tx1 - tx0) * 0.55, ty0 + (ty1 - ty0) * 0.62), (tx0 + (tx1 - tx0) * 0.55, ty1), 255, 2, True)
    poly([(tx0 + 28, ty0 + 24), (tx0 + (tx1 - tx0) * 0.28 - 24, ty0 + 24), (tx0 + (tx1 - tx0) * 0.28 - 24, ty0 + (ty1 - ty0) * 0.34 - 24), (tx0 + 28, ty0 + (ty1 - ty0) * 0.34 - 24)], 255, 2, True, True)
    rx0, ry0 = W - 1120, 130
    for i in range(5):
        poly([(rx0, ry0 + i * 46), (W - 130, ry0 + i * 46), (W - 130, ry0 + (i + 1) * 46), (rx0, ry0 + (i + 1) * 46)], 255, 2, True, True)
    line((rx0 + 190, ry0), (rx0 + 190, ry0 + 230), 255, 2, True)
    nx0, ny0 = 130, H - 330
    poly([(nx0, ny0), (nx0 + 640, ny0), (nx0 + 640, H - 130), (nx0, H - 130)], 255, 2, True, True)
    for i in range(1, 5):
        line((nx0, ny0 + i * 40), (nx0 + 640, ny0 + i * 40), 255, 1, True)
    # centre marks, a revision triangle
    for (cx_, cy_) in [(W / 2, 70), (W / 2, H - 70), (70, H / 2), (W - 70, H / 2)]:
        circle(cx_, cy_, 14, 255, 2, True)
    poly([(W - 330, 260), (W - 290, 330), (W - 370, 330)], 255, 2, True, True)

    c30, s30 = math.cos(math.radians(30)), 0.5

    def iso(px, py, pz, ox, oy):
        return (ox + (px - py) * c30, oy + (px + py) * s30 - pz)

    def box(ox, oy, a, b, c, bx=0, by=0, bz=0, wd=3, f=False):
        pts = {}
        for i in (0, 1):
            for j in (0, 1):
                for k in (0, 1):
                    pts[(i, j, k)] = iso(bx + i * a, by + j * b, bz + k * c, ox, oy)
        for (i, j, k), p in pts.items():
            for (i2, j2, k2) in ((1, j, k), (i, 1, k), (i, j, 1)):
                if (i2, j2, k2) != (i, j, k) and (i2 >= i and j2 >= j and k2 >= k):
                    q = pts[(i2, j2, k2)]
                    if (i, j, k) == (0, 0, 0):
                        dashed(p, q, 150, 14, 9, wd - 1, f)
                    else:
                        line(p, q, 255, wd, f)

    def cylinder(ox, oy, r, h, bx, by, wd=3):
        def ell(z):
            cx, cy = iso(bx, by, z, ox, oy)
            return [(cx + r * math.cos(t) * c30 * 1.414 * 0.99, cy + r * math.sin(t) * 0.58) for t in np.linspace(0, 2 * math.pi, 90)]
        poly(ell(0), 255, wd, True)
        poly(ell(h), 255, wd, True)
        for sgn in (-1, 1):
            cx, cy = iso(bx, by, 0, ox, oy)
            line((cx + sgn * r * 1.38, cy), (cx + sgn * r * 1.38, cy - h), 255, wd)

    def dim(p, q, off, f=False):
        dx, dy = q[0] - p[0], q[1] - p[1]
        n = math.hypot(dx, dy)
        nx, ny = -dy / n * off, dx / n * off
        a, b = (p[0] + nx, p[1] + ny), (q[0] + nx, q[1] + ny)
        line(p, (a[0] + nx * 0.15, a[1] + ny * 0.15), 255, 1, f)
        line(q, (b[0] + nx * 0.15, b[1] + ny * 0.15), 255, 1, f)
        line(a, b, 255, 2, f)
        for pt, sg in ((a, 1), (b, -1)):
            ux, uy = dx / n * sg, dy / n * sg
            for s in (-1, 1):
                line(pt, (pt[0] + ux * 26 - uy * 8 * s, pt[1] + uy * 26 + ux * 8 * s), 255, 2, f)
        for t in np.linspace(0.1, 0.9, 9):
            c = (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t)
            line((c[0] - ny / abs(off) * 6, c[1] + nx / abs(off) * 6), (c[0] + ny / abs(off) * 6, c[1] - nx / abs(off) * 6), 255, 1, f)

    # an isometric assembly low on the right, a second smaller one on the left, a plate below
    ox, oy = 2700, 1500
    box(ox, oy, 360, 360, 120, 0, 0, 0)
    box(ox, oy, 200, 200, 190, 60, 60, 120)
    cylinder(ox, oy, 70, 160, 160, 160)
    box(ox, oy, 120, 520, 60, 520, -80, 0)
    dim(iso(0, 360, 0, ox, oy), iso(360, 360, 0, ox, oy), 70)
    dim(iso(360, 0, 0, ox, oy), iso(360, 360, 0, ox, oy), -70)
    ox2, oy2 = 640, 1760
    box(ox2, oy2, 240, 240, 90, 0, 0, 0)
    box(ox2, oy2, 120, 120, 150, 60, 60, 90)
    dim(iso(0, 240, 0, ox2, oy2), iso(240, 240, 0, ox2, oy2), 60)
    ox3, oy3 = 1800, 1950
    box(ox3, oy3, 300, 180, 40, 0, 0, 0, 2)
    cylinder(ox3, oy3, 34, 90, 70, 70, 2)
    cylinder(ox3, oy3, 34, 90, 230, 110, 2)
    # circles with centre lines, a bolt circle, a section hatch
    cx, cy = 760, 640
    for r, wd in [(310, 2), (250, 3), (150, 3), (84, 3), (40, 2)]:
        circle(cx, cy, r, 255, wd)
    for a in range(0, 360, 45):
        t = math.radians(a)
        circle(cx + 200 * math.cos(t), cy + 200 * math.sin(t), 18, 255, 2)
    dashed((cx - 400, cy), (cx + 400, cy), 190, 40, 12, 2)
    dashed((cx, cy - 400), (cx, cy + 400), 190, 40, 12, 2)
    for a in range(0, 360, 15):
        t = math.radians(a)
        line((cx + 310 * math.cos(t), cy + 310 * math.sin(t)), (cx + 332 * math.cos(t), cy + 332 * math.sin(t)), 255, 1)
    hx0, hy0 = 1240, 330
    poly([(hx0, hy0), (hx0 + 330, hy0), (hx0 + 330, hy0 + 330), (hx0, hy0 + 330)], 255, 3, True)
    for i in range(0, 12):
        line((hx0 + 12 + i * 26, hy0 + 318), (hx0 + 12 + 80 + i * 26, hy0 + 238), 190, 1)
    poly([(hx0 + 40, hy0 + 40), (hx0 + 290, hy0 + 40), (hx0 + 290, hy0 + 290), (hx0 + 40, hy0 + 290)], 255, 1, True, True)
    dim((hx0, hy0 + 330), (hx0 + 330, hy0 + 330), -80)
    # a gear and a long curve with ticks
    gx0, gy0 = 3080, 700
    pts = []
    for i in range(0, 720):
        t = math.radians(i / 2.0)
        pts.append((gx0 + (230 + (26 if (i // 18) % 2 == 0 else 0)) * math.cos(t), gy0 + (230 + (26 if (i // 18) % 2 == 0 else 0)) * math.sin(t)))
    poly(pts, 255, 3, True)
    circle(gx0, gy0, 150, 255, 2)
    circle(gx0, gy0, 56, 255, 3)
    dashed((gx0 - 320, gy0), (gx0 + 320, gy0), 190, 36, 12, 2)
    dashed((gx0, gy0 - 320), (gx0, gy0 + 320), 190, 36, 12, 2)
    curve = [(300 + t * 3200, 1180 + 120 * math.sin(t * 5.5) + 60 * math.sin(t * 13)) for t in np.linspace(0, 1, 400)]
    poly(curve, 200, 2)
    for i in range(0, 400, 10):
        p = curve[i]
        line((p[0], p[1] - 10), (p[0], p[1] + 10), 200, 1)
    for (ax, ay, ar, a0, a1) in [(1900, 2380, 700, 200, 340), (3400, 2000, 520, 120, 250), (180, 1200, 600, -80, 80)]:
        d.arc([(ax - ar) * S, (ay - ar) * S, (ax + ar) * S, (ay + ar) * S], a0, a1, fill=170, width=2 * S)
    for (p, q, r_) in [((1500, 1620), (1800, 1880), (2050, 1880)), ((2400, 280), (2150, 540), (1950, 540))]:
        line(p, q, 230, 2)
        line(q, r_, 230, 2)
        circle(p[0], p[1], 10, 255, 2)
    ink_l = np.asarray(L.resize((W, H), Image.LANCZOS), np.float32) / 255.0
    st_l = np.asarray(Q.resize((W, H), Image.LANCZOS), np.float32) / 255.0
    X, Y = grid(W, H)
    mid = np.exp(-(((X / W - 0.5) / 0.25) ** 2 + ((Y / H - 0.47) / 0.23) ** 2)).astype(np.float32)
    ink_l *= 1 - 0.80 * mid
    st_l *= 1 - 0.55 * mid
    # the drafting grid, inside the range: a fine one and a stronger one every fifth line, and a faint dot at each crossing
    gy_, gx_ = np.mgrid[0:H, 0:W]
    minor = ((gx_ % 24 == 0) | (gy_ % 24 == 0)).astype(np.float32)
    major = ((gx_ % 120 == 0) | (gy_ % 120 == 0)).astype(np.float32)
    grid_l = np.clip(minor * 0.45 + major * 0.55, 0, 1) * (1 - 0.7 * mid)
    del gx_, gy_
    cyan_s = tone(cyan, 0.040)
    img = img + grid_l[..., None] * tone(cyan, 0.030) * 0.55
    img = img + st_l[..., None] * cyan_s * 1.0
    spill = blur((ink_l[..., None] * np.ones(3, np.float32)), 0.010) * tone(cyan, 0.30) * 0.5 + ink_l[..., None] * mix(tone(cyan, 0.45), np.ones(3, np.float32), 0.12)
    return np.clip(img, 0, 1.2).astype(np.float32), np.clip(spill, 0, 1).astype(np.float32)


def calm(P, seed):
    """calm: a still sea at dawn. A glowing sun path that widens towards the viewer, layered wave bands with lit crests and deeper troughs, haze at the horizon."""
    rng = np.random.default_rng(seed)
    x, y = grid(W, H)
    u, v = x / W, y / H
    hz = 0.44
    white = np.ones(3, np.float32)
    blush = np.array([1.0, 0.82, 0.66], np.float32)
    lav = np.array([0.80, 0.84, 1.0], np.float32)
    aqua = np.array([0.46, 0.88, 1.0], np.float32)
    deep = np.array([0.52, 0.76, 1.0], np.float32)
    sx = 0.58
    sky = ramp(np.clip(v / hz, 0, 1), [(0.0, tone(lav, 0.86)), (0.5, tone(np.array([0.74, 0.90, 1.0], np.float32), 0.92)), (0.85, tone(blush, 0.92)), (1.0, tone(np.array([1.0, 0.86, 0.62], np.float32), 0.96))])
    g = np.exp(-(((u - sx) * 1.3) ** 2 + ((v - hz) * 2.0) ** 2) / 0.05)[..., None]
    img = mix(sky, tone(blush, 0.995), g * 0.85)
    sunr = np.exp(-(((u - sx) * 1.8) ** 2 + ((v - hz + 0.03) * 2.6) ** 2) / 0.0016)[..., None]
    img = mix(img, white, sunr * 0.9)
    cl = to_full(fbm(rng, FW, FH, 3.2, 5)) * np.exp(-((v - 0.22) / 0.15) ** 2)
    img = mix(img, tone(blush, 0.99), np.clip((cl - 0.45) * 1.5, 0, 1)[..., None] * 0.55)
    img = mix(img, tone(lav, 0.80), np.clip((cl - 0.55) * 2.0, 0, 1)[..., None] * 0.20)
    xs = np.arange(W, dtype=np.float32)
    bands = 22
    far, near = tone(aqua, 0.86), tone(np.array([0.40, 0.72, 1.0], np.float32), 0.675)
    for i in range(bands):
        k = i / (bands - 1)
        yb = hz + (1 - hz) * (k ** 1.5) * 1.02
        amp = 0.004 + 0.045 * k ** 1.3
        ph = rng.uniform(0, 6.28, 3)
        fr = 3.4 - 1.8 * k
        wave = amp * (np.sin(xs / W * fr * 2 * math.pi + ph[0]) + 0.5 * np.sin(xs / W * fr * 4.3 * math.pi + ph[1]) + 0.25 * np.sin(xs / W * fr * 9.1 * math.pi + ph[2]))
        ry = (yb + wave) * H
        cov = np.clip((y - ry[None, :]) / 2.0 + 0.5, 0, 1)[..., None]
        hue = mix(far, near, k ** 0.8)
        trough = np.clip((y - ry[None, :]) / ((1 - hz) * H * 0.13 * (0.6 + k)), 0, 1)
        Lb = 0.83 - 0.14 * k - 0.17 * trough * (0.5 + k)                                # crest lit, trough deeper
        Lb = np.clip(Lb + 0.10 * np.exp(-((y - ry[None, :]) / (3 + 5 * k)) ** 2), 0.66, 0.99)   # a bright line on each crest
        body = tone(hue, Lb)
        # the sun path: a glow column that widens with k, broken by a shimmer
        wpath = 0.025 + 0.14 * k
        path = np.exp(-((u - sx) / wpath) ** 2)
        shimmer = 0.5 + 0.5 * np.sin(x / (22 + 70 * k) + k * 9 + np.sin(y / 40.0) * 2)
        body = mix(body, tone(np.array([1.0, 0.78, 0.50], np.float32), 0.88), (path * (0.45 + 0.55 * shimmer) * (0.85 - 0.2 * k) * (1 - trough * 0.3))[..., None])
        img = mix(img, body, cov)
        mist = np.exp(-np.clip(y - ry[None, :], -300, 3000) / (0.03 * H)) * (y >= ry[None, :] - 80)
        img = mix(img, tone(blush, 0.99), np.clip(mist, 0, 1)[..., None] * 0.10 * (1 - k))
        # glints: short bright dashes on the crests near the path
        if k > 0.1:
            n = int(14 + 60 * k)
            gxs = np.clip(rng.normal(sx * W, (0.03 + 0.12 * k) * W, n), 2, W - 3).astype(int)
            gys = np.clip((ry[gxs] + rng.uniform(1, 18 + 30 * k, n)).astype(int), 2, H - 3)
            for gx_, gy_ in zip(gxs, gys):
                ln = int(rng.uniform(8, 20 + 60 * k))
                x0_, x1_ = max(gx_ - ln, 0), min(gx_ + ln, W)
                img[gy_:gy_ + 1 + int(k * 3), x0_:x1_] = mix(img[gy_:gy_ + 1 + int(k * 3), x0_:x1_], white, 0.55 + 0.4 * rng.random())
    hzm = np.exp(-((v - hz) / 0.018) ** 2)[..., None]
    img = mix(img, tone(blush, 0.995), hzm * 0.55)
    return quiet(img.astype(np.float32), 0.35, 0.5, 0.5, 0.3, 0.2)


def glass_night(P, seed):
    """glass-night: a city seen through rain-wet glass at night. Large soft bokeh, finer ones, rings, light streaks, uneven clusters and a few bright cores."""
    rng = np.random.default_rng(seed)
    x, y = grid(FW, FH)
    u, v = x / FW, y / FH
    navy, teal, blue = np.array([0.08, 0.30, 0.55], np.float32), np.array([0.05, 0.75, 0.85], np.float32), np.array([0.22, 0.38, 1.0], np.float32)
    mag, amb = np.array([0.95, 0.22, 0.60], np.float32), np.array([1.0, 0.62, 0.20], np.float32)
    top, bot = tone(navy, 0.0040), tone(np.array([0.06, 0.26, 0.45], np.float32), 0.014)
    img = vgrad(top, bot, FH, FW)
    n1, n2 = fbm(rng, FW, FH, 2.0, 4), fbm(rng, FW, FH, 2.4, 4)
    img = img + (smooth(0.35, 0.95, n1)[..., None]) * tone(teal, 0.016) * 0.9 + (smooth(0.3, 0.9, n2)[..., None]) * tone(blue, 0.016) * 0.9
    img = img + np.exp(-(((u - 0.20) * 1.3) ** 2 + (v - 0.85) ** 2) / 0.10)[..., None] * tone(teal, 0.020)
    img = img + np.exp(-(((u - 0.85) * 1.4) ** 2 + (v - 0.20) ** 2) / 0.08)[..., None] * tone(blue, 0.020)
    img = to_full3(np.clip(img, 0, 2))
    # clusters: where the lights gather
    clus = to_full(fbm(rng, FW, FH, 2.6, 3))
    # light streaks: long soft diagonal trails
    streak = np.zeros((H, W), np.float32)
    S = Image.new("L", (W // 2, H // 2), 0)
    ds = ImageDraw.Draw(S)
    for _ in range(46):
        x0_, y0_ = rng.uniform(0, W // 2), rng.uniform(H // 8, H // 2)
        ln, ang = rng.uniform(250, 900), rng.normal(-0.42, 0.05)
        ds.line([x0_, y0_, x0_ + ln * math.cos(ang), y0_ + ln * math.sin(ang)], fill=int(rng.uniform(60, 220)), width=int(rng.uniform(2, 6)))
    st = np.asarray(S.resize((W, H), Image.BICUBIC), np.float32) / 255.0
    st = (st * 0.5 + blur(st[..., None], 0.02)[..., 0] * 1.5)
    img = img + st[..., None] * tone(mix(teal, blue, 0.5), 0.032) * 0.8
    layer = np.zeros((H, W, 3), np.float32)
    spill = np.zeros((H, W, 3), np.float32)
    cols = [teal, blue, mix(teal, np.ones(3, np.float32), 0.35), amb, mag]
    pr = np.array([0.34, 0.30, 0.14, 0.14, 0.08])
    pr /= pr.sum()

    def disc(px, py, r, col, a, softv, ring_k, target):
        R = int(r * 1.5) + 2
        x0, x1, y0, y1 = max(int(px) - R, 0), min(int(px) + R + 1, W), max(int(py) - R, 0), min(int(py) + R + 1, H)
        if x1 <= x0 or y1 <= y0:
            return
        yy, xx = np.mgrid[y0:y1, x0:x1].astype(np.float32)
        dd = np.hypot(xx - px, yy - py) / r
        dsk = 1 - smooth(1 - softv, 1 + softv * 0.4, dd)
        ring = np.exp(-((dd - 0.93) / (0.05 + softv * 0.12)) ** 2) * ring_k
        target[y0:y1, x0:x1] += (a * (dsk * 0.75 + ring))[..., None] * col

    # large soft bokeh in front, medium, fine and far
    for r_lo, r_hi, cnt, a_lo, a_hi, softv, rk in [(180, 420, 18, 0.16, 0.34, 0.85, 0.15), (60, 170, 90, 0.12, 0.34, 0.55, 0.45), (14, 60, 420, 0.14, 0.50, 0.35, 0.60), (4, 13, 700, 0.20, 0.70, 0.30, 0.20)]:
        for i in range(cnt):
            r = float(np.exp(rng.uniform(math.log(r_lo), math.log(r_hi))))
            px = rng.uniform(-50, W + 50)
            py = H * (rng.random() ** 0.75) * 0.97
            if rng.random() > 0.35 + 0.9 * clus[int(np.clip(py, 0, H - 1)), int(np.clip(px, 0, W - 1))]:
                continue
            col = cols[rng.choice(len(cols), p=pr)]
            a = rng.uniform(a_lo, a_hi)
            disc(px, py, r, tone(col, 0.040) * 1.0, a, softv, rk, layer)
            if r < 70 and rng.random() < 0.10:               # a bright core: the few pixels that may pass the clamp
                disc(px, py, r * 0.55, np.clip(mix(col, np.ones(3, np.float32), 0.55), 0, 1), 0.55, 0.25, 0.0, spill)
    img = img + layer
    return quiet(img.astype(np.float32), 0.30), np.clip(spill, 0, 1)


def paper(P, seed):
    """paper: warm laid paper, visible fibres of several tints, a deep tooth, folds with a lit and a shaded side, a soft shadow gradient and a light vignette."""
    rng = np.random.default_rng(seed)
    cream = np.array([1.0, 0.95, 0.84], np.float32)
    tan = np.array([0.95, 0.80, 0.60], np.float32)
    x, y = grid(FW, FH)
    u, v = x / FW, y / FH
    mott = fbm(rng, FW, FH, 3.0, 5)
    mott2 = fbm(rng, FW, FH, 9.0, 4)
    sh = np.zeros_like(u)
    warp = (fbm(rng, FW, FH, 1.4, 3) - 0.5) * 0.10
    for ang, off, wd, amp in [(12, 0.60, 0.018, 0.9), (-5, 0.20, 0.014, 0.5), (82, 0.70, 0.016, 0.7)]:
        a = math.radians(ang)
        dist = ((u - 0.5) * math.sin(a) * 1.6 - (v - 0.5) * math.cos(a)) + (off - 0.5) + warp * 0.5
        z = dist / wd
        sh += amp * (-z * np.exp(-z * z) * 1.6)
    corner = np.clip(1 - (np.hypot(u - 1.0, v - 0.0) / 0.22), 0, 1)
    sh += -0.6 * corner ** 2
    # a broad light gradient: lit from the top left, shaded to the bottom right
    grad = 0.5 * (1 - u) * 0.6 + 0.5 * (1 - v) * 0.6
    Lp = 0.90 + 0.07 * (grad - 0.3) + (mott - 0.5) * 0.045 + (mott2 - 0.5) * 0.020 + sh * 0.11
    Lp = np.clip(Lp, 0.665, 0.995)
    hue = ramp(np.clip(1 - (Lp - 0.66) / 0.33, 0, 1), [(0.0, cream), (0.6, mix(cream, tan, 0.35)), (1.0, tan)])
    img = to_full3(tone(hue, Lp))
    ht = np.asarray(Image.fromarray(rng.random((H // 2, W // 2), dtype=np.float32), "F").resize((W, H), Image.BICUBIC))
    ht = ht + 0.6 * rng.random((H, W), dtype=np.float32)
    gy, gx = np.gradient(ht)
    img *= (1 + (-(gx + gy) * 0.030)[..., None])
    S = 2
    Fh = Image.new("L", (W * S, H * S), 128)
    d = ImageDraw.Draw(Fh)
    for _ in range(90000):
        x0, y0 = rng.uniform(0, W), rng.uniform(0, H)
        ln = rng.uniform(10, 60 if rng.random() < 0.2 else 34)
        a = rng.uniform(0, 6.28)
        b = a + rng.normal(0, 0.45)
        mx, my = x0 + math.cos(a) * ln * 0.5, y0 + math.sin(a) * ln * 0.5
        ex, ey = mx + math.cos(b) * ln * 0.5, my + math.sin(b) * ln * 0.5
        val = int(np.clip(rng.normal(128, 30) + (30 if rng.random() < 0.45 else -30), 30, 235))
        d.line([x0 * S, y0 * S, mx * S, my * S, ex * S, ey * S], fill=val, width=S if rng.random() < 0.8 else 2 * S)
    fib = (np.asarray(Fh.resize((W, H), Image.LANCZOS), np.float32) - 128) / 128.0
    tint = np.array([1.0, 0.96, 0.88], np.float32)
    img *= (1 + fib[..., None] * 0.20 * tint)
    for _ in range(1600):                                   # flecks
        px, py = int(rng.uniform(2, W - 2)), int(rng.uniform(2, H - 2))
        img[py - 1:py + 2, px - 1:px + 2] *= 0.985 - rng.uniform(0, 0.05)
    return quiet(img.astype(np.float32), 0.20)


MAKERS = {
    "material-light": lambda P: aurora(P, 11),
    "material-dark": lambda P: silk(P, 23, True),
    "material-green": lambda P: forest(P, 37),
    "material-gold": lambda P: silk(P, 41, False),
    "blueprint": lambda P: blueprint(P, 53),
    "calm": lambda P: calm(P, 61),
    "glass-night": lambda P: glass_night(P, 73),
    "paper": lambda P: paper(P, 89),
}

# ------------------------------------------------------------------------------------------------------ fit, finish, export

def lum(c):
    return 0.2126 * c[..., 0] + 0.7152 * c[..., 1] + 0.0722 * c[..., 2]


def allowed_range(P):
    """The luminance a pixel may have so that text (7:1), muted and dim (4.5:1) and accent (3:1) read on it: the rule of lookbg."""
    g = float(lum(to_lin(P["bg_top"])))
    lo, hi = 0.0, 1.0
    for ink, ratio in [("text", 7.0), ("muted", 4.5), ("dim", 4.5), ("accent", 3.0)]:
        li = float(lum(to_lin(P[ink])))
        if li > g:
            hi = min(hi, (li + 0.05) / ratio - 0.05)
        else:
            lo = max(lo, ratio * (li + 0.05) - 0.05)
    return lo, hi


def smax(a, b, k):
    return 0.5 * (a + b + np.sqrt((a - b) ** 2 + k * k))


def fit(img, P):
    """Keep the picture inside the luminance range the Look's ink needs, keeping hue. The pictures are drawn in that range already (`tone`),
    so this only soft-clips what is left outside; it never stretches or squeezes the whole picture into a narrow band."""
    lo, hi = allowed_range(P)
    lin = to_lin(img)
    L = lum(lin)
    tlo = lo * 1.07 if lo > 0.02 else 0.0
    thi = hi * 0.93 if hi < 0.9 else 0.992
    if hi < 0.9:                                            # a dark Look: if the lightest 1.5 percent are far too bright the whole picture is eased down first
        top = float(np.percentile(L[::3, ::3], 98.5))
        if top > thi * 1.6:
            lin = lin * (thi * 1.6 / top)
            L = lum(lin)
    k = 0.02 * (thi - tlo) + 1e-4
    L2 = smax(L, tlo, k) if tlo > 0 else L
    L2 = -smax(-L2, -thi, k)
    L2 = np.clip(L2, tlo, thi)
    out = lin * (L2 / np.maximum(L, 1e-6))[..., None]
    mx = out.max(-1)
    bad = mx > 1.0
    if bad.any():                                           # towards the same-luminance grey until it fits
        Lg, m = L2[bad], mx[bad]
        tt = np.clip((m - 1.0) / np.maximum(m - Lg, 1e-6), 0, 1)[:, None]
        out[bad] = out[bad] + (Lg[:, None] - out[bad]) * tt
    return to_srgb(out), (lo, hi)


def grainy(img8, rng, sigma):
    """Film grain, multiplicative so it never lifts a pixel out of the allowed range much, with blue-noise-like fineness."""
    h, w = img8.shape[:2]
    n = rng.normal(0, 1, (h, w)).astype(np.float32)
    n2 = rng.normal(0, 1, (h, w, 3)).astype(np.float32) * 0.35
    return img8 * (1 + sigma * (n[..., None] + n2))


def finish(key, img, P, spill=None):
    """A gentle vignette in linear light first, then the fit, so the finished picture is inside the allowed range everywhere."""
    x, y = grid(img.shape[1], img.shape[0])
    r = np.hypot((x / img.shape[1] - 0.5) * 1.1, (y / img.shape[0] - 0.5) * 1.3)
    vig = (1 - 0.16 * smooth(0.35, 1.0, r))[..., None]
    img = to_srgb(to_lin(img) * vig)
    img, (lo, hi) = fit(img, P)
    if spill is not None:                                   # bright marks (stars, ink, bokeh cores) drawn after the fit: a few percent of pixels
        img = screen(np.clip(img, 0, 1), spill, 1.0)
    return np.clip(img, 0, 1), (lo, hi)


def export(key, img):
    os.makedirs(WORK, exist_ok=True)
    os.makedirs(OUT, exist_ok=True)
    rng = np.random.default_rng(1234)
    sigma = {"paper": 0.012, "blueprint": 0.010}.get(key, 0.014)
    big = np.clip(grainy(img, rng, sigma), 0, 1)
    Image.fromarray((big * 255 + 0.5).astype(np.uint8), "RGB").save(os.path.join(WORK, key + "-3840.jpg"), "JPEG", quality=JPEG_Q, optimize=False, progressive=False, subsampling=2)
    # the shipped size: from the grain-free master (the best anti-aliasing), then its own finer grain
    small = np.asarray(Image.fromarray((img * 255 + 0.5).astype(np.uint8), "RGB").resize(FINAL, Image.LANCZOS), np.float32) / 255.0
    small = np.clip(grainy(small, np.random.default_rng(4321), sigma), 0, 1)
    final = Image.fromarray((small * 255 + 0.5).astype(np.uint8), "RGB")
    dest = os.path.join(OUT, key + ".jpg")
    final.save(dest, "JPEG", quality=JPEG_Q, optimize=False, progressive=False, subsampling=2)
    final.resize((1280, 800), Image.LANCZOS).save(os.path.join(WORK, key + ".png"))
    return dest


def make(key):
    P, base = palette(key)
    img = MAKERS[key](P)
    spill = None
    if isinstance(img, tuple):
        img, spill = img
    img, (lo, hi) = finish(key, img, P, spill)
    dest = export(key, img)
    Lq = lum(to_lin(img[::7, ::7]))
    out = float(np.mean((Lq < lo * 0.995) | (Lq > hi * 1.005)))
    print("   %s: %.2f percent of sampled pixels outside the clamp range" % (key, out * 100))
    print("%-15s base=%-5s range=[%.3f, %.3f] -> %s (%d KB, 3840: %d KB)" % (key, base, lo, hi, os.path.relpath(dest, ROOT), os.path.getsize(dest) // 1024, os.path.getsize(os.path.join(WORK, key + "-3840.jpg")) // 1024), flush=True)


def sheet():
    tw, th = 640, 400
    cs = Image.new("RGB", (tw * 4 + 50, th * 2 + 30), (24, 24, 28))
    for i, k in enumerate(KEYS):
        p = os.path.join(WORK, k + ".png")
        if os.path.exists(p):
            cs.paste(Image.open(p).resize((tw, th), Image.LANCZOS), (10 + (i % 4) * (tw + 10), 10 + (i // 4) * (th + 10)))
    dest = os.path.join(WORK, "contact-sheet.png")
    cs.save(dest)
    print("contact sheet", dest)


def main(argv):
    if len(argv) >= 2 and argv[0] == "make":
        for k in argv[1:]:
            make(k)
    elif argv == ["all"]:
        for k in KEYS:
            make(k)
        sheet()
    elif argv == ["sheet"]:
        sheet()
    elif len(argv) == 2 and argv[0] == "palette":
        P, base = palette(argv[1])
        print(base, {k: tuple(int(round(float(c) * 255)) for c in v) for k, v in P.items()})
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main(sys.argv[1:])

