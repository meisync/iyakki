# SDK Impl triage, 2026-12-06

Lane `alpha.14/lane-triage`. Scope: every F-SDK row with Impl under 100 and every planned F-SDK row that is not already parked (135 rows; the two deprecated rows F-SDK-04 and F-SDK-6600 are listed and left alone). Decided by the lead under the delegation of 2026-11-21 (see ALPHA-8-DECISIONS.md): useful and device-free means A, needs something else B, needs the owner C, clearly not for this line D. Rule kept: park, never deprecate; only a WHOLE planned row can leave the percentages (docs/development/parked-rows.txt), so a partly built row is never class D (its unbuilt part is a planned row that can be). Honest Impl/Test numbers are not changed by this document.

## Counts

| Class | Rows | Meaning |
|---|---|---|
| A | 70 | build now, device-free, grouped in 6 lanes below |
| B | 52 | build later: needs a device, QEMU, a cluster, the gate or another row first |
| C | 9 | needs the owner: a decision or a physical action (questions below) |
| D | 2 | parked now (F-SDK-2428, F-SDK-9952b) |
| - | 2 | deprecated before the rule, left as they are |

## Decisions applied

* D: F-SDK-2428 (Pi 5 network boot of the loader) and F-SDK-9952b (PowerShell run on a real Windows computer). Both are planned rows; a PARKED note was added to the row in FEATURES.md and the id to docs/development/parked-rows.txt. Nothing deprecated, no number changed.
* Not parked on purpose: mobile client (F-MOB-*), Settings pages, AI IDE, Machines/KVM, pinch zoom, touch/sweep, HP touch. Windows and Mac writers beyond the plan: the owner asked for them on 2026-12-04, so only the part that needs a machine we do not have is parked.
* Rows whose remaining part is only a real run (device, cluster, real account) are class B and keep Impl; they are not split into new planned rows (feature-rows rule).
* Duplicate scope: F-SDK-9963a and F-SDK-9999a name the same work (state through `resume_item`); one test set closes both. F-SDK-7801 rides with F-SDK-9948.

## Questions for the owner (class C)

* **F-SDK-34**: Q: bump the tile ABI to 2 with additive `Access` and pinch (old tiles keep working)? Recommended: yes, prepared behind version negotiation.
* **F-SDK-447**: Physical: the owner runs the touch session. Recommended: after the gate on Monday with the pack on both machines.
* **F-SDK-764**: Physical: the owner's own test. Recommended: Lenovo, Monday.
* **F-SDK-9913**: Q: show the "Try without a key" group in the TALES and Agents choosers too? Recommended: yes.
* **F-SDK-2701**: Q: delete the old host-files dialog after the real-window test? Recommended: yes, after one passed run.
* **F-SDK-9996**: Q: flip the `calendar` default to the SDK app and remove the old tile? Recommended: yes.
* **F-SDK-9986**: Q: offer plain FTP at all? Recommended: build explicit FTPS only; plain FTP stays refused (build FTPS after the answer).
* **F-SDK-9942a**: Q: retire `classic-chat` now (the SDK Chat is default since 2026-12-03)? Recommended: yes, keep `ChatApp` used by AI IDE/FLOWS/DASH.
* **F-SDK-9952a**: Q: cross-build with the `x86_64-pc-windows-gnu` target on Linux, sign the manifest, no antivirus scan in the release? Recommended: yes, state it in the release notes.

## Lane briefs (class A)

### L1: SETTINGS pages and the core answer (12 rows)

Rows: F-SDK-7498, F-SDK-9950g, F-SDK-9976, F-SDK-9976a, F-SDK-9976b, F-SDK-9976c, F-SDK-9954, F-SDK-9956, F-SDK-9810, F-SDK-9811, F-SDK-9812, F-SDK-9814.

Settings pages in the SDK look (owner-asked area). Crates: iyakki-app-settings-account, -people, -data, -system, -look, -screen, -agents, -developer (read-only seam), iyakki-agent (additive `served` calls and the installer job read), iyakki-ui-sdk (Retry state). Work: make every page that reads a core call say "the core did not answer" with Retry instead of "none" (7498, 9976 to 9976c), finish the card pattern of Account, People, Data, Look and Screen (9810, 9811, 9812, 9814), the agent install/sign-in progress on the card and its core job read (9954, 9956), the service-account key page (9950g). Test first on the in-memory ports at 1280x720, 800x480, 360x740, text 1x and 3x; additive core calls need `IYAKKI_CORE_SURFACE_WRITE=1`. Run with mcargo on a Mac (or devbuild on hp-test), crate filters only.

### L2: FILES, places and app data views (12 rows)

Rows: F-SDK-9904, F-SDK-9571, F-SDK-2500, F-SDK-5902, F-SDK-5903, F-SDK-9990, F-SDK-9940, F-SDK-9950, F-SDK-9950a, F-SDK-9950b, F-SDK-9950e, F-SDK-9950f.

Files app and its places. Crates: iyakki-app-files, iyakki-ui-sdk placeport, iyakki-webcrypto (SigV4 from existing HMAC and SHA-256), iyakki-app-disks, iyakki-approot, iyakki-apps (shell ports), iyakki-agent webservice (tilehome). Work: S3 place with a fake S3 server (5902), wire remote/host/drive places through `PortPlace` (5903), Google Drive rest: rename/move buttons, 8 MB range reads, LocalSink, status note (9950, 9950a, 9950b, 9950e, 9950f), usage and gathered views (9571), standard folders as defaults for Media/Camera/Browser/Recording (9940), USB attach card and announcement (2500), app-root port for tile and shell (9990, 9904). Test first with fakes; real stick, real bucket and real Google runs stay Manual needed and are not claimed. Additive core calls: surface regen.

### L3: TALES, GIT and LAB (12 rows)

Rows: F-SDK-9400, F-SDK-9402, F-SDK-9994, F-SDK-9946, F-SDK-9970, F-SDK-9970a, F-SDK-9975, F-SDK-9975a, F-SDK-9970b, F-SDK-9970c, F-SDK-9975b, F-SDK-9975c.

The three media/dev apps and their browser tiles. Crates: iyakki-app-tales, iyakki-tile-tales, iyakki-sdk-tile (additive wire message), iyakki-app-git, iyakki-git-model, iyakki-agent webservice tiles (LabExtras), iyakki-apps (CoreTalesPort, CoreGitPort). Work: pictures through `image_models()` (9946), picture pixels over the tile wire and a rebuilt tile.wasm (9994, 9400), TALES chips, bars, voices and the level core call (9970 to 9970c), README pictures in GIT: repo path, https public-host fetch with a yes, threaded reads (9975 to 9975c), LAB vision job (9402). Fakes and temp folders only; sound card, real model and real Gitea runs are Manual. Bless new golden frames deliberately.

### L4: CORE lifecycle and resume (12 rows)

Rows: F-SDK-7412, F-SDK-9103, F-SDK-9987, F-SDK-9572, F-SDK-9943, F-SDK-9949, F-SDK-9972, F-SDK-9973a, F-SDK-9974, F-SDK-9979, F-SDK-9963a, F-SDK-9999a.

Restart, background and app-data lifecycle. Crates: iyakki-agent (sessions, helpers.rs, micgate, cli), iyakki-core (livechildren), iyakki-linuxinit, iyakki-approot, iyakki-apps (taskbar, resume), iyakki-ui-sdk (`UiApp::resume_item`), iyakki-shared. Work: connector/web sessions come back (9943), audio and tile helpers adopted after a live restart (9972), Linux apps pivot into their app root (9103), manifest `storage` field (9987), apps join `AUTO_READY` one by one (9572), microphone gate in the shell (9949), banner names the image variant (9973a), launcher task bar (9974), background apps (7412), `resume_item` for the other apps (9979, 9963a, 9999a; one test set closes the duplicate rows). Fake processes and fake sessions; the device runs stay Manual.

### L5: UI SDK widgets, input and choosers (11 rows)

Rows: F-SDK-7410, F-SDK-7804, F-SDK-624, F-SDK-740, F-SDK-811, F-SDK-7490, F-SDK-7495, F-SDK-8900, F-SDK-9947, F-SDK-9948, F-SDK-9948a.

Widget polish and model choosers. Crates: iyakki-ui-sdk (multiline, richtext, table, modal, assistant::Choice), iyakki-apps (key reader), iyakki-app-doctor, iyakki-app-learn, iyakki-app-chat, iyakki-agent (Copilot list), iyakki-app-settings-developer. Work: grapheme table generated in-house from the Unicode data files with the notice line (9948, 9948a), Ctrl+Tab (9947), keyboard walk on the remaining screens (7495), dialog `cx` and dismiss (811), rich text italic, table scroll and resize (624), finger drag in Doctor and Learn (740), Copilot ids from `copilot help` (7410), vendor chips and typed `Choice` fields and the AI IDE/TALES move to the SDK chooser (7490, 8900), Git wizard instance list (7804). Test first; goldens only after the red run.

### L6: RELEASE tools, QEMU scripts, agent accounts (11 rows)

Rows: F-SDK-7411, F-SDK-8000, F-SDK-9981, F-SDK-9982, F-SDK-9573, F-SDK-8001, F-SDK-9951, F-SDK-9952, F-SDK-9969, F-SDK-9573b, F-SDK-9955.

Device-free release and dev tooling. Crates/dirs: iyakki-usbwrite (macOS trait + diskutil, Windows module, cargo check --target windows-gnu), dist/release (stage-release.sh, test-stage-release.sh), dist/qemu scripts (cdp_window_drive.js host half), dist/buildhost (toolbox.py), iyakki-agent (toolbox chat tool, agent accounts in the vault, Claude/Copilot vault revoke), iyakki-app-ide. Work: 9981, 9982, 9952, 9969, 8000, 8001, 7411, agent accounts (9955), vaulted login revoke and terminal run folder (9573, 9573b, 9951). Canned `diskutil` output and a fake vendor program in tests; a build on a Mac is done through mcargo. No device writes.

## The table

Impl/Test is the value in FEATURES.md at the time of triage.

| ID | Impl/Test | What is missing | Class | Decision |
|---|---|---|---|---|
| F-SDK-04 | 0/70 | (deprecated before 2026-11-21; replaced by F-SDK-05..16) | - | Excluded from the triage: already deprecated (owner rule applies to new rows only), nothing changed. |
| F-SDK-34 | 99/50 | Tile ABI 2: `Access` operation (names for a screen reader) and a pinch event change the published ABI. | C | Q: bump the tile ABI to 2 with additive `Access` and pinch (old tiles keep working)? Recommended: yes, prepared behind version negotiation. |
| F-SDK-7410 | 95/50 | Copilot model list read from `copilot help` (the `--model` description) instead of the built-in 30 ids. | A | L5 (0.5d) iyakki-agent copilot models; parse a fixture of the help text. |
| F-SDK-7411 | 98/50 | AI IDE feature-to-task map: remaining view/test items. | A | L6 (0.5d) iyakki-app-ide, iyakki-board-model. |
| F-SDK-7412 | 90/50 | Apps sent to the background and brought back: the core owns the running app so a screen restart keeps it. | A | L4 (2d) iyakki-agent + iyakki-shell; no sound/keyboard in background unless allowed. |
| F-SDK-3506 | 85/50 | Duplicate parts of the old chat screen go with 9942a; picture tried by a person in shell and tile. | B | After F-SDK-9942a (owner word) and a person trying the tile. |
| F-SDK-3405 | 85/50 | STORE on SDK: picture comparison per card state, installs to the end on a real cluster, firmware pack from a real folder. | B | Needs a cluster and a Mac mini/PC run (Lenovo k3s when online). |
| F-SDK-9913 | 92/50 | Keyless models: TALES chooser and Settings > Agents chooser need the owner word; real screen run. | C | Q: show the "Try without a key" group in the TALES and Agents choosers too? Recommended: yes. |
| F-SDK-7801 | 98/50 | MultiLine bidi/combining: rest is F-SDK-9948/9948a. | B | Closed by L5 (9948, 9948a). |
| F-SDK-7804 | 75/50 | Git/SSH wizard: list of the cluster Gitea instances inside the SDK wizard (a port method + a step); certificate pinning stays out. | A | L5 (1d) iyakki-app-settings-developer; pinning waits for an owner word (not part of this slice). |
| F-SDK-2902 | 60/70 | Assistant CALLS an app tool with the approval card in the guest (a scripted model). | B | Needs F-SDK-9941 (scripted model in the QEMU guest). |
| F-SDK-447 | 0/0 | Touch on real screens (Lenovo, Mac mini 2018): lists, tabs, forms, dialogs, keyboard raised, scrolling. | C | Physical: the owner runs the touch session. Recommended: after the gate on Monday with the pack on both machines. |
| F-SDK-624 | 50/50 | Rich text italic face, table horizontal scroll and column resize, menu parts; pages that use them not moved. | A | L5 (2d) iyakki-ui-sdk richtext/table; page moves are lanes of the big-screens plan. |
| F-SDK-3701 | 62/50 | Platform services and Clusters pages: rest of the page (deploy wizard etc.) is F-SDK-9971; device try. | B | After F-SDK-9971 and a cluster run. |
| F-SDK-740 | 98/50 | Doctor and Learn take no finger drag (`wants_touch`); real touch screen run is Manual. | A | L5 (0.5d) iyakki-app-doctor, -learn. |
| F-SDK-811 | 99/50 | Dialog call sites without a `cx` and the exit `dismiss` not wired. | A | L5 (0.5d) iyakki-ui-sdk modal. |
| F-SDK-3111 | 75/50 | TALES pictures drawn and chips: remaining pieces are the children F-SDK-9970..9970c. | B | Closed by its children (lane L3); then a device with sound. |
| F-SDK-7450 | 90/50 | TALES shell port pictures and saved sound: children F-SDK-9946, 9994. | B | Closed by lane L3 children; device run. |
| F-SDK-764 | 0/0 | Hot push on a real device: three pushes in a row, time to the first frame. | C | Physical: the owner's own test. Recommended: Lenovo, Monday. |
| F-SDK-1462 | 90/0 | QEMU session checks for the moved ports written, never run; guest-account Mesh check is F-SDK-9968. | B | Needs a QEMU run (`dist/qemu/run-split-proof.sh`) on a KVM host (HP via devbuild or the gate). |
| F-SDK-1380 | 45/30 | Input device layer (`input`, `fnkeys`, `touchbar`, `touchpad`, `touchscreen`, `inputprofile`) still in iyakki-apps; hook for spawn. | B | Large move, after the gate; Mac mini keyboard/touch check. |
| F-SDK-1751 | 80/50 | Forms, login, downloads in the frame: pinned post (F-SDK-9998) and a real run. | B | Needs F-SDK-9997/9998 and a machine run. |
| F-SDK-1847 | 70/70 | QEMU check of mode 3: key and killed UI program not written; no run. | B | Needs F-SDK-9969 then a QEMU boot with Chrome on a KVM host. |
| F-SDK-2427 | 60/50 | Loader fetches kernel over the network on the Pi 5: UDP4 binding is F-SDK-2428 (parked). | B | Parked part in F-SDK-2428; stays partial for the written part; needs the iyakki-boot checkout and a Pi 5. |
| F-SDK-2463 | 70/30 | Full web engine (WPE) on the Pi 5 image: aarch64 Buildroot web variant never built. | B | Needs an aarch64 Buildroot build (hours) and the Pi 5 (Mac mini/AMD build host in a gate-free window). |
| F-SDK-2464 | 55/30 | USB attach end to end per device kind (keyboard, mouse, drive, camera) on one machine each. | B | Needs F-SDK-2500 and a real stick/devices. |
| F-SDK-2465 | 75/70 | Files view for drives and standard folders: defaults used by apps are F-SDK-9940. | B | Closed by F-SDK-9940 (lane L2). |
| F-SDK-2466 | 85/50 | Per-folder Share switch: FTPS/FTP are F-SDK-9986; real network run. | B | Needs 9986 decision and a real network. |
| F-SDK-2470 | 0/0 | Classic Settings form dispatchers and tests are deleted with the classic screen. | B | Needs real-machine checks of F-SDK-2468 and the owner flip of classic-settings. |
| F-SDK-2701 | 90/50 | HOST FILES: delete `iyakki-tile-hostfiles` (owner gated D-1202-6/7) and real window with a real file. | C | Q: delete the old host-files dialog after the real-window test? Recommended: yes, after one passed run. |
| F-SDK-4901 | 80/50 | Apps of connector/web session after live restart is F-SDK-9943; the real live restart on a machine. | B | After L4 (9943) and a device run. |
| F-SDK-4902 | 90/50 | Helpers survive a live restart: audio/tile helpers are F-SDK-9972. | B | After L4 (9972); a VPN session drop measured on a device. |
| F-SDK-5600 | 85/50 | Chat wallpaper picture: the work folder source and screen size are F-SDK-5601. | B | After F-SDK-5601 (a lane brief item of L2 spill; 0.5d). |
| F-SDK-5800 | 90/70 | Real-time options: PREEMPT_RT flavour (F-RT-05, parked) and the latency measurement on a board. | B | Board run; F-RT-05 parked. |
| F-SDK-5801 | 40/30 | Full web engine on the owner machines (Mac mini 2018, Lenovo, HP, MacBooks): image variant choice and a real build. | B | Needs the web-variant image build and boot on those machines. |
| F-SDK-5900 | 66/50 | One Files app: S3 place (F-SDK-5902) and remote/drive places wired (F-SDK-5903). | B | Closed by L2 children. |
| F-SDK-5950 | 80/50 | Copilot hand-off: choose by fleet and model router (F-SDK-9944), PR branch fetch, mirror row. | B | After the fleet/model router rows (F-FLEET) are usable. |
| F-SDK-6600 | 0/0 | (deprecated, moved to F-BOOT-51) | - | Excluded from the triage: already moved. |
| F-SDK-7424 | 85/50 | LAB parity tests: picture comparison on a real screen. | B | Needs a device screenshot comparison run. |
| F-SDK-7484 | 85/50 | GIT on the SDK: children F-SDK-9975..9975c; real host pages not run. | B | Closed by lane L3; real Gitea run. |
| F-SDK-7490 | 94/50 | AI IDE chat pane and TALES still use the older pixel chooser `iyakki-chatview::model_picker`; real device run left. | A | L5 (1d) move both to the SDK chooser; the device run stays Manual needed. |
| F-SDK-7495 | 95/50 | Keyboard walk on the remaining SDK screens: 13 screens decided; code and tests for the rest. | A | L5 (1d) per TAB-BEHAVIOUR-2026-12-03.md. |
| F-SDK-7498 | 84/50 | Remaining Settings pages that read a core call still say "none" when the core did not answer (first page done). | A | L1 (0.5d) crate iyakki-app-settings-*, closed by F-SDK-9976*. |
| F-SDK-8000 | 70/50 | Toolbox (`dist/buildhost/toolbox.py`): chat tool, cargo through it, git index back (those are 8001). | A | L6 (0.5d) docs/tests; close with 8001. |
| F-SDK-8301 | 90/50 | CHAT browser tile dictation: microphone gate is F-SDK-9949; no browser microphone (D-1202-7). | B | After F-SDK-9949. |
| F-SDK-9103 | 60/50 | Linux app launcher pivots into `<home>/.data/<appid>/` (today into its own sandbox folder, KI-4320). | A | L4 (1.5d) iyakki-linuxinit linuxapps_init.rs + iyakki-approot::namespace; device run is Manual. |
| F-SDK-9400 | 75/50 | Browser TALES: reading aloud and pictures served (writing is served); pictures need the wire of 9994. | A | L3 (1d) iyakki-agent webservice tiles, with 9994. |
| F-SDK-9402 | 60/50 | Browser LAB: the vision job on a camera/screen source and saving/copying a picture (file source served). | A | L3 (1.5d) iyakki-agent LabExtras; model runs are fakes. |
| F-SDK-8900 | 90/50 | Typed fields (provider, context, cost, sign-in) on `Choice`: 278 build sites need a constructor first. | A | L5 (1d) iyakki-ui-sdk assistant::Choice constructor + fields; mechanical sweep. |
| F-SDK-9900 | 60/50 | HOST FILES for a window's computer through the connector app (no file door in the connector yet). | B | Needs the iyakki-connect file door (connector lane) first. |
| F-SDK-9904 | 90/70 | Handing the app-root port out, write side and the preopen (design of what asks); read-only port written. | A | L2 (1.5d) iyakki-approot + shell; decide the ask card, device run later. |
| F-SDK-9966 | 95/70 | Core side of the network Share switch built; real network run and protocol choice (9986). | B | After F-SDK-9986 answer; real network. |
| F-SDK-9981 | 90/70 | macOS lean writer: platform trait + `diskutil` implementation, same refusal rules (Impl 90; build runs on a Mac). | A | L6 (1d) iyakki-usbwrite; unit tests with canned diskutil output; the Macs (mcargo) build it. |
| F-SDK-9982 | 70/50 | Windows lean writer code (70): admin prompt, disk calls; needs a real Windows or VM for the run. | A | L6 (1.5d) iyakki-usbwrite windows module compiled with cargo check --target x86_64-pc-windows-gnu; run is 9952b (parked). |
| F-SDK-9910 | 90/50 | Google Drive place over Drive v3: first real run with a real Google account at the Lenovo. | B | Needs the owner's Google client id/secret and the Lenovo online. |
| F-SDK-9910b | 95/50 | Google service-account route: real key, real run. | B | Needs a real service account key (owner) and the Lenovo. |
| F-SDK-9995 | 0/0 | `WorkView` over `WorkPort` with in-memory `MemWork`. | B | Needs F-IDE-93 and F-FLEET-25..27 usable (other rows first). |
| F-SDK-9996 | 0/0 | Calendar default flip and old tile removal (parity gaps closed). | C | Q: flip the `calendar` default to the SDK app and remove the old tile? Recommended: yes. |
| F-SDK-9986 | 0/0 | FTPS and plain FTP servers for the per-folder Share switch. | C | Q: offer plain FTP at all? Recommended: build explicit FTPS only; plain FTP stays refused (build FTPS after the answer). |
| F-SDK-9987 | 0/0 | App manifest `storage` field (plain/encrypted/compressed) and size limit: additive optional field, lint, enforcement. | A | L4 (1.5d) iyakki-approot + manifest lint; optional so old signed manifests stay valid. |
| F-SDK-9988 | 30/50 | Parent of the app-data views: remaining is F-SDK-9571. | B | Closed by F-SDK-9571 (L2). |
| F-SDK-9989 | 50/50 | Migration of old app data at an update: engine written; apps join one by one (F-SDK-9572). | B | After F-SDK-9572 and a real update run. |
| F-SDK-9920 | 85/50 | Vault for Claude Code/Copilot logins: real vendor login/logout run. | B | Needs real vendor accounts; children 9951/9573. |
| F-SDK-9997 | 90/50 | Download card for a frame link: needs the core Files port for the save. | B | After F-SDK-5903 (Files port wired). |
| F-SDK-9571 | 90/70 | Facet call, client, drawing and screen test for the usage and gathered Pictures/Videos/Audio/Documents views. | A | L2 (2d) iyakki-app-files + iyakki-app-settings-data + facet; chat tools `app_data_view`, `app_data_usage`. |
| F-SDK-9572 | 0/0 | Each built-in app reads/writes only through its own root, then joins `AUTO_READY`. | A | L4 (2d) one app per commit, `app_data_migrate` asks; start with the apps whose old place is one folder. |
| F-SDK-9573 | 70/50 | Vendor-side revoke of a vaulted Claude Code login when the interface program is separate from the core. | A | L6 (0.5d) ExtLoginFacet::revoke_vaulted over the socket; real vendor call is Manual. |
| F-SDK-2428 | 0/0 | Pi 5 UEFI UDP4 binding of the TFTP `Transport`, menu source entry, signed digest list. | D | PARKED: network boot is not for alpha.14; needs a Pi 5 run and a TFTP host. Parent keeps the written part. |
| F-SDK-2500 | 0/0 | USB attach card drawn on screen, shell announces a plugged drive, unplug event. | A | L2 (1.5d) iyakki-app-disks::usb + shell announcement; a real stick is Manual needed. |
| F-SDK-5601 | 0/0 | Chat wallpaper: chat work folder source and real screen size need a core call. | B | Small (0.5d) core call; do after L2 as spill (A if a lane has time). |
| F-SDK-5902 | 0/0 | Object storage (S3) place of the Files app: SigV4-signed list/read/write/copy/delete/share link. | A | L2 (2d) iyakki-app-files + iyakki-webcrypto (HMAC/SHA-256 exist); fake S3 server in tests; real bucket run is Manual. |
| F-SDK-5903 | 0/0 | Remote (SFTP/FTPS), host and drive places wired in the shell through `PortPlace`. | A | L2 (1.5d) iyakki-apps shell port, `files_copy`/`files_move` ask. |
| F-SDK-8001 | 0/0 | Toolbox: a chat tool for it, cargo through it, `git add` coming back, a real coding agent run. | A | L6 (1.5d) dist/buildhost + iyakki-agent tool (asks); run by a real agent is Manual. |
| F-SDK-9990 | 0/0 | Browser tile hands an SDK app its root port instead of the home (`webservice/tilehome.rs`). | A | L2 (1d) iyakki-agent webservice; shell side exists. |
| F-SDK-9994 | 0/0 | Picture pixels over the tile wire for browser TALES, and the real machine pictures; tile.wasm rebuild. | A | L3 (1.5d) iyakki-sdk-tile additive wire message, iyakki-tile-tales; rebuild the wasm tile. |
| F-SDK-9940 | 55/50 | Media, Camera, Browser downloads and Recording must use the standard folders as defaults (core names them; apps not wired). | A | L2 (1.5d) one app at a time: iyakki-app-media, -camera, -browser, recording. |
| F-SDK-9941 | 0/0 | QEMU check where the assistant calls an SDK app tool with the approval card: scripted model in the guest. | B | Needs a scripted model/recorded tool call in the guest (harness work + QEMU run). |
| F-SDK-9943 | 0/0 | Apps of a connector or web session come back after a live core restart (only the screen writes the record today). | A | L4 (1d) iyakki-agent session resume; fake sessions. |
| F-SDK-9942 | 50/50 | Old chat host doors: kept and tested; removal when classic chat is retired. | B | After F-SDK-9942a (owner word). |
| F-SDK-9944 | 0/0 | Copilot cloud route rest: choose agent by fleet and model router, fetch PR branch, Settings mirror row. | B | Needs the fleet and model router rows. |
| F-SDK-9946 | 0/0 | TALES on the SDK draws pictures with the machine picture models (`image_models()` via the router), not only the composer. | A | L3 (1d) iyakki-apps CoreTalesPort::pictures_make/picture_redraw. |
| F-SDK-9947 | 90/50 | Ctrl+Tab as the second walk key in the native shell key reader (written test first). | A | L5 (0.5d) iyakki-apps input reader. |
| F-SDK-9948 | 75/50 | MultiLine: full Unicode grapheme table and caret spot after Up/Down (hand table and caret written). | A | L5 (1d) iyakki-ui-sdk multiline; test first. |
| F-SDK-9949 | 70/50 | Dictation and voice recorder never hold the microphone at once: agent lock written; shell MicLock to use it. | A | L4 (0.5d) iyakki-agent micgate + shell. |
| F-SDK-9950 | 40/50 | Google Drive in Files, rest: md5 check of resumable upload (written), rename/move button, reads over 8 MB, Settings page. | A | L2 (0.5d) finish what needs no real account; the rest are 9950a..g. |
| F-SDK-9948a | 0/0 | Grapheme table generated in-house from the Unicode data files (data licence notice). | A | L5 (1d) generator script + data files + NOTICE line; decision: Unicode licence is permissive, add the notice. |
| F-SDK-9942a | 0/0 | Remove the duplicate parts of the usual chat screen when `classic-chat` is retired. | C | Q: retire `classic-chat` now (the SDK Chat is default since 2026-12-03)? Recommended: yes, keep `ChatApp` used by AI IDE/FLOWS/DASH. |
| F-SDK-9978a | 90/50 | Files empty state for a Google service account with nothing shared: real run. | B | Needs a real service account. |
| F-SDK-9950a | 85/50 | Rename and Move buttons for a place (Google first): `PlaceConnector::rename`/`move_to` written; button and tools left. | A | L2 (0.5d) iyakki-app-files. |
| F-SDK-9950b | 70/50 | Read over 8 MB in pieces (`ReadRange`): written; the Files place reading a big file and a real run left. | A | L2 (0.5d) place reader loop; real run is Manual. |
| F-SDK-9950c | 90/50 | Settings page for Google client id/secret: written; real Google run. | B | Needs the owner's Google registration and the Lenovo online. |
| F-SDK-9950d | 85/50 | Reconnect/Connect button meaning when the read-only switch differs from the sign-in: real run. | B | Needs a connected drive run. |
| F-SDK-9950e | 0/0 | A real `LocalSink` in the shell so the Download button shows and a big file lands in Downloads. | A | L2 (1d) additive core call + iyakki-apps sink; core surface regen. |
| F-SDK-9950f | 80/50 | `CoreGoogleDrive::details` does not show the status note (`sign in again`) beside the read-only switch. | A | L2 (0.25d) iyakki-apps Google port. |
| F-SDK-9950g | 85/50 | Settings page for Google service account keys (label + masked JSON key into the vault). | A | L1 (1d) iyakki-app-settings-account, vault port; chat tool asks. |
| F-SDK-9951 | 60/50 | Vault: vendor-side revoke at sign-out (restore into a private folder, run `claude logout`). | A | L6 (0.5d) finish tests with 9573; Copilot side; real vendor call is Manual. |
| F-SDK-9952 | 70/30 | Windows writer release: stage `iyakki-usbwrite-VERSION-windows-x86_64.exe` in stage-release.sh; install.ps1 checks. | A | L6 (1d) dist/release stage-release.sh + test-stage-release.sh; build/run steps are 9952a/b. |
| F-SDK-9968 | 0/0 | QEMU check that a guest account is refused on the MESH page (second account in the guest). | B | Needs a QEMU run with two accounts. |
| F-SDK-9969 | 40/30 | Host half of the mode-3 QEMU check: key through the `iyakki-connect window` canvas and killed UI program (`cdp_window_drive.js`). | A | L6 (1d) dist/qemu scripts; the run is 9969a. |
| F-SDK-9970 | 75/50 | TALES: speed and voice chips, level bars, reading each paragraph aloud while the story is shown (golden frames). | A | L3 (1d) iyakki-app-tales; bless new golden frames. |
| F-SDK-9970a | 70/50 | TALES shell port offers voices, chosen voice/speed and sound level; device with sound needed to prove. | A | L3 (0.5d) CoreTalesPort; run on a device is Manual. |
| F-SDK-9952a | 0/0 | Windows writer build: cross-build or build on Windows; scanner decision. | C | Q: cross-build with the `x86_64-pc-windows-gnu` target on Linux, sign the manifest, no antivirus scan in the release? Recommended: yes, state it in the release notes. |
| F-SDK-9952b | 0/0 | Run `install.ps1` in PowerShell 5.1/7 on a real Windows computer with a real stick. | D | PARKED: no Windows machine anywhere in our test set; the pwsh test group runs when pwsh exists. |
| F-SDK-9969a | 0/0 | The QEMU run of mode 3: key typed on the window canvas. | B | Needs a QEMU boot of the lean image + Chrome on a KVM host, after F-SDK-9969. |
| F-SDK-9971 | 0/0 | Platform services page rest of the old page (deploy wizard, Upgrade, Remove, Connect): 2500 lines to move. | B | Needs 2-3 lanes and a cluster to prove; after the gate. |
| F-SDK-9972 | 0/0 | Live restart keeps the audio and tile helpers (Reconciler adoption) and forwards an adopted helper's audit lines. | A | L4 (1.5d) iyakki-agent helpers.rs + iyakki-core livechildren; fake child processes. |
| F-SDK-9973a | 0/0 | Browser banner for a missing full engine names the image variant that fits (`engine_advice`). | A | L4 (0.5d) additive field in the banner core call; iyakki-shared webengine. |
| F-SDK-9974 | 50/50 | Task bar on the launcher (chips of background apps only); waiting app shown; built part ran. | A | L4 (0.5d) iyakki-apps taskbar. |
| F-SDK-9975 | 70/50 | GIT: a picture inside a README drawn (written for an in-memory port). | A | L3 (0.25d) finish with 9975a..c. |
| F-SDK-9975a | 50/50 | GIT shell port reads and decodes README pictures (repo path); web address fetch needs a yes and a real host. | A | L3 (1d) iyakki-apps git port, iyakki-git-model; web part Manual. |
| F-SDK-9976 | 40/50 | Sweep of Settings pages not yet listed: say "the core did not answer" with a Retry. | A | L1 (1d) iyakki-app-settings-* pages, iyakki-ui-sdk Retry state. |
| F-SDK-9976a | 70/50 | Pages over facets with quiet empty defaults (Devices, Sound, Wi-Fi) need an additive `served` call. | A | L1 (1d) iyakki-agent-api + iyakki-agent; regenerate core surface (IYAKKI_CORE_SURFACE_WRITE=1). |
| F-SDK-9573b | 0/0 | Typing `claude` in the terminal tile gets the private run folder of the vaulted login (path test with an installed package). | A | L6 (0.5d) iyakki-agent cli.rs managed, claude_run_folder. |
| F-SDK-9970b | 85/50 | Level bars and remembered voice/speed across a restart (voice/speed written; level needs a core call). | A | L3 (0.5d) with 9970c. |
| F-SDK-9970c | 0/0 | Sound level bars follow the sound being read: additive core call for the playing level. | A | L3 (1d) iyakki-agent media; core surface regen. |
| F-SDK-9975b | 80/50 | README pictures at a web address: binary-safe https-only public-host fetch the person says yes to; async. | A | L3 (1d) iyakki-agent host reader binary mode; rule `readme_web_address_ok` exists. |
| F-SDK-9975c | 0/0 | README repository pictures read on a thread (a slow host holds the open call today). | A | L3 (0.5d) CoreGitPort::readme_picture. |
| F-SDK-9976b | 70/50 | Devices Display/Bluetooth rows, Sound keys outputs and other `Hardware`/`SoundControl` list reads. | A | L1 (0.5d) iyakki-app-settings-screen, -sound-keys, -network. |
| F-SDK-9976c | 0/0 | The pages not in 9976a/9976b with a quiet empty list. | A | L1 (0.5d) survey with grep, then the same Retry pattern. |
| F-SDK-9979 | 50/50 | A background app keeps its state across a screen restart: hook `resume_item` built; the other apps hand state over. | A | L4 (1d) with 9963a/9999a, one app per commit. |
| F-SDK-9962 | 95/50 | Settings side navigation with icons: seen on a real screen vs Ubuntu list. | B | Owner compares on a real screen (Manual needed). |
| F-SDK-9953 | 90/50 | Settings Agents cards: real device states (install, sign-in). | B | After 9954/9956 and a device run. |
| F-SDK-9954 | 60/50 | Agent card install/sign-in progress: port + fake written; the core adapter returns no job. | A | L1 (1d) iyakki-app-settings-agents; pairs with 9956. |
| F-SDK-9955 | 0/0 | Several accounts of one agent kind: vault tree `cloud/agents/<kind>/<label>`, run/login folder per account. | A | L6 (2d) iyakki-agent + vault; design in SETTINGS-AGENTS-CARDS-DESIGN.md; first account stays today's login. |
| F-SDK-9956 | 0/0 | Core install and sign-in jobs read by the Agents cards (phase, percent, line, device code, tail); additive read if needed. | A | L1 (1.5d) iyakki-agent cli installer + core API additive; surface regen. |
| F-SDK-9957 | 0/0 | `Open` button on a signed-in agent card needs a chat call naming the account. | B | After F-SDK-9955. |
| F-SDK-9958 | 0/0 | Chat tools for agent accounts (`agents_account_add`, `_remove`, `agents_default_set`). | B | After F-SDK-9955. |
| F-SDK-9963a | 0/0 | Apps other than CALENDAR, RADIO and CHAT hand their state to the core (FILES path, BROWSER address need an owner rule). | A | L4 (1.5d) start with the apps where the state is simple (no path or address); FILES/BROWSER ticket text: decision = only an app-relative name and a host without query, never a full path/URL. |
| F-SDK-9999a | 0/0 | Duplicate of 9963a scope (CHAT open thread and the other apps through `resume_item`). | A | L4 same work as 9963a; close both together (note: duplicate rows, keep both, one test set). |
| F-SDK-9977 | 0/0 | Host files through the connector: pinned-TLS transport, folder picker/drop page. | B | After the connector file door (F-SDK-9900). |
| F-SDK-9978 | 70/50 | Google service account: shared drives and empty state; real account run. | B | Needs a real service account. |
| F-SDK-9810 | 90/50 | Settings Account area card pattern: removing the Matrix account has no question (KI-4895); not seen on a screen. | A | L1 (0.5d) iyakki-app-settings-account; ask card for Matrix removal; screen is Manual. |
| F-SDK-9811 | 90/50 | Settings People area card pattern: Mode row goes round instead of opening; not seen on a screen. | A | L1 (0.5d) iyakki-app-settings-people. |
| F-SDK-9812 | 90/50 | Settings Data area card pattern: Updates page keeps old letter keys and update-found cards. | A | L1 (1d) iyakki-app-settings-data/-system. |
| F-SDK-9814 | 80/50 | Settings Look and Screen form pages on the Settings look: remaining forms and tests written red first. | A | L1 (1d) iyakki-app-settings-look, -screen. |
