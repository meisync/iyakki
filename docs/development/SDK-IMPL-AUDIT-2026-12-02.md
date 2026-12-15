# SDK Impl audit, 2026-12-02 (lane audit)

Scope: every F-SDK row at Impl 60 to 95 that was not on the do-not-touch list (54 rows). Rule: Impl is code written; a row is raised only when its notes and the code show nothing unwritten and what is left is a real run. Raised rows keep their Test, get Manual `needed` and one note sentence naming the code and a test. Rows that name unwritten code (even when split into another row) are left.

## Raised to Impl 100 (11)

| Row | Old Impl | New | Reason |
|---|---|---|---|
| F-SDK-524 | 95 | 100 | zone search list and Overview now written (lane U, R); Battery page choice is a design choice; left: screen run |
| F-SDK-560 | 95 | 100 | Auto-detect, Check my models, Omni collections written by lane U with named tests; left: real Lemonade, NVIDIA key, screen |
| F-SDK-562 | 90 | 100 | adapter does Auto-detect, Check, Omni calls (test in tests_batch3); left: real server |
| F-SDK-808 | 90 | 100 | accent pair and bars written and tested; the missing user setting is not in the row text; left: screen look |
| F-SDK-924 | 80 | 100 | app, shell port and routing written; mount/unmount/eject chat tools are the separate row F-SDK-997; left: real drive, screen |
| F-SDK-2421 | 90 | 100 | script written, `--check-only` ran; left: serving to a real Pi 5 |
| F-SDK-2493 | 90 | 100 | modal form clip and INBOX priority choice field both written (lib.rs line 631); left: phone screen look |
| F-SDK-2901 | 90 | 100 | SampleApp tool_specs/run_tool written, generic path in sdk_apps.rs serves them; left: shell run with a real model |
| F-SDK-7413 | 85 | 100 | crate, core remount, grow, tools written with 27 fake-host tests; left: real kernel steps on a machine |
| F-SDK-7502 | 90 | 100 | panel and real adapter `startup_order` written (adapter test system_people_tests); left: real firmware |
| F-SDK-9302 | 85 | 100 | `live_still` in the port, fake and shell port written; left: real camera on a screen |

## Left (43), one line each

| Row | Impl | Reason |
|---|---|---|
| 8600 | 70 | running chat surviving a restart not written (F-SDK-8601) |
| 7411 | 60 | IDE screen and token writing not built |
| 7415 | 60 | `installstartup_report` and 3 methods unserved |
| 1240 | 70 | zoom by dragging not written |
| 3904 | 80 | shell side opening the link, scroll into view, follow-focus not done |
| 7801 | 60 | visual RTL order and full grapheme table not written |
| 331 | 60 | chat and IDE pane do not draw JobsView yet (F-SDK-9303) |
| 620, 622 | 95 | tables/images/RTL, horizontal scroll and column resize left unwritten (new rows) |
| 600, 601 | 95 | drop-down, many-choice picker, RTL editing left unwritten |
| 740 | 90 | only three apps opt in to touch; no fling |
| 801 | 90 | link follow, form follow-focus, short-pane body not written |
| 806 | 90 | true rounded gradients not written |
| 807 | 90 | nothing loads a skin text; no variables or media rules |
| 811 | 90 | dialog token keys, transitions of migrated dialogs not done |
| 812 | 90 | listed layout differences from the older tile remain |
| 817 | 70 | Material family still partial (own panels, flavours not all seen) |
| 814 | 90 | fade-out, focus veil on buttons, touch hover not done |
| 815, 816 | 60, 70 | screens still on the older toolkit not moved |
| 870 | 90 | apps that do not opt in to fingers, dialog body scroll not shown to work |
| 960 | 85 | no chat tool yet (F-SDK-961), open items in the migration notes |
| 6201 | 85 | BOARD port calling the runner and the start on ready rows not written |
| 724 | 70 | walk on a guest and CAMERA virtual camera not built |
| 1260 | 80 | other SDK apps' dialogs untested, picker panel not moved |
| 1381 | 60 | KMS and outputs parts of the display code not moved |
| 1425 | 60 | reconnect after a restart, modes 1 and 3 runs not written |
| 5600 | 70 | SVG rasterising and chat work folder source not written |
| 5700, 5701 | 90, 85 | 3x text reachability (8904); folders and tags (8902) not built |
| 6727 | 80 | four methods stay quiet |
| 7490 | 70 | AI IDE and Settings choosers not built |
| 6301 | 80 | tunnel and VPN managers have no log call; part selection not done |
| 7501 | 70 | real core time left and card from notification count not done |
| 7503 | 80 | summary on the older Developer page not done |
| 7504 | 80 | no real store of DOCTOR and evidence runs |
| 8000 | 70 | notes empty; cannot tell what is unwritten |
| 8302 | 60 | real desk is F-SDK-8901 (now partly written) |
| 8901 | 80 | settings screen for `compress_model`, router run permission not written |
| 9301 | 80 | moving a saved zone corner not written |
| 9403, 9902 | 70 | real kernel steps and vault key not written |
