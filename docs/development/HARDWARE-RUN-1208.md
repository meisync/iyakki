# Hardware run 2026-12-08 (HP, Lenovo, Pi 5)

**For:** the release owner. **Status:** PARTIAL, stopped early (see "Why it stopped"). Evidence: `~/iyakki-work/hwrun-1208/<machine>/`.
Machines: hp-test (192.168.68.64, HP Pavilion 16, `dev info` says IYAKKI 0.1.0-alpha.14 built 2026-12-08), lenovo3 (192.168.68.108, Legion Pro 5, alpha.12 built 2026-12-02), pi5 (not reached). Both laptops stayed signed in; nothing was rebooted, updated or signed out.

| Machine | Check | Row | Result | Evidence |
|---|---|---|---|---|
| hp-test | Top-bar label | F-DEV-22 | PASS (label right for this client) | `hp-test/02-home-widgets-no-plus.png`; `dev whoami` |
| lenovo3 | Top-bar label | F-DEV-22 | PASS (same reasoning) | `lenovo3/01-home.png` |
| hp-test | Home widgets: clock, date, calendar-less panel, Stocks, News with refresh buttons | F-SDK-9999i | FAIL on that image only (it did not contain the `+`; see "HP on 1208h" below, where it is present) | `hp-test/02-home-widgets-no-plus.png` |
| lenovo3 | Home widgets and stock panel | F-SDK-9999i | FAIL on this image: refresh button only, no `+`, no News panel (alpha.12 programs) | `lenovo3/01-home.png` |
| hp-test | News reader (open an item) | F-SDK-9999i | NOT-REACHABLE: not tried, run stopped first | none |
| hp-test | Wi-Fi popup (Settings, Network, Look for Wi-Fi) | F-NET-31 | PASS for opening: popup titled Wi-Fi with 7 networks, lock icons, bars, `in use` on the joined one, Rescan, x. Closing it with `dev input` FAILED, see KI-5998. Nothing joined | `hp-test/04-wifi-popup.png` |
| hp-test | Bluetooth popup | F-SDK-700 | NOT-REACHABLE (popup on screen could not be closed) | none |
| hp-test | Settings Sound Test | (Sound page) | NOT-REACHABLE | none |
| hp-test | Time zone Detect | F-TIME-05 | NOT-REACHABLE. Zone before: `time.zone = America/Los_Angeles` (already Pacific, `dev config get`); unchanged | `dev config list` |
| hp-test | Browser volume and mute | F-SND-22 | NOT-REACHABLE | none |
| lenovo3 | Machines tile, Ctrl+Alt+S | F-FLEET-33 | NOT-REACHABLE (not tried) | none |
| both | Screen switcher, background runs | - | NOT-REACHABLE | none |
| lenovo3 / hp-test | Master and host pairing (task B) | F-FLEET-19 and others | NOT RUN | none |
| pi5 | All Pi 5 checks | - | NOT RUN | none |

## Label rule (check 1)
`iyakki_shared::devmode::access` gives `OS DEV` when any paired computer holds an OS-level scope, `APP DEV`, `DEV · custom`, plain `DEV`. A paired computer with the trusted-computer switch on adds the banner `DEV · TRUSTED COMPUTER <name>`, which the row says keeps its own words, and this is what both screens show (muthu-amd-2 is trusted on both). Our client holds update, power, files:system and kube:write on the HP (OS-level) and update on the Lenovo, so the access label would be `OS DEV`; the trusted banner takes the place of it. Right as designed; the `OS DEV` word itself was not seen on a screen.

## Findings
* The HP's `dev screenshot` and `dev state` first gave a 640x719 picture of a classic shell layer (buttons in 640 space, text in 1920 space) and a few seconds later the real 1920x1200 UI. Screens lag injected input by several seconds. Not reproduced afterwards; noted only.
* `input click "x"` matches `mutratakaaar_EXT` and `xfinitywifi` in the Wi-Fi popup (substring match); the client refused and asked for more of the name, nothing was clicked.
* KI-5998: the Wi-Fi popup could not be closed with a touch tap on its x, with a swipe, or with the Escape key, over `dev input`; `dev state` also does not see the popup (it keeps listing the page below). The popup was still open when the run stopped.

## Why it stopped
The Wi-Fi popup stayed open on the HP after four attempts to close it (tap on x, swipe, Escape twice). A fifth attempt (key name `Esc`) was refused by the tool permission layer, so I stopped sending input to a machine the owner is watching. The owner can close the popup with the keyboard or mouse. The remaining checks, Task B (pairing) and the Pi 5 section were not run. No FEATURES.md row changed: nothing passed end to end on hardware.

## Pi 5 section
Not run (the lead's later request). Plan: label, Home and tile open and close, Settings Sound / Bluetooth / Wi-Fi / Display read only with a screenshot each, `dev diag`, Pi rows (HDMI sound card, F-SDK-5800 read only); Wi-Fi/Bluetooth popups, fleet screens, Machines tile, stock `+` are NOT-IN-THIS-IMAGE on alpha.12.

## HP on 1208h
Machine hp-test (192.168.68.64), signed in as admin, nothing rebooted, updated or signed out, nothing typed into a password field, nothing joined or paired. Evidence: `~/iyakki-work/hwrun-1208/hp-1208h/`. Note: `dev info` on this machine printed `IYAKKI 0.1.0-alpha.14 built 2026-12-08` (uptime 4 min at start), not the 1208h string; the screens do have the 1208h features. Lenovo (task B): `dev --device lenovo3 diag` says image 0.1.0-alpha.12 built 2026-12-02, so NOT-READY: task B skipped.

| Check | Row | Result | Evidence |
|---|---|---|---|
| 1 Stock panel `+`, Add symbol card, Esc, News reader | F-SDK-9999i | PASS: `+` (button `Add symbol`) opens the card, Escape closes it, nothing added; a News headline opens the reader (title, source, text, Close), `input click "Close"` closes it | `01-home.png`, `02-add-symbol.png`, `03-after-esc.png`, `04-news.png` |
| 2 Wi-Fi popup opens and closes | F-NET-31 | PASS: opens with 7 networks, `dev state` lists the popup texts (Rescan, network names), key Escape closed it on the first try; nothing joined | `14-wifi-popup.png`, `15-wifi-after-esc.png` |
| 3 Bluetooth popup | F-SDK-700 | NOT-REACHABLE: Bluetooth is off on this machine (`powered off`), Scan answers `Turn Bluetooth on first.`; I did not switch the radio on. Page and the paired phone card seen | `09-bluetooth.png`, `10-bt-scan.png` |
| 4 Settings, Sound, Test | Sound page | PASS for the card and no error: `Play a test chime` started at once (no question card appeared), message `Started: playing a test sound.`; sound itself not heard | `07-sound.png`, `08-chime.png` |
| 5 Time zone | F-TIME-05 | PASS: zone America/Los_Angeles; `Detect now` showed `Time zone set to America/Los_Angeles (from ipinfo.io).`, zone unchanged | `11-time.png`, `12-detect.png` |
| 6 Machines tile and chord | F-FLEET-33 | PASS for the top-bar button: list shows hp-test (up, idle) and lenovo3 (up, idle), Escape closes it without switching. Ctrl+Alt+S: NOT-REACHABLE (the dev key names have Ctrl+x but no Alt chords: `ctrl+alt+s` is refused by the client) | `05-machines.png`, `06-ctrlaltS.png` |
| 7 Dev label | F-DEV-22 | PASS: top bar reads `DEV · TRUSTED COMPUTER muthu-amd-2`; state lists a `developer mode on` button | `01-home.png` |
| 8 Dialog border | dialog border line | PASS by sight on the Add symbol card, the News reader and the Wi-Fi popup: a thin light outline around the panel. A Settings confirm dialog was not opened (the only ones near are Sign out / power) | `02-add-symbol.png`, `04-news.png`, `14-wifi-popup.png` |

### What `dev state` shows for popups
Add symbol card and the News reader: `dev state` keeps `app: Home` and lists the page below, but the reader's buttons are reachable by label (`click "Close"`); the Add symbol card text was not listed. The Wi-Fi popup texts were listed. Escape closed all three.

### KI-5998 (Wi-Fi popup close)
Not reproduced on this image: Escape closed the popup first time, and `input click "Close"` closed the news reader. The earlier failure was on the older image. The KI stays open until a second run confirms it on a clean image; one hardware run is not enough to raise any Test number (AUTOTEST.md: 100 needs a machine-level PASS with human evidence), so no Test or Manual field changed; dated notes were added to F-SDK-9999i, F-NET-31, F-FLEET-33, F-DEV-22 and F-TIME-05.
Left on Home when done.

# Hardware run on image 1208h

## MacBook Pro on 1208h

Machine: mbp-t7, Apple MacBookPro14,1, 192.168.68.62, signed in as admin, dev mode (trusted computer). Run 2026-12-08, read-mostly, no reboot, no sign-out, no password field touched. Evidence under `~/iyakki-work/hwrun-1208/mbp-1208h/`.

Finding first: `dev info` reports `IYAKKI 0.1.0-alpha.14 ... built 2026-12-08`, core 0.1.0-alpha.14, uptime about 2 min, and Home shows no MACHINES tile. So this is not the build with the Machines tile (the withdrawn finding).

| # | Check | Result | Row | Evidence |
|---|-------|--------|-----|----------|
| 1 | Top-bar dev label | PASS: `DEV - TRUSTED COMPUTER muthu-amd-2` in the top bar of Home and Settings | none | 01-home.png |
| 2 | Stock panel `+`, Add symbol card, News panel | NOT-REACHABLE: no stock panel on any Home group; Settings, Desktop widgets says the stock bar is Off and needs a consent yes (not given: it would send data) | F-SDK-9999i | 04-widgets.png |
| 3 | Wi-Fi popup | NOT-REACHABLE: Wi-Fi is joined (wlan0, excellent signal); the picker opens only when not joined, and Settings, Link has no button for it. Nothing joined | F-NET-31 | 02-machine-page.png |
| 4 | Bluetooth popup | NOT-REACHABLE: controller is powered off, Scan answers `Turn Bluetooth on first.`; radio not switched on, nothing paired | F-NET-19 | 04b-bluetooth-page.png, 04d-bluetooth-popup.png |
| 5 | Settings, Sound, Test card | PARTIAL: `Play a test chime` started at once with no question; page says `playing on Speakers/headphones (HDA Intel PCH) - automatic`, IYAKKI volume 70 %, mute off, boost 0 dB. Not heard (no one in the room to listen) | none | 05a-sound.png, 05b-test-card.png |
| 6 | Battery and keyboard backlight pages | PASS read-only for Battery (page shows `No battery found`, KI-6001); no keyboard backlight page exists (Keyboard page has none, Display has Brightness 100 %) | F-BATT-04 | 06a-battery.png, 06b-keyboard.png |
| 7 | Machines tile, Ctrl+Alt+S | NOT-REACHABLE: no MACHINES tile in the six groups (the withdrawn finding); the dev client cannot send Ctrl+Alt+S (only Ctrl+x keys) | F-FLEET-33 | none |
| 8 | Settings confirm dialog border | PASS: the Finnhub consent card (Desktop widgets, Consent card) shows the thin border line; Cancel closed it, nothing saved | dialog border | 08-confirm-dialog.png, 08-crop.png |
| 9 | Time zone | PASS read-only: America/Los_Angeles, automatic zone on (ipinfo.io), 24-hour, network time on | none | 09-time.png |

Ended on Home (99-home-end.png). Bugs: the withdrawn finding, KI-6001. Also noted: the dev client has no way to send Ctrl+Alt chords.

**Lead's correction (2026-12-08, 15:05):** the withdrawn finding (the MacBook Pro 'is not the 1208h build, no Machines tile') was withdrawn. `dev diag` shows the same image string on the HP and the MacBook Pro (`0.1.0-alpha.14 ... from v0.1.0-alpha.14-362-g2240ac626`, the commit of 1208h; `dev info` prints only the base name). The Machines view is opened by Control + Alt + S and by the top-bar chip that appears when a fleet has members, not by a Home tile; the stock panel is Off by default in Settings, Desktop widgets. The `No battery found` finding (KI-6001) stands.

## Live updates 2026-12-08

The two GRUB-booted machines (lean packs are refused there) were brought to the 1208h programs by the delta route: three delta patches per machine (`iyakki`, `iyakki-ui`, `iyakki-audiodec`, taken from `pack-1208h/boot/ROOT.SFS`), applied with `dev patch apply --next-boot --shell`, then `dev reboot`. No kernel, initrd or GRUB change. The running files match the pack byte for byte (sha256 of `/usr/bin/iyakki` 67299c0d..., `iyakki-ui` 3c65c333..., `iyakki-audiodec` c9d07c67...).

| Machine | Before | After | Sign-in |
|---------|--------|-------|---------|
| lenovo3 (Legion Pro 5, 192.168.68.108) | image alpha.12 (2026-12-02) with older live patches | 1208h programs, patches `lenovo3-iyakki-1208h`, `lenovo3-iyakki-ui-1208h`, `lenovo3-iyakki-audiodec-1208h`; boots to the Sign in screen | NOT DONE: this computer holds no `input:password` scope on lenovo3, so typing at the password field is refused; the owner signs in or grants the scope in Settings, Developer mode. Home, top-bar label and Settings are unchecked there |
| macmini-disk (Mac mini 2018, 192.168.68.102) | image alpha.11 (2026-12-01) with older live patches | 1208h programs, patches `macmini-disk-iyakki-1208h`, `-iyakki-ui-1208h`, `-iyakki-audiodec-1208h`; signed in, Home shows `DEV - TRUSTED COMPUTER`, Settings opens | done |

What stays old: the base image files (the kernel, initrd, GRUB, every file that is not one of the three programs); `dev diag` and Settings still print the old image string (alpha.12 on lenovo3, alpha.11 on the Mac mini) because that string comes from the image, not from the programs. The Lenovo had 16 patches (the limit), so the four newest `lenovo3-iyakki*` alpha.14 patches (12081035, 12080503) were removed first; the Mac mini had room.

Rollback: `iyakki dev --device NAME patch remove ID` for the three `*-1208h` ids (newest first), then `dev reboot`; the alpha.14 patches underneath come back. Pulled old programs: `~/iyakki-work/patch-1208h/NAME/old/`.

## Lenovo and HP fleet pairing 2026-12-08

Lane hwfleet. Master lenovo3 (192.168.68.108, 2560x1600), host hp-test (192.168.68.64, 1920x1200), both on the 1208h programs, signed in, group `pairtest`. Neither machine was restarted, updated or signed out. Screenshots are in `~/iyakki-work/hwrun-1208-fleet/` (not in the repo). The dev client cannot send Control + Alt chords, so the Machines tile was reached through the top-bar switcher.

| # | Step | Result | Evidence |
|---|------|--------|----------|
| 1 | Pair the Lenovo with the HP | NOT-RUN: the two were already one pair group (`Settings, Fleet`: hp-test `this computer`, lenovo3 `up`, both listed with fingerprints); not unpaired to pair again | 08-hp-fleet.png |
| 2 | Both appear in the master's list | PASS: switcher shows `lenovo3 - up - idle` and `hp-test - up - idle`; MACHINES tile lists both with fingerprints | 03-lenovo-chip.png, 12-lenovo-after-allow2.png |
| 3 | Open the Machines tile from Home | FAIL: no Home group shows it (KI-6002); Control + Alt + S not sendable; the tile opened only through the switcher | 02-lenovo-devices.png |
| 4 | Pick hp-test on the master | PASS: card on the Lenovo `Show hp-test [13d6-...] on this computer ... Allow / Deny` (answered on the Lenovo) | 05-lenovo-card.png |
| 5 | Host not sharing | PASS: sentence `hp-test is not sharing its screen` (KI-5973 wording); sharing switched on at the HP in Settings, Fleet (trusted dev computer answered the hard card, audit `display.host.on`) | 06-lenovo-after-allow.png, 09-hp-share-card.png |
| 6 | Approve on the host | PASS with a detour: the card sits in the HP's MACHINES tile, which the HP could open only by picking lenovo3 in its own switcher after the Lenovo shared its screen too (KI-6002). The HP page then said `lenovo3 asks to see this screen and type on it. Allow?`; answered at the HP. Audit HP: `display.view.request`, `display.view.approved`, `display.screen.open`, `display.view.start viewer=lenovo3` | 17-hp-machines.png, HP and Lenovo `dev logs --system` |
| 7 | Host appears as shown on the master | PASS: tile shows `Screen of hp-test` 2322x1451 and the list line `hp-test ... shown now` | 12-lenovo-after-allow2.png, 18-lenovo-view.png |
| 8 | Type a short text across | PASS: with the HP on Settings, search cleared, `dev input text 'qzx'` on the Lenovo made the HP's Settings search field read `qzx`, `Nothing matches "qzx"`; audit `display.input.start/stop events=13` on both. No password field involved | 23-hp-typed-qzx.png |
| 9 | Host's screen full size | PARTIAL: the view is already 2322x1451 of 2560x1600 and there is no separate full-size control; the picture itself stayed flat (KI-6003, UNPROVEN) | 18, 19, 20-lenovo-view-*.png |
| 10 | Control + Alt + Home | NOT-REACHABLE: the dev client cannot send it | none |
| 11 | Leave | PASS: top-bar switcher, pick lenovo3: master back on Home, audit `display.view.stop ... reason=back`, host `closed by the viewer`, `events=13` | 25-lenovo-left.png |
| 12 | Cut the link (cable pull) | NOT-REACHABLE (not allowed to disturb the network); `Stop sharing this screen` at both hosts was pressed at the end: `This computer no longer shares its screen; a running view ended` | Settings, Fleet |

Side effects and mistakes. Both machines now had a pending or running view of each other (HP asked to see the Lenovo, whose approval line also says to open the list with Control + Alt + S). One blind `Down`+`Return` on the Lenovo's Home opened Remote files (empty, harmless, closed with Back); lesson: check the switcher is open with `dev state` before keys. Escape was not sent to either Home. The audit of the two machines was not searched for the typed test text because it was not a secret. Both machines ended on Home; both `Share this screen` switches are off again, as they were. Bugs: KI-6002, KI-6003.

## Phone run 2026-12-08

Phone: Samsung SM-E156B (serial RZCX90NSW5W), the owner's own phone. Only `adb install -r` of the debug APK over the existing app (same debug key, accepted). Nothing uninstalled, no data cleared, no other app touched. APK: `~/iyakki-work/mobile-apk/a15phone/iyakki-mobile-0.1.0-alpha.14-experimental-debug.apk` (sha256 c4fea292deb65b2074a4e773aea9a811eb6db51c70b3e077db1d4f12fd7d9584), built from release/alpha.15 d9a7a0178 by `dist/mobile/build-apk.sh`; the core wasm (`iyakki-mobile-wasm`, 583329 bytes, `check-core.mjs` ok) was built on a Mac with mcargo (192.168.68.104) and copied back with scp; the APK was assembled on the AMD PC (aapt2/d8/apksigner only, no cargo). Page files in the installed APK are byte-identical to the worktree (checked by pulling the APK). Evidence: `~/iyakki-work/hwrun-1208-phone/`.

| Step | Result | Evidence |
|---|---|---|
| 1 Build the APK | PASS | see above |
| 2 Install and launch | PASS (`Success`, version 0.1.0-alpha.14-experimental) | a-launch-1.png |
| 3a Start-up shows only the logo while loading | PASS: shots taken in a loop right after launch show the emblem alone on the dark screen (two sizes), no header, buttons or text; then My computers | a-launch-1.png, a-launch-3.png, a-launch-5.png |
| 3b QR page: Scan, Make a code and Wallet under one QR tab; Make page without Wallet | PASS, with a bug: the page has `Scan a code`, `Make a QR code`, `Wallet` (b-qr7.png); the Make page has Text box, Take the phone's clipboard, Show the code and no Wallet button (b-make.png). But from Home the QR tile does not land there on one tap (KI-6004) | b-qr7.png, b-make.png, b-qr.png, b-qr3-fast.png |
| 3c Wallet card: remove with a confirm, set an expiry | PARTIAL / NOT-REACHABLE: a throwaway code `hwrun1208test` was made (QR shown), the Save form has name, number, unit list with hours, days, months, years (PASS for the units) and Save pressed. Save needs the phone's own lock (system biometric prompt, `BiometricPromptRoot`); I may not use the owner's fingerprint or PIN, so I cancelled it (`Not opened.`). Nothing was saved, so the wallet list, Remove with confirm, and Expiry on a saved card were not reached; no card of the owner was opened | c-unit-list2.png, c-shown.png, c-save-section.png, c-kbd-closed.png |
| 3d Zoom changed after a remote view | NOT-REACHABLE: needs a remote view of one of the owner's computers and a person to judge the zoom; not started | none |

Bug found: KI-6004 (the QR tile's tap also presses the button under it). Another look: the wallet lock prompt came up unintentionally twice through that bug, both cancelled with Back; no card was shown. A short tail: the Save form's name field showed the typed text as grey, like a placeholder; unclear if it is the value (not checked further). The phone was left on the app's home screen (My computers), z-final-home.png.

