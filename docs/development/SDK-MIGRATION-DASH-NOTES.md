# DASH on the UI SDK, the read slice: migration notes (2026-11-28, lane 15)

Owner decision 2026-11-26: every app moves onto the UI SDK. DASH is `crates/iyakki-tile-dash` (about 5700 lines: `app.rs` 3971, `charts.rs` 1079, `repair.rs`) over the engine `iyakki-dash`, with the shell adapter `dash.rs` and its 1800-line test file. Method: [SDK-MIGRATION-TEMPLATE.md](SDK-MIGRATION-TEMPLATE.md). This is one complete honest slice: **read**. Editing, the query box and the assistant are later slices (F-SDK-1241, F-SDK-1242).

## What the old tile does

A board of panels on a 24-column grid (line, area, bar, stacked bar, pie, donut, gauge, stat, heatmap, table, text), each filled by a query on a data source; a time range, refresh, variables; a panel editor with a query box, a data-source page with repair banners, sharing, import and export, zoom by dragging, hover tooltips; the assistant's chat beside the board.

## What was built

| Piece | Where |
|---|---|
| The app `DashApp: UiApp`: Boards (a list), Board (range tabs, panels in a scroll area), Panel (one enlarged), Sources | `crates/iyakki-app-dash/src/lib.rs` |
| The port `DashPort`, the plain data it speaks (`Board`, `PanelView`, `Body`, `Unit`, `SourceRow` ...), the in-memory port `MemDash` | `crates/iyakki-ui-sdk/src/dash.rs` |
| The chart widget (line, area, bars, stat, gauge, table) from Theme and Metrics tokens only, additive | `crates/iyakki-ui-sdk/src/chart.rs` |
| The shell's port `CoreDashPort` over the engine (the usual tile's environment, `dash::env_for`; one thread per panel query; frame to `Body`), the tile `DashSdkTile`, the person's choice `dash` (31st id of `iyakki_shared::sdkapps`) | `crates/iyakki-apps/src/apps/dash_sdk.rs`, `sdk_apps.rs` |
| The browser preview `iyakki-ui-preview --app dash` | `crates/iyakki-ui-preview/src/bin/iyakki-ui-preview.rs` |

The app depends on `iyakki-ui-sdk` only; the SDK took no dependency on the engine crate (the shell port converts). SDK changes are additive: two new modules (`dash`, `chart`) and their lines in `lib.rs`, the two names in `dist/sdk/gen-widget-docs.py` (`PAGES`), regenerated `docs/sdk/reference`. In the shell crate, `dash.rs` gained one function (`env_for`, the environment the old tile already built inline).

## Differences from the old tile

| Difference | Why | Open? |
|---|---|---|
| Pages (Boards, Board, Panel, Sources) instead of one board with a chat beside it; a wide pane keeps the 24-column grid, a narrow one stacks the cards in reading order. | One pane at a time works at 360 wide and at text 3x. | Decided. |
| Read only: no editor, query box, add, move, resize, duplicate, remove, variables, save, share, import, export, template, repair banner, add a source. | Slice. F-SDK-1241 and F-SDK-1242. | Yes. |
| Stacked bars, pie, donut and heatmap are drawn as plain bars of the named values (a pie's slices are the last value of each series, as in the old model). | The chart widget has line, area, bars, stat, gauge and table. | Yes (F-SDK-1242). |
| The time range is changed for this viewing only (the port does not write the file); the old tile saved it with the board. | Read slice. | Decided. |
| The time axis is in UTC (`HH:MM`); the old tile used the computer's zone. | The SDK app has no zone. | Yes. |
| No hover tooltip, no zoom by dragging, no right-hand axis, no thresholds or colours by value, no table sort or paging. | Left for the next slice. | Yes. |
| Every source shows "Not tried yet"; the old tile showed the result of its test and the repair plan. | The port does not test sources yet. | Yes. |
| Series colours, card and well colours come from the Look (`series_color`, card, well, ok, amber, err), not the old fixed palette; Material skins restyle the cards. | No colour literal is allowed in an SDK app. | Accepted. |
| Chart text is the skin's Caption, Small and Display sizes. | Same reason. | Accepted. |
| Chat tools: none. The old tile's assistant has dashboard tools inside its own chat pane. | F-SDK-1243 (planned). | Yes. |

## Tests

* `iyakki-app-dash` (Mac M4 Pro, in-memory port): 18 lib tests (the list of boards, opening one and the panels of every kind, wide grid and narrow stack, Loading then ready and a failed panel beside a good one, the range by keys and by tap and what the port is told, enlarging a panel by tap or digit and Esc a step at a time, refresh and an empty board, the sources, a refusing port and its recovery, a board closed under the app, id/title/hint/help, every control named, inside the pane and 44 high on touch at three sizes, text 1x and 3x, on six screens; source rules; goldens at three sizes and Material light and dark; a scroll test with the shared harness, wheel, trackpad and keys) and 1 touch test (five sizes, text 1x and 3x).
* The SDK modules: `dash` (2 tests: units, the memory port) and `chart` (3 tests: ticks, the clock label, thinning); `iyakki-ui-sdk` lib tests pass (785 on the Mac before the docs were regenerated; the docs test then needed `gen-widget-docs.py`, done).
* The shell port and tile (`dash_sdk_tests.rs`): the boards listed and opened over real dashboard files, a panel with a missing source failing with the engine's sentence while a text panel stays ready, the range changed without writing the file, the sources listed, a frame turned into each kind of body, the tile's name and accent. Run 2026-11-28 on the build host (Linux): 6 `dash_sdk` tests, the tile registration tests (`sdk_apps`, `sdkapps`, `chat_themes`, 34 in all) pass.
* **Not run:** a real data source, a device, a browser, the pictures of the app in Material gold and classic (no picture writer in this slice), a WASM tile, a parity test with the old tile.

## What took longest

1. Choosing the line between the port and the engine: the old tile keeps panel results and the running queries in its own state; the port holds one answer per panel and drops answers of an older run.
2. `ListView::key` swallows letters for its type-to-search, so the page's own letter keys (`s`, `r`) must be tried before it.
3. A card taller than the window leaves the pane in the accessibility list: the hit region is clipped to the window and dropped when less than a touch target is inside (the digit keys still open that panel).

# Slices 2 and 3: the editor and the rest of the old screen (2026-11-29, lane K)

Rows F-SDK-1241 (editing), F-SDK-1242 (the rest of the old screen), F-SDK-3003 (the port), F-SDK-3004 (the chart), F-SDK-3005 (the chat tools). The read slice above stays as it was; this is what changed and what is still open.

## What was built

| Piece | Where |
|---|---|
| Port additions, all with a refusing default so no other port breaks: `BoardSpec`, `PanelSpec`, `VarSpec`, `Step`, `DashTone`, `TemplateRow`, `ShareRow`; `spec`, `save`, `create`, `delete`, `templates`, `export`, `import`, `panel_csv`, `test_source`, `shares`, `set_shares`, `zoom`; five more kinds of panel; `Line::right`; `PanelView::steps`; `Body::Text`; `body_csv`; `MemDash` keeps all of it | `crates/iyakki-ui-sdk/src/dash.rs` |
| Chart: stacked bars, pie, donut, heatmap, text, the second axis, thresholds on a stat, a gauge and each bar, `tip_at`, `time_at`, `plot_rect` | `crates/iyakki-ui-sdk/src/chart.rs` |
| The editor page (panels list and variables list, forms, undo, save, leave asks) | `crates/iyakki-app-dash/src/edit.rs` |
| The pages and wiring: new, templates, import, export, delete, share, test a source, the banner, the tooltip, zoom by dragging, the table's sort and paging, the CSV page | `crates/iyakki-app-dash/src/lib.rs` |
| 29 chat tools (11 free, 18 asking) | `crates/iyakki-app-dash/src/chat_tools.rs` |
| The shell port: `spec_of` and `apply_spec` (what the editor holds goes into the engine's dashboard, what it does not hold stays), save through the engine's own `save_dashboard` (the operator's overwrite check included), create from a template, delete with unsharing, export and import through the engine's text, sharing through `Env::set_shares`, testing a source, a window of time as epoch milliseconds | `crates/iyakki-apps/src/apps/dash_sdk.rs` |

## What the screen is

* **Boards**: buttons New dashboard, Templates, Import, Edit and Delete (for the chosen board), Data sources, Refresh. A board list that does not fit the buttons leaves the least needed out first (`fit_buttons`), never the first two.
* **Board**: Back, Refresh, Edit, Share, Export, and Back to the time range while a window is zoomed. A banner says how many panels failed and why, with a button to the data sources (left out when the pane has no room: each card says its own sentence).
* **Editor**: a list of panels (kind, place, size, query), keys `a` add, `e` change, `d` duplicate, `x` remove (asks), `h j k l` move, `+` `-` wider and narrower, `v` variables, `t` details, `u` `r` undo and redo, `s` save, Esc leaves (asks when changes are not saved). A move or a resize that would cover another panel is refused in words. The panel form: kind, title, data source, query, unit, smallest and largest value, thresholds (`80:amber, 95:red`) and the words of a text panel; a wrong entry is said in the form and the form stays.
* **Enlarged panel**: the tooltip follows the pointer on a line, area, stacked, bar, pie or donut chart; a drag over the plot zooms into that window (the board's range reads `custom` and a button goes back); a table sorts by each column and pages by twenty rows; Export CSV shows the numbers as text.
* **Data sources**: Test and Test all say how each stands (the engine's own sentence, never a credential).

## Differences from the old tile

| Difference | Why | Open? |
|---|---|---|
| The query is one text field (up to 4096 characters) | The SDK's multiline editor with the engine's completion is not embedded in the form yet | Yes, F-SDK-3030 |
| No assistant beside the board | Needs the assistant port with the board as context | Yes, F-SDK-3031 |
| No adding or editing a data source | The form is generated from the engine's kinds and every secret goes to the vault | Yes, F-SDK-3032 |
| A failed source has a banner that leads to the sources, but the repair plan is not applied | Applying a plan changes an address: it must ask and say what changes | Yes, F-SDK-3033 |
| The tooltip is on the enlarged panel only | The cards sit in a scroll area | Yes, F-SDK-3034 |
| Sharing is only for an administrator and only for boards that use nothing but the local cluster | The engine's own rule (`Env::set_shares`), unchanged | Decided |
| The window being dragged is drawn as a translucent rectangle of the accent | A Look colour with a low alpha | Accepted |

## Tests (what was run, on Macs)

* `iyakki-app-dash`: 53 lib tests (18 older, 8 of them re-checked after the buttons moved, plus the editor, the pages, the tools and the pictures: every control named inside the pane at three sizes and text 1x and 3x on thirteen pages, goldens at three sizes and Material light and dark).
* `iyakki-ui-sdk`: the `dash` module (5 more tests), the `chart` module (8 more).
* `iyakki-apps` `dash_sdk`: 15 tests with the engine's fake connectors (no network).
* **Not run:** on a screen, against a real data source or the vault, with a person's eye on the pictures, and the shared board of another account (only the refusals are tested).
