# Evidence survey (2026-12-01)

For the Sunday target (CORE and SDK rows about 99% tested, APPS Test 70%): what the DOCTOR and the widget apps really exercise, which rows could cite them,
and the runner that produces the results (`dist/autotest/evidence-run.py`, `evidence-rows.py`; library `evidencerun.py`, `evidencerows.py`; unit tests
`python3 -m unittest discover -s dist/autotest/tests -p "test_evidence*.py"`). Numbers come from `python3 dist/autotest/evidence-rows.py X --counts` and
`dist/features/progress-stats.py` at commit 9a98eba3b.

## (a) The DOCTOR

* Rules: 33 ids in `crates/iyakki-shared/src/doctor.rs` (one small function each, `diagnose` runs them and sorts). `iyakki dev doctor [--detail]` prints
  `[Severity] sentence`, then the detail (administrators) and `fix: label`. **A clean machine prints only "Everything checked is fine."**: the report lists
  findings, not checks. A rule that is quiet is therefore weak evidence (absence of a finding).
* Real or fake: the rules are pure functions of `Facts`; on a device the tile (`iyakki-tile-doctor`) gathers the Facts from the real machine (disk, meminfo,
  clock, routes, DNS, sound cards, cameras, firewall, k3s state, audit log). Unit tests (`doctor_tests.rs` 30, `iyakki-app-doctor` 43, `iyakki-tile-doctor` 21)
  use made-up Facts (fakes). The device report is the only real run.
* Kinds, as the runner treats them: 18 `probe` rules read this machine on every report (cluster, node address, disk, clock, network, dev port, memory, swap,
  firewall, update, crash marker, failed services): quiet = `pass` with strength `absence-of-finding`. 10 `condition` rules fire only when a state holds that the
  report does not show (developer-mode ending, vault locked with waiting items, firewall blocking the dev port, VPN on but down, exposure, models, engine
  crash or graphics fallback, vault note): quiet = `could-not-run`. 5 `hardware` rules (sound card, chosen output, camera, engine camera and microphone): `could-not-run`
  when the hardware is absent.
* Other DOCTOR surfaces (diagnostics bundle `diagshare`, `checkup` hardware check-up, `manualtest`, `sounddoctor`) are not driven by the runner; CHECK-UP is a
  Home tile that tests hardware and is a candidate for a later runner step.

## (b) The widget apps

* The Home tile SAMPLE opens an app titled **Widgets** (`iyakki-app-widgets`, "the bench"; seen on the Mac mini 2018). It has 12 groups and 31 components
  (ListView, TreeView, ScrollArea, Gestures, Form rows, Tabs, Dialogs, Modal form, Context menu, Picker, Path field, Multi-line, Rich text, Toasts, Status line,
  Tooltip, Cards, Icons, Table, Files view, Chat/Browser/Terminal/Editor/Audio/Camera views, Pointer, Key and Text-input monitors) plus Summary and Reports pages.
  Each component has Try it, Steps and Log tabs, states and a checklist of manual steps (tester marks Works/Broken/Skip).
* `iyakki-app-sample` (the older tabbed SAMPLE: Notes, Browser, Files, Terminal, Edit, Cameras, Media, Events) is in the tree with 21 tests; it is not what the tile shows
  on the device build seen.
* Unit tests: widgets 18, sample 21 (they render at three sizes into a fake canvas; the device runs are the only run on a real screen).
* The device cannot be driven at three sizes; the runner records the one screen size (1920x1080 on the Mac mini). A pane "passes" when `dev state` shows the app,
  the pane's heading is in the content pane (x of 300 or more), `dev state` text is not hidden and the screenshot is not blank. That shows the pane draws and is
  reachable; it does not show the widget behaves (the bench's own manual steps do that).
* SDK rows: 614 in the SDK group, Test under 100: 603; Impl under 100: 206 (code not written).

## (c) Map: rows to checks

Rows considered: live CORE (37) and SDK-group (614) rows with Test under 100. `evidencerows.classify`:

| class | CORE | SDK | meaning |
|---|---|---|---|
| coverable | 5 | 82 | the Feature text names a DOCTOR subject or a widget; a passing check could be cited |
| needs-hardware-or-decision | 5 | 212 | Manual `needed`, or the text names real hardware (camera, Bluetooth, speaker, GPU...) |
| code-not-finished | 0 | 206 | Impl under 100: no honest Test raise until the code exists |
| no-check | 21 | 108 | no existing check covers it (unit tests or a new scenario are the lever) |

The keyword mapping over-approximates (a word like "switch" or "memory" also appears in rows about something else): "coverable" is an upper bound and each row
still needs a human read before a Test value changes. Honest reading: of 31 CORE rows under 100 only 5 have any DOCTOR or pane candidate, and of 608 SDK rows only
82, so the DOCTOR and the widget app alone cannot take CORE and SDK to 99%; most of that lever is real-socket and unit tests and new scenarios.

## The runner

`evidence-run.py RESULTS --device NAME` (client from `IYAKKI_CLIENT`): `dev doctor` -> 34 results (`doctor:doctor-report` and one per rule); the open widget app ->
one result per group (12), component (31) and Results page (2). One JSON file per check: check id, device, time, status (`pass`, `fail`, `could-not-run`),
reason, what was run, what was observed. A pass without an observation is refused in code. `fail` with `ran: true` means the check ran and found a problem on the
machine (a DOCTOR finding), not that the runner broke. It never types, never presses Esc or q, only clicks buttons that `dev state` lists, and does not open the
widget app itself (open the SAMPLE tile first).

## Not done

* Three sizes on the device; the gate image in QEMU (needs the harness); the older tabbed SAMPLE panes (not on the device); CHECK-UP and the diagnostics bundle.
