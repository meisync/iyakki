# Device UI tests

**For:** people who test the shell on a real device or in QEMU, and the pipeline. **Status:** F-DEV-17, partial (see the row).

Owner request 2026-11-15: whenever something is tested by hand on the Lenovo (or any machine), the same steps are captured as screenshots
and scripted so the pipeline can run them. `dist/devtest/` does that through developer mode (`docs/DEVELOPER-MODE.md`): `dev state`
(app, page, focused field, text and buttons with places), `dev input key|click|tap|text`, `dev screenshot`, `dev config get`.

## Run it

```
./run.sh device-ui --device lenovo-t7 --scenarios all --out ~/iyakki-work/devtest-runs/RUN
./run.sh device-ui --qemu target/buildroot-pc-push --scenarios all --out DIR
```

`--device` takes a name from `iyakki dev devices` (the client is `$IYAKKI_CLIENT` or `target/release/iyakki`; the runner never builds it).
The device must be signed in and showing Home or Settings; anything else in front means every scenario is SKIPPED with that reason
(the person is using it, or it is at the sign-in screen). The runner uses only paired devices you name.

## Reading the report

`DIR/<device>/report.html` is one file: a table of scenarios (pass, fail, error, skipped, with the reason), then for each scenario its
checks (including the skipped ones, marked) and its screenshots as thumbnails with the text read from them (OCR when tesseract is
installed). The full PNGs sit in `DIR/<device>/<scenario>/NN-label.png`; `results.json` has the same data. Exit status 0 means no scenario
failed or errored (skips are fine) and at least one ran; 1 a failure; 2 nothing could run (device unreachable, all skipped).
A FAIL is a finding, not noise: for example the contrast checks measure the real pixels, so a Light theme page whose subtitle is grey on
a dark wallpaper fails with the measured ratio.

## Safety rules (the guard in `devui.py` enforces them; tests in `dist/devtest/tests`)

* `dev input` cannot answer approval cards or the power menu; scenarios never depend on one, never use `dev shell` or `dev reboot`.
* Never type a password, never sign in. A screen that is not signed in refuses all input.
* Every key, text and tap is checked against a **fresh** `dev state` first. On Home only navigation keys, `s` and `w` go through (Esc, `q`,
  `o`, `p` and every other letter are shortcuts there: sign out, power menu, apps). `text` goes only into a focused, non-secret field and never
  on Home. Power, sleep, lock and the sign-out chord are refused everywhere; taps on labels that look like power, sign out, delete, reset are refused.
* Scenarios that change a setting read the original first and register `t.on_restore(fn)` BEFORE changing it; the runner runs the restore in a
  `finally`, whatever the checks said, and a failed restore fails the scenario. Then it returns to Home with the top bar's home button.
* QEMU only: the throw-away guest gets a scratch account made by typing, the way `dist/qemu/dev-pair-test.py` does it. That never happens on a real device.

## Writing a scenario

Python, in `dist/devtest/builtin_scenarios.py`:

```python
@scenario("my-page", devices=("real", "qemu"), restore="none (read-only)")
def my_page(t):                       # t is a devui.Test
    st = open_page(t, "Network")       # Home -> `s` -> sidebar button; raises Skip when the page is not in this build
    s = t.shot("network", st)          # NN-network.png
    t.assert_not_blank(s)
    t.assert_line_contrast(s, r"^Network$", 4.5)
    t.assert_no_overflow(st)
```

Helpers: `t.dev.state() key() click() click_sidebar() tap() tap_text() wait_for(app=, page=, text=) config_get()`, `t.shot`, `t.check`,
`t.assert_text` (OCR, else the state's text), `assert_not_blank`, `assert_contrast(region)`, `assert_text_contrast`, `assert_line_contrast`,
`assert_no_overflow` (sideways only: a page taller than the screen scrolls), `t.differs(a, b)`, `t.on_restore`. A feature that is not in the
build: `raise Skip("not in this build")`, never a failure.

Text files, `dist/devtest/scenarios/*.scn`, one step per line (`#` comments; header lines `name:`, `devices:`, `restore:`, `doc:` first):
`key NAME`, `text ...`, `click LABEL`, `click-sidebar LABEL`, `tap-text TEXT`, `wait app=X page="Y Z" text=REGEX`, `shot LABEL`, `expect-text REGEX` (OCR), `expect-state-text REGEX` and `expect-no-state-text REGEX` (the text `dev state` reports: exact on small screens),
`expect-not-blank`, `expect-page NAME`, `skip-unless-button LABEL`, `restore-click LABEL`. See `scenarios/firewall-page.scn`.

## First scenarios

`home-launcher`, `settings-pages` (8 sidebar pages plus the search box), `display-theme` (restores the theme), `wallpapers` (`w` on the Display page,
restores by picture), `appearance` (skipped when the build has no such page), `model-picker` (chat, Ctrl+P, Down keys; never Enter), `text-size`
(restores `display.size`), `firewall-page-text` (a text scenario).

## QEMU mode

`--qemu BUILD_DIR` boots `images/` of that folder the way `dist/qemu/dev-pair-test.py` does (the `Vm` class of that script is the boot recipe and the pairing steps, and
`qemu_guest.py` calls it: nothing is mirrored), makes a scratch account, switches developer mode on, reads the one-time code off the
screen with tesseract, pairs this computer and grants the diagnostic scopes. **Without tesseract the pairing code cannot be read**: the guest is
booted, two monitor screenshots (first screen, Home) are checked (not blank, they differ) and every other scenario is SKIPPED with that reason.
Set `IYAKKI_DEVTEST_KEEP=1` to keep the scratch folder.

## Settings written on the UI SDK (three scenarios, `scenarios/settings_sdk.py`)

Python scenarios may also live in `scenarios/*.py` (the loader imports them). These three run on a real device and in QEMU; each turns the
SDK Settings on through Settings, Appearance, key U (`SETTINGS version`), and puts the choice back through the classic Appearance page (the SDK host's
classic `Network` page has a button that opens the classic Settings):

* `settings-sdk-open`: the areas tree on the first screen (Account, Data, People, System; page rows are titles, not raw ids), search finds `firewall` and
  `time`, and the first page of each of the 16 areas (found by search, because the tree stops scrolling, KI-1057) opens: heading below the top bar, no error
  line, not blank; at least 13 areas must open a panel (15 do; Network is a classic page with its button).
* `settings-sdk-touch-write`: Time page, a touch tap on `12/24 hour` changes the clock face (page and top bar), the button does not move, a second tap at the
  SAME place changes it back (the KI-1056 check); the face is read first and tapped back in the restore.
* `settings-sdk-search-deeplink`: search `wifi` must show the classic tag (fails today: KI-1058), `network` shows it, the `VPN` result opens the VPN panel,
  the shell's deep links F7 (Time) and the DEV badge (Developer mode) open their panels. `tab:vpn` itself cannot be sent by `dev input` (noted as skipped).

QEMU image of the current commit: `dist/devtest/qemu-current.sh` makes `~/iyakki-work/qemu-current-<commit>/` (reuses an existing full build's kernel and RAM disk, adds
the core program of HEAD AND the UI program `iyakki-ui` of HEAD (a second build, since the UI is its own program by default) as a second cpio, records the commit in `COMMIT`; about 4 min the first time for each build, 30 s for the folder). Run with
`IYAKKI_QEMU_MEM=4096 IYAKKI_CLIENT=<folder>/iyakki IYAKKI_USB=target/debug/iyakki-usb TMPDIR=~/iyakki-work/tmp-local ./run.sh device-ui --qemu <folder> --scenarios settings-sdk-open,settings-sdk-touch-write,settings-sdk-search-deeplink --out ~/iyakki-work/devtest-runs/NAME`.
4096 MB is needed: the RAM disk of a current full build unpacks to 1.4 GB, over half of 3 GB, and the guest then has no network (pairing times out).

## Test gestures, sizes and row evidence (F-DEV-26 to F-DEV-33; design in `DEVTOOLS-PLAN.md`)

All of it is developer mode only: a paired computer with the `input` scope (state: `debug`, pictures: `install`), every call in the audit log
under its own name. Not run on a device yet: the examples are the forms the unit tests drive.

| What | Command (developer client) | Scenario step (`.scn`) | Python (`t.dev`) |
|---|---|---|---|
| Wheel | `iyakki dev input wheel 640 400 down 3` (`up`, `left`, `right`; 1 to 50 notches) | `wheel down` or `wheel down 640 400 3` | `wheel(x, y, "down", 3)` |
| Pinch (two fingers) | `iyakki dev input pinch 640 400 100 150 400` (from 100% to 150% in 400 ms) | `pinch 640 400 100 150` | `pinch(x, y, 100, 150, ms=400)` |
| Drag (press, hold, travel, release) | `iyakki dev input drag 300 500 300 200 --hold 600 --ms 500` | `drag 300 500 300 200 hold=600 ms=500`, `drag-from "Row name" 0 -200 hold=600` | `drag(x1, y1, x2, y2, hold=600, ms=500)` |
| Finger drag (scrolls, never clicks) | `iyakki dev input drag 300 500 300 200 --finger` | `drag 300 500 300 200 finger` | `drag(..., finger=True)` |
| Long press | `iyakki dev input hold 300 500 800` | `hold 300 500 800` | `hold(x, y, 800)` |
| A drag by hand | `iyakki dev input press 300 500`, `move 300 350`, `release 300 200` | `press 300 500`, `move 300 350`, `release 300 200` | `pointer("press", x, y)` |
| Chord | `iyakki dev input chord ctrl+shift+l` (`key` takes the same names) | `chord ctrl+shift+l` | `chord("alt+2")` |
| Test surface | `iyakki dev surface 640x480 --seconds 120`, `iyakki dev surface reset` | `set-size 640x480` (put back at the end) | `set_size(640, 480)`, `reset_size()` |
| Text size | `iyakki dev config set display.size 1.5` | `set-scale 1.5` (the old value is put back) | `config_set("display.size", "1.5")` |
| Whole text | `iyakki dev state --text-dump`, `iyakki dev state --widgets` | `expect-text-exact Save changes`, `expect-widget switch Wi-Fi = on` | `st.dump`, `st.widgets`, `t.assert_text_exact("...")` |
| Focus | the `focus:` line of `iyakki dev state` | `expect-focus-value role=field name="Name" alice` | `st.focus`, `t.assert_focus_value("alice", role="field")` |
| Small picture | `iyakki dev screenshot --scale 4 -o s.png`, `--region 0,0,1280,720` | (automatic: half size on a screen wider than 2600 pixels) | `IYAKKI_DEVTEST_SHOT_SCALE=1..8` forces it |

* **Wheel**: the pointer is put at the place first, then one notch every 16 ms. No click is made.
* **Pinch**: two fingers at the place, spread or closed from one percentage of their first distance to another; the app hears what a touch
  screen makes (`Pinch` steps and `Ctrl`+plus or minus, then the end of the pinch).
* **Drag**: the button goes down at once, stays for `--hold` ms, travels for `--ms` ms and comes up; each step at its time on the device, so a
  long-press-then-drag (a reorder) is `--hold 600`. With `--finger` it is a finger: the page scrolls, a sideways travel is one swipe, and no
  click is made; a finger held 450 ms first becomes the same drag as the button's. `swipe` is unchanged (ten moves on one beat, no hold).
* **The switch guard**: a press that travels (`swipe`, a button `drag`, `hold`, `press`) is refused when it starts on a switch, by the runner
  (before anything is sent: "... starts on the switch 'Wi-Fi'") and by the device (403). A finger drag passes. `--force` (`force` in a step) is
  the tester saying the switch may change. The device knows a switch only where the app says so (SDK screens); on other screens the guard
  cannot see one.
* **Chords**: `ctrl+2`, `ctrl+shift+l`, `alt+2`, `alt+shift+f`, `ctrl+tab`, `ctrl+shift+tab`, `shift+tab`, `shift+left`, `ctrl+shift+end`,
  `ctrl+alt+1..9`, `ctrl+alt+left`, `ctrl+alt+shift+right`, `ctrl+alt+tab`, `ctrl+alt+m`, `F1` to `F12`, and the sound, light and player keys
  as `fn+volumeup`, `fn+volumedown`, `fn+volumemute`, `fn+micmute`, `fn+brightnessup`, `fn+brightnessdown`, `fn+kbdlightup`,
  `fn+kbdlightdown`, `fn+playpause`, `fn+next`, `fn+prev`, `fn+stop`. Refused: `fn+power`, `fn+sleep`, `fn+lock`, `ctrl+enter`, Shift with an
  F-key, and the runner still refuses `Esc` and `q` on Home.
* **Test surface**: the UI program draws the whole screen on a picture of that size at the top left of the real screen, black around it. State,
  places and pictures are the surface's. 240x240 up to the real screen; it ends at `reset`, after `--seconds` (10 to 3600, default 600) or when
  developer mode goes off. Updates of the UI program wait while it is on.
* **Whole text**: an SDK heading drawn one letter at a time comes back as one line. `--text-dump` prints every text of the screen once, top to
  bottom (lines, then control names and values that no line carries); `--widgets` prints role, name, value and state of each control. A
  password field's value is never sent.
* **Small picture**: the picture is cut and made smaller in the UI program before it crosses to the core, so a 4K screen is 2 MB instead of
  33 MB (KI-9564). With an older UI program the core shrinks the whole frame itself: right, but no faster.

### `proves:` and the evidence files

A scenario says which rows it is evidence for: `proves: F-SDK-8623, F-SHELL-12` in a `.scn` header, or `@scenario("name", proves=("F-SDK-8623",))`.
A step `for-row F-SDK-8623` makes the checks after it count for that row only (`for-row all` ends that). After a run the runner writes
`OUT/DEVICE/evidence/F-SDK-8623.json` (row, machine, date, client version, and per scenario: verdict, each check with pass, fail or skipped,
the pictures) and `evidence/index.md` (one line a row). Verdicts: `pass` (at least one real check, none failed), `fail`, `error`, `skipped`,
`no-check`. The files are evidence to read: the runner never writes a Test number, and nothing reads them back into `FEATURES.md`.

```
name: reorder-by-long-press
devices: real, qemu
restore: the list order is put back by the second drag
proves: F-SDK-8623
wait app=sample
drag-from "Second item" 0 -80 hold=600 ms=400
expect-text-exact Second item
shot after-reorder
```

## Limits (honest)

The wheel, pinch, drag, chords, test surface and whole text of the section below need an image with the i6 developer tools (core and UI program); on an older image the runner's new steps fail with the device's own sentence. No scrollbar detector yet; OCR checks need tesseract (without it the state's text
is used and labelled); contrast is measured on a box estimated from the line's place, so it is a screening check, not a WCAG audit; the text
shown on screen in chat, inbox, terminal and editors is not in `dev state` (only button names).

## In the pipeline

`./run.sh device-ui ...` is a thin wrapper of `dist/devtest/run.py`. `dist/buildroot/nightly-push.sh --device-ui NAME` prints (never runs) the
command to use after the person has installed the pack; the script still has no network step. Unit tests: `python3 -m unittest discover dist/devtest/tests`.

## Testing the components by hand

The WIDGETS bench (docs/development/UI-SDK.md, "Testing the components by hand") is the manual test for the UI SDK on a device, in QEMU or in the browser preview. Switch it on with key B in Settings, Appearance, open SAMPLE, and for each component work through its Steps tab and mark Works, Broken or Skip; use Report issue for anything Broken (one JSON and one Markdown file, with the environment and the last 30 events). Read the results with the Summary and Reports pages or with the assistant (`widgets_reports`). Try each page at a small and a large pane, at text 1x and 3x, with touch and with a mouse, and say which in the report (it is attached automatically).

## Round 3 scenarios on the MacBook Pro 14,1 (lane r3 mbp-14-1, 2026-12-14)

Python scenarios in `dist/devtest/scenarios/r3_*.py`, run on a real computer with a camera and a sound card (each puts back what it changed): `app-camera-photo-timer-mirror` and
`app-camera-video-avi` (a photo with the 3 s timer and a video are made, pulled with `dev files pull`, read and removed), `sample-cameras-consent-answers` (the four yes answers of
SAMPLE's camera card, Settings, Camera privacy and Revoke; about four minutes), `settings-sound-volume-mute-chime` (volume, mute, the softvol plan, and a playback PCM of the card
that runs while the test chime plays), `settings-bluetooth-audit-lines` (the audit log of the switch and a scan), `app-checkup-steps-no-person` and
`app-checkup-battery-no-battery-wording` (the second is red until KI-12301 is on the device), `app-system-figures-agree-with-kernel` (red until KI-13202 is on the device) and
`settings-keyboard-applespi-fnmode`. Lessons: the dev shell takes `--device` BEFORE `--`, else the command runs on the default device; a Settings page shows a line of words after the
first press and moves the rows, so look at the state again before the second press; the Settings search box is emptied with its Clear button (KI-13203).
