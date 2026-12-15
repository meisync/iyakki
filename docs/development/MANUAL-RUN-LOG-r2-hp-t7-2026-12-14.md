# Round 2 run log, lane r2-hp-t7 (N=5), 2026-12-14

Machine: HP Pavilion Laptop 16-af0xxx, dev name `hp-t7` (192.168.68.54), image IYAKKI 0.1.0-beta.1 (built 2026-12-11, pc-x86_64), 1920x1200, signed in as admin, developer mode (Trusted computer switch). UI program at the start: `ui-d7f207ac37ab` (the round's UI patch had not arrived; see the end of this log). Client: the dev client of an earlier lane build, own dev home. Evidence (pictures, results.json, report folders) is outside the repository under `~/iyakki-work/r2/hp-t7/` (auto1 .. auto11).

## The nine runner scenarios fixed by KI-10501 (autotest, `--profile machine hp-t7`)

| Scenario | Result | Why |
|---|---|---|
| F-SDK-910 (SYSTEM) | PASS | Overview figures, Processes sorted by processor then by number |
| F-SDK-7520b (SAMPLE terminal, five Esc) | PASS (once FAIL `no button named 'Leave'`, a timing flake; PASS on three other runs) | |
| F-SDK-7520 (CLI tile) | FAIL | KI-12502: the CLI tile has no Full button; the label matches the battery chip |
| F-SDK-915 (INBOX tasks) | stops at `Delete`, runner guard by design (KI-12504) | done by hand, see below |
| F-SDK-3101 (BOARD, SDK) | FAIL then SKIP | `wait page="Appearance"` never matches on the SDK Settings (KI-12503); changed to `text=`; then the Board switch row is not a listed button (KI-12501) |
| F-SDK-160, F-SDK-163, F-DRIVERS-28, F-SETSTAT-01 | NOT-APPLICABLE | their `hw:` targets are the Lenovo, the MacBook Pro 14,1 and the Mac mini 2014 |

## New scenarios (dist/autotest/scenarios), all PASS on hp-t7 in one run (auto9: 18 PASS counting rows; auto11 for the Inbox read-only one)

| File | App | What it does |
|---|---|---|
| F-SDK-8905.scn (rows 8905, 2493) | INBOX | Tasks, New task: form with Title focused, Priority choice normal, high, low, back to normal, Cancel; nothing saved |
| F-SDK-925.scn (rows 925, 1600, 998) | PDF | Downloads list, open iyakki-test.pdf (Page 1 of 2), Next and Previous page, Zoom in twice, Zoom out, Fit width, Page list, Close |
| F-SDK-914.scn (rows 914, 2803) | RAG | status line, Documents list (3 sample documents, Delete and Back to search drawn), Evidence page, a search for `python` finds `sample-python-practice.md`, Agentic switched and put back |
| F-SDK-227.scn (rows 227, 224) | CALENDAR | month, next month, Today, New event form with the Title focused and text typed, Cancel, Alarms switched and put back |
| F-SDK-964.scn (rows 964, 2486) | LEARN | Plans, Quizzes (empty states), F1 help card, Esc |
| F-SDK-7487b.scn (row 14) | MARKDOWN | opens empty with Top and Links |
| F-SDK-3704.scn (rows 3704, 2900) | Settings, Account area | Vault, Vault state, Encrypted home, Secret providers, Account read; no secret value shown |
| F-SDK-1704.scn (rows 1704, 9921) | CHAT | chips drawn; My documents, Agent, Read aloud switched and put back; Approvals read, never pressed; Ctrl+P chooser opens, Esc closes |
| F-SDK-2484.scn (rows 2484, 2492) | INBOX | Notifications, Tasks, Approvals pages and their buttons, read only |

The runner never raises a row by itself here: every honest scenario names something under `not-covered`, and `migrate-impl-test.py --from-autotest` reports `0 row(s) would be raised`. Test values were raised by hand for the two rows that ran their main clause.

## Hand runs (client, not the runner)

| # | Step | Result |
|---|---|---|
| 1 | Inbox, Tasks, New task `r2 hp task`, Save | audit `inbox.task.add r2 hp task` |
| 2 | Next state | audit `inbox.task r2 hp task: ... is now doing.` |
| 3 | Delete | a dialog `Delete this task?` / `Delete the task "r2 hp task"?` with Cancel and Delete; Delete tapped by place; audit `inbox.task.delete r2 hp task`; the earlier lane's `lane be test task` was left as found |
| 4 | Calendar, + Event, Title `r2 hp cal`, Save | `Event added.`, the day column shows `09:00 r2 hp cal`, `until 10:00 - reminder 10 min before` |
| 5 | Select the event, Delete key | the dialog `Delete the event "r2 hp cal"?` with Delete and Cancel; Delete tapped; `Deleted "r2 hp cal".`, audit `calendar.delete r2 hp cal`; `Nothing planned` |
| 6 | Calendar, Clock & alarms | alarm page `No alarm is set.`, the clock face and `PST (UTC-08:00)` match the top bar |
| 7 | **Calendar header at big text**: Settings > Display > Text and button size `Huge 200%`, then Calendar | the tabs (Calendar, Clock & alarms), the Alarms and + Event buttons, the month title, Today and the arrows and the day title all sit on one row each with room to spare, nothing overlaps or is cut off at 1920x1200 (picture `cal-huge-header.png`); the wrap path itself is therefore not reached on a screen this wide (it needs a narrower pane). Size put back to Normal 100% (`config get display.size` Normal) |
| 8 | RAG with the old UI: Documents, Evidence, search `python` | the keyword result `[1] sample-python-practice.md` with `local - keyword 1.8 - vector 0.13` |
| 9 | Chat, Send with no model | the typed text appears as a message and the line `No chat model selected. Open Settings -> Models, add a provider and pick a model.` with a `Choose another model (Ctrl+P)` chip; nothing pending; `+ New chat` clears it (the thread was `not saved yet`) |
| 10 | Chat, Ctrl+P | the chooser lists `Try without a key - 2 models (internet)`, Claude Code (agent, not installed), GitHub Copilot (agent, not installed); no zone chips (All, Local, Network, Internet) are drawn with this short list |
| 11 | Settings > Sound > Play a test chime | `Started: playing a test sound.` stays on the page after 6 s (no word on how it ended: KI-10401 is the fix for this, not on this UI program) |
| 12 | Home after leaving Calendar open | no background chip on the launcher; a reopened Calendar is on December again (F-SDK-9974, F-SDK-9963a are not on this image) |
| 13 | Inbox, Notifications: the group note `17 new devices on your network`, Open | the group opens its list of 17 notes and shows `Trust all`, `Ignore`, `Clear group`, `Mute source`, `Close group` (none pressed: trusting a device and ignoring change the network watch); Close group; the group was then marked unread again with `Read or unread` (audit `inbox.read`), as found |
| 14 | Inbox, a note, `Add to calendar` | a small form (Title, Date, Starts at, Cancel, Add); Add wrote `inbox.calendar Failed: r2 pending test` and a dot on tomorrow in the month; the event was deleted again (dialog, `calendar.delete`) |
| 15 | Clean-up of my own chat send (hand run 9) | the send with no model had made a note `Failed: r2 pending test` and a run record: the run was deleted in Runs (`Delete this run and its record?`, `Run deleted.`) and the note deleted (`inbox.delete`); notifications are back to the four found at the start |
| 16 | RAG, a click on a result card | `Copied the passage.` and the toast `Copied to clipboard` (the clipboard now holds a sample passage); a drag with `dev input swipe` across the text is a click and selects nothing visible, so the pointer-selection part of F-SDK-1001 was not shown |

## Rows

| Row | Old | New | Evidence |
|---|---|---|---|
| F-SDK-925 | 100/50 | 100/70 | scenario F-SDK-925.scn PASS on hp-t7 |
| F-SDK-1002 | 100/50 | 100/70 | hand runs 13 and 14: the group list with its Trust all, Ignore, Clear group, Mute source and Close group buttons, and Add to calendar writing `inbox.calendar`; Trust all, Ignore, Clear group and the small motion pictures were not run |
| F-SDK-8905 | 100/50 | 100/70 | scenario F-SDK-8905.scn PASS on hp-t7, plus hand runs 1 to 3 for the Tasks save and delete audit lines |
No change (already 70 or the main clause not run): F-SDK-914, 2803, 227, 224, 964, 2486, 1704, 9921, 2484, 2492, 1600, 998, 910, 915, 223 (notes only); F-SDK-2493, 3704, 2900, 14, 3101, 7520 (not proven here, see the KIs).

## KIs found

KI-12501 (SDK Board switch not reachable), KI-12502 (F-SDK-7520 CLI scenario invalid), KI-12503 (SDK Settings page name empty for `wait page=`), KI-12504 (guard words), KI-12505 (OCR misses small words), KI-12506 (pre-patch behaviour kept for the re-check).

## After the UI patch (ui-6650f7b9ed83, checked with `dev ps`), 2026-12-14 about 01:00 to 01:35

Stray state: after the patch the machine was at the sign-in screen; I signed in with the owner-given password file (typed at the sign-in screen only, never printed) and it opened on MCP; no other stray text, page or prompt was found. One slip of mine: I sent the word `Display` while Calendar was in front (focus was not checked): its `a` key switched `Alarms` to hidden and I pressed `a` again (shown); nothing else changed. The old dev client of another lane was deleted from disk meanwhile; a copy of a client now sits in `~/iyakki-work/r2/hp-t7/iyakki`. The runner refuses to start (disk 93 percent), so everything below was done by hand with the same steps as the scenarios.

| Check | Result |
|---|---|
| Calendar header at Huge 200% | one row with room to spare (tabs, Alarms, + Event, title, arrows, day heading), empty state sentence wraps in its pane (`cal-huge-newui.png`); size back to Normal |
| Scenario steps by hand: Inbox task form, PDF, RAG, Chat chips and chooser, Learn, Settings Vault and Account, F-SDK-910 System | all behave as in the runner passes |
| KI-10401 Play a test chime | `last test: Played a short chime on plughw:0,0.` appears: proven |
| KI-10602 Manual tests list | Raspberry Pi, KV260, Jetson listed: proven |
| KI-10603 swipe on switch rows (Settings, Time) | scrolled, nothing pressed: proven |
| Tales Write screen | story pane left, Create a story pane right, compact chips (Kids, Teens, Adults, Kind, Tone, Model, Options): seen |
| KI-10601 theme Light | NOT reaching the screen (KI-12507); Dark restored |
| KI-10301 Not recommended mark | not seen (KI-12508); switch put back off |
| KI-9962 SAMPLE typing by touch, KI-10040 remove with dependent, Git Branches after New branch (KI-10101) | not run (Widget bench must stay off, nothing to remove, no repository set up) |
