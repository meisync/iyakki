# Run log, lane sdkdev-a, 2026-12-15 (Lenovo lenovo-105, 2560x1600, image 0.1.0-beta.1 built 2026-12-14; HP hp-t7 for one scenario)

Client: the dev client of the round-8 build, own dev home per machine. `dev state` was read before every input; no secret field was touched; no approval card was answered; the machine was left on Home. Evidence (outside the repository): `~/iyakki-work/sdkdev-a-evidence/` (screenshots of the hand runs), scenario runs `~/iyakki-work/sdkdev-a-run6`, `-run8` (Lenovo) and `-run-hp`.

Scenarios added (dist/devtest/scenarios), each ran PASS on the Lenovo:

| Scenario | Row | What was seen |
|---|---|---|
| sdkdev-a-flows-step-updates | F-SDK-3023 | FLOWS, flow `Health check`: the row opens Runs, the Flows tab tapped again keeps the flow chosen, Step updates opens `Step updates · Health check` with `Every step is up to date.` and Back |
| sdkdev-a-dash-query-multiline | F-SDK-3030 | DASH, Add panel: Query takes two lines (Enter), no suggestion button and no error when the source cannot answer; Cancel and Escape save nothing. Also PASS on the HP |
| sdkdev-a-chat-rich-link-and-picker | F-SDK-624b, F-SDK-8304 | CHAT answer with links: a tap on a link shows where it goes and opens nothing; the model chip opens the tree chooser with groups, counts, Manage models; typing `claude` opens the matching group; Cancel changes nothing |
| sdkdev-a-linuxwin-xterm | F-SDK-960 | LINUX WINDOW: XTerm starts, status line, Stop returns to the list. By hand also: typing `echo sdkdev-ok` printed its output, a second window made the strip `1: XTerm 2: XTerm` |

The flows and chat scenarios use data that exists on the Lenovo only (a flow named Health check, an earlier chat); on the HP they stop with a missing-button error, which is a missing fixture, not a failure of the feature. The HP has no xterm in its sandbox (the linux window scenario is skipped).

Rows looked at and not raised: F-SDK-3706 (the header rule form keeps its value in the vault: not typed), F-SDK-3700 (the media server needs a share first, KI-9742), F-SDK-920 (HOST FILES says it is not available on this system), F-SDK-6200 (the IDE Board tab draws, but a context menu needs a right click the dev client cannot send), F-SDK-806 and F-SDK-8801 (changing the look or pairing was not judged safe on a test machine in use).

Found: KI-21600 (seam lines in the Linux window picture).
