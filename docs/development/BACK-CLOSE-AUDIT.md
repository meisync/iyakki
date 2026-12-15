# Back and Close audit (F-SHELL-67)

**For:** anyone changing a tile, Settings or the shell's top bar.
**You will get:** where Back is drawn, what it and Esc do on every tile, and where leaving loses unsaved work. Audited from the code on 2026-11-25 (branch f-shell-67); the Esc column of the first table was run (`shell_back_tests`), the rest is read from source.

Caveat: only IDE, the shared-app wrapper, EDIT, CHAT and DASH implement `leave_guard`. For every other tile, "not asked" means no guard exists and the tile has a form or job by its design; whether a draft is really lost on each was not tried on a screen (row F-SHELL-68 starts by checking each one).

## The one rule now in force

* The top bar of every tile (`Screen::App`, drawn in `crates/iyakki-shell/src/shell.rs`) draws `← Back` at `back_rect` (top right, 94 x 30 logical units at x = width - 114). It is now a real button named `Back` (`Event::Tab(BACK_TAB)`): `dev state`, the screen reader and `dev input click Back` see it. Before this change it was plain text with a coordinate check, so a crawl through `dev state` found no `Back` button on 41 of 42 tiles (the crawl's "Radio draws Back as plain text" is this).
* Back leaves the tile (to the tile kept aside, else Home) after asking the tile's `leave_guard`; Home (icon and F11) asks the same question. A tile with unsaved work or a running job opens its own Close question and stays; pressing again while it is open leaves.
* Esc: leaves the tile on 37 of the 42 tiles' first screen; five keep Esc for something inside them (table). Inside a tile Esc steps out of the innermost thing (a dialog, a field, a sub-page) first.
* Not covered (panes workspace): with several panes (`panes.ws`) the single-screen Back is not drawn; each pane has its own bar (row F-SHELL-70).

## Tiles (42 on the tile table)

| Tile | Back (top bar) | Esc on the first screen | Unsaved work or running job when leaving | Gap |
|---|---|---|---|---|
| CHAT | yes | leaves | embedded editor: asked on Esc; Back/Home did not ask (fixed); a typed message draft is not asked | message draft kept? (F-SHELL-68) |
| RAG | yes | leaves | none held | in-page Back (T 63) steps up inside the tile: two meanings (F-SHELL-69) |
| MCP | yes | leaves | server form: Esc is the in-page `Back` | in-page Back = Esc, not the header Back (F-SHELL-69) |
| CLI | yes | leaves | running terminal session closes without a question | F-SHELL-68 |
| EDIT | yes | leaves | dirty buffer: Esc asked, Back and Home did not (fixed: `leave_guard`) | Close card has Discard and Cancel only, no Save (F-SHELL-68) |
| RUNS | yes | leaves | none | none |
| USERS | yes | leaves | add-user form not asked | F-SHELL-68 |
| SETTINGS | yes | leaves (narrow window: first back to the list) | pages with drafts (Firewall draft, Memory draft, forms) leave without a question | header Back leaves Settings, in-page `Back` / `< All settings` goes up one level: two meanings (F-SHELL-69); drafts F-SHELL-68 |
| BROWSER | yes | leaves | downloads/forms in a page not asked | F-SHELL-68 |
| RADIO | yes | leaves | none (playback continues in the background by design) | none |
| SKILLS | yes | leaves | skill form not asked | F-SHELL-68 |
| NET SCAN | yes | leaves | running scan not asked | F-SHELL-68 |
| MESH | yes | leaves | none | none |
| USAGE | yes | leaves | none | none |
| SYSTEM | yes | leaves | none | none |
| CALENDAR | yes | leaves | event form not asked | F-SHELL-68 |
| MEDIA | yes | leaves | none (background play by design) | none |
| AI IDE | yes | stays (Esc closes panes, prompts, cards) | tasks still working: asked on Back; Home did not ask (fixed); the Back click did not ask either (fixed, it bypassed the guard) | Esc never leaves: use Back |
| DATA | yes | leaves | edited table not asked | F-SHELL-68 |
| TALES | yes | stays (writer) | story writer: unsaved text not asked | F-SHELL-68 |
| STORE | yes | leaves | running installs continue in the installer indicator by design | none |
| DASH | yes | leaves | unsaved dashboard: asked on Esc and board Back, Back/Home did not ask (fixed) | none |
| FLOWS | yes | leaves | flow editor edits not asked | F-SHELL-68 |
| CAMERA | yes | leaves | running recording stops on leave without a question | F-SHELL-68 |
| VOICE | yes | stays (dictation, assistant) | text with pending Apply/Discard not asked | F-SHELL-68 |
| DISKS | yes | leaves | running format/resize asks inside its own cards | none |
| K8S | yes | leaves | none | in-page Back (`T_BACK`) = up one level (F-SHELL-69) |
| LINUX WINDOW | yes | leaves | running Linux program is closed without a question | F-SHELL-68 |
| LAB | yes | stays | running job not asked | F-SHELL-68 |
| GIT | yes | leaves | in-page Back (`T_BACK`) = up one level; wizard Back = previous step | F-SHELL-69 |
| DOCTOR | yes | leaves | none | none |
| LEARN | yes | leaves | in-page Back (T_BACK) = up one level | F-SHELL-69 |
| DEV TOOLS | yes | stays (field editing) | none | none |
| REMOTE FILES | yes | leaves | running transfer not asked | F-SHELL-68 |
| CAMERAS | yes | leaves | none (leaving closes the cameras by design) | none |
| PDF | yes | leaves | none | none |
| AUTH | yes | leaves | add-code form not asked | F-SHELL-68 |
| SAMPLE | yes | leaves | none | none |
| MARKDOWN | yes | leaves | none | none |
| FIREWALL | yes | leaves | rules draft not applied: not asked | F-SHELL-68 |
| CHECK-UP | yes | leaves | running test not asked | F-SHELL-68 |

Custom tiles (store apps and WASM/remote tiles) use the same header and `leave_guard`; their in-tile Esc is up to the tile (`tile.rs`, `tile_wasm.rs`, `tile_remote.rs` return `Flow::Back` on Esc).

## Settings sub-pages with their own `Back`

`settings_share.rs` (sharing), `settings_usbc.rs`, `settings_browserheaders.rs` (key `b` and Esc), Developer mode pages and others draw an in-page `Back` that goes up one level inside Settings, while the header `Back` leaves Settings. Both are named `Back`. That is the one inconsistency left; changing it means the header Back goes up one level first on tiles with sub-pages. Split to F-SHELL-69.

## What this change fixed

1. Back is a registered button (name `Back`, same rectangle on every tile), tested on all 42 tiles at two sizes.
2. The Back click used to leave without asking `leave_guard` (so even the AI IDE's running-task question was skipped); it asks now, and so does Home.
3. EDIT, CHAT's embedded editor and DASH now ask before Back or Home drops unsaved work, with the same question their Esc already asked.

## Split rows

* F-SHELL-68: the Close card for every tile with a draft or a running job (Keep or Save, Discard, Cancel), the remaining tiles above.
* F-SHELL-69: one meaning of Back inside tiles with sub-pages (header Back steps up one level, in-page Back buttons removed or renamed).
* F-SHELL-70: Back and Close in the several-panes workspace.
