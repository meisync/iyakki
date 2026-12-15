#!/usr/bin/env python3
"""Make the Android launcher icons and the page's logo from the IYAKKI emblem (crates/iyakki-shell/assets/logo.png, the picture the OS
shows; drawn by dist/brand/draw-logo.py). Nothing else is read; the same files come out on every run.

    python3 dist/mobile/make-icons.py RES_DIR ASSETS_APP_DIR

Writes into RES_DIR: mipmap-<density>/ic_launcher_foreground.png (the adaptive icon's front layer: the emblem inside the safe middle
of 108 dp), mipmap-<density>/ic_launcher.png and ic_launcher_round.png (for launchers without adaptive icons), and
mipmap-anydpi-v26/ic_launcher.xml and ic_launcher_round.xml (the adaptive icon: that front layer on the colour ic_launcher_background
of res/values). Writes ASSETS_APP_DIR/logo.png for the page header. Needs Pillow, like the other brand scripts.
"""
import os, sys
from PIL import Image, ImageDraw

HERE = os.path.dirname(os.path.abspath(__file__))
LOGO = os.path.join(HERE, "..", "..", "crates", "iyakki-shell", "assets", "logo.png")
BACK = (20, 24, 31, 255)  # the same dark as res/values ic_launcher_background
DENSITIES = {"mdpi": 1.0, "hdpi": 1.5, "xhdpi": 2.0, "xxhdpi": 3.0, "xxxhdpi": 4.0}
ADAPTIVE = """<?xml version="1.0" encoding="utf-8"?>
<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">
    <background android:drawable="@color/ic_launcher_background" />
    <foreground android:drawable="@mipmap/ic_launcher_foreground" />
</adaptive-icon>
"""


def emblem(side):
    """The emblem cut to what is drawn, scaled to fit a square of `side`, centred, on nothing."""
    logo = Image.open(LOGO).convert("RGBA")
    logo = logo.crop(logo.getbbox())
    k = side / max(logo.size)
    logo = logo.resize((max(1, round(logo.width * k)), max(1, round(logo.height * k))), Image.LANCZOS)
    out = Image.new("RGBA", (side, side), (0, 0, 0, 0))
    out.alpha_composite(logo, ((side - logo.width) // 2, (side - logo.height) // 2))
    return out


def on_shape(side, round_shape):
    """The emblem on the dark background: a rounded square, or a circle."""
    ss = 4
    mask = Image.new("L", (side * ss, side * ss), 0)
    d = ImageDraw.Draw(mask)
    if round_shape:
        d.ellipse((0, 0, side * ss - 1, side * ss - 1), fill=255)
    else:
        d.rounded_rectangle((0, 0, side * ss - 1, side * ss - 1), radius=side * ss // 5, fill=255)
    mask = mask.resize((side, side), Image.LANCZOS)
    out = Image.new("RGBA", (side, side), (0, 0, 0, 0))
    out.paste(Image.new("RGBA", (side, side), BACK), (0, 0), mask)
    inner = round(side * (0.62 if round_shape else 0.70))
    out.alpha_composite(emblem(inner), ((side - inner) // 2, (side - inner) // 2))
    return out


def main():
    res, assets = sys.argv[1], sys.argv[2]
    for name, k in DENSITIES.items():
        d = os.path.join(res, "mipmap-" + name)
        os.makedirs(d, exist_ok=True)
        # the adaptive layer is 108 dp; launchers may cut all but the middle 66 dp, so the emblem stays inside 60 dp
        layer = round(108 * k)
        inner = round(60 * k)
        fg = Image.new("RGBA", (layer, layer), (0, 0, 0, 0))
        fg.alpha_composite(emblem(inner), ((layer - inner) // 2, (layer - inner) // 2))
        fg.save(os.path.join(d, "ic_launcher_foreground.png"), optimize=True)
        on_shape(round(48 * k), False).save(os.path.join(d, "ic_launcher.png"), optimize=True)
        on_shape(round(48 * k), True).save(os.path.join(d, "ic_launcher_round.png"), optimize=True)
    d = os.path.join(res, "mipmap-anydpi-v26")
    os.makedirs(d, exist_ok=True)
    for f in ("ic_launcher.xml", "ic_launcher_round.xml"):
        with open(os.path.join(d, f), "w") as out:
            out.write(ADAPTIVE)
    os.makedirs(assets, exist_ok=True)
    emblem(160).save(os.path.join(assets, "logo.png"), optimize=True)


if __name__ == "__main__":
    main()
