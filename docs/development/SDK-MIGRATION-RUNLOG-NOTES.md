# The full RUNS screen on the UI SDK: migration notes (2026-11-27)

Owner decision 2026-11-26: every app moves onto the UI SDK. RUNS is the sixth app after USAGE, CALENDAR, FIREWALL, RADIO and CHAT, and the second RUNS: [SDK-MIGRATION-RUNS-NOTES.md](SDK-MIGRATION-RUNS-NOTES.md) moved the small browser tile `iyakki-tile-runs`. This one moves the real native screen, `crates/iyakki-tile-runlog` with its adapter `crates/iyakki-apps/src/apps/runs.rs`. Method: [SDK-MIGRATION-TEMPLATE.md](SDK-MIGRATION-TEMPLATE.md) step by step. These are the findings, written from what was built and run.

## The decision: a second app, `iyakki-app-runlog`, not an extension of `iyakki-app-runs`

Both screens were read in full before deciding.

| | `iyakki-app-runs` (the web tile) | `iyakki-app-runlog` (the native screen) |
|---|---|---|
| What a run is | `RunRow` (id, status, prompt) and `RunView` (flat lines, waiting questions) | `RunMeta` and `RunLog` (events), a verdict on the hash chain |
| What it changes | Stop, Approve, Deny (the person's tap) | Delete (asks), Stop and Dismiss of jobs |
| What it reads besides | nothing | the detached jobs, their logs, the copy slot, the audit log |
| Its port | `runs::RunsPort` (list, get, stop, decide) | `runlog::RunLogPort` (list, load, delete, jobs, job log, stop, dismiss, copy) |
| Its data | its own words, shared with the browser tile host's `runs` domain | the tile API's plain data (`iyakki_tile_api::runs`), shared with the old tile and the chat strip |

Putting the two in one app would have meant one port that is the union of both (a port with `decide` that the native screen never had, and with `load` and jobs that the web tile host does not serve), and every golden, parity test and row of F-SDK-280 to F-SDK-285 would have been rewritten. Two apps over two ports keep both finished pieces as they are, and each port stays a small truthful list of what its screen asks. The cost is two apps named Runs; the shell tells them apart by the person's choice: `runs` is the small one, `runlog` the full one, and `sdk_apps::tile_for` opens the full one first when both are chosen. The manifest id of the new app is `runlog`; the app id the shell and the policy know is still `runs`.

## What the old tile does (listed before anything was written)

**Runs screen.** A switch of two buttons at the top: `Runs` and `Jobs (n running)`. On the left a list of runs, each with its prompt, its time (UTC), its tool call count, its task label (`Task t1 · Agent 1 · F-APP-01`) and a status chip; the first is open at once. On the right the verdict on the record (`✓ record verified (hash chain intact)` or `⚠ NOT TRUSTWORTHY: <why>`, audited as `runs.tampered` every time such a record is opened), the timeline (what was asked, what the model asked for, the exact change put in front of the person with `+` and `-` in colour, each decision and who made it, each tool result, the timing and usage lines, the answer, a failure or a stop), scrolled by lines, selectable with the mouse. Buttons: `Show task` and `Show row` (only for a task's run; they ask the shell to open the IDE), `Copy transcript`, `Delete run` (asks; `y` deletes, anything else cancels; audited `runs.delete`), `Refresh`, `Filter: all|<agent or task>`. An empty list says "No agent runs yet". The status line says "Run deleted." or why a delete was refused.

**Keys.** Up and Down choose, PageUp and PageDown and the wheel scroll the record, `r` reads again, `f` cycles the filter through the agents and tasks that have runs and back to all, `g` and `b` show the task or the row, `c` copies the transcript, `d` asks to delete, `j` switches to the jobs, Esc leaves; Ctrl+A selects the record's text; a drag past the edge of the record scrolls it.

**Hand-offs.** `open_item("jobs")` (a notification about a job) opens the Jobs list; `open_item("run:<id>")` (the board's agent panel) clears the filter and opens that run, or says "That run is not recorded (yet)."

**Jobs.** One row for each of the person's detached jobs, running ones first: a spinner (amber and still when the job has shown no sign of work for 20 s) or a mark, the label, how long it ran, a bar (sliding when the output gives no percentage, filled when it does), the last line, the buttons `Log` and `Stop` (`Dismiss` once it ended, `Stopping…` and off while a stop runs). Stop runs TERM, a pause and KILL on a thread of its own and is audited `job.stop <id> <label>`. `Log` opens the tail of the job's log under the list with `Follow` and `Close`; the log follows the end until the person scrolls up and then keeps its place while new lines arrive; Esc closes it, Esc again leaves. The list is read every second (every three with nothing to show).

**Permissions and approvals.** None of its own: the port is the signed-in person's run store and jobs. A delete asks (the person's key or tap), a stop is the person's tap.

**Tests of the old tile:** 13 in `lib.rs`'s `tests.rs` (`formats_dates`, the two timeline tests, list/open/audit, tampered, delete asks, refused delete, up/down/rows/Esc, copy transcript, filter and links, the four sizes, the jobs switch, the empty jobs list) and 12 in `jobs_tests.rs` (animation only while a job runs, the poll's pacing, running jobs first, a finished job's one event line, the log follows and keeps its place, the log pages and dismissing closes it, Stop once on a thread of its own, rows fit and buttons are big enough, the sliding bar, the quiet job in amber, how a job ended is said).

## What was built

| Piece | Where |
|---|---|
| The app `RunLogApp: UiApp`: the switch, the runs `ListView` (search filter), the record panel with the verdict, the buttons and the delete question, the jobs `ListView` with one panel for the job under the cursor and its log | `crates/iyakki-app-runlog/src/lib.rs` |
| The port `RunLogPort`, the in-memory port `MemRunLog`, the words of a record (`timeline`, `fmt_time`, `LineKind` instead of a colour) | `crates/iyakki-ui-sdk/src/runlog.rs` |
| The shell's port over the person's run store, jobs, audit log and copy slot, and the tile `RunLogTile`; the person's choice `runlog` (seventh id of `iyakki_shared::sdkapps`) | `crates/iyakki-apps/src/apps/runlog_sdk.rs`, `sdk_apps.rs` |
| The browser preview `iyakki-ui-preview --app runlog` | `crates/iyakki-ui-preview/src/bin/iyakki-ui-preview.rs` |
| The chat tools `runs_list`, `runs_get` (free), `runs_stop`, `run_delete` (ask) | `crates/iyakki-apps/src/apps/chat_runs.rs`, wired in `chat_settings.rs`; `ChatPort::runs` |

The old tile, its adapter and the chat strip (which still draws the old Jobs strip from `iyakki-tile-runlog`) stay in the tree; the usual screen stays the default.

## How the lists are used, and the key conflict

Both lists are `ListView` with `Select::Single`; the **cursor is the chosen row**: the run under the cursor is the one open on the right, the job under the cursor is the one the buttons act on. `ListView` swallows every printable key into its search filter, and the old screen has one-letter commands (`r`, `f`, `g`, `b`, `c`, `d`, `j`), so the search takes keys only after `/` or a tap on Search (`wants_keyboard` is true then); Esc clears the filter first, then gives the keys back, then leaves. The agent-or-task filter is its own thing (the `f` key and the `Filter:` button) and works with the search together. The jobs list has no search (the old one had none). Enter on a run puts the record in front on a pane too short for both (below); Enter on a job opens its log.

## The chat tools (every switch has a tool, or a row says which is missing)

| Screen control | Tool | Asks |
|---|---|---|
| the list of runs (what the screen shows) | `runs_list` | no |
| a run opened (the record and its verdict) | `runs_get` | no |
| Delete run | `run_delete` | yes |
| (Stop of a run that goes on: not on the old screen; the web screen's Stop) | `runs_stop` | yes |
| Jobs: Stop, Dismiss, Log | the agent's `job_list`, `job_status`, `job_tail`, `job_stop` (they exist since the Jobs strip) | stop asks |
| Copy transcript, Refresh, Filter, Show task, Show row, the switch | none: they change nothing outside the screen | n/a |
| Approve, Deny of a waiting question | none: `approvals_decide` is in the HTTP API only (F-SDK-282) | open |

The tools call the functions the screen calls (the run store's `list`, `load`, `delete`, `stop_live`) and write the same audit lines (`runs.delete`; `runs.chat.stop` for a stop by chat). They live in `iyakki-apps` with the other Settings-frame tools (`chat_runs.rs`, next to `chat_themes.rs` and `chat_monitor.rs`), not in `iyakki-agent`: that is the place where the shell's chat tools that are an `Entry` are added; `iyakki-agent` holds the tools of the model's own run (`jobtools.rs`).

## Parity with the old tile

**Same, by test (`src/tests.rs`, `tests/parity.rs`):** all 13 tests of the old `tests.rs` and 12 of `jobs_tests.rs` are ported or covered (the list is in the test file's header; `formats_dates` and the timeline tests are in the SDK's `runlog` module with the functions they test). The parity tests drive the older tile and the app with the same data and the same steps and compare after **every** step: the runs on the list and their order, the chosen run, the verdict on its record, the filter, the delete question, the scroll, the word to the person, the request to the IDE, the screen (runs or jobs), the jobs and their order, the open log and its text and scroll, whether the answer to the shell is Back, the audit lines (so `runs.tampered` is written the same number of times, even for a press at the end of the list) and what the copy slot holds. A script of 44 steps on the runs (rows, arrows, a page, the wheel, copy, the links, six turns of the filter, delete asked, cancelled and done, until the filtered list is empty) and one of 19 on the jobs (log, wheel, page, Esc, Stop twice, Dismiss, `j`, the switch) end in the same state; the transcript is the same text; the same verdict words; every control the older tile draws is a control of the app; the empty screen, the hint and the jobs' state words are the same.

**Differences:**

| Difference | Why | Open? |
|---|---|---|
| PageUp and PageDown are Left and Right (a page of the record or of a log); End is the Follow button. The hint says so. | `UiKey` has no PageUp, PageDown or End. | Open, F-SDK-325 |
| No selecting text with the mouse, Ctrl+A, Ctrl+C or the right-click menu in the record and the log; Copy transcript and Copy log (new) copy everything. | The SDK has no selectable text region or context-menu hook. | Open, F-SDK-326 |
| The spinner turns and the bar without a percentage slides while a job shows work (still under reduced motion and when quiet); the shell does not redraw while a job runs yet. A quiet job is amber with its "no activity for ..." line, as before. | No animation clock or redraw request in `UiApp`. | Partly closed: F-SDK-327 (app and host side), the shell's redraw is F-SDK-7488 |
| The jobs list has Log, Stop and Dismiss on every row (the panel no longer repeats them). | Closed by `ListView` row buttons (`Item::with_buttons`). | Closed, F-SDK-328 |
| A row of the runs list shows the prompt and the status; the time, the tool calls and the task label are on the first lines of the open record. The status is a word at the right, not a coloured chip. | `ListView` rows are one line with a detail. | Closed (decided); cosmetic |
| The list has a Search field (new) and the keys go into it only after `/` or a tap on it. | New with `ListView`; the old screen had none. | Closed |
| Delete asks with two buttons, Delete and Cancel, as well as `y` and any-other-key; Esc cancels. | A touch screen has no `y`. | Closed |
| A line of the record that starts with spaces (a decision, a line of the change) keeps its indent; two spaces inside a line become one. | The SDK's `wrap` joins words. | Closed; cosmetic |
| On a pane too short for the list and the record together (a phone at the largest text) one is shown at a time; Enter or a tap on a row shows the record, `List` or Esc goes back. At 360x440 with text 3x the buttons that do not fit are left out (the keys still work). | No scroll container (template gap 2). | Closed; the bound is tested |
| The jobs are read at the host's pace (every second, every three with nothing to show) from the heartbeat; the old strip read from the wall clock. | `UiApp` has `cx.now_ms` only; the wall clock for "how long" is the port's. | Closed; no visible difference |
| Stop's thread is the port's, not the screen's. | Core rule: the screen starts no thread. | Closed |
| Colours, fonts, radii are the Look's; the delete button is not red. | The SDK allows no colour literal. | Accepted |
| The older screen's hover highlight on rows and buttons. | Hosts send no pointer moves to SDK apps (F-SDK-222). | Open, F-SDK-222 |
| A WASM tile and the `runs` domain of the browser tile host for this screen. | Needs `CoreRunLog` and a core arm. | Open, F-SDK-329 |

**Tests of the old tile not ported as they were:** `it_animates_only_while_a_job_runs` and `the_bar_slides_without_a_percentage_and_fills_with_one_and_the_frames_differ` (frames and animation: F-SDK-327; the new tests check that the bar fills to the percentage, that a job without one is still, and that a finished job stays listed), `the_poll_is_paced_by_the_clock_the_strip_was_given` (ported to the host's clock; the chat's "hurry" and the workspace change belong to the strip in the chat, F-SDK-331), `a_finished_job_gives_one_event_line...` (its event line is the chat's: only "stays until dismissed" is ported).

## What the SDK lacks (found by this migration)

1. `UiKey` keys PageUp, PageDown, End, Home (F-SDK-325).
2. Selectable text and a context-menu hook (F-SDK-326).
3. An animation clock or a redraw request (F-SDK-327), also hover (F-SDK-222) and a scroll container (template gap 2: the record is scrolled by hand in the app).
4. Row actions in `ListView` (F-SDK-328).
5. The Jobs strip of the chat and the AI IDE (F-SDK-331): the old crate cannot be deleted before it moves.
6. A way to tell two apps with the same screen apart in the shell's table of choices: here `runlog` is a second id for the policy's `runs`; `tile_for` special-cases it.

## Where it ran

On this PC, 2026-11-27, debug builds, zero warnings:

* `cargo test -p iyakki-app-runlog`: 31 app tests and 5 parity tests passed (the golden test wrote 18 files on one run and compared them on the next).
* `cargo test -p iyakki-ui-sdk -p iyakki-ui-preview`: 353 SDK tests (5 of them the new `runlog` module's, and `docs_fresh`) passed.
* `cargo test -p iyakki-apps --features testing --lib` filtered to `runlog chat_runs sdk_apps runs_sdk chat_themes chat_port chat_reachability`: 56 passed, among them the 5 real-store and real-job-engine tests of `runlog_sdk`, the 5 chat tool tests, the choice and the reachability gate.
* `cargo test -p iyakki-core --test dependency_ratchet --test kernel_single_reader --test boundary --test ui_agent_uses --test layer_split --test feature_matrix`: the five ratchets passed; `feature_matrix` fails only on the board-cfg citations of F-BOOT-46, F-BOOTARM-02 and F-BOOTARM-04 (the `iyakki-boot` submodule is not in a worktree: the base), and no row of F-SDK-285 or F-SDK-320 to F-SDK-331 is named.
* Pictures of the new app and of the old tile with the same data at 360x740, 800x480 and 1280x720 (runs, a record that is not trustworthy, the delete question, the jobs, a job's log) and of the new app at text 3x on a phone: `IYAKKI_SHOTS=dir cargo test -p iyakki-app-runlog --test pictures -- --ignored`; looked at.
* `iyakki-ui-preview --app runlog` started and served its page; the frames were not looked at in a browser.

Not run: on a screen or a device, a touch screen, a live agent run through the real services, a model, the chat tools through a real chat, `./run.sh app-check` (the tests above hold its rules: names, bounds, targets, no styling numbers, source rules, goldens), a WASM tile, the Settings page.
