# Manual and runner log, round 2 lane 4, Mac mini 2012 (`mini2012`), 2026-12-14

**For:** anyone who has to repeat or check these runs. Machine: Apple Macmini7,1, dev name `mini2012` (192.168.68.109), image IYAKKI 0.1.0-beta.1 built 2026-12-11, UI program `ui-d7f207ac37ab` for the whole run (the round-2 UI patch had NOT reached this machine, so the fixes of the round were not verifiable). Own dev home `~/iyakki-work/dev-home-mini2012`, client `qemu-current-71c8ddb06/iyakki`. Start state: Home, nothing focused, no stray text found (the Cameras view showed only its permission question; Back left it unanswered).

## Runner, all existing scenarios (`./run.sh device-ui --device mini2012 --scenarios all`)
5 passed, 7 failed or errored, 6 skipped (5 min). PASS: home-launcher, model-picker, ide-git-tab-actions, ide-panel-and-terminal, settings-sdk-touch-write. The six `settings-pages`, `display-theme`, `wallpapers`, `appearance`, `text-size` scenarios ERROR (they wait for a classic Settings page name; this build shows the SDK Settings with page name empty), `settings-sdk-open` and `settings-sdk-search-deeplink` FAIL (tree headings and the classic-only page sentence are not in the state text; the tree shows 83 pages with `More (n)` rows). SKIPPED: firewall page, git clone form, agents, git keys, wheel scenarios (no such buttons in the SDK Settings). These are scenario staleness, not device findings; the old scenarios need a rewrite for the SDK Settings.

## New scenarios (dist/devtest/scenarios/*.scn), all PASS on `mini2012` (second run: 9 of 9, files and edit re-run: 2 of 2)
settings-time-page, settings-battery-page, settings-startup-page, settings-storage-page, settings-host-name-page, system-app-tabs, disks-app-list, files-app-navigation, edit-app-panes. A new verb `expect-state-text` (the device's own screen text) was added to the runner because OCR of small text was unreliable on this screen (a first run with OCR failed 5 of 10 for that reason only). The Power page could not be a scenario: the runner guard refuses the label `Power` by design; it was read by hand (below). Restores: edit-app-panes presses `A-` at the end (A+ is the only change); all others are read-only.

## By hand
| Entry | Steps | Seen | Result |
|---|---|---|---|
| r2m-1 | Settings > Power | profiles Performance, Balanced (Chosen), Power saver; `Sleep when idle` Never; power button; line `The processor is in the Performance profile now.` while Balanced is chosen | KI-12403 found |
| r2m-2 | SYSTEM > Hardware, Read again | `Nothing to show.` | KI-12402 found |
| r2m-3 | Settings > Install to disk | `Copying from Copying from /dev/sda (...) (...)` doubled; `No disks found. Look again.` | KI-12401 found and fixed in code |
| r2m-4 | CHECK-UP > Microphone > Record 2 seconds | Fail `The sound stays in the core ...`; audit `start dictation ok` then `discard dictation` | KI-10402 reproduced; fixed in code (judged by the loudest level) |
| r2m-5 | Settings > Time, Battery (`This computer has no battery`), Startup (8 running, 4 not on this machine), Storage, Host name | all as the scenarios expect | rows below |

## Fixes of the round that apply here: NOT verified (UI patch not on the machine)
KI-10601 theme, KI-10603 swipe on a switch row, KI-10602 Manual tests list, KI-10401 sound test wording, Tales two-pane layout, Store KI-10040 and KI-10301, Calendar header, SAMPLE editor via touch KI-9962, Git Branches KI-10101: all need the new UI program; `dev ps` still showed `ui-d7f207ac37ab` at the end of the run. The touch path of KI-9962 on this machine was not tried (no touch screen on this Mac mini).

## Rows
F-SDK-5900 Test 50 to 70, F-SDK-1303 Test 0 to 30 (see their notes). Unit tests (mcargo, Mac .107, iyakki-apps lib): checkup 40 passed incl. the new KI-10402 test; install_source_tests 1 passed.
Left as found: Home signed in; A+ undone by the scenario; no setting changed.

## Follow-up on the patched UI (`ui-6650f7b9ed83`, source 7dac61db4), same day
- The 9 new scenarios re-run: 9 PASS, 0 failed (`~/iyakki-work/devtest-runs/r2-mini2012-new`).
- Install to disk still shows the doubled `Copying from` line (KI-12401 is in this branch, not in the pushed build): old behaviour unchanged. CHECK-UP microphone was not re-run (tile click did not find CHECK-UP in two tries after the group tab); KI-10402 stays as reproduced on the old UI.
- KI-10602 proven (Manual tests list has Raspberry Pi, KV260, Jetson). KI-10301 proven (Not recommended on the cards; switch put back off in Settings > Cloud mode).
- KI-10601 NOT fixed (KI-12405): Light chosen, screen stays dark. KI-10603 NOT fixed here (KI-12406): a swipe from the `12/24 hour` row scrolled and flipped it; put back.
- Tales Write: two panes and compact chips are there; a doubled heading at the top of the left pane (KI-12404).
- Not run: Store KI-10040 (needs an install), Calendar header at big text, Git Branches, SAMPLE editor touch.
Left as found: theme Dark, 12/24 hour 24-hour, Show all AI tools off, Home.
