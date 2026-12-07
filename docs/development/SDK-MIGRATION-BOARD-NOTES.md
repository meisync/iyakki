# BOARD on the UI SDK, first slice: migration notes (2026-11-28, lane 14)

Method: [SDK-MIGRATION-TEMPLATE.md](SDK-MIGRATION-TEMPLATE.md); closest example [SDK-MIGRATION-GIT-NOTES.md](SDK-MIGRATION-GIT-NOTES.md). Rows F-SDK-966 (the slice), F-SDK-1220 to F-SDK-1224 (the rest).

The older tile (`crates/iyakki-tile-board`, 4198 lines: the board in `lib.rs`, the dependency screens in `deps.rs`) reads and writes the features file itself and is a tab of the AI IDE. This slice: the rows by status, one row in full, a move with its comment, one step back.

| Piece | Where |
|---|---|
| Port `BoardPort` (`read`, `move_row`, `undo`), plain data `Row`, `Snapshot`, in-memory `MemBoard` (additive SDK module, in the docs page `runs`) | `crates/iyakki-ui-sdk/src/board.rs` |
| App `BoardApp: UiApp` (status strip with counts, search, list, one row that scrolls, Move to buttons, Material comment form, Undo) | `crates/iyakki-app-board` |
| Shell port `CoreBoardPort` over the board model and the first workspace's features file (atomic write with `.bak`, audit lines `board.move`, `board.undo`), tile `BoardSdkTile` | `crates/iyakki-apps/src/apps/board_sdk.rs`, `sdk_apps.rs` |
| Preview `iyakki-ui-preview --app board` | `crates/iyakki-ui-preview` |

## Differences from the old tile

* Status strip and list instead of Kanban columns; no Table, Phases, Graph, review cards, results, coverage, agents, notes (F-SDK-1222, 1223).
* No add, delete, edit, blocker dialogs, conflict dialog, autosave or file watch; each move is saved at once (F-SDK-1221, 1224).
* Not reachable by a person's choice: BOARD has no policy app id (it is an AI IDE tab). `sdkapps.rs` and the other id lists were not touched (F-SDK-1220).
* The old tile's own tests (`deps_tests.rs`, `review_tests.rs`) belong to the unbuilt screens and are not ported.
* Chat: `board_list` and `board_update` of the agent already read and move rows; undo has no tool (F-SDK-1224).

## Run

`iyakki-app-board` 22 lib + 1 touch (Mac, goldens at 3 sizes and Material light and dark, compared on a second run); SDK suite 784; `iyakki-apps` `board_sdk` 7 and `sdk_apps` 19; `feature_matrix`, `dependency_ratchet`, `layer_split`, `boundary` on the build PC; `app-check --no-tests` clean.
Not run: a screen or device, the preview by eye (no picture looked at), a WASM tile, parity with the old tile.

## The second layer (2026-11-29, lane L; rows F-SDK-1220 to F-SDK-1224)

The port gained additive calls that refuse by default, so an older port keeps working: `version`, `add`, `delete`, `edit`, `mark_reviewed`, `test_report`, `run_tests`, `agents`, `assign`, `members` and `hand_off`. The pure parts are in `iyakki-ui-sdk::boardplus` (the dependency rules of the older tile written again: ready, waiting, blocked, the layers and the critical path, a loop; sorting by a column; the phases). The app has the add, edit and delete forms (the shared form holds eight fields, so the lists have a form of their own), a conflict dialog when the file changed while a form was open, the views columns, table, phases, graph, review, agents and tests (keys c t p g v a e), the hand-offs to the AI IDE and 12 more chat tools. A phone shows one Views and one Actions button. What is not here is the new rows F-SDK-3100 to F-SDK-3103. Run on Macs: 53 app tests, 842 SDK tests, 13 shell port tests over real temporary files; the core ratchets on the build PC.
