# Manual run log, lane bd, 2026-12-13

Device: HP Pavilion 16 (dev name hp-t7), beta.1 image of 2026-12-11, driven with `iyakki dev` (state, click, tap, key, text, screenshot, logs, patch). Evidence PNGs are in `~/iyakki-work/bd-run/` (outside the repo). Test files were put on the device by short dev patches (root shell step), all removed afterwards.

Method notes: `dev input swipe` over Settings rows acts as a click on the row under the press and toggled six settings by accident; all were restored by clicking the rows (log lines `labels off`, `bar_battery off`, `columns 6`, `tabular off`). Do not swipe in Settings. `key PageDown` scrolls Settings.

## BOARD (F-SDK-966, 1221, 1222, 1223, 1224, 3101, 3103)
Steps: switched on Settings > Appearance > Board tab (applies after a workspace reopen); opened the AI IDE workspace appstest-proj holding a 12-row test FEATURES.md; used the Board tab. Add dialog (F-A-13), edit dialog fields, tests-and-files dialog, a root-side change of the file (read again by itself; "The file changed and was read again."), a root-side title change while the form was open (conflict dialog, Keep mine), delete and Undo; Columns (side by side with Files and Chat hidden), Table sorts, Phases, Graph (critical path, ready now, Zoom, Fit), review card and Mark done, Move to partial (comment required), search, counts strip; Tests tab ("No test command is set up"); Agents tab ("No agent is working... Ready to start (3)").
Seen: all as stated; evidence ide0-3, b1, add1-2, det13, ed1-5, cf1-4, del1-3, undo1-2, col1, tab1-4, ph1, gr1, wide1-2, rv1-2, mv1-3, sr0-1.
Not covered: narrow pane level and read-only guest workspace (Layout panes scale content), agent chips and Assign, test command, chat tools, the board_default_view choice.
Result: 1221 and 1222 to Test 100; 966, 1223, 1224, 3101, 3103 stay 70.

## GIT (F-SDK-947, 1520, 7484, 7485)
Steps: switched on Git repositories; clone hp-demo (a.txt modified, b.txt untracked). Stage, Unstage, Stage all with cards and Cancel; commit form, card, "Committed 219ef08"; keys a, u, s, c, Enter; second commit fcd8ce1 with a failing pre-commit hook and commit.gpgsign=true with a bogus gpg.program (no hook, no signing ran); audit lines seen; branch and tracking, "1 ahead, 2 behind", changed files, history 50 then 61 of 61, file and commit diffs.
Evidence: git0-1, g2-g9, st1-3, un1, sa1, cm1-3, k0-4, gu1-4, lay1-5.
Not covered: narrow pane with Back (947); 7484 and 7485 not run (image predates the KI-9560 fix, no Gitea connection).
Result: 1520 to Test 100; 947, 7484, 7485 stay 70.

## K8S (F-SDK-946)
Steps: Dev cluster (managed k3s) Running, namespaces, kinds, Pods, Secrets (values hidden, YAML `hash: ••••••`), Events, Pod Logs with Previous and Tail, Allow changes off. Evidence k8s0-8.
Found: Filter shows no input (KI-9960). Not covered: stopped cluster with Start, narrow columns, goldens, container choice. Stays 70.

## DASH (F-SDK-948)
Steps: "Local cluster (k3s)" board with 20 panels, time range keys, panel enlarge with Export CSV and Sort, Data sources page, a failing panel with its sentence. Evidence dash0-4.
Not covered: line, area and gauge charts, narrow stack, goldens. Stays 70.

## FLOWS (F-SDK-1160, 1161, 1540, 1543)
Opened only ("No flows yet"); nothing run. All stay 70.

## PDF (F-SDK-998, 1600, 3601)
Steps: iyakki-test.pdf (2 pages). Ctrl+A lit both text lines, Esc cleared; Find "IYAKKI" gave "2 matches on 1 page". A dev mouse drag and a double click selected nothing (the PDF app wants touch, so a drag scrolls; KI-9620), not filed as a bug. Evidence pdf1-8.
Not covered: long press, the seven chat tools, pinch and swipe (a person's step with fingers, 3601). All stay 70.

## Restore
Settings new-screens switches Flows, Git repositories, Board tab back off (screenshot fin2); display.size Normal; test workspace FEATURES.md restored, test repos and remote deleted; patches bd-board, bd-conf, bd-gitprep, bd-gitrest, bd-gitup, bd-clean removed (dev patch list checked).
