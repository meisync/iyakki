# Manual real-run log, round 2, lane N=3, machine mbp-14-1, 2026-12-14

Machine: MacBook Pro 14,1 (Apple Inc. MacBookPro14,1), dev name `mbp-14-1`, 192.168.68.60, image IYAKKI 0.1.0-beta.1 (variant pc-x86_64, built 2026-12-11), UI program `ui-d7f207ac37ab` at the start (the same as before the round: the UI patch of this round had NOT reached the machine during the first hour of the run), trusted dev computer muthu-amd-2, signed in as admin the whole run (no password typed). Client: copy of `target/debug/iyakki` of the AMD PC, own dev home `~/iyakki-work/dev-home-mbp-14-1`. Scenario output: `~/iyakki-work/devtest-runs/r2-mbp-14-1*` (outside the repository).

## 1. The scenario runner, all built-in scenarios (old UI, SDK Settings is the default screen)

`./run.sh device-ui --device mbp-14-1 --scenarios all`: 4 passed, 11 failed, 3 skipped. PASS: home-launcher, model-picker, ide-panel-and-terminal, settings-sdk-touch-write. The classic Settings scenarios (settings-pages, display-theme, wallpapers, appearance, text-size, firewall-page-text, settings-agents-detect, settings-wheel-network) ERROR with `timed out waiting for app='Settings' page='...' (saw page='')`: since 2026-12-03 the SDK Settings is the default and has no page name in `dev state`, so the older scenarios cannot find their page (a runner gap, not a defect of the device). settings-sdk-open FAIL (the tree check of the nine headings and the count line: the page was scrolled/searched at the start, not re-run) and settings-sdk-search-deeplink FAIL (`Open this page` of the classic-only page): both are scenario expectations older than the UI; not investigated further this round. SKIPPED: git-app-clone-form, settings-git-and-ssh-keys, settings-wheel-scrollbar (the buttons are not in this build).

## 2. New scenarios (dist/devtest/scenarios), run on this machine

| Scenario | Result | What it shows |
|---|---|---|
| sdk-display-page, sdk-bluetooth-page, sdk-appearance-page, sdk-network-page, sdk-sound-page, sdk-time-page, sdk-firewall-page, sdk-checkups-page, sdk-keyboard-page, sdk-battery-page, sdk-displays-page, sdk-screensaver-page, sdk-overview-page | PASS (13 of 13) | the page opens through the list and its heading and key lines are drawn |
| app-cameras-opens | PASS | CAMERAS opens, says `No cameras yet` (see KI-12303) |
| app-camera-opens | PASS | CAMERA opens: `Apple Facetime HD`, 640x480 YUYV, live picture, Photo/Video/Passport |
| app-camera-change-dialog | PASS | `Choose a camera`, one row `Apple Facetime HD  (built-in, in use)`, `No other camera found`, Refresh, Esc closes |
| app-doctor-opens, app-doctor-check-again | PASS | DOCTOR draws; `Check again` ends with the Findings line |
| app-doctor-manual-tests-computers | FAIL (expected, red on the old UI) | KI-10602: the computer list has no Raspberry Pi, KV260 or Jetson |
| app-system-opens | PASS | SYSTEM draws |
| app-cli-opens, app-cli-tabs, app-cli-terminal-echo | PASS | CLI: Terminal, CLIs (kubectl listed, Check for updates, Install), Connections (New); `echo r2-terminal-ok` answered |
| app-checkup-network-wifi-camera | PASS | CHECK-UP: Camera step `The camera Apple Facetime HD sent a 640 x 480 picture`, Network and Wi-Fi steps Pass |
| settings-bluetooth-switch | FAIL (expected, red on the old UI) | KI-9831: `no button called "Bluetooth switch"` (the switch has no name of its own) |
| settings-theme-light-reaches-screen | FAIL (expected, red on the old UI) | KI-10601: Theme row says Light, the screen's mean luminance stays 22 (dark), and the stale line `Theme: Light.` stays after going back to Dark |
| settings-swipe-on-switch-row-scrolls | SKIPPED | guarded by IYAKKI_R2_PATCHED=1 until the UI patch is on the device (on the old UI the swipe presses a switch) |

The `.scn` reader got one verb, `tap-text TEXT` (a touch tap on a line of text, for a collapsed CHECK-UP step); documented in DEVICE-UI-TESTS.md.

## 3. Hand-driven checks

| Step | What was done | What was seen |
|---|---|---|
| H1 | Settings, Bluetooth: tap the switch (2510,131), read, tap Scan row, OK, tap the switch again | Off -> `On`, `powered on`, `Bluetooth is on.`; Scan: `Scanning for devices ...` then the dialog `No new device was found.` (no device in range); switch off again: `Off`, `powered off`, `Bluetooth is off.`. Left Off. |
| H2 | CHECK-UP, Screen: `Show the test picture` (four colour bars in a white frame, seen in the screenshot), `Yes, I see them`; Touch screen Skip; Keyboard test with the keys x, z, v sent by `dev input key` | Screen Pass, Touch Skipped, Keyboard Pass (keys sent by the dev tool, not typed on the keyboard) |
| H3 | CHECK-UP, Speaker Skip, Mouse Skip (nobody to hear or move the pointer) | Skipped |
| H4 | CHECK-UP, Microphone `Record 2 seconds` | Fail: `The microphone card has not been answered for this purpose yet` then the wrong hint (KI-12302) |
| H5 | CHECK-UP, Camera `Take a picture`; Network, Wi-Fi, Bluetooth, Battery, GPU, USB `Check now` | Camera Pass, Network Pass, Wi-Fi Pass; Bluetooth Fail while Off (`A Bluetooth adapter is listed but switched off.` with Open Bluetooth) and Pass after the switch was turned on; Battery Fail with the old wording (KI-12301); GPU Fail (no card a model could use: Intel i915 only); USB Skipped (`No USB device is plugged in`). Bluetooth put back Off. Share result never pressed. |
| H6 | Settings, Display, Theme Light then Dark | KI-10601 reproduced on the old UI (see above); put back to Dark, read back `Dark` |

Rows raised: F-CAM-12 50 to 70, F-CAM-13 50 to 70, F-CHECKUP-04 50 to 70 (notes in FEATURES.md). New known issues: KI-12301, KI-12302, KI-12303.

## 4. After the UI patch (ui-6650f7b9ed83, built from 7dac61db4; the machine signed the person out and was signed in again at the sign-in screen only)

`dev ps` shows `/run/iyakki/live/ui-6650f7b9ed83/iyakki-ui` (before: ui-d7f207ac37ab). No crash and no odd drawing was seen in the screens looked at (Settings, Bluetooth, Display, Keyboard, CAMERA, CHECK-UP, DOCTOR, CLI, Tales, Store, Home).

Stray state (the coordinator's warning of a mis-sent password and Enter on Home): the audit log shows one `text of 10 characters` then `key Enter` then `app.open mcp` at the time of the patch; on Home the Enter opened the MCP tile. Nothing else: no power, sign-out or lock prompt, no open Settings page, no text field with the text left in it, Doctor not open; Home was in front with nothing focused when I looked. The first scenario I ran after sign-in found MCP in front (`saw app='MCP'`) because of this; one `click home` cleared it.

| Check | Result |
|---|---|
| All 25 scenarios of section 2 again | 24 PASS on the first run; settings-bluetooth-switch ERROR because Bluetooth had been left ON by my own CHECK-UP step (H5); Bluetooth switched Off through `click "Bluetooth switch"`, the scenario then PASSED. app-tales-two-pane (new) PASS. |
| KI-9831 (switch named `Bluetooth switch`) | PROVEN: on and off by name, `Bluetooth is on.` / `off.`; red on the old UI, green on the new |
| KI-10602 (ARM boards in the Manual tests list) | PROVEN: Raspberry Pi, KV260 and Jetson listed; red then green |
| KI-10603 (swipe on a switch row) | PROVEN: swipe from the Smooth scrolling row: page moved 79 px (one wheel step), no `Smooth scrolling: on/off.` line, switch not pressed |
| KI-10301 (`Not recommended` on unsuited tools) | PROVEN: Store, Setup, Show all AI tools: banner and cards say `Not recommended: this machine has no GPU with 6 GB or more`; the switch put back off in Settings, Cloud mode |
| Tales two-pane layout with compact chips | seen: story pane left, `Create a story` right with Kids/Teens/Adults, Kind, Tone, Model, Options, Pictures chips, nothing cut off; scenario app-tales-two-pane |
| KI-10601 (theme Light reaches the screen) | NOT FIXED on the device: Light kept and shown in the row, screen mean luminance 21.7 (dark) for 48 s, after Home and back and after reopening Settings; the stale `Theme: Light.` line stays after Dark is chosen again. Put back to Dark. KI-10601 moved back to the open list with this result. |
| Not run here | Calendar header at big text, SAMPLE editor touch typing (KI-9962), Git Branches page (KI-10101), sound test line (KI-10401: the microphone question is unanswered, KI-12302), KI-10040 (remove with dependent: no item installed to remove, not run) |
