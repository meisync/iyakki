# Manual real-run log, lane t7-hp, 2026-12-13 (night)

Machine: HP Pavilion Laptop 16-af0xxx, dev name `hp-t7` (192.168.68.54), image IYAKKI 0.1.0-beta.1 (built 2026-12-11, variant pc-x86_64), 1920x1200, signed in as admin, developer mode with the Trusted computer switch. The other HP name (hp-test) was not used. `dev state` was read before every input (app and focused field); no password was typed or read. Widget test bench stayed off. Evidence (screenshots, runner output) is outside the repository in `~/iyakki-work/t7-hp-run/`.

| # | Step | Result |
|---|---|---|
| 1 | Store, Setup | 26 items; line `4 AI tools are hidden because the best GPU here (NVIDIA Ampere GPU (10de:25aa)) has under 6 GB usable for models`; button `Show all AI tools` |
| 2 | Press `Show all AI tools` | 30 items; the line says `Show all AI tools: on ... (Settings, Cloud mode switches it off again)`; audit `settings.show_all_ai on`; a new section `Hardware` chip appeared |
| 3 | Settings, search `cloud mode`, Cloud mode | the same switch drawn on (screenshot settings-cloud-on.png); `What it hides` lists nothing hidden; Automatic, Desktop |
| 4 | Turn the switch off | audit `settings.show_all_ai off`; Store Setup back to 26 items and the hidden-tools line (as found) |
| 5 | Voice, Recorder, Record | refused: `This screen cannot keep a sound file: the sound stays in the core and only words come back ... Nothing was recorded.` (known KI-4029, unchanged on beta.1); Read aloud page shows `Voice: HTTP · kokoro-v1 · 127.0.0.1`; no reading was started |
| 6 | System: Overview, Processes, By service, Hardware | Overview 14 cores, memory 4.3 GB of 33.1 GB, load 1.54, up 1d 12h; By service shows one group `host` with 199 processes while the dev k3s runs (KI-8401 again); Hardware tab lists machine, firmware F.11, Secure Boot on, display, input devices; switched back to Single processes |
| 7 | Chat: Approvals chip | stepped Ask first, Auto-approve safe, Auto-approve safe kept, Hands-off, Ask first; audit `agent.approvals` auto, auto-pinned, hands-off, ask; Agent chip on, off, on (no audit line for the agent switch); no model is set up so the chat tools were not run (the `Try a free model` choices go to the internet and were not used) |
| 8 | Runner `run.py --profile machine hp-t7 --rows F-SDK-915` | FAIL `no button called "home"` (scenario pressed home while on Home): KI-10501 |
| 9 | Same scenario after `click-if-button home` | ran the Tasks steps (task added `inbox.task.add`, moved on `inbox.task ... is now doing`), then stopped at the runner guard on `Delete` (by design); the task was deleted by hand (`inbox.task.delete`), Tasks list empty again |
| 10 | Runner, F-SDK-910 | FAIL `no button called "Number"`; fixed to `key p`; rerun PASS (Overview figures, Processes sorted by processor, then by number) |
| 11 | Calendar (Ask & Create): + Event | form with Title focused, Date, Starts at, Minutes, Repeat, Remind, Notes; Repeat to monthly; Save: `Event added.`, audit `calendar.add t7 hp run`; day pane `until 10:00 · repeats monthly · reminder 10 min before`; PageDown to January 2027 showed it on the 13th; PageUp back |
| 12 | Calendar: second event with Ctrl+S, Delete, Esc, Delete, y | saved by Ctrl+S; Delete asked `Press y to confirm, or Esc to cancel`; Esc kept it; y deleted (`calendar.delete`) for both; `Nothing planned` |
| 13 | Clock & alarms, + Alarm | clock hands and `22:50:02 PST (UTC-08:00)` matched the top bar; alarm 03:30 daily `alarm.add`; `Next: "t7 alarm" in 4h 40m` (right for 22:50); switch off gave `No alarm is set.`, on gave Next again; Delete asked, Esc kept, y deleted (`alarm.delete`); Alarms shown/hidden button and the `a` key toggled |
| 14 | Clean-up | Show all AI tools off, Approvals Ask first, Agent on, no task, no event, no alarm, Voice and Chat left, device on Home signed in |

## Rows

F-SDK-3401: Test 70 to 100, Manual passed (the one clause nobody ran, the Show all AI tools switch, ran here; every other clause had real runs on other machines). Notes only, Test unchanged: F-SDK-3500, F-SDK-3501, F-SDK-910, F-SDK-981, F-SDK-223.

## Not run

Voice recording (KI-4029), Read aloud (nothing was read), any chat tool (no model), assistant-planned calendar entries, touch drag of an Installed row (the dev swipe cannot hold a row), a second cluster (needs a vault profile), Linux window (install not attempted, KI-9174 and KI-9490 stand).
