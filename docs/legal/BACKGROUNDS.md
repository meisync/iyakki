# Look backgrounds: where the pictures come from

**For:** the owner and anyone who checks the licences of what ships.
**You will get:** how each Look gets its background and the provenance record of the pictures.

## What shows

* While a Look is chosen and the person has not chosen a wallpaper of their own ("Theme default"), the screen shows the background of the Look.
* **Main route:** a picture drawn for the Look: `dist/brand/backgrounds/<look key>.jpg`, 2560 x 1600 baseline JPEG, compiled into the shell and decoded by the in-house JPEG decoder. At run time it is covered over the screen around a focal point, softened towards the Look's ground, and every pixel is held to the contrast the Look's ink needs (text 7:1, muted and dim 4.5:1, accent 3:1; `iyakki_uikit::lookbg::render_from_master`), so no picture can make the screen unreadable.
* **Fallback:** a background drawn in-house from the Look's own palette (`iyakki_uikit::lookbg`, deterministic, no picture), used for a Look that has no picture (a custom Look with colours of its own) and when a picture cannot be decoded. The Settings line and the assistant say which one shows; a picture that cannot be used is written to the access log.
* The person's own choice (Plain, a drawn wallpaper, their own image) always wins and is never replaced by a Look change.

## Where the pictures come from (2026-11-29)

**Made by the repository's own code. No AI image model, no third-party image, no download.** Owner decision 2026-11-29: the model first tried (SDXL, CreativeML Open RAIL++-M) is not under a permissive licence, so no AI model is used. The eight pictures are drawn by `dist/brand/make-look-backgrounds.py`:

* Value noise, fractal noise and domain warping (aurora ribbons and silk folds), cloth shading with a luminous edge, layered ridgelines with mist and pines (a hand-written ridge function), wave bands with a sun reflection, bokeh discs, technical line art drawn with supersampling (isometric blocks, circles, bolt circle, hatching, dimension lines with ticks; no letters), paper fibres and creases, film grain and a vignette.
* Everything is integer-seeded (`numpy.random.default_rng(seed)`), so the same code and the same palettes give the same pixels. Seeds are in the `MAKERS` table of the script.
* **Colours come from the Look.** The script reads `crates/iyakki-uikit/skins/<key>.look` (and the base theme in `theme.rs`, `ui.rs` and `fx.rs` for what the file leaves out); a palette change and a re-run give new art in the new colours. Version 2 (2026-11-29) draws every picture directly inside the luminance range in which the Look's text (7:1), muted and dim (4.5:1) and accent (3:1) colours keep their contrast (`tone()`: a colour direction at a chosen luminance), instead of squeezing a finished picture into a narrow band; the last step (`fit`) only soft-clips what is left outside, with a small margin for grain and JPEG. The shell's own clamp (`iyakki_uikit::lookbg::render_from_master`) stays as the safety net. A light Look can only be light (luminance at least 0.64 to 0.70) and a dark one only dark (at most 0.045 to 0.054), so depth there comes from hue, chroma and structure; the few bright marks of a dark picture (stars, blueprint ink, bokeh cores) are added after the fit and stay under 3 percent of the pixels, which the shell clamp softens on screen. A test counts the pixels the clamp would still touch (at most 3 percent); the generator prints the same figure.
* The 3840 x 2400 master is drawn first; the shipped 2560 x 1600 file is made from it (Lanczos, anti-aliased) with its own film grain, written as a baseline JPEG, quality 88, 4:2:0.
* **Licence:** the pictures are the output of this repository's code and carry the repository's licence. No third-party image or model is used or shipped.
* **Tool dependencies:** numpy (BSD-3-Clause) and Pillow (HPND), used only on the development machine to run the script. They are not part of any image or release, so no entry in `THIRD-PARTY-NOTICES` is needed (none).
* Sizes: 150 to 780 KB each (the dark smooth ones are the smallest); the eight together are about 3.5 MB of the image. The 3840 x 2400 files stay in the work folder (decoding and holding 9 million pixels in the shell would cost more than the extra detail is worth).

To redraw: `python3 -m venv --system-site-packages ~/iyakki-work/venv-art`, then `~/iyakki-work/venv-art/bin/python dist/brand/make-look-backgrounds.py all` (one Look: `make <key>`), look at `~/iyakki-work/backgrounds/art/contact-sheet.png`, commit the changed JPEGs.

## Provenance table

| Look key | Generator | Seed | Master | Shipped file | Size | Date |
|---|---|---|---|---|---|---|
| material-light | `make-look-backgrounds.py` v2 (aurora ribbons with bright rims, striation, glints, light rays) | 11 | 3840x2400 | `dist/brand/backgrounds/material-light.jpg` | 590 KB | 2026-11-29 |
| material-dark | same, v2 (indigo and violet silk, luminous fold edges, stars) | 23 | 3840x2400 | `material-dark.jpg` | 154 KB | 2026-11-29 |
| material-green | same, v2 (dawn valley, nine ridges, mist, sun rays) | 37 | 3840x2400 | `material-green.jpg` | 539 KB | 2026-11-29 |
| material-gold | same, v2 (golden silk, fine dust and glints) | 41 | 3840x2400 | `material-gold.jpg` | 626 KB | 2026-11-29 |
| blueprint | same, v2 (technical sheet: frame, title blocks, isometric parts, dimensions) | 53 | 3840x2400 | `blueprint.jpg` | 539 KB | 2026-11-29 |
| calm | same, v2 (still sea, sun path, layered waves) | 61 | 3840x2400 | `calm.jpg` | 594 KB | 2026-11-29 |
| glass-night | same, v2 (night glass, large and fine bokeh, light streaks) | 73 | 3840x2400 | `glass-night.jpg` | 190 KB | 2026-11-29 |
| paper | same, v2 (warm paper, fibres, folds, shadow gradient) | 89 | 3840x2400 | `paper.jpg` | 776 KB | 2026-11-29 |

Not yet checked on a real screen.
