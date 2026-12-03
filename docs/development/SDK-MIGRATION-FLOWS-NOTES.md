# FLOWS on the UI SDK: migration notes, slice 1 (2026-11-28)

Owner decision 2026-11-26 (reconfirmed 2026-11-28): every app moves onto the UI SDK. FLOWS (`iyakki-tile-flows`, about 9,800 lines with its tests, the workflow IDE) is the largest tile, so it moves in three slices. Method: [SDK-MIGRATION-TEMPLATE.md](SDK-MIGRATION-TEMPLATE.md); read first the [RUNS](SDK-MIGRATION-RUNS-NOTES.md) and [RADIO](SDK-MIGRATION-RADIO-NOTES.md) notes. This file records slice 1 as built and run.

## The slices

| Slice | What | State |
|---|---|---|
| 1 | The flow list, the run list, one run's page and its changes (Run, Run draft, Stop, Run again, Retry, Skip, Run from here, Approve, Reject) | Written and unit-tested on fakes (this file) |
| 2 | The editor and its graph (canvas, nodes, edges, minimap, zoom, palette, properties form, text view, undo/redo), the run graph and the waterfall | Planned, F-SDK-1160. Needs an additive SDK graph widget |
| 3 | Board, defaults, hooks, history, import/export, templates, node updates, the assistant pane, the failure card, pictures and report | Planned, F-SDK-1161 |
| - | Chat tools for retry, skip and run-from-here | Planned, F-SDK-1162 |
| - | WASM tile, browser host, preview entry | Planned, F-SDK-1163 |

## What was built

| Piece | Where |
|---|---|
| The port `FlowsPort { flows, runs, run, detail, start, cancel, retry, skip, rerun_from, decide }`, the plain data (`FlowRow`, `RunRow`, `RunPage`, `StepRow`, `StepDetail`, `RunStatus`, `StepState`, `FlowsError`) and the in-memory port `MemFlows` (flows, runs, pages and step lines you set, queued errors, a record of every call and audit line, a `demo()` account) | `crates/iyakki-ui-sdk/src/flows.rs` (additive; listed on the "RunsPort" page of the SDK reference) |
| `TabStrip::height(c, m, w)`: the height a strip takes, so a screen can leave it out when it would not fit (additive, one method) | `crates/iyakki-ui-sdk/src/tabs.rs` |
| The app `FlowsApp: UiApp` | `crates/iyakki-app-flows/src/lib.rs` |
| The shell's port over the account's flows jobs (`FlowsJobs` through the existing `JobsPort`), the conversion of an engine `Run` into the app's page and lines (`page_of`, `detail_of`) | `crates/iyakki-apps/src/apps/flows_sdk.rs` (`CoreFlowsPort`) |
| The shell tile `FlowsSdkTile` and the person's choice (`flows` is the 25th id of `iyakki_shared::sdkapps`, set by the chat tool `display_sdk_apps_set`) | `crates/iyakki-apps/src/apps/sdk_apps.rs`, `crates/iyakki-shared/src/sdkapps.rs` |
| Pictures in the classic skin and the four Material flavours | `crates/iyakki-app-flows/tests/pictures.rs` (ignored; `IYAKKI_SHOTS=dir`) |

The model types are the SDK's own (like RUNS): the engine's `Run` has the graph, the heal cards and a hundred fields the screen does not show, and the SDK may depend on no IYAKKI model crate beyond `iyakki-tile-api`. The port formats the text (times as `3m ago`, attempts as `2/4`, pretty JSON), so the app has no clock and no engine. Slice 2 will need to carry the flow's nodes and edges as plain data in the same way (a `FlowGraph` of boxes and edges), not the engine's `Flow`.

## What the screen is

* **Home**: the tabs Flows and Runs (Left and Right). Flows: a `ListView` (name, `v3 · 5 steps · 2 triggers`, `draft changed`); Run starts the chosen flow's published version, Run draft its draft (a flow with no published version runs its draft either way, as the native tile); Enter or a tap shows that flow's runs (All runs goes back). Runs: a `ListView` (`id · flow` and `status · version · when`); Enter or a tap opens the run. `/` or a tap on Search puts the keys in the filter; Esc clears it, then leaves.
* **A run**: the header (flow, id, a status badge, version, trigger, timing), a banner in the native tile's words, the steps as a list (state and `2/4` attempts), the tabs Output, Input, Log, Attempts for the chosen step (a tap or Enter chooses; again for the whole run) in a scroll region of its own, and the buttons that fit the run and the step. Stop run, Skip and Run from here ask in the Material dialog first; Retry, Approve, Reject and Run again do not (as the native tile). Keys of the native tile: `c` stop, `r` retry, `s` skip, `R` run from here, `y` approve, `n` reject, `a` run again; Left/Right change the tab, Page Up/Down scroll the lines, Esc goes back.
* **Reading**: both screens read again every two seconds of the host's clock and after every change; a failed call is a red sentence and the old data stays.
* **Scrolling**: the lists scroll by wheel, trackpad, finger and keys (`ListView`); the lines of a step are a region of their own. `ScrollRoute` sends the wheel to the region under the pointer (`wants_hover` is true on a run), a finger as wheel steps by the shell.
* **Look**: every colour from `cx.colors()`, every size from the skin's tokens; no styling number and no colour literal (the two lints pass); the buttons come from `widgets::button_flow`, the badge from `cards::badge`, the tabs from `TabStrip`, the lists from `ListView`, the confirmation from `Dialog::ask`.

## Differences from the native tile (what a person would notice)

| Difference | Why | Open? |
|---|---|---|
| No graph: a run is a list of steps, not boxes and arrows with dashes on the busy edges; no zoom, minimap or waterfall | Needs the graph widget of slice 2 | Yes, F-SDK-1160 |
| No run list beside the run, no Newer/Older buttons: Back returns to the run list | One column that holds at 360 wide and at text 3x | Cosmetic |
| The banner has no Open log, Ask the agent to fix, Dismiss or settings buttons; the failure card of the assistant is not shown | Slice 3 | Yes, F-SDK-1161 |
| No Pictures or Report tabs for a run that used a browser | Slice 3 | Yes, F-SDK-1161 |
| No designer: Enter on a flow shows its runs, it does not open the flow | Slice 2 | Yes, F-SDK-1160 |
| The step buttons are shown only when they apply (Retry for a failed step, Skip for a failed or waiting one, Approve and Reject for a waiting one), not always with a "Click a step first" message | Fewer dead buttons | Improvement |
| Skip and Run from here ask first; the native tile did both at once | The dialog is the SDK's way for a change that is hard to undo | Improvement |
| At the largest text on a phone the button bar gives up its least needed buttons (Refresh, then Run from here, then Skip ...), Back and the answers stay; the lines of a step are left out when the pane has no room for the tabs and one line | Nothing may leave the pane | Closed |
| Colours, radii, row heights follow the Look and its skin (classic or one of the four Material flavours), not the native tile's fixed palette | SDK rule | Accepted |
| No hover highlight, no node tips | Needs hover of rows (F-SDK-222) and the graph | Open |
| Times (`3m ago`, `took 12 s`) come as text from the port at each read, so they move every two seconds, not every frame | The app has no wall clock | None the person sees |

## Tests (what was run)

`crates/iyakki-app-flows`: 22 unit tests in `src/tests.rs` (lists, empty and refused account, Enter on a flow, Run and Run draft, the run page, the four tabs and the whole run, the two-second read, approve and reject by button and key, retry and a refusal, stop/skip/run-from-here ask and a No changes nothing, run again, the native tile's keys, a key that does not fit does nothing, limits, every control named inside the pane and 44 high on touch at three sizes and text 1x and 3x on six screens, id/title/hint/help, the two source rules, golden frames at three sizes, two Material skins, the shared scroll harness over the flow list, the run list and the lines of a step) and `tests/touch.rs` (every control answers a finger at five sizes and text 1x and 3x). `iyakki-ui-sdk::flows::tests` (2). `iyakki-apps::apps::flows_sdk::tests` (3: the state words one to one with the native tile's, a run to a page, a step's four tabs). Goldens are committed under `crates/iyakki-app-flows/tests/golden` (18 files).

Not run: a real screen, touch on a device, the real engine behind `CoreFlowsPort` (the port is tested for its conversions; the calls are one-line forwards of the same job traits the native tile uses), the browser preview, a WASM tile, the pictures by a person's eye beyond the ones named in the report. The old tile's own tests (`flows_tests.rs` in the shell, `fake_tests.rs` in the crate) are not ported: they test the editor, the board and the rest, which are slices 2 and 3; the run-list and run-page parts of them are covered by the tests above in the SDK's way.

## What the SDK lacks (found by FLOWS)

1. **A graph widget** (nodes as named hit regions with ports, edges as paths with moving dashes, pan, zoom, drag to connect, minimap, rubber-band): the whole of slice 2.
2. A way to know a tab strip's height before drawing it (added, `TabStrip::height`).
3. Everything the RUNS notes list (row colour in `ListView`, a keyboard walk over named controls).

# Slice 2a: the editor as a step list (2026-11-29, lane A)

Owner 2026-11-29: every app on the UI SDK, finished in code today. The graph (F-SDK-1160) needs an SDK graph widget that does not exist; instead of waiting, the editor is built as a **step list** over the same port, which a graph can replace later without changing the port. Rows: F-SDK-1540 (the app), F-SDK-1541 (the shell port), F-SDK-1542 (chat reach), F-SDK-1543 (graph, planned), F-SDK-1544 (what the list leaves out, planned); KI-1714, KI-1715.

## What was built

| Piece | Where |
|---|---|
| Port additions, all with defaults so no other port breaks: `draft(flow)`, `kinds()`, `save_draft(&FlowDraft)`, `publish(flow)`; plain data `FlowDraft`, `EditStep`, `Prop`, `PropKind`, `KindRow`; `MemFlows::set_draft` and `saved_draft`, the demo has drafts for both flows | `crates/iyakki-ui-sdk/src/flows.rs` (additive; the reference page `runs.md` regenerated) |
| The editor screen, its undo stacks, forms and questions | `crates/iyakki-app-flows/src/editor.rs`, entered from `lib.rs` (Edit button, key `e`, `Screen::Edit`) |
| The real port: `draft_of` and `apply_draft` (pure, tested), `kind_rows`, and the four methods of `CoreFlowsPort` over `get_draft`, `save_edit`, `publish` | `crates/iyakki-apps/src/apps/flows_sdk.rs` |

## What the screen is

Flows tab, choose a flow, Edit (or `e`). Two lists: the steps (name, `kind . n settings`) and the settings of the chosen step (the first row is the step's name). Wide: side by side; phone: stacked. Buttons that apply only: Save (when changed), Publish, Add step, Change, Delete step, Move up, Move down (not at an end, not on a flow that branches), Undo, Redo, Back. Keys: Up/Down in the list, Left/Right between the lists, Enter on a step goes to its settings, Enter on a setting changes it (a form; an on/off setting flips at once), `a` add, `c` change, `d` delete, `k`/`j` move, `u`/`r` undo and redo, `s` save, `p` publish, Esc back. Nothing is written before Save; Publish asks in the Material dialog, saves first when needed, and the new version shows on the list at once; leaving with unsaved changes asks. A draft with more than 200 steps or 40 settings in one step is refused in words (not cut). A refusal of the port is a red sentence and the draft stays as it was.

## Differences from the native editor

| Difference | Why | Open? |
|---|---|---|
| A list of steps in node order, not a graph; no pan, zoom, minimap, drag to connect, palette, copy and paste, text view | No SDK graph widget | Yes, F-SDK-1543 |
| Only top-level text, number and on/off settings are listed and changed; nested values, credentials and policies are kept on save | A form per nested value is a screen of its own | Yes, F-SDK-1544, KI-1714 |
| A flow that branches shows its steps in node order and cannot move them (it says why); a new step is added at the end and joined to the step before it | Order is the graph's there | Yes, F-SDK-1544 |
| A straight flow gets its edges made again from the list order on save (conditions on an edge between two steps that stay neighbours are kept) | The list is the only view of the order | Closed |
| Undo and redo are 50 deep and live as long as the editor is open | Screen state | Cosmetic |
| Publish passes the person as approver as the native tile does and does not list the assistant's changes | Port gap | Yes, KI-1715 |
| Colours, sizes and shapes come from the skin (classic and the Material flavours) | SDK rule | Accepted |

## Chat reach

The screen has no switch without a tool: `flow_get` (free) shows the nodes with kind and settings, `flow_edit` (asks) adds, updates and removes nodes and edges of a DRAFT, `flow_publish` (asks, always). No new tool was needed; moving a step is `add_edge` and `remove_edge`, undo and redo are screen state only (F-SDK-1542).

## Tests

* `iyakki-app-flows` 43 lib tests (23 older plus 20 in `editor_tests.rs`: opening by button and key, a refused open, a text setting through the form, number digits and an on/off flip, the name row, Esc in a form, add with kind and name and a free id, delete, move and the ends, undo and redo, a branching flow, Publish asks and saves first, a flow with no steps, port refusals, leaving with and without changes, only the editor's calls reach the port, every control at three sizes, text 1x and 3x, mouse and touch on eight screens, the source rules, goldens at three sizes (steps, publish dialog) and Material light and dark, the shared scroll harness over 60 steps and over 40 settings, the limits) and 1 touch test; `iyakki-ui-sdk` flows tests 3; `iyakki-apps` flows_sdk 8 (5 new on real `Flow` values) and the 21 `sdk_apps` tests, run on a Mac (M4 Pro) with `--features testing`.
* The goldens of the Flows home screen changed (an Edit button) and were rewritten; the two `run-dialog-material-*` goldens were stale before this lane (the dialog's scrim colour differs) and were rewritten as well.
* **Not run:** a real flow store behind the port (publish refused by validation), the screen on a device, a browser preview, a WASM tile, the feature_matrix gate (see the report), the agent crate's tool tests.

# Slice 2b and 3: the graph, the pages around a flow, the tile (2026-11-29, lane K)

Rows F-SDK-1160 (the graph), F-SDK-1161 (the pages), F-SDK-1163 (the tile), F-SDK-3000 (the widget), F-SDK-3001 (the port), F-SDK-3002 (the tools).

## What was built

| Piece | Where |
|---|---|
| The graph model (`Graph`, `Camera`, a tidy layout, the rules for a new arrow) and `GraphView` (named hit regions, pan, zoom, drag a box, join, minimap, moving dashes) | `crates/iyakki-ui-sdk/src/graph.rs`, `graphview.rs` |
| Port additions with refusing defaults: arrows and places in a draft, places, timing and arrows in a run page, `agent_changes`, `history`, `rollback`, `export`, `import`, `templates`, `from_template`, `new_flow`, `delete_flow`, `hooks`, `set_hook` | `crates/iyakki-ui-sdk/src/flows.rs` |
| The editor's Graph and Text views, Copy and Paste, Connect, Unlink, Condition, Tidy, zoom; arrows kept true after every change (a straight flow is joined again in the order of the list; once the person has joined or unjoined steps the arrows are theirs) | `crates/iyakki-app-flows/src/editor.rs` |
| A run as a graph (steps coloured by state, a moving dash on the arrow work goes along) and as timing bars | `lib.rs`, `waterfall.rs` |
| The pages around a flow: history with Roll back, templates, webhooks, the text of an export; new, import and delete on the flows list | `manage.rs`, `lib.rs` |
| 13 more chat tools | `tools.rs` |
| The shell port: places and arrows written back, run timing, history, templates, the assistant's changes | `crates/iyakki-apps/src/apps/flows_sdk.rs` |
| The tile: the wire over a tile's door, `serve`, the guest, `tile.wasm`, the preview entry | `crates/iyakki-sdk-tile/src/flows.rs`, `crates/iyakki-app-flows/src/guest.rs`, `tests/wasm32_guest.rs` |

## What the Graph view does

Choose a step by a tap, the arrow keys (the nearest box that way) or Tab. `o` or Connect arms a join: the next box chosen is the other end (the same box, or a pair already joined, is refused in words; Esc cancels). Choose an arrow by its middle: Unlink takes it away, Condition names when it is taken. Drag a box to move it (told once on the drop, one undo step). Tidy puts every box one row below the boxes that point to it. `+` `-` `0` and the wheel zoom, Fit shows the whole graph, the minimap shows only when the graph does not fit. When the arrows are the person's own the list view stops offering Move up and Move down (the order is the arrows').

## Differences from the old tile

| Difference | Why | Open? |
|---|---|---|
| No drag from a box to another to join them | A second drag state; the join is Connect and a tap | Yes, F-SDK-3020 |
| Add step is the palette (a form with the kinds), not a side panel | One pane at a time | Accepted |
| No board (lanes), account defaults, webhook creation, node updates, assistant pane, failure card, browser pictures or QA report | Split off | F-SDK-3021 to F-SDK-3025 |
| The browser tile host has no `flows` arm yet | The conversions live in `iyakki-apps`; the agent cannot use them | Yes, F-SDK-3010 |

## Tests (what was run)

* `iyakki-ui-sdk`: 5 model tests, 9 view tests and 4 port tests (a Mac).
* `iyakki-app-flows`: 82 lib tests (an editor and run set of 41 older ones, plus the graph, text, copy and paste, arrows, drag, pages, tools, goldens and the size checks), the touch test, and the wasm32 guest test (run on Linux in the real tile sandbox against a core scripted with `serve`).
* `iyakki-sdk-tile`: 6 wire tests over the in-memory port.
* `iyakki-apps` `flows_sdk`: 13 conversion tests with real `Flow` values.
* **Not run:** on a screen, against a real flow store, in a browser, or by a person.
