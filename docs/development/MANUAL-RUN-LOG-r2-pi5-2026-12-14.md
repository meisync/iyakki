# Manual real-run log, lane r2-pi5, 2026-12-14

Machine: Raspberry Pi 5 16 GB, dev name `pi5`, 192.168.68.108, image IYAKKI 0.1.0-alpha.12 rpi5-aarch64, core 0.1.0-beta.1, UI program `/usr/bin/iyakki-ui` (the image's own, NOT patched), HDMI 1920x1080, trusted dev computer muthu-amd-2, signed in as admin the whole run (no password typed). Dev home copy `~/iyakki-work/dev-home-pi5`, client of `qemu-current-s1b`. Evidence: ~/iyakki-work/devtest-runs/r2-pi5/pi5/ (runner report.html, results.json, PNGs) and ~/iyakki-work/r2/pi5/.

## State of the Appearance, New screens (experimental) switches at the start (read, none changed by this lane)
ON: Chat, Settings, Doctor, Cameras, Remote files, Network scan. OFF: Use the new screens everywhere, Editor, Terminal, Calendar, Runs, Widget test bench, Linux window, Developer tools, Hardware check-up, System, Drives, PDF viewer, Paired computers, Document search, Inbox, Tales, Cluster, Model lab, Store, Flows, Git repositories, Dashboard. The Widget test bench is OFF. The read was by screenshot with PageDown (no swipe).

## Runner (`./run.sh device-ui --device pi5`)
| Scenario | Result |
|---|---|
| home-launcher | PASS |
| settings-pages | ERROR (waits for page name, old UI gives none: KI-12602) |
| appearance | ERROR (same) |
| firewall-page-text | SKIPPED (no Firewall button found) |
| NEW settings-sound-text, -home-layout-text, -desktop-views-text, -display-text, -screen-saver-text, -desktop-widgets-text, -displays-text, -bluetooth-text, -keyboard-text, -appearance-new-screens-text | PASS (10 of 10) |
| NEW settings-radio-text | SKIPPED (Radio page is behind More (7), search does not find it) |
| NEW settings-accessibility-text, settings-accessibility-toggle (Big focus ring pressed and put back), settings-sound-mute-toggle (Mute pressed and put back), settings-sound-keys (Tab, Down, Right, Left on the volume row, net change none) | PASS |
| NEW radio-app-text | PASS |
The runner was NOT asked for `--scenarios all`: the auto-mode classifier refused that first call (it includes the settings-sdk scenarios that flip the SETTINGS version choice, which the owner's rule does not want on this machine's switches); the read-only and self-restoring ones were named one by one.

## By hand
| Step | What was done | What was seen |
|---|---|---|
| 1 | RADIO from the Media group (the usual tile), Enter on Sooriyan FM, stop by tapping the stop button | ON AIR, 128 kbit/s, level bars moving; stopped: STANDBY, Nothing is playing |
| 2 | Screen saver: Idle for 10 to 5 and back to 10 min; Esc on an open Screen saver style | options open under the row, value kept, 10 min restored (a first Esc left Settings once: KI-12601) |
| 3 | Sound: Increase and Decrease IYAKKI volume, Right and Left keys, Mute with Enter twice, Play a test chime | 15 to 20 to 15 twice; muted true then false; chime says only `Started: playing a test sound.` after 9 s (KI-10401 fix is not on this image) |
| 4 | Desktop widgets: Watch list opened its Symbols field, Esc | field `AAPL, MSFT, NVDA, GOOGL, AMZN`, closed, nothing changed |
| 5 | Search `sound`: groups named above results; Collapse the list: icon rail; reopened Settings: rail kept (saved); Show page names | rail persisted, names put back |
| 6 | Bluetooth: Messages and calls, Allowed numbers, Back, Back | Phone view `No phone is chosen...`; `No numbers yet`; returned |

## Fixes of this round that apply (all fixed in code, none proven: this image runs the old UI)
Tales two-pane layout, Store KI-10040 and KI-10301, KI-10601 (Light theme), KI-10603 (swipe on a switch), KI-10602 (Manual tests list), KI-10401 (sound test says how it ended: the old line was read, unchanged), Calendar header, SAMPLE typing KI-9962, Git Branches KI-10101: not on this image.

## Rows touched
F-SDK-9814, F-SET-42, F-SET-14: Test 70 to 100, Manual passed (done). F-SET-30, F-SET-31, F-SET-40, F-SET-10, F-NET-36: Test 50 to 70. KI-12601, KI-12602, KI-12603 found.

## Left as found
Idle for 10 min, mute off, volume 15 %, Big focus ring off, page names shown (not the rail), no new-screens switch touched, Home on screen, RADIO stopped.
