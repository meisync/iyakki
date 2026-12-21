# The full web engine on the Raspberry Pi 5 (F-BROW-106): design

**For:** the lead who tests and merges this lane, and whoever makes the first aarch64 build. **You will get:** what blocks the engine on the
Pi 5 today, how the engine is built, packaged, delivered at a person's click, started and limited, which graphics path it uses, the size
budget, the licence table, what was tested where, and the exact commands for the parts that need a builder or the board.
Written 2026-12-14 (lane `alpha.17/i5-browser`). Blockers: KI-16401 to KI-16412. Older documents this builds on:
[FULL-BROWSER.md](../FULL-BROWSER.md) (the engine and its helper), [WEB-ENGINE-SERVED-PLAN.md](WEB-ENGINE-SERVED-PLAN.md) (the core serves the
engine to the UI program), [REMOTE-PATCH.md](REMOTE-PATCH.md) (root layers), `crates/iyakki-drivers/src/apply.rs` (the link farm of driver packs).

## 1. What is there today, and what blocks it

Read on the board on 2026-12-14 with read-only developer commands (`iyakki dev info`, `dev state`, `dev shell --system`): Raspberry Pi 5,
16 GB, image 0.1.0-alpha.12 `rpi5-aarch64`, kernel 6.12 with `vc4-drm` (HDMI) and `v3d`, `/dev/dri/renderD128`, sound cards `vc4-hdmi-0/1`,
no touch device, root = an overlay in RAM over the image with 8 patch layers from the data volume, data volume ext4 with 58 GB free, libc musl
(`/lib/ld-musl-aarch64.so.1`). Of the engine there is nothing: no helper, no WebKit, no C++ runtime, no GStreamer, no Mesa, no fonts.

| # | Blocker | KI |
|---|---|---|
| 1 | The aarch64 recipe (`build.sh rpi5web`) was never built | KI-16401 |
| 2 | The browser package of F-BROW-40 is the helper alone; a default image has none of the 330 MB of libraries it needs | KI-16402 |
| 3 | WebKit's own program paths are compiled in: it must sit at `/usr/libexec/wpe-webkit-2.0`, not in a data folder | KI-16403 |
| 4 | The developer patch pack is too small for it (200 files, 128 MB) | KI-16404 |
| 5 | The safe-graphics code did not see a board's graphics (no PCI vendor file): fixed in code, not run | KI-16405 |
| 6 | Sound through the HDMI cards from the engine is untried | KI-16406 |
| 7 | No touch device on the test board | KI-16407 |
| 8 | Size: it cannot be in the boot volume or the default image | KI-16408 |
| 9 | Licences: LGPL parts; who publishes it is the owner's decision | KI-16409 |
| 10 | No aarch64 Linux builder is set up | KI-16410 |
| 11 | WebKit's own sandbox is off (as on x86_64) | KI-16411 |
| 12 | The delivery by links is tested on folders only | KI-16412 |

## 2. How the engine is built for aarch64

The engine is not built by IYAKKI's Rust workspace: it is WPE WebKit, GStreamer, Mesa and their libraries built by Buildroot, plus our small C
helper (`dist/webview/wpe-helper`). The recipe is the existing variant `rpi5web` (the Pi 5 image recipe + `iyakki_web.fragment` +
`iyakki_web_rpi5.fragment`). The same Buildroot, the same musl toolchain and the same package versions as the Pi image make the libraries fit
the image's libc and base libraries.

**Where.** On a native aarch64 **Linux** system, never on the x86_64 build PC (it runs the gate) and not under emulation (WebKit under an
emulated CPU takes days). macOS cannot run Buildroot, so on an Apple Silicon Mac the builder is a Linux guest (the VM recipe of F-APPLE-02, or
Lima, which one of the two Macs has); on k3s it is a Job on an aarch64 node (the Pi 5 itself has k3s, 4 cores and 16 GB: slow, but it works
and needs no other machine). Needs about 40 GB of disk, 16 GB of RAM (`JOBS=4` on the Pi), several hours the first time.

**Two builds, one difference.** `dist/webview/build-engine-aarch64.sh --version V` (refuses anything but aarch64 Linux with status 3,
before anything is built):

1. `ARCH=aarch64 dist/buildroot/build.sh rpi5` into `target/buildroot-rpi5-aarch64` (a finished build is not started again);
2. `ARCH=aarch64 dist/buildroot/build.sh rpi5web` into `target/buildroot-rpi5web-aarch64` (`--v3d` adds `WEB_V3D=1`, section 5);
3. `dist/webview/make-engine-layer.sh` runs `make-engine-layer.py` over the two `target/` trees and then `iyakki engine-layer build`.

`make-engine-layer.py` takes every file and relative link of the web tree that the base tree does not have **and** that lies in a place
the device accepts (section 3). What it does with the rest:

* a new path outside those places (programs in `/usr/bin`, udev rules, settings in `/etc`) is **left out and listed** in the report;
* a path the base has with the same content is the image's and is skipped; a path the base has with **other** content stays the image's
  too and is listed (the device never replaces a file of the image); `--strict` makes that a failure;
* a shared library the web build keeps in `/lib` that a file of the layer asks for (libudev, asked for by libinput) is **carried in
  `usr/lib/`**, where the loader finds it as well;
* the script reads the dynamic section of every program and library of the layer itself (no `readelf` needed): a library that neither
  the layer nor the base has is a **failure**, except for the inactive audio and video bridge, which waits for its add-on by design;
* with the builds' `legal-info` folders the licence texts of every package the web build has and the base has not, and the web build's
  package list, go in under `usr/share/doc/iyakki-browser-engine/`; an archive that is signed for a store must have them;
* failures: more than 1800 files or 900 MB, a missing must-have (the helper, a `libWPEWebKit-*` library, `WPEWebProcess`,
  `WPENetworkProcess`), a helper that is not a program for the named architecture, a set-user-id, set-group-id or world-writable file,
  something that is neither a file nor a link.

The archive is `engine.tar.zst`, made reproducibly (names in order, no time, no owner, modes 0644 or 0755). `iyakki engine-layer build`
then unpacks it into a scratch folder, applies **the device's own check** (`enginelayer::check_tree`), measures size, count and checksum,
and only then signs the description: a layer a device would refuse is never signed. `iyakki engine-layer check` does the same without a key.

A dry run of the script's decisions over the x86_64 `web` and `libre` trees on the build PC (2026-12-14, read only, nothing written;
the two trees were not built from the same commit, so the count of "other content" paths is not meaningful): 1196 entries, 533 MB
unpacked, licence texts of 60 packages, libudev carried, no failure. It is the only real data so far; no aarch64 web tree exists yet.

## 3. How it is packaged and delivered: the engine layer

A **signed component, downloaded at the person's click, never shipped by us in an image**:

```
<store>/browser/<arch>/engine.json       the signed description (purpose `enginelayer`, the store's key)
<store>/browser/<arch>/engine.tar.zst    the archive
```

`engine.json` names: name `iyakki-browser-engine-layer`, format 1, version, arch, libc (`musl`), archive size and SHA-256, unpacked size, file
count, the engine (`wpewebkit 2.50.5`), the graphics drivers inside (`software`, later also `v3d`), the SPDX list of licences, where the source
offer is, the image release it was built against, the two permissions (`net.connect`, `speaker.play`, the same as F-BROW-40; a description
that asks for more is refused even when signed), the key and the signature. It is written by `iyakki engine-layer build` (the key file is
read, never printed; `dist/webview/make-engine-layer.sh` calls it).

**On the device** (`crates/iyakki-agent/src/enginelayer.rs`), after the person approved the card:

1. the description is read from the store **the person added and pinned** (never a built-in address) and checked against the pinned key,
   this machine's architecture and libc, and the caps;
2. the data volume must have room for the archive and the unpacked files side by side, plus 64 MB;
3. the archive is streamed to `<data>/addons/browser-engine/<version>/engine.tar.zst.part`, its size and SHA-256 are checked;
4. it is unpacked by our own tar and zstd reader into `.../<version>/tree/` and **every entry is checked again on the device**: only plain
   files, folders and relative links that stay inside the tree; only the allowed places (`usr/lib/`, `usr/libexec/`, `usr/share/`,
   `etc/fonts/`, and never `usr/lib/modules`, `usr/lib/firmware`, `usr/libexec/iyakki/` except the helper and the screen portal,
   `usr/share/iyakki/` except the graphics marker, `usr/lib/iyakki/` except the web extension); no set-user-id, set-group-id or world-writable file; the count and the bytes are those of
   the signed description; the must-have files are there; the helper is an ELF program for this machine;
5. `current` is switched last; a failure at any step leaves the old version (or nothing) and no part file;
6. the engine is **linked into the running root** (below), so the Browser can use it without a restart.

**Why links, and why they are safe.** WebKit must be at its built paths (KI-16403). The root of an IYAKKI system is RAM over the image, so a
link made there is gone at power-off: the same reason driver packs are a link farm rebuilt at every start (`iyakki-drivers/src/apply.rs`).
The engine does the same, file by file: folders are made as real folders (a link to a whole folder would let anything written there
later land inside the component), and for every file of the tree whose path does **not exist** in the root one link is made. A link of
the tree (`libfoo.so.1 -> libfoo.so.1.2`) is copied as the same relative link, so it resolves among the root's own paths. A path that
exists is never touched: the image always wins, so the layer cannot replace `/usr/bin/iyakki`, a library of the image or a setting. The
links the component made are written to a record in RAM (`/run/iyakki/browser-engine.links`): that record, not a guess from link
targets, says what is the component's, so an update replaces its own stale links and nothing else. At every start `late_boot` calls `enginelayer::link_at_boot` (bounded, never fatal,
one log line). Removing the component with the chat tool removes exactly the recorded links, then the folder. The Store's Remove button deletes the
folder; the links then point nowhere, the engine counts as absent at once, and they are gone at the next start (KI-16413). The helper then sits at
`/usr/libexec/iyakki/webview-helper`, the place the image variants use, so **nothing else changes**: `webengine::embedded_helper`,
the served engine of the UI program, the Browser on the SDK, MEDIA's video view and the assistant's browser tools find it as they do on x86_64.

An alternative was weighed and not taken: putting the engine into `iyakki/patches/active` as a first-stage overlay layer. It works without
links, but it depends on the lean boot (the full boot does not use layers), takes one of 16 layer places, puts the engine under the
three-failed-starts switch of the patches, and a layer the system started with cannot be deleted until the next start.

The one-file browser package of F-BROW-40 stays for images that already carry the libraries (a `web` image built with
`BR2_PACKAGE_IYAKKI_WEBVIEW_HELPER_PACKAGE_ONLY=y`). The device chooses: the image has `libWPEWebKit` of its own, so the helper package; it
has not, so the engine layer. The Store card, the Install button and the chat tools are the same for both. An image without the
libraries never gets the one-file package (it could not start, KI-16402): when the pinned store has no whole engine for the machine,
the install is refused with that reason and nothing is kept.

## 4. Start, stop, profile, permissions: everything through the core

Nothing new starts the engine: the existing path does (`webengine::helper_env`, the `iyakki-webview` client, the served sessions of
`WEB-ENGINE-SERVED-PLAN.md`). What the core gives and takes:

| Thing | Who decides | Record |
|---|---|---|
| Install or update the engine | the person, on the card (size, licences, the two permissions, what it replaces); the chat tool `browser_package_install` always asks | audit `browser.engine.install` |
| Remove | the person; `browser_package_remove` always asks | audit `browser.engine.remove` |
| Status | free: `browser_package_status` (installed version, linked or not, graphics path, what the store offers with `check`) | none |
| Links in the root | the core alone (install, every start, remove); never over an existing path | log line, audit on install and remove |
| Start of a helper for a tab | the Browser (F), the account's host policy first and for every address after | audit `browser.full` (existing) |
| Profile (cookies, sign-ins) | per person, `/var/lib/iyakki/web-profile/<user>`, mode 0700; protect-browser-data (F-VAULT-06) as on x86_64 | existing |
| Camera, microphone, screen of a page | the page permission cards (existing) | existing |
| Graphics path | the core (`webgraphics`, section 5); Settings, Browser graphics | engine log, audit when it changes |

The engine gets a small environment of its own (no inherited variables), network and sound, and no other access (KI-16411 says what that
does not give: WebKit's own sandbox is off).

## 5. Graphics: software now, V3D as an opt-in build

**Decision: llvmpipe (software) is the default on the Pi 5.** Four Cortex-A76 cores draw pages well enough for a first working browser
(x86_64 measured 28 pictures a second for a VP9 video in QEMU on four cores; the Pi is unmeasured), it is the path every other machine has
proven, and a wrong picture from an untried GPU driver is worse than a slow one.

* Code (this lane): `kernelfacts::drm_board_drivers` names the cards that have no PCI vendor file by their kernel driver (`vc4-drm`, `v3d`);
  `webengine::force_software_gl` says software when a board card is present and the engine's marker (`/usr/share/iyakki/web-gl-drivers`, inside
  the layer) does not name its driver. So `LIBGL_ALWAYS_SOFTWARE=1` and the thread count are set on the Pi, and the status line says why.
* **V3D (GLES 3.1 on the Pi's VideoCore VII)** is an opt-in build: `WEB_V3D=1 ARCH=aarch64 dist/buildroot/build.sh rpi5web` appends
  `iyakki_web_rpi5_v3d.fragment` (Mesa's `v3d` and `vc4` drivers) and the marker then reads `software v3d`; the automatic mode then uses the
  card and the freeze fall back of `webgraphics` protects it as on a PC. It becomes the default only after a board run shows correct pages
  (F-BROW-110). The helper renders offscreen into shared memory, so V3D would speed up WebKit's compositing and WebGL, not the copy to the
  screen.
* Video decoding stays software (VP9, AV1 through dav1d, Opus, Vorbis); the Pi 5 has no hardware decoder for them that GStreamer could use
  here except HEVC, which the engine does not offer.

## 6. Size budget

| Part (x86_64 web build, measured) | MB |
|---|---|
| `libWPEWebKit-2.0.so` | 115 |
| `libLLVM` (Mesa's software renderer) | 96 |
| `libgallium` (Mesa) | 34 |
| ICU data | 32 |
| fonts (Liberation, DejaVu, Noto) | 15 |
| GStreamer plug-ins | 9 |
| the rest (GLib, libsoup, codecs, the C++ runtime, helper) | about 30 |
| **unpacked** | **about 330** |
| **as `engine.tar.zst`** (estimate, not measured) | **100 to 130** |

Caps in code: 400 MB download, 900 MB unpacked, 1800 files; free space needed: twice the unpacked size plus 64 MB. The default image grows by
nothing. RAM: the libraries are read from the data volume (page cache), not copied into the RAM root; a web process uses 0.3 to 1.1 GB
(measured on x86_64), which a 4 GB Pi 5 can hold for one or two tabs and the 16 GB test board easily.

## 7. Licences and who publishes

| Part | Licence | How it reaches the person |
|---|---|---|
| The helper, the GStreamer glue plug-ins of `dist/webview/wpe-helper` | Apache-2.0 (ours) | in the layer |
| WPE WebKit | LGPL-2.1-or-later and BSD-2-Clause | in the layer; a separate program, never linked |
| libwpe, WPEBackend-fdo | BSD-2-Clause | in the layer |
| GStreamer and its plug-ins, glib-networking, GLib, libsoup | LGPL-2.1-or-later | in the layer |
| Mesa | MIT | in the layer |
| LLVM | Apache-2.0 WITH LLVM-exception | in the layer |
| ICU | Unicode-3.0 | in the layer |
| libvpx, dav1d, Opus, Vorbis | BSD-3-Clause, BSD-2-Clause | in the layer |
| Fonts: Liberation, Noto, DejaVu | OFL-1.1, Bitstream-Vera | in the layer |
| The C++ runtime of gcc | GPL-3.0-or-later WITH GCC-exception-3.1 | in the layer |
| H.264 and AAC (FFmpeg) | not in the layer | the separate audio and video add-on, as on x86_64 |

Rules kept: nothing of it is in the default image or linked into an IYAKKI program (LICENSING.md item 9); every licence text is inside the
layer; the build's `legal-info/` (sources of the LGPL parts) is the source offer and is published beside the archive; the card shows the
licence list before the click; row `browser-engine-layer` in `legal/downloads.txt`.

**Open questions for the owner.** (1) Who publishes the layer: the official store (then the source offer is ours to keep available), or only
private stores for now (the code's state: no built-in address). (2) May the Pi 5 image carry a pinned official store key so the card works
without the person adding a store. (3) V3D by default after one good board run, or stay on software until a second board confirms.

## 8. What can be tested where

| Part | Where | State |
|---|---|---|
| Description, signature, caps, path rules, unpack checks, links, update, remove, boot links | unit tests on folders, a Mac build host (`mcargo`) | run in this lane |
| Chat tools and the Store install job choosing the layer | unit tests with a fake store | run in this lane |
| Board graphics choice | unit tests on a fake `/sys` | run in this lane |
| The layer builder (difference, pruning, refusals, reproducible archive) | `python3 dist/webview/test_make_engine_layer.py` (any host; no build) | run in this lane |
| The aarch64 build of the engine | an aarch64 Linux builder | **not run** (F-BROW-107) |
| Install by click, links on the real root, a site, scroll, cookies, restart | the Pi 5 | **not run** (F-BROW-108) |
| Video with sound over HDMI | the Pi 5 | **not run** (F-BROW-109) |
| V3D | a `WEB_V3D=1` build and the Pi 5 | **not run** (F-BROW-110) |
| Touch | a Pi 5 with a touch display | **not run** (F-BROW-111) |

## 9. Commands for the parts that were not run

Build (on the aarch64 Linux builder, in a checkout of this branch; `KEY` is the store's signing key file, kept outside the repository):

```
sh dist/webview/build-engine-aarch64.sh --out /build/engine --jobs 4
sh dist/webview/make-engine-layer.sh --base /build/engine/base/target --web /build/engine/web/target \
     --legal /build/engine/web/legal-info --arch aarch64 --version 2026.12-1 --key-file "$KEY" --out /build/engine/store --iyakki PATH/iyakki
```

The result is `/build/engine/store/browser/aarch64/engine.json` and `engine.tar.zst`; put the folder on the private store the Pi 5 has
pinned. On the Pi 5 (developer commands from the paired computer; read `dev state` before every input):

```
iyakki dev --device pi5 state                         # Home, signed in
# Store, Setup, "Full web engine", Install, confirm the card   (or in CHAT: "install the full web engine")
iyakki dev --device pi5 shell --system -- ls -la /usr/libexec/iyakki/webview-helper /usr/libexec/wpe-webkit-2.0
iyakki dev --device pi5 logs --system | grep -i "browser engine"
# Browser: example.org, F; then a video page; then restart and open it again
```

## 10. A private store over https that no public authority signs (F-STORE-11)

The engine is read only from a store source the person pinned, over https. A store on the LAN usually has a self-signed or private-CA certificate, which the
public roots refuse. The Store therefore pins the server's certificate beside the catalog key, per source.

Serve a test store (on the AMD PC or a Mac; the store server makes its own self-signed identity when it is started with `--tls`, see docs/development/STORE-SERVER.md,
or use any https server whose self-signed certificate has the host's IP or name as a subject alternative name and `basicConstraints=CA:FALSE` (a CA certificate is refused as a server certificate, KI-16421; the server must also send a TLS close_notify):

1. Put the engine folder (`browser/aarch64/engine.json`, `engine.tar.zst`, section 9) and a signed `catalog.json` under the server's root.
2. On the Pi 5, Store, Settings, Add a catalog: type `https://<host>:<port>/`. The card shows two fingerprints: the catalog key's and, as a second line, the
   certificate's (subject, expiry, SHA-256). Compare both with what the store's owner gave you; the yes pins both.
3. Install the engine as in section 9. A different certificate at that address later is refused with "this store's certificate is not the one you trusted"; pin
   the new one with the chat tool `store_tls_pin_set` (give the `id` from `store_settings`, then the fingerprint the owner gave you). Without a fingerprint the tool only shows what the server presents.

Plain http stays refused for the engine, and a store behind a public certificate needs no pin. Not yet proven on a real Pi 5.
