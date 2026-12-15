# Manual real-run log, lane mm18-real, 2026-12-13 (Mac mini 2018)

**Machine:** `macmini-disk` (`dev info`: Apple Macmini8,1, 3840x2160, image alpha.11 with the 2026-12-12 20:55 `/usr/bin/iyakki-ui`, core beta.1, developer mode "trusted computer"). Driven from the lead's computer with `target/debug/iyakki dev --device macmini-disk` (`state`, `input click`, `input key Escape`, `input text`). Nothing was built; nothing ran on the AMD PC. Before every key the app was read with `dev state` (app CLI, `focused: a text field`; in SAMPLE the app was Widgets, which does not report a focused field for its views).

## mm18-1  F-SDK-7520 hold Esc leaves a whole terminal session (CLI, SDK version)
- **Setup:** Settings > Appearance > `Terminal (new screens, experimental)` pressed once (the CLI tile was the usual screen before: no Full button, tabs Terminal / CLIs / Connections; after it: A-/A+, a prompt line, Full, Run). **Put back at the end** (see below).
- **Run 1:** dock CLI > `Full` > card "Open a full terminal?" > `Allow`. The screen then showed only `Leave` and the hint (text of the app is hidden by the device, buttons are listed). Six `input key Escape` calls one after the other, 0.5 to 0.6 s apart (first at 10:48:02.6, last 10:48:05.7). Next `dev state`: no `Leave`, the prompt line `admin@iyakki:/home/admin$` and `Full` were back, app still CLI. **The chord fired on the sixth press on a real device.**
- **Run 2 (stays open):** `Full` > `Allow`; five Esc presses in a row, `Leave` still there. Three Esc, the key `x`, four Esc: `Leave` still there. (Between the groups the state reads took longer than the 1.2 s gap, so the count had restarted anyway; this shows the session stays open for fewer than six presses, not the exact reset rule.)
- **Not proven:** a physical key held down (the dev client sends separate presses), LINUXWIN.
- **Finding (KI-9985):** in SAMPLE > Embedded views > Terminal view, the pane shows the hint and `Leave` after `Full` > `Allow`, but 6 presses 0.5 s apart (2.5 s) and 8 presses sent at once did not leave; the sample's own code calls `TerminalView::key`, the chord is in `key_at`.
- **Put back:** `Leave`, Back, Settings > Appearance, the Terminal toggle pressed again.
- **Scenario:** `dist/autotest/scenarios/F-SDK-7520.scn` (written, not yet run by the runner).

## mm18-2  checked and not usable as proof
- HOST FILES on the Mac mini: the SDK app opens and says "Host files are not available here ... only in the desktop window" (correct on bare metal; no row raised).
- SAMPLE > Editor view: a click on a line and `input text zq` changed nothing visible in the editor text (the click landed on a list row, not the editor; the pane does not report focus). Nothing recorded as a pass.
