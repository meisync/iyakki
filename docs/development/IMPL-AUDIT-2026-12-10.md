# Impl audit 2026-12-10 (lane implaudit)

Branch alpha.17/lane-implaudit, from integration/alpha.17. Counted the way `dist/features/progress-stats.py` counts: rows that are not deprecated and not in `docs/development/parked-rows.txt`, Impl under 100.

Start of the lane: 3016 rows, Impl 97.9 percent, 152 rows under 100 (parked 51). This lane's own changes: F-NET-36 was already built and is re-rated partial 100/50; 14 whole-row PARKED planned rows that were missing from `parked-rows.txt` are added to it (65 parked now). After: 3002 rows, Impl 98.4 percent, 136 rows under 100 (listed below; the 137 of the script count before F-NET-36 left the gap is 136 after).

## Counts by class (rows still under 100, not parked)

| Class | Rows | Impl points left |
|---|---|---|
| CODE | 57 | 2286 |
| NEEDS-OWNER | 20 | 744 |
| NEEDS-HARDWARE | 56 | 1633 |
| NEEDS-EXTERNAL | 4 | 228 |
| total | 137 | 4891 |

Class rules: CODE = a lane can write it on a Mac or the Linux builder with fakes (the proof on a device may still be Manual, but code is left). NEEDS-OWNER = the Notes wait for a decision or the classic-tile flip. NEEDS-HARDWARE = what is left is a real run (device, phone, screen, real cluster, real site) or code that cannot be judged without one. NEEDS-EXTERNAL = a vendor program, key, pin or service.

Honest caveat: many CODE rows are large (a decoder, a server, a cross-crate move) and were not attempted in the hours of this lane; CODE says writable, not small.

## CODE

| Row | Impl | What is left |
|---|---|---|
| F-CLIENT-18 | 0 | zoom to the focused region on a narrow page: the stream must name the focus (not written) |
| F-CLIENT-19 | 0 | opt-in Data saver, JPEG/WebP for photo-like regions (not written; asked for only if cheap) |
| F-MOB-07 | 0 | signed pairing offer facet on the instance (make, list, cancel), VPN addresses, chat tools; approval wording delegated to the lead |
| F-MOB-11 | 0 | RADIO stream sender to the phone (nothing written; the client sound path may already carry it, not tried) |
| F-MOB-12 | 0 | phone plays the radio frames via its own decoder; needs a foreground-service permission, only provable on a phone |
| F-MOB-13 | 30 | client page sends `class` from a phone, compact IDE layout at 412 wide |
| F-MOB-14 | 40 | home screen of the app asking each computer for the digest, node test of the page part |
| F-MOB-29 | 0 | Store apps on the client's Home (tile says it cannot be shown yet, F-MOB-24) |
| F-MOB-92 | 0 | rename a saved computer from the long-press sheet (SDK sheet needs a text field; owner: only if cheap) |
| F-MOB-73 | 0 | resume of a stopped transfer and files over 8 MB (ranges in the files facet; D-MOBILE-53 keeps the 8 MB limit on purpose) |
| F-MOB-43 | 40 | wire `panePlan` bare into the Mobile view's page (F-MOB-49 is its user) |
| F-MOB-52 | 0 | draw Features/Board, Tasks, plan steps and other tiles in the Mobile view, one port at a time |
| F-MOB-151 | 0 | live wave of the phone's own sound (Visualizer needs RECORD_AUDIO, deliberately not used; D-MOBILE decision)  |
| F-NET-38 | 0 | SCO call sound into the mixer/microphone and MNS push of new messages (plumbing writable with fakes; sound proof needs a phone) |
| F-SHELL-68 | 85 | close card for CHAT draft, SETTINGS drafts, BROWSER (code left) |
| F-SHELL-69 | 85 | detector on sub-pages of every tile (needs each page opened by a harness) |
| F-QA-11 | 92 | see Notes: what the proof shows was run; remainder (a real signed release run) after the owner's key step |
| F-FLEET-28 | 95 | real runners for `build` (needs a defined workspace build command) and `collect_logs` |
| F-FLEET-48 | 80 | home bar shows the icon only (name missing); real host run needs HP + Mac mini |
| F-FLEET-49 | 90 | the shell moving a host shown by chat to a display; real two-display run needs hardware |
| F-PDF-17 | 88 | JPEG 2000 decoder; Greek/Cyrillic recognition needs a retrain with matching fonts |
| F-BROW-102 | 85 | per-site Forget this site for the full engine; encrypted-home profile folder (KI-3965) |
| F-TALES-18 | 93 | in-house VP8 inter-frame decoder + sound, or H.264 decoder; poster frame; video generation call (large) |
| F-ARCH-07 | 92 | about 100 other agent files and the shell outside the tiles still to move into iyakki-core-local |
| F-IDE-32 | 40 | database store behind the ledger port (parked sub-part F-IDE-99): Settings switch/chat tool, callers |
| F-UPD-34 | 85 | Settings page shows the new patch states; cause of KI-3917 hang not reproduced |
| F-UPD-35 | 70 | machine page in the AI IDE and Settings page draw the history; device run |
| F-UPD-37 | 95 | apps a release lists are applied (reuse the store update path, see F-UPD-39) |
| F-UPD-38 | 80 | delta files from the previous release, call from `release.sh`; macOS-failing test-stage-release.sh needs Linux |
| F-UPD-39 | 75 | apply app packages in the same approval; switch on the old System update page |
| F-APPFS-03 | 80 | Files app views and Settings usage page (F-SDK-9988), limit from the app manifest (F-SDK-9987) |
| F-APPFS-04 | 85 | moving single-file places and running the move at an update (F-SDK-9989) |
| F-APPFS-05 | 90 | same standard folder names in the Files picker; decision on a home with a file where a folder belongs |
| F-APPFS-06 | 70 | manifest `storage` field (F-SDK-9987); device run |
| F-SDK-7412 | 90 | see Notes: remaining pieces of background/foreground (fakes proven) |
| F-SDK-9913a | 75 | TALES SDK app has no group yet (KI-6141); Allow answer vs a real service |
| F-SDK-9999k | 80 | CLI `iyakki sdk test APP SCRIPT` and chat tool `sdk_test_run` |
| F-SDK-5903a | 60 | file bytes from a server place through the core's transfer queue, write side; KI-6122 approval card |
| F-SDK-624a | 0 | planned 0/0 on purpose (lead 2026-12-09): the work is carried by F-SDK-624b, 624c and 624d; nothing is written under this ID |
| F-SDK-624d | 50 | KI-6120/6121: 4 MB check before reading the body, the card on the wire to the web tile and the inbox |
| F-SDK-811a | 94 | `platform_services` and the `setup_sdk` plan still need the host-clock dialog (F-SDK-811b) |
| F-MSG-08 | 98 | key backup on the server (/room_keys), SSSS secret storage, QR verification |
| F-SDK-7533 | 0 | eye on secret boxes outside the boxed TextField (browser dots, Wi-Fi picker, terminal lines, textarea) |
| F-SDK-2464 | 55 | on-screen USB card, shell announcement, unplug event (F-SDK-2500); then real devices |
| F-SDK-2466 | 85 | FTPS/FTP server (F-SDK-9986, own lane); real network run |
| F-SDK-2701 | 90 | DATA and Settings inline dialogs on the SDK app; host-files facet copy beyond Uploads (core-api surface change) |
| F-SDK-5600 | 92 | core call that tells the screen width (F-SDK-5601); needs the screen program to own it |
| F-SDK-8301 | 90 | check that the recorder is not used by the voice recorder at once (F-SDK-9949) |
| F-SDK-9402 | 90 | clipboard picture slot and video frames (F-SDK-9402a) |
| F-SDK-9402a | 50 | video frames: the tile host has no frame reader or decoder; openapi document needs regenerating on Linux |
| F-IDE-153 | 90 | Hands-off page check boxes (F-IDE-154 parked), NetworkPolicy from the package-mirror box |
| F-SDK-9995 | 70 | WorkView: edges/plans/computers, a line per machine in the switcher, SAMPLE pane, DAG drawing |
| F-SDK-9580 | 35 | core call reading bucket address/keys, shell port, Settings form, place in the strip (needs a gate round); real bucket (KI-5000) |
| F-SDK-9976d | 90 | served Bluetooth control that can fail a read (UI/OS split; no device-free code left per the lane) |
| F-SDK-229t | 90 | hand-drawn trees (IDE file tree, git repo list, vault list) onto `TreeView`; Settings side navigation |
| F-SDK-9955a | 85 | Settings port sign-in of another account (shell change); vaulted token per Copilot account |
| F-SET-100 | 90 | colour chip in the shared SDK row (`settingrows`) for the wallpaper row |

## NEEDS-OWNER

| Row | Impl | What is left |
|---|---|---|
| F-MOB-18 | 0 | home gate: which instance listens for WireGuard and opening a port at home are the owner's decisions |
| F-MOB-20 | 0 | any instance through home: builds on F-MOB-18 (owner decision) |
| F-QA-06 | 75 | pins and owner decisions in PIN-DECISIONS.md; hash-locked npm installs (code) after the pins |
| F-QA-16 | 90 | the owner's looking at the sampled passes |
| F-INBOX-09 | 99 | D-BROWSERPUSH-SERVICE: which push service (relay, self-hosted gateway or none) |
| F-BOOTARM-06 | 70 | licence read by a person; baseline scripts calling board-cfg everywhere (code) after that |
| F-BOOT-25 | 92 | D-SIDE-VS-LEAN choice; loader taking the small RAM disk (code) after it |
| F-APPLE-02 | 74 | how IYAKKI reaches the Mac's `limactl` (decision); then the API through the Mac's 6443 forward |
| F-SDK-34 | 99 | dock.open for a tile, names for screen readers, browser run of EDIT/CLI; the move of every other app (classic-tile flip) |
| F-SDK-9999n | 35 | where the step file is read (owner's decision), then run against a device and QEMU |
| F-SDK-811b | 92 | plan as a page or as a card (owner choice), then the remaining dialog sites |
| F-SDK-5801 | 40 | which image variant ships by default; then banner and chat tool (F-SDK-9973) |
| F-SDK-5950 | 80 | router choice (F-SDK-9944 parked), PR-branch fetch needs GitHub credentials in the core and a real run |
| F-IDE-152 | 90 | which side runs the toolbox (F-SDK-8001a), then the real runner to the container |
| F-SDK-9996 | 50 | calendar default flip and old tile removal (classic-tile flip, own gate) |
| F-SDK-9989 | 60 | AUTO_READY stays empty until F-SDK-9572; run at update cannot precede sign-in |
| F-SDK-5903 | 50 | each port's approval for a bulk copy; then SFTP/FTPS proof |
| F-SDK-9942 | 50 | host doors removal breaks installed tiles (D-SDK-9942); owner gated |
| F-SDK-9944 | 25 | router choice (plan not decided), PR branch fetch with the owner's token path |
| F-SET-60 | 85 | PARKED sub-part: rail choice kept between sessions needs a core call (no new core call allowed in that lane) |

## NEEDS-HARDWARE

| Row | Impl | What is left |
|---|---|---|
| F-MOB-10 | 90 | real computer + real card on a screen; phone's automatic clipboard listener (KI-4962) is page code but only provable on the phone |
| F-MOB-16 | 0 | phone camera/microphone as virtual sources (Android permissions, a phone) |
| F-MOB-17 | 0 | device key in Android Keystore (a phone; same step as desktop key stores F-CLIENT-02) |
| F-MOB-19 | 90 | real picker and the owner's phone (Manual needed) |
| F-MOB-28 | 80 | owner try on the phone: Watching on, count per tile |
| F-MOB-49 | 70 | the run from the owner's phone (locked; password needed), first paint and round trips unmeasured (KI-4992) |
| F-NET-34 | 60 | the real link F-NET-37 against a phone |
| F-NET-37 | 90 | SDP client and HFP session against a real Android phone (and an iPhone: no MAP) |
| F-KBD-9985 | 90 | owner's trackpad and screen run; Impl row is the Manual run |
| F-SHELL-67 | 70 | tooltip on a real screen |
| F-SHELL-70 | 90 | Back/Close in the several-panes workspace drawn on a real screen |
| F-STORE-05 | 93 | real-kernel dm-crypt run (root, IYAKKI_TEST_DM); alpha.7 additions on fakes |
| F-BOOT-02 | 94 | Secure Boot boot of a repaired release image on real hardware |
| F-FLEET-23 | 0 | real run on two machines (switch, type, return, unpair, pull cable) |
| F-FLEET-33 | 70 | show another computer, Ctrl+Alt+S chord on the HP |
| F-FLEET-38 | 0 | real fleet run on two machines (KI-5920..5922 block it) |
| F-DEV-21 | 95 | a paired developer computer against a real work master |
| F-BROW-99 | 80 | real-site start-up timing (YouTube, BBC) with network on Mac and AMD host |
| F-BROX-23 | 60 | GPU path on AMD/NVIDIA/Intel/Apple and putting `Accel` under shell blits (large cross-crate change) |
| F-BROX-03 | 97 | run with a real security key; PIN protocol, engine `navigator.credentials`, sync |
| F-BROX-15 | 75 | numbers from a second Mac and the MacBookPro14,1, tuning on real sites |
| F-BOOTARM-04 | 90 | the Pi 5 board (U-Boot SD numbering, EFI start, display hand-over) |
| F-UPD-32 | 95 | a real image build and a device reading /etc/iyakki/layers.json |
| F-UPD-33 | 95 | a run on a real device |
| F-UPD-36 | 90 | real store on the k3s; no script runs `component publish` (a person's command) |
| F-APPFS-01 | 85 | real app wiring not run |
| F-APPFS-02 | 90 | two-button card on a real screen |
| F-SDK-9913 | 92 | real service run of the keyless group |
| F-SDK-9999i | 95 | owner's screen run of the stock `+` button |
| F-SDK-2902 | 60 | a scripted model in the guest (F-SDK-9941 parked) / real hardware screen |
| F-SDK-1462 | 90 | QEMU session checks never printed PASS in this lane (Macs only; needs Linux QEMU host) |
| F-SDK-1380 | 45 | move of the input device layer, proof is a real touch test and keyboard check on a Mac mini |
| F-SDK-1751 | 98 | real run on a machine with a real site |
| F-DEVMODE-33 | 90 | seeing the three levels on a real device |
| F-DEVMODE-35 | 60 | a paired computer at App level on a real device |
| F-K8S-32 | 70 | real k3s run of the adapter; K8S tile prompt F-K8S-33 |
| F-K8S-36 | 40 | builder pod on the Lenovo: the whole-sequence command, cleanup, digest-pinned image (partly code, proof on cluster) |
| F-BROW-90 | 90 | JSON viewer and cookie editor (PARKED sub-parts) need WPE headers on the build host |
| F-VPN-05 | 88 | single-server profile on real hardware |
| F-VPN-16 | 88 | session as another user on an image, a refused peer on the real kernel (init/account change judged by a boot) |
| F-BOOT-50 | 55 | a real machine with two IYAKKI disks |
| F-SDK-2427 | 60 | Pi 5 and a TFTP host (parked F-SDK-2428); iyakki-boot submodule |
| F-SDK-2463 | 70 | multi-hour Buildroot aarch64 build and a Pi 5 run |
| F-SDK-5800 | 95 | PREEMPT_RT kernel flavour (F-RT-05) and latency measurement on a board |
| F-SDK-9103 | 60 | real unshare/bind-mount run; namespace-or-chroot decision |
| F-IDE-97 | 0 | real hands-off run on a trusted dev computer (planned, no code) |
| F-IDE-161 | 50 | two real machines; other computer's core accepting a background run |
| F-SDK-9900 | 75 | pinned-TLS layer, browser page, background pump (F-SDK-9977) |
| F-SDK-9966 | 97 | SSDP clash (KI-4180), runs with the real firewall and a second computer |
| F-SDK-9986 | 95 | FTPS server run with a real network client and the firewall |
| F-SDK-9581 | 90 | shell round trip and a real stick |
| F-SDK-9997b | 70 | real site over TLS, a real screen, chat tools through a served core |
| F-SDK-9950e | 80 | real LocalSink on a real machine |
| F-SDK-9977 | 35 | pinned-TLS socket vs a real connector, hostdoor_pump timer, browser page, loose files |
| F-PQ-02 | 0 | image check, then QEMU/hardware run with `openssl s_server` |
| F-PQ-03 | 90 | owner's run of the Security page line with the switch |

## NEEDS-EXTERNAL

| Row | Impl | What is left |
|---|---|---|
| F-PDF-18 | 97 | Adobe cmap-resources data (BSD) supplied by the owner; a reading of Appendix C |
| F-KV260-05 | 30 | no pinnable DPU-PYNQ download; board needed |
| F-APPLE-03 | 45 | PINS in dist/asahi/PINS, a linux-asahi tree, an M1/M2 boot |
| F-EXTA-18 | 0 | Codex CLI and Gemini CLI real flags/login/tool route; each vendor's program installed by a person |
