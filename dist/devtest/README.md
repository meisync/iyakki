# dist/devtest: device UI test runner

Drives a paired IYAKKI device (or a QEMU guest) through developer mode, takes screenshots, checks them and writes a report.
Full guide: `docs/development/DEVICE-UI-TESTS.md`.

```
./run.sh device-ui --list
./run.sh device-ui --device lenovo-t7 --scenarios all --out ~/iyakki-work/devtest-runs/RUN
./run.sh device-ui --device lenovo-t7 --scenarios home-launcher,display-theme --out DIR
./run.sh device-ui --qemu target/buildroot-pc-push --out DIR        # boots a scratch guest (needs tesseract to pair it)
python3 -m unittest discover dist/devtest/tests                      # no device needed
```

Output: `DIR/<device>/<scenario>/NN-label.png`, `DIR/<device>/results.json`, `DIR/<device>/report.html` (self-contained).
Exit status: 0 all run scenarios passed (skips are fine), 1 a scenario failed or errored, 2 nothing could run.

Files: `devui.py` (Device, guard, state/TSV parsing, contrast maths, report), `builtin_scenarios.py` (the Python scenarios and the
`.scn` reader), `scenarios/*.scn` (one-step-per-line scenarios), `qemu_guest.py` (the scratch guest), `run.py` (the runner), `tests/`.
Python 3 standard library only; Pillow and tesseract are used when installed and their checks are reported as skipped when not.

## Rows from a run (F-DEV-37)

```
python3 dist/devtest/run-rows.py DEVICE m-chat-list-and-tools ... --target real --image 0.1.0-beta.2 --home HOME --out DIR   # runs map entries, writes DIR/run-result.json
python3 dist/features/raise-from-run.py DIR/run-result.json --dry-run                                                      # the diff of FEATURES.md; without --dry-run it is written
```
`row-map.json` lists, per `steps/m-*.json` scenario, the rows it checks, the highest Test each may get (70 or 100) and the machine capabilities it needs.
Nothing is raised for a FAIL, a fake target, a scenario not in the map, or a rise of more than 30 points. Tests: `python3 -m unittest discover dist/devtest/tests` and `dist/features/tests`.

## QEMU lane 2 (2026-12-16): `row-map-q2.json`, `steps/q2-*.json`, `run-cycle.py`

A second map for the scenarios written against a QEMU guest of the gate image (owner decision 2026-12-16: a QEMU run counts as real for SDK and app rows). Same format as `row-map.json`; both tools take it with `--map dist/devtest/row-map-q2.json`.
```
python3 dist/devtest/run-rows.py qemu-guest q2-chat-chooser ... --target qemu --image 0.1.0-beta.1 --home GUESTHOME --map dist/devtest/row-map-q2.json --out DIR
python3 dist/devtest/run-cycle.py qemu-guest q2-before-core-restart q2-after-core-restart --action core-live-restart --map dist/devtest/row-map-q2.json --image 0.1.0-beta.1 --home GUESTHOME --ssh-port PORT --key KEY --out DIR
python3 dist/features/raise-from-run.py DIR/run-result.json --map dist/devtest/row-map-q2.json --dry-run
```
`run-cycle.py` runs a BEFORE scenario, does one disturbance in the guest over its root ssh door (today: the running core program is handed to `iyakki live-restart`) and runs an AFTER scenario; the one run in its result is the AFTER entry and passes only when all three parts pass. A BEFORE entry lists `cycle-only` in `needs`, so no run result with only the usual `desktop` capability can raise a row from it.
Limits found on the way: the step words have no scroll, so a Settings page below the visible part of the page list is reached only through a shortcut (the `More (N)` groups, the Overview shortcuts, the `Open Settings` buttons of other apps); CHAT and TALES give the dev client no text (use `expect-control`); the lint refuses a tap on any label with the words power, lock, install, delete and so on (`Clock & alarms` is fine since 2026-12-16, `Power` and `Install to disk` pages are not tapped).

## QEMU lane 3 (2026-12-16): `row-map-q3.json`, `steps/q3-*.json`, `extsteps.py`

Three step words that `iyakki dev steps` does not have are done by the runner itself (`dist/devtest/extsteps.py`; a file that uses one is cut into pieces, the plain pieces go to `dev steps`, the rest are done over `dev state --json` and `dev input`, and one report comes out in the words of `dev steps`):
```
{"scroll": "down 50 at 150,500"}          wheel, 1 to 50 notches, at X,Y or over the control named (default: the screen middle); the Settings page list is at 150,500
{"tap-nth": "Back#2"}                      the 2nd control of that exact name, ordered top to bottom then left to right (Back#1 is the top bar's, Back#2 the page's)
{"expect-switch": "Relay=off"}             the switch or check box of that exact name shows on or off
```
`python3 dist/devtest/run-rows.py qemu-guest q3-settings-developer-mode ... --target qemu --image 0.1.0-beta.1 --home GUESTHOME --map dist/devtest/row-map-q3.json --out DIR`. A Settings page far down the list is reached with `{"scroll": "down 50 at 150,500"}` after `{"key": "s"}`; Settings remembers nothing between runs (`s` shows the list again), but a page that reads a cluster needs `wait 6000` after the tap (KI-28202). Tests: `python3 -m unittest dist/devtest/tests/test_extsteps.py`.

## Step words (lane steptype, 2026-12-16)

`iyakki dev steps` (Rust: `crates/iyakki-ui-sdk/src/testkit_device.rs`, the device in `crates/iyakki-agent/src/devmode/cli_steps.rs`) knows `tap`, `tap-nth LABEL#N`, `type`, `clear`, `key`, `focus-next`, `focus-prev`, `scroll`, `wait`, `expect-text`, `expect-no-text`, `expect-control`, `expect-switch NAME=on|off`, `expect-focus LABEL`, `screenshot`, `dump-tree`; `iyakki dev steps --words` lists them without a device.
- `type` and `clear` go only into a focused plain text field of an app: the client refuses at run time on Home, over an approval or power card, with nothing focused and in any secret, password, vault, key or token field (the text is then never printed: the step shows as `type [hidden]`). The lint of `rowmap.py` also wants an `expect-focus LABEL` naming a non-secret field right before them.
- `key` on Home sends movement keys only; `key Ctrl+Tab`, `Ctrl+Shift+Tab`, `F6` reach an app that opted in to the second walk key (an app that did not gets the plain Tab, as a person's keys do: KI-28001).
- `extsteps.py` is the path for an older client (no `--words`): `run-rows.py` probes `steps --words` and hands the whole file to a client that lists all words, else runs the extra words itself over `dev input`.

## Typing scenarios on the real HP (lane dev15, 2026-12-16): `row-map-dev15.json`, `steps/h15-*.json`

Three files are in the map (a search field that names itself after a tap: Settings, RADIO, GIT). Six more are not in the map and are run with `iyakki dev steps FILE` (CALENDAR + Event, GIT Clone from address, FLOWS New flow, STORE search, BROWSER address bar, CHAT message line): the dialog fields report an empty focus name (KI-29100), so the lint's required `expect-focus` cannot be written; CHAT and BROWSER give no text, so the typed line is read from a screenshot, and `clear` does nothing there (KI-29101), so the files send `End` and `Backspace` steps. Nothing is sent, saved or cloned (Cancel at the end).
## Real Mac mini 2014, lane dev16 (2026-12-16): `row-map-dev16.json`, `steps/d16-*.json`, `steps/d16t-*.json`, `make-tolerant.py`

On a real screen the dev client's text list is one word per entry and about 96 entries long (KI-29200), so many phrase checks written against QEMU fail although the words are drawn. `make-tolerant.py steps/m-X.json` writes `d16t-m-X.json` with one `expect-text` per word (and the longest word for an `expect-no-text`); the originals are untouched and the map entries cap their rows at 70. 22 of the 42 originals that failed on the Mac mini 2014 pass as tolerant variants (Sample panes, Store, Settings fleet, keyboard, account, developer, people, data pages, Calendar, Radio, the core restart pair, the three q3 Settings pages); the rest are real data differences (disks, a K8S cluster, real processes, existing flows) or newer labels (Inbox buttons without key letters).
New typed scenarios (the client refuses typing into secret fields; nothing is sent, saved, cloned or loaded): mapped `d16-chat-filter-type`, `d16-settings-search-type`, `d16-store-search-type`, `d16-flows-search-type`, `d16-inbox-tabs-real` (each starts from Home and returns there); unmapped because the form fields have no accessible name (KI-29201, the lint wants a non-empty `expect-focus`) `d16-calendar-event-form-type`, `d16-flows-new-dialog-type`, `d16-git-clone-form-type`, `d16-browser-address-type`, and `d16-chat-type-message-line`, which FAILS on purpose (KI-29202: `dev state` keeps the focus on `Filter chats`). Run them with `iyakki dev steps FILE` once the right app is open.
```
python3 dist/devtest/run-rows.py mini2012 dist/devtest/steps/d16-chat-filter-type.json ... --target real --image 0.1.0-beta.1 --map dist/devtest/row-map-dev16.json --home DEVHOME --client CLIENT --out DIR
```
