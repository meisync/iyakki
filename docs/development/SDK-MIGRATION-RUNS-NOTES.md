# RUNS on the UI SDK: migration notes (2026-11-27)

Owner decision 2026-11-26: every app moves onto the UI SDK. RUNS is the fourth app after USAGE, CALENDAR, FIREWALL and RADIO (the radio notes call themselves the third; the order of the work is what counts), and the second to use `ListView` (the runs are its rows). Method: [SDK-MIGRATION-TEMPLATE.md](SDK-MIGRATION-TEMPLATE.md) step by step. Read first: the [radio](SDK-MIGRATION-RADIO-NOTES.md), [firewall](SDK-MIGRATION-FIREWALL-NOTES.md) and [calendar](SDK-MIGRATION-CALENDAR-NOTES.md) notes and the UI-SDK.md section "Lists and trees". These are the findings, written from what was built and run.

## Which tile this is (a finding)

There are **two** RUNS screens in the tree, and only one of them is what the task named:

| Tile | Crate | What it is | Where it runs |
|---|---|---|---|
| The **web tile** | `iyakki-tile-runs` (600 lines, `tile.wasm`) | The run list and one run's lines, the waiting questions with Approve and Deny, Stop; reads through the tile host's `runs` domain (JSON calls) | The browser (`webservice/tiles.rs`, the Tiles page); never in the native shell |
| The **shell screen** | `iyakki-tile-runlog` + `apps/runs.rs` + `runs_port.rs` | The full page: timeline with decisions, integrity check, copy, delete, the Jobs list; no questions, no Stop | The native shell (`PApp::Runs`) |

This migration moves the first one (the task's `crates/iyakki-tile-runs`). The second is a different feature set and stays as it is; it is a candidate of its own (the notes at the end). Because the web tile never had a native mount, the shell mount below is a **new** way to open the web tile's screen natively: the person chooses "the SDK version" of RUNS and gets the reduced screen (list, lines, questions, Stop) in place of the fuller one, so the old screen stays the default and nothing is lost by default.

## What the old tile did (the list the migration started from)

One crate, two screens, title `RUNS` (list) or `<id> <status>` (a run), accent a blue (40, 110, 220), no icon of its own.

* **List:** the person's runs (up to 40), one row each: a coloured bar (red for `fail`/`error`, blue for `running`, green otherwise), the first line of the request, the status under it; `No runs yet.` when empty; a click on a row opens the run. Buttons **Refresh** (action 2), **Up** (3) and **Down** (4) (the last two only when the rows do not fit; a page at a time).
* **A run:** buttons **Back** (1), **Refresh** (2), **Stop** (9, only while the run is `running`), **Up** and **Down**; the lines of the run (the last 60), clipped to the width; `Nothing recorded yet.`; below, when a question waits: `asks: <summary>` (or `asks (1 of N): <summary>`) with **Approve** (7) and **Deny** (8) for the first question; the answer is sent once with `{run, call, verdict}` and the run is read again.
* **Reading:** the list and the open run are read again every three seconds of `Tick` time and after every change. A failed call is one red line (the old list stays); it clears when the next call works.
* **Keys:** none (the tile only had hit regions).
* **Permissions and approvals:** the manifest asks for `runs.list`, `runs.get`, `runs.decide`, `runs.stop`. Approve, Deny and Stop are the person's own click (the host only makes `Hit` for a real pointer release). The service refuses another person's run or question ("no such run", "no such waiting question") and accounts without the chat right. Audit: `tile.call tool=runs_list|runs_get|runs_stop`, `tile.decide ... verdict=approve|deny`.
* **Tests (nine in `src/lib.rs`, three in `tests/wasm32_guest.rs`):** `the_list_shows_each_run_with_its_status_and_a_hit_region_per_row`, `opening_a_run_reads_it_and_back_returns_to_the_list`, `the_open_run_and_the_list_are_read_again_every_three_seconds_of_tick_time_and_not_before`, `a_failed_call_is_said_in_a_line_and_the_old_list_stays`, `long_lists_scroll_by_a_page_inside_the_bounds_and_long_text_is_clipped_to_the_width`, `hostile_answers_never_panic_and_the_dark_theme_changes_the_colours`, `a_question_of_the_open_run_is_shown_with_approve_and_deny_and_answered_by_a_click`, `deny_sends_a_no_a_failed_answer_is_said_and_with_no_question_the_buttons_do_nothing`, `stop_is_there_only_for_a_run_that_goes_on_and_asks_the_service_to_stop_that_run` and the three wasm32 guest tests (the committed `tile.wasm` draws what the native tile draws, a fresh build does too, without the capabilities every call is refused).

## What was built

| Piece | Where |
|---|---|
| The port `RunsPort { list, get, stop, decide }` with the plain data (`RunRow`, `Pending`, `RunView`, `RunsError` = a sentence, `state_of`) and the limits of the old tile as constants; the in-memory port `MemRuns` (runs and views you set, queued errors, a record of every call and audit line, a `demo()` account) | `crates/iyakki-ui-sdk/src/runs.rs` |
| The app `RunsApp: UiApp` (list as a `ListView`, run view with wrapped lines, the question with Approve and Deny, Stop, Back, Refresh, paging) | `crates/iyakki-app-runs/src/lib.rs` |
| The shell's port over the person's own run store, the waiting questions (`approvals`, `decide_approval`) and the live runs (`stop_live`), with the lines made the way the browser tile host makes them | `crates/iyakki-apps/src/apps/runs_sdk.rs` (`CoreRunsPort`, `line_of`) |
| The shell tile `RunsTile` and the person's choice (`runs` is the fifth id of `iyakki_shared::sdkapps`, set by the chat tool `display_sdk_apps_set`) | `crates/iyakki-apps/src/apps/sdk_apps.rs` |
| The browser preview `iyakki-ui-preview --app runs` | `crates/iyakki-ui-preview/src/bin/iyakki-ui-preview.rs` |

The model types are the SDK's own (`iyakki_ui_sdk::runs`), not `iyakki-tile-api`'s: the web tile had its data as JSON in its own file (and `tile-api`'s `runs` module is the *runlog* tile's model, which has events, integrity and jobs and is not this tile's). The older tile keeps its types until it is deleted; `tests/common/mod.rs` turns the SDK's port into the older tile's JSON `Source`, so one in-memory port feeds both.

## How the list is used

The runs are one `ListView` (`Select::Single`, search over the request text and the status): a row's id is the run id, its label the request (or `(no request text)`), its detail the status. A tap or Enter on a row opens the run (activation). The list swallows every printable key for its filter; the older tile had no keys, so only `r` (read again) and `/` (focus the filter) are commands: a printable key is a filter key only after `/` or a tap on Search; Esc clears the filter, then gives the keys back, then leaves. On a run the keys are Esc (back to the list), `r`, Up and Down (scroll); there is **no key for Stop, Approve or Deny** (see the differences).

## Parity with the older tile

**Same, by test (`src/tests.rs` and `tests/parity.rs`):** the nine tests of the old `src/lib.rs` are ported one by one under their own names (the three wasm32 guest tests are about the module, see "Not done"); the older tile and the app, each over a port of its own with the same data, make the same calls in the same order for a 21-step script (list, open, refresh, back, ticks of 2.9 s and 0.2 s, deny, approve, approve with nothing waiting, stop, stop again, open a row that is not there, stop and approve on the list), say the same words after every step (title, request lines, statuses, the lines of a run, `asks (1 of 2): ...`, error sentences) and draw the same buttons under the same names with the same action numbers (Back 1, Refresh 2, Approve 7, Deny 8, Stop 9). A refused refresh, stop and approve is the same sentence in both and the question stays.

**Differences (closed = decided and tested; open = a gap with a row):**

| Difference | Why | Open? |
|---|---|---|
| Rows are `ListView` rows (the request, the status dimmed at the right, 44 high), not 30-unit rows with a coloured bar; the status colour is only on the run's title (red, blue, green). | The list widget has no per-row colour. | Cosmetic, open with a row colour in `ListView` |
| New: a search filter over the runs (`/`, or a tap on Search), and keys Up, Down, Enter, `r`, Esc. | The list widget; the old tile had no keys. | Closed |
| The Up and Down page buttons of the list are gone (the list scrolls by wheel, keys and its own cursor); on a run they stay, named `Up` and `Down`, shown when the lines do not fit. | `ListView` scrolls itself. | Closed |
| The buttons sit in a row under the title (wrapping on a phone), not in the 32-unit bar; Approve and Deny sit under the question at the top, not in a bar at the bottom. | One flow layout that holds at 360 wide and at text 3x. | Closed |
| **There is no key for Stop, Approve or Deny.** The older tile's rule was "the person's own click"; a key can be injected, a pointer release cannot. | Safety, as the older tile. | Open (F-SDK-284: the keyboard walk over named controls, so a keyboard person can use them) |
| At the largest text on a phone the header gives up, in this order: rows of the question (to one), Refresh, and only then the Up and Down buttons; Back, Stop, Approve and Deny always stay. `r` and the three-second read remain. | Nothing may leave the pane. | Closed |
| The lines are wrapped, not clipped with `...`; each line is a named control (role Text) for a screen reader. | SDK rule, better. | Improvement |
| A program that is not given the run store says `The runs are not available now.` (and `that run is not going on`, `no such run`, ...) in a red line. | The port can refuse. | Improvement |
| The three-second read counts the host's clock from the last read (the older tile: ticks added up). | The SDK app has no `dt`. | None the person sees |
| The shell's lines of a run are the browser host's (`assistant:`, `asks:`, `answer:` ...) and the request itself is not a line (as in the web tile); the full screen's timeline (`You: ...`, decisions with `✓`, results) is not this screen. | Same words as the tile it moves. | Closed |
| Page background is the Look's gradient, colours from the Look (the `asks:` line in the Look's amber). | SDK rule. | Cosmetic |
| No hover highlight on rows and buttons. | F-SDK-222. | Open until hover |

## Chat tools

The screen has three changes: **Stop**, **Approve** and **Deny** (and reads: the list and a run). The agent has no tool for any of them today: the HTTP API has the routes `runs_list`, `runs_get`, `runs_stop` and `approvals_decide` and the agent's own tools cover chat and pending work (`pending_list` is the background-work ledger, not runs), but there is no chat tool `runs_list`, `run_read`, `run_stop` or `approval_decide`. Row F-SDK-282 plans them with the same functions as the screen (the port's calls), the changing ones asking. Not written here: they live in `iyakki-agent` (tool lists, approvals wording), outside this task's lane.

## Not done

* **WASM tile and the browser host**: the browser still serves the older `tile.wasm`; the SDK app has no `CoreRuns` port in `iyakki-sdk-tile`, no `--features tile` build and no sandbox test (row F-SDK-283). The three `wasm32_guest` tests of the older tile are therefore not ported.
* **Chat tools** (above).
* **Settings -> Appearance row**: the choice between the screens is the chat tool `display_sdk_apps_set` only (as for CALENDAR and RADIO).
* **The older tile is not deleted**; it is the browser's screen. When F-SDK-283 is done and the checklist of the template is all yes, `iyakki-tile-runs`, its `tile.wasm`, the tile host's `runs` arm and `tests/parity.rs` go together.
* **The full shell RUNS screen** (`iyakki-tile-runlog`: timeline, integrity, delete, jobs) is not migrated; it needs `TreeView` or a detail pane, a confirm dialog and the jobs list, and is a larger job of its own (row F-SDK-285).

## What the SDK lacks (found by Runs)

1. **A keyboard walk over named controls** (focus ring and Enter on a focused control): without it a screen that must not have a key for a dangerous action cannot be used by keyboard alone.
2. **A row colour or status mark in `ListView`** (a small tone per item).
3. Everything the radio and firewall notes already list (hover, scroll container, form and dialog widgets).

## Where it ran (2026-11-27, this PC, one build)

One build of the workspace in a private target dir (reflinked from the shared fast target), then the tests; no warnings.

| Run | Result |
|---|---|
| `iyakki-app-runs` (lib + `tests/parity.rs`) | 19 + 4 passed (the picture writer is `#[ignore]`d; run by hand, 13 pictures written and looked at) |
| `iyakki-ui-sdk` (all: lib 348 including the 2 new `runs::tests`, `docs_fresh` 2, `docs_recipes` 12) | all passed, 0 failed |
| `iyakki-ui-preview` (lib 3, the two JS tests 1 + 1; the binary with `--app runs` was started and served its page to `curl`; no browser drove it) | passed |
| `iyakki-shared` (lib 1245 including the `sdkapps` tests with the fifth id, 1 ignored as before, and two integration tests) | all passed |
| `iyakki-apps --lib` filtered `runs_sdk sdk_apps chat_themes` | 24 passed (3 new in `runs_sdk`, the old `sdk_apps` and `chat_themes` choice tests with the fifth id) |
| the five ratchets (`dependency_ratchet`, `kernel_single_reader`, `boundary`, `ui_agent_uses`, `layer_split`) | all green (11, 2, 3, 5, 2 tests) |
| `feature_matrix` | 4 of 5 pass; `matrix_is_consistent` fails ONLY on the eight `board-cfg::tests::...` citations of F-BOOTARM-02, F-BOOTARM-04 and F-BOOT-46 (the `iyakki-boot` submodule is missing in a worktree); the new rows, the totals line and the ceiling pass |
| `app-check crates/iyakki-app-runs --no-tests` | one finding, `colour-literal` on `pub const ACCENT: [u8; 4]`, the same finding the firewall and radio crates have for their tile accents (the shell's `Look` wants the old tile's colour); the rest clean |

Not run: a real screen, touch, the browser preview in a browser, a live run stopped or a question answered through the real services (the shell port's `stop` and `decide` are tested for refusal only, because making a live run needs a running agent), the old wasm32 guest tests (they are about the old module).
