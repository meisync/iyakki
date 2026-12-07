# Slice 1 triage (88 rows), read only

Legend: A one scenario proves the whole row; B one visible clause provable, rest unit; C not provable by a screen or a guest; D unclear. Run date of the triage: 2026-11-25. Strings marked verified were found in the Rust source at the file:line shown.

Common route to a Settings page (from existing scenarios): `key s`, `wait app=Settings`, `skip-unless-button NAME`, `click-sidebar NAME`, `wait app=Settings page="NAME"`, `shot page`, `expect-not-blank`, `expect-text TEXT`, `expect-page NAME`. A button label drawn as a blue pill is not found by OCR: prove it with `skip-unless-button`.

Strict note: no row of this slice is class A. The rows are almost all API/engine/cluster/model rows with long Feature texts; a single scenario cannot cover every clause, so the empty `not-covered` rule for rung 70 cannot be met without splitting.

| ROW | class | target | route to the screen | expectations (verified strings, with file:line) | precondition | note |
|---|---|---|---|---|---|---|
| F-A11Y-02 | C | - | - | - | - | API-level, no screen. |
| F-A11Y-02b | B | qemu | Keys `super+alt+s` on the signed-in desktop (devtest key verb accepts super+ chords, devui.py:115; not proven to reach the guest as the Shell chord, shell_access.rs:4-6), then `shot` | `Screen reader: no voice. Settings, Voice` (iyakki-shell/src/shell_access.rs:530, drawn only when the reader is on and has a problem); spoken text `Screen reader on. ...` is audio (shell_access.rs:218) | signed-in scratch guest whose image has NO reading voice (unverified); restore with a second `super+alt+s` | Visible clause = the on-screen no-voice sign (last clause of the row). Everything else (queue, interrupt, per-computer file, sign-in/lock screens, speech of control walk) is audio or unit-only: stays with unit tests. Row text carries the a-row clause too, so the b scenario must not claim it. |
| F-AI-11 | C | - | - | - | - | needs a real Lemonade server or a fake serving download progress lines; the unit test already feeds sample lines. No screen without a fake. |
| F-AI-15 | C | - | - | - | - | Settings -> Models has a `Lemonade GPU/CPU` button (key G, settings_pages.rs:168) but only on a Lemonade provider: needs a fake Lemonade provider (no `net` profile yet) and a GPU. Header text unverified. |
| F-AIHW-04 | C | - | - | - | - | needs a remote cluster with GPU nodes (kubectl get nodes); guest has no cluster. |
| F-APPLE-01 | C | - | - | - | - | needs a real Mac with the macOS bridge; hardware. |
| F-APPS-03 | C | - | - | - | - | WASM tool packages for the agent: API-level, no screen; unit tests with wasm guests. |
| F-APPS-42 | C | - | - | - | - | private store as a k3s platform service: needs a cluster and registry. |
| F-APPS-45 | C | - | - | - | - | tile apps run on the in-house page engine in a launcher tile; install-from-catalog route not verified; bridge/quota/host checks are API level. Could be split later (catalog lists Calculator, Notes, Converter). |
| F-APPS-49 | C | - | - | - | - | needs a cluster registry plus an OCI push; no screen in a scratch guest. |
| F-APPSTORE-23 | B | qemu | route to Store as for F-MEDIA-09.scn, section `Installed` (store.rs:53) | header button `Check (c)` (iyakki-apps/src/apps/store.rs:2021); `Update all N (U)` only when updates exist (store.rs:2030) | scratch guest has no updates, so the Updates chip and Update all review cannot be reached; a fake catalog (the missing `net` profile) is needed | Visible clause is only the Check button. Update-all review, skipping rules, progress and summary stay with unit tests. |
| F-ARCH-02 | C | - | - | - | - | a repository ratchet over source files, not behaviour of an image. |
| F-ARCH-03 | C | - | - | - | - | crate API shape; no runtime or screen. |
| F-ARCH-04 | C | - | - | - | - | test harness in test builds only; nothing on a real image. |
| F-ARCH-05 | C | - | - | - | - | refactor ratchet; no screen. |
| F-ARCH-06 | C | - | - | - | - | refactor ratchet; no screen. |
| F-ARCH-07 | C | - | - | - | - | refactor ratchet (kernel_single_reader counts); no screen. |
| F-AUTH-03 | C | - | - | - | - | storage rules of the `auth.codes` vault secret (locked, damaged, 200 limit): internal; no screen can show a damaged book. |
| F-BACKUP-05 | C | - | - | - | - | needs admin proof, machine data and a restore chain; a Settings Backup page would prove only the page. Unit. |
| F-BACKUP-06 | C | - | - | - | - | chain format and restore order: file-level API, unit. |
| F-BJS-01 | C | - | - | - | - | page-script clicks inside the built-in reader; needs a served page with scripts (no `net` profile). |
| F-BOOT-13 | D | - | - | - | - | the boot splash is drawn before any session exists; the runner steps run on a session, and the galaxy animation and `L` log key are not reachable through the shell verbs (D: unclear whether a runner shot of the boot screen exists). |
| F-BOOT-21 | C | - | - | - | - | monitor re-probe of DRM connectors: needs a real GPU and a late monitor. |
| F-BOOT-25 | C | - | - | - | - | GRUB logo wait and the Mac firmware list: boot loader on a Mac; the QEMU runner does not boot through GRUB (unverified). |
| F-BOOT-26 | B | qemu | boot of a first-start image, no clicks: `expect-serial` | stage texts `Formatting the data partition (first start only)…`, `Setting up your home folder…`, `Starting your desktop…` (iyakki-core/src/boot.rs:1171-1176) | unproven that the ram profile formats a data partition or prints these on the serial console (boot screen text may only go to the framebuffer); check first | mke2fs options and the 5.3 s timing are unit/hardware; only the text could be shown. Tentative, verify reachability before writing. |
| F-BOOT-28 | C | - | - | - | - | measurement scripts run on host (UEFI/GRUB/throttled USB); the log-rate-limit line is the only guest fact (`printk.devkmsg`, boot.rs:583) and is not a screen. |
| F-BOOT-32 | C | - | - | - | - | needs USB network adapter hot-plug; image kernel has no ACPI PCI hot-plug (AUTOTEST.md pilot section). |
| F-BOOT-35 | C | - | - | - | - | `dev update` of a lean image with staging, pointers and a rollback entry: needs a lean image pair and a reboot; API level, a dev-verb scenario would be large. |
| F-BOOT-36 | C | - | - | - | - | cable and Wi-Fi race: needs a real adapter and a cable. |
| F-BOOT-37 | C | - | - | - | - | GRUB menu font rendering; QEMU boots without GRUB in the runner (unverified); real screens needed. |
| F-BOOTARM-02 | C | - | - | - | - | host-side board table and generator: a host tool, no guest, no screen. |
| F-BROW-05 | C | - | - | - | - | picture decoders (WebP, SVG, GIF, srcset): need served pages; decoder-level unit tests with fixtures. |
| F-BROW-26 | C | - | - | - | - | complex-script shaping in a page: needs a served page or data URL and OCR of Devanagari/Arabic (OCR unreliable); D-ish. Unit. |
| F-BROW-30 | C | - | - | - | - | drop-down popups inside a web page: needs a served page (no `net` profile). |
| F-BROW-31 | C | - | - | - | - | cookies, localStorage, indexedDB in the vault: engine-level, needs pages and sign-ins. |
| F-BROW-35 | C | - | - | - | - | print to PDF, PDF viewer, save page: needs a page and a file chooser; unit/agent tests. |
| F-BROW-39 | C | - | - | - | - | Q/S/T/M keys on a page and an assistant that answers: needs a page and a model. |
| F-BROW-44 | C | - | - | - | - | chat-driven browser automation with consent prompts: needs a model and a page. |
| F-BROW-45 | D | - | - | - | - | D: `iyakki browser-test spec.json` could run in the guest via `expect-sh`, if the guest has the web engine and the sample fixture (dist/samples/browser-test-login-form.json); unverified, worth checking first. |
| F-BROW-50 | C | - | - | - | - | autoplay in the full engine, measured on a Mac with VP9 video: hardware and sound. |
| F-BROW-51 | C | - | - | - | - | speed and cache measurements: timing, not pass/fail on a screen. |
| F-BROW-56 | C | - | - | - | - | full-engine speed tuning on real GPUs/llvmpipe: measurement. |
| F-BROW-62 | C | - | - | - | - | needs the full web engine and a page with H.264 video to raise the bar. |
| F-BROW-65 | C | - | - | - | - | engine probe events (0x90): needs the full engine and a page. |
| F-BROW-66 | B | qemu | `key s`, `wait app=Settings`, `skip-unless-button Browser`, `click-sidebar Browser`, `wait app=Settings page="Browser"`, `shot page` | `Developer tools for the chat agent: off. Press d to change.` (iyakki-apps/src/apps/settings_browserdev.rs:22); after `key d` the same line ends `: on.` | guest account; press d again to restore; the change is audited (audit verb `expect-audit` possible, regex unverified) | Visible: the per-person switch, default off. The three tools, scrubbing, ring buffers and the `off` answer are agent-level: unit tests. |
| F-BROW-68 | C | - | - | - | - | Developer tools panel while browsing: needs a page loaded in the Browser; collection, scrubbing and Copy as text are unit. |
| F-BROW-69 | C | - | - | - | - | camera, microphone, screen share permission questions: needs the engine, a page that asks, a device list. |
| F-BROW-70 | C | - | - | - | - | red capture chip/sign from the engine state: needs a capturing page. |
| F-BROW-75 | C | - | - | - | - | chat tool fetching HTTP headers over the network: needs a server. |
| F-BROW-78 | C | - | - | - | - | camera and microphone choosers in the Browser question: needs devices and the engine. |
| F-BROW-79 | C | - | - | - | - | DUPLICATE of the a/b split: Feature text is the whole row; see F-BROW-79a (done) and F-BROW-79b. |
| F-BROW-79b | B | qemu | `key s`, `wait app=Settings`, `skip-unless-button Browser`, `click-sidebar Browser`, `wait app=Settings page="Browser"`, `shot page`, then `key H`, `shot page` | Custom headers sub-page with buttons `Add`, `Edit`, `Enable / Disable`, `Delete`, `Back` (settings_browserheaders.rs bh_buttons, `H` opens it) ; `Custom headers` row on the Browser page (settings_pages.rs:198) | none; `key Escape` to return; the button pills are blue so OCR may miss them: use `skip-unless-button Add` | Visible clause is only that the list opens. Add/edit with a hidden-value form, vault storage, domain filter, 16 per request, https-only, redirect-hop checks need a local HTTP target and the agent: unit tests. Weak value, low priority. |
| F-BROW-81 | C | - | - | - | - | version map and recipe hash: file/parser logic; no screen. |
| F-BROW-82 | B | qemu | `click-if-button Not now`, `skip-unless-button group Devices & System`, `click group Devices & System`, `skip-unless-button STORE`, `click STORE`, `wait text="Setup"`, `click Setup`, `wait text="This machine"` (route copied from F-MEDIA-09.scn), then open the card Browser audio and video | `Build it here (k3s)` button (store_setup_view.rs:476; always pushed, muted when k3s is down) in the card `Browser audio and video` (store_setup.rs:1458 uses the same name); use `skip-unless-button Build it here (k3s)` because OCR misses blue pills | scratch guest has no k3s: only the muted button is shown; card may be absent on an image without the add-on (unverified: then SKIP) | Visible: the card and the button. Consent text, the no-k3s plain message and the no-map-entry message need a click path that was not verified: unit. Not reaching 70 alone. |
| F-BROW-83 | C | - | - | - | - | k3s Job spec and build: needs a cluster. |
| F-BROW-84 | C | - | - | - | - | recipe and package hash checks: file level; needs a build result. |
| F-BROW-85 | C | - | - | - | - | stamp and rebuild notice: needs an image whose GStreamer changed; inbox note `Browser audio and video needs a rebuild` (agent/avbuild.rs:17) cannot be provoked in a scratch guest. |
| F-BROW-88 | C | - | - | - | - | tabs come back after reopening the Browser: needs loaded web addresses (no `net` profile); reader path only. |
| F-BROW-89 | C | - | - | - | - | context menu over an engine page (Cut/Copy/Paste/Select all): needs the full engine; the Mac cause is unproven. |
| F-BROW-91 | C | - | - | - | - | safe graphics fallback after an unclean session on a given GPU: needs a crashed session and a GPU id; unit. Its page row is F-BROW-92a/b. |
| F-BROW-92 | C | - | - | - | - | DUPLICATE: see F-BROW-92a (done) and F-BROW-92b. |
| F-BROW-92b | B | qemu | `key s`, `wait app=Settings`, `skip-unless-button Browser`, `click-sidebar Browser`, `wait app=Settings page="Browser"`, `shot page`, then `key g`, `shot page` | `Graphics: Software (safe)` (title format settings_browsergraphics.rs:41 + label shared/webgraphics.rs:32; Automatic->Software on g, webgraphics.rs:37-43) and toast `Browser graphics: Software (safe). It applies the next time the browser engine starts.` (settings_browsergraphics.rs:129-130); first screen shows `Graphics: Automatic: hardware` (agent/webgraphics.rs:506) | guest account must be administrator (else toast `Only an administrator changes the browser's graphics mode.` :122); press g twice more to restore Automatic (Software->Hardware->Automatic) | Visible: the `g` cycle. Rest (t after fall back, newer file not changed, damaged file, scrolling on small window, unclean-session fall back) is API/unit or needs window sizes: stays unit. Changes a device setting, so restore. |
| F-BROW-98 | C | - | - | - | - | mixed-content blocking, bad-site list, certificate view: needs https and http pages from a server. |
| F-BROX-13 | C | - | - | - | - | decoded-picture cache: performance internals. |
| F-BROX-14 | C | - | - | - | - | parsed-style cache: performance internals. |
| F-BROX-19 | C | - | - | - | - | web-font glyph widths for layout: engine internals. |
| F-BROX-22 | C | - | - | - | - | HTTP/2 through an HTTP proxy, coalescing: needs a proxy and server; measurement. |
| F-BSHARE-03 | C | - | - | - | - | chat tools asking approval (`builds_*`): needs a model; approvals are unit-tested. A chat scenario would need a fake model. |
| F-BUG-01 | C | - | - | - | - | bug rows with container logs: needs a cluster and workspace board; no screen. |
| F-CAM-01 | C | - | - | - | - | ONVIF/mDNS/SSDP discovery on a real LAN; fakecam serves RTSP/HTTP only, not WS-Discovery. |
| F-CAM-04 | C | - | - | - | - | motion detection on live frames: fakecam (AUTOTEST.md) can feed motion, but polygon zones, masks and encrypted events need a camera session; larger lane, class B later (camera tile with fakecam at 10.0.2.2). |
| F-CAM-05 | C | - | - | - | - | inbox notices from motion events: needs a running watch plus quiet hours and rate limits. |
| F-CAM-10 | C | - | - | - | - | passport rules table: picker only when a camera is present (camera tile is greyed in a guest); table content is data; unit. |
| F-CAM-12 | C | - | - | - | - | MacBook facetimehd camera: real hardware. |
| F-CAM-13 | C | - | - | - | - | camera chooser: needs two cameras (guest shows `No camera found. Plug in a USB camera.`, camera.rs:1027); hardware or a fake V4L2 device. |
| F-CAM-14 | C | - | - | - | - | Scan QR in a browser session using the browser camera: needs a client browser with a camera. |
| F-CAM-17 | C | - | - | - | - | chat tools for cameras with approvals: needs a model. |
| F-CAM-18 | C | - | - | - | - | vision model summary of a motion event: needs a model and an event. |
| F-CAM-20 | C | - | - | - | - | RTSP client features (rtsps trust, H.265, audio): fakecam covers MJPEG only. |
| F-CHAT-17 | C | - | - | - | - | web_search, web_fetch, weather: need the internet. |
| F-CLOUD-23 | C | - | - | - | - | tenant switcher over a cloud profile: needs a real tenant stream. |
| F-CLOUD-33 | C | - | - | - | - | tenant pod vault link (`/readyz`): cloud profile pod; `expect-http` is skipped on QEMU. |
| F-CLOUD-72 | C | - | - | - | - | cloud flow identity and unattended secrets: cloud service logic; unit. |
| F-CLUSTER-02 | C | - | - | - | - | extra local k3s clusters: needs k3s running (memory heavy); not in a scratch guest. |
| F-CLUSTER-05 | C | - | - | - | - | GPU badge from remote cluster nodes: needs a cluster. |
| F-CONN-02 | C | - | - | - | - | host-side `iyakki-connect serve`; the browser harness test (chrome.rs, ignored) already exists; not a guest scenario. |
| F-CONN-03 | C | - | - | - | - | host-side connector file exchange; not a screen. |
| F-CONN-04 | C | - | - | - | - | device-key sign-in with Ed25519: needs the connector and a remote side. |

Summary: A=0, B=7, C=79, D=2, not done=0, total=88
