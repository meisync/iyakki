# Where the Test column stands and what blocks each rung

**For:** the owner and the lanes that write tests. **You will get:** the counts per rung, the rows below 50 sorted by what blocks them, and the backlog for the rungs above.  Written 2026-11-25 from FEATURES.md (the numbers change when the matrix does; regenerate with `python3 dist/features/test-pending-map.py`).

## The rungs (from the iyakki-feature-rows rules)

| Test | What it means | Rows now |
|---|---|---|
| 0 | nothing run | 31 |
| 30 | parts or fakes | 61 |
| 50 | ceiling for fakes-only tests | 838 |
| 70 | against the real thing in part: two passing runs from two different runs on the image commit, nothing uncovered | 522 |
| 100 | a real run | 432 |

Average Test over the 1884 rows that are not deprecated: 65.5%. To reach 75% about 900 rows would have to move from 50 to 70 (20 points each).

## Below 50: 92 rows

### A. Planned: nothing built yet (16)

* `F-ARCH-08` 0/0: A separate tile crate for faster builds (measured gain small: 9 to 14 s)
* `F-BOOT-11` 0/0: Secure Boot, route 2: our own `shim` signed by Microsoft (shim-review), so no key enrolment is needed
* `F-BOOT-43` 0/0: KV260 card boot menu: the generated IYAKKI `extlinux` menu (normal, SSH diagnostics, recovery, display-tree ch
* `F-BOOT-44` 0/0: aarch64 loader (`aarch64-unknown-uefi`, builds and boots in QEMU `virt` today): proof on the real boards is th
* `F-BOOT-45` 0/0: Raspberry Pi 5: the loader card variant (`make-arm-variant.sh`: firmware starts `u-boot.bin`, U-Boot starts th
* `F-BOOT-47` 0/0: Universal boot card: one image that starts on UEFI firmware (the loader as `EFI/BOOT/BOOT*.EFI`) and on U-Boot
* `F-BOOT-48` 0/0: One aarch64 image for the ARM boards (Raspberry Pi 5, AMD Kria KV260, Apple Silicon VM): a shared root and one
* `F-BOOTARM-06` 0/0: Wire the generator and the U-Boot button into the products: the baseline image scripts and `iyakki-usb` call `
* `F-BROX-26` 0/0: The shell and the in-house engine use `Accel` (F-BROX-23) for their own expensive passes (layer blits, picture
* `F-CAM-22` 0/0: Stereo camera tools: two cameras or a side-by-side device shown together, left/right pair capture, a calibrati
* `F-CAN-01` 0/0: CAN and CAN FD tools (CANivore and other SocketCAN adapters): core `CanFacet` with a fake, a CAN page (interfa
* `F-GPIO-01` 0/0: GPIO configuration with a quick install: core `GpioFacet` over `/dev/gpiochipN` with per-board line-name table
* `F-KV260-05` 0/0: KV260 vision acceleration through the DPU in the programmable logic: the design and firmware files are downloa
* `F-LIFE-18` 0/0: Players and capture after a real suspend are checked on hardware and fixed (P-04, P-16, P-17)
* `F-RPI-06` 0/0: Raspberry Pi 3 "IYAKKI lite" (headless, 1 GB): design only in RASPBERRY-PI-PLAN.md sections 5 and 13.2; the bo
* `F-RPI-07` 0/0: Raspberry Pi running-system pieces, each with a chat tool and an approval: install the `rpi5-wifi` pack from t

### B. Visible-part sub-rows: a QEMU scenario can prove the page (scenario exists or is written, not yet run twice) (8)

* `F-A11Y-02a` 100/0: Screen reader mode, visible part: Settings, Accessibility offers the Screen reader switch
* `F-BROX-25a` 100/0: Graphics acceleration switches, visible part: Settings, Browser, Graphics shows the acceleration choice
* `F-DISP-14a` 100/0: Screen resolution choice, visible part: Settings, Displays (administrators) is a page of its own
* `F-LAUNCH-06a` 100/0: Home screen wallpaper, visible part: Settings, Appearance shows the wallpaper choice
* `F-LAUNCH-12a` 100/0: Top bar from the Look, visible part: Settings, Appearance is the page where the Look's top bar items are chose
* `F-LAUNCH-20a` 100/0: Top bar button order, visible part: Settings, Appearance is the page where the right-hand bar buttons are list
* `F-NET-07a` 100/0: Settings Network Wi-Fi, visible part: Settings, Network (administrators) is a page of its own
* `F-SDK-215a` 100/0: Sources of app.permissions, visible part: Settings, Apps access is a page of its own

### C. Needs real hardware or a person at a machine (a fake cannot reach 50) (36)

* `F-APPLE-03` 45/30: Apple Silicon, native Asahi Linux variant for M1 and M2
* `F-BOOT-01` 100/30: Boot on real PCs: test matrix (UEFI/BIOS laptops, desktops, mini PCs) and a hardware compatibility list
* `F-BOOT-06` 100/30: Touch screens: multi-touch-only panels, first finger drives the pointer, tap lands at the finger's position
* `F-BOOT-12` 100/30: Secure Boot, route 3: enrol our key directly in the PC's firmware (no shim) on machines that allow custom keys
* `F-BOOTARM-05` 100/0: First-boot guides for the two loader variants (`docs/BOARD-RPI5-LOADER.md`, `docs/BOARD-KV260-LOADER.md`: what
* `F-BROW-55` 100/30: Blocking in the full web engine (WPE WebKit): the same rules written as WebKit's content-blocker JSON (blocks,
* `F-BROW-59` 100/30: Web helper paints on the GPU when it can: EGL display on the render node (GBM), fdo initialised for EGL, finis
* `F-BROW-60` 100/30: Page fullscreen in the full web engine (YouTube's button, F, double click): the helper installs the WPE fullsc
* `F-BROW-77` 100/30: Microphones for pages in the full web engine on a real sound card (`dist/webview/wpe-helper/micshare.c` + `mic
* `F-DEV-18` 100/30: One-cable link, why no other computer is seen (`iyakki_agent::directlink::tb`, `checks::watch`): the computer'
* `F-GEMVOICE-08` 100/30: EXPERIMENTAL. Gemini voice assistant, what is left of the shell side: a press-to-talk RELEASE (the shell sees 
* `F-HW-02` 100/30: Real microphone / camera capture (cpal, v4l features)
* `F-INST-12` 100/30: Window installer and planner on Windows and macOS hosts
* `F-INST-28` 100/30: aarch64 installer: install the aarch64 image to a disk from the booted stick (the aarch64 image has no data pa
* `F-INST-29` 100/30: Legacy BIOS boot on 4096-byte-sector (4Kn) disks: the BIOS option of the planner (`--bios`) for a shared disk 
* `F-KBD-11` 100/30: T2 MacBook keyboard, trackpad and Touch Bar (MacBookPro16,2 measured): `hid-apple` (keyboard, loaded by the HI
* `F-KV260-04` 100/0: First boot on a real KV260: one-page owner guide (`docs/BOARD-KV260-FIRST-BOOT.md`: card, serial settings, wha
* `F-LIFE-14` 100/30: Music pauses when a Bluetooth headset disconnects instead of moving to the room speakers (P-05)
* `F-LOSS-06` 100/30: Real-hardware proof of the drive-loss path: pull the USB-C cable of the Samsung T7 on the MacBookPro16,2 for a
* `F-MODELHOST-01` 100/30: Model host on your network, guided page (Settings -> Models -> Mac / GPU host; Store → Setup → "Use a Mac's GP
* `F-NET-05` 100/30: Bluetooth userland (the umbrella over scanning and pairing, HID, tethering and the A2DP sink, which are the ro
* `F-PKG-07` 100/30: USB writer for Windows (raw disk access, volume locking, admin prompt)
* `F-PKG-08` 100/30: USB writer with a window (drag the image, pick the stick, one button)
* `F-PKG-14` 100/30: Run on other base operating systems: `dist/test-bases.sh` runs the static program on Alpine, Debian, Ubuntu, F
* `F-RPI-04` 100/30: Raspberry Pi 5 kernel and image recipe: the Raspberry Pi tree at a pinned tag (`dist/rpi/kernel.pin`, GPL-2.0,
* `F-RPI-08` 100/0: Raspberry Pi 5 first boot on the owner's 16 GB board with an SD card, a serial adapter and Ethernet: guide `do
* `F-SND-05` 100/30: Sound on the T2 MacBook's `aaudio` (period of one frame, 4 channels of 24-bit in 32, 48 kHz only): when `dmix`
* `F-SND-06` 100/30: T2 Mac browser sound and safe capture: the web engine plays through `iyakkiweb` (`linear` over `route` over th
* `F-UPD-30` 100/0: Hardware checklist for the update fault cases (`dist/autotest/checklists/F-UPD-30.json`, read by the Doctor ta
* `F-VOICE-04` 100/0: Verification on a real microphone and speaker
* `F-VOICE-20` 100/0: Verification of the VOICE tile and the system sounds on a real microphone and speakers (a USB microphone, HDMI
* `F-VOICE-24` 100/0: Verification of the voice recorder on a real microphone and speaker (a USB microphone, a five minute recording
* `F-VOICE-35` 100/30: EXPERIMENTAL (owner decision 2026-11-10: it stays experimental and labelled so until real voices and room nois
* `F-VOICE-43` 100/30: Alexa Voice Service provider behind the voice seam (LWA device linking, HTTP/2 with a downchannel, multipart R
* `F-VOICE-46` 100/30: EXPERIMENTAL (off by default, labelled so everywhere). Wake phrase refinements: a chime when it hears you, mis
* `F-VOICE-60` 100/30: EXPERIMENTAL. Wake phrase in browser sessions (the page's microphone) and while the Voice tile is open

### D. Needs a real service, engine build or cluster (9)

* `F-AI-02` 100/30: Live verification against OpenAI / Claude / Gemini
* `F-ASSIST-52` 100/30: EXPERIMENTAL, optional, off by default (owner request 2026-11-13). Google Gemini as the chat and tool-calling 
* `F-BROW-64` 100/30: Full web engine loads H.264/AAC from libraries the user downloads (not shipped): the engine finds the plugin a
* `F-BROW-72` 100/30: Build switch for camera, microphone, screen share and WebRTC in the full web engine: WEB_MEDIA=1 (default 0, l
* `F-BROW-73` 100/30: Mock devices and test pages for media: IYAKKI_WEBVIEW_MOCK_MEDIA=1 turns on the engine's mock capture devices 
* `F-BROX-21` 100/30: Full engine: a message on pages that only offer H.264 video (a black player today), and hardware H.264 decodin
* `F-BSHARE-04` 100/30: Shared build store on this PC's k3s (`dist/k8s/iyakki-store/`: namespace, quota, 10 GiB claim, optional static
* `F-CLOUD-76` 100/30: Cloud tenants, native tile connector (stage 2 of docs/development/CLOUD-MULTITENANT-PLAN.md): a tenant's tiles
* `F-MEDIA-12` 100/30: Download media from video sites through the optional yt-dlp extractor, fetched from the vendor at the person's

### E. Fakes-only tests may reach 50: tests exist but are not mapped or do not cover the whole row (candidates for the mapping pass) (23)

* `F-BROW-33` 100/30: Mail, documents and office web apps (Gmail, Outlook, Docs, Sheets, Notion, Slack) usable: the combination of F
* `F-BROW-99` 80/30: Script interpreter speed: cut the start-up script cost of heavy pages (about 1.5 s cached for YouTube on the d
* `F-BROX-15` 75/30: Browser speed: layout and style speed, and tuning of the full engine
* `F-BROX-23` 60/30: One graphics-acceleration abstraction for the shell and the in-house engine (`iyakki-uikit::accel`): a capabil
* `F-BROX-24` 90/30: Full engine: graphics acceleration parts decided in one place (`iyakki_shared::webaccel::plan`): compositing, 
* `F-CLIENT-09` 100/30: The window program carries the media half and tells the truth about the key, and the Mac says Cmd+V, EXPERIMEN
* `F-DISP-03` 100/30: KMS without a library (`display/kms.rs`): the DRM ioctls and structs written from the kernel's `drm_mode.h` (r
* `F-INST-15` 100/30: Install to disk copies from the disk the system is running from and lists every other disk, including a remova
* `F-LIFE-19` 100/30: Time to sync NTP on route return, SSH back-off reset, VPN roam with no uplink, chat stream idle timeout, firew
* `F-LIFE-20` 100/30: The remaining plain file writes of persistent state go through the atomic writer (P-14)
* `F-LINAPP-18` 100/30: Linux graphical programs: sound out of the sandbox and GPU access
* `F-LINAPP-19` 100/30: Linux apps: Debian base from a signed list (the release pin, then the signed Release file of the archive) inst
* `F-PKG-04` 100/30: `hw` image with firmware blobs for WiFi/NIC/GPU
* `F-QA-17` 100/30: Beta documents for a person outside the team: `docs/INSTALL-GUIDE.md` (which image for which machine, writing 
* `F-SDK-147` 100/30: Renderers for the media surface: the browser Canvas2D renderer and the client WASM engine draw the video pictu
* `F-SDK-19` 100/30: SAMPLE: the first app written only against the UI SDK (`iyakki-app-sample`, a to-do list; depends on `iyakki-u
* `F-SHELL-09` 100/30: Desktop window (egui) for development
* `F-SPLIT-02` 100/30: `iyakki dev push-apps --bin FILE [--target] [--against]`: the apps program as one hot-patch file, a binary del
* `F-STORE-05` 93/30: Encryption of the data volume (design: docs/development/DATA-VOLUME-ENCRYPTION.md). Slice 1 built: the pure `i
* `F-SYS-10` 100/30: SYSTEM tile: network bytes per host process (not only per container), by eBPF or conntrack accounting, and the
* `F-VOICE-08` 100/30: The word being said: `WordTimeline`/`WordClock` (pure, `wordtime.rs`) give the current word of a piece from th
* `F-VOICE-45` 100/30: Word times: native durations from the Indic text-to-speech models
* `F-WEBSVC-15` 100/30: Headless web service as an image: a Buildroot image (ISO or disk) with only the headless program, and a measur

## At 50: 838 rows

* **420** need a person or a real machine (Manual: needed): the ceiling for them is a person with the board, the microphone, the phone.
* **81** have a scenario file under `dist/autotest/scenarios/`: they rise to 70 when two runs pass on one image commit with nothing left uncovered (needs the gate image; the first batch of 63 ran 2026-11-24, 15 failed for scenario reasons and were edited 2026-11-25; none has been run again).
* **351** are Manual: none and have no scenario: the **scenario backlog**. By area (most first):

| Area | Rows | Area | Rows | Area | Rows |
|---|---|---|---|---|---|
| BROW | 32 | CORE | 19 | SDK | 19 |
| DRIVERS | 14 | FLOW | 13 | VOICE | 13 |
| CAM | 10 | K8S | 9 | BOOT | 9 |
| IDE | 8 | ROUTER | 8 | WEBDEV | 8 |
| INST | 7 | GIT | 7 | RADIO | 6 |
| RAG | 6 | TALES | 6 | ARCH | 6 |
| SHELL | 6 | DISP | 5 | DASH | 5 |
| WEB | 5 | UPD | 5 | LINAPP | 5 |
| SETUP | 5 | SND | 5 | VPN | 5 |
| HOTSPOT | 5 | NET | 4 | APPS | 4 |

## At 70: 522 rows

To reach 100 each needs a real run: **150** of them are marked Manual: needed (a person at the real machine), the others need a real service or a long soak.

## What moves the number, in order of cost

1. **Run the 81 existing scenarios twice on the gate image** (about +20 per row that passes): the scenarios exist, the image comes with the gate. Not run today for lack of the image.
2. **Map the tests of category E to their rows and raise 30 to 50 where the tests cover the whole row**: a few hours of review, at most the 23 rows of category E (about 0.24 points, and fewer once each row is checked: most say in their notes what was not run).
3. **Write scenarios for the 351 backlog rows**: a few days of work for the lanes; each scenario must name what it covers and leave `not-covered` empty before it can raise a row.
4. **People with hardware**: the Manual: needed rows (about 420 at 50 and 150 at 70).
