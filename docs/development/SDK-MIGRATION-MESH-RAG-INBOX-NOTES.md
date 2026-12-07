# MESH, RAG and INBOX on the UI SDK: migration notes (2026-11-28, lane 5)

Method: [SDK-MIGRATION-TEMPLATE.md](SDK-MIGRATION-TEMPLATE.md); earlier example [SDK-MIGRATION-SYSTEM-NOTES.md](SDK-MIGRATION-SYSTEM-NOTES.md). Rows F-SDK-913 to F-SDK-915 and F-SDK-1000 to F-SDK-1004, KI-1300.

## What was built

| Piece | Where |
|---|---|
| Ports and in-memory fakes `MeshPort`/`MemMesh`, `RagPort`/`MemRag`, `InboxPort`/`MemInbox` | `crates/iyakki-ui-sdk/src/{mesh,rag,inbox}.rs` (additive: three `pub mod` lines, three names on the `runs` page of `dist/sdk/gen-widget-docs.py`) |
| Apps `MeshApp`, `RagApp`, `InboxApp` | `crates/iyakki-app-mesh`, `iyakki-app-rag`, `iyakki-app-inbox` |
| Shell ports and tiles | `crates/iyakki-apps/src/apps/{mesh,rag,inbox}_sdk.rs`, `sdk_apps.rs` (`MeshTile`, `RagTile`, `InboxTile`, three arms of `tile_for_in`) |
| The person's choice: `mesh`, `rag`, `inbox` are ids 18 to 20 of `iyakki_shared::sdkapps` | `crates/iyakki-shared/src/sdkapps.rs` |
| Browser preview `--app mesh|rag|inbox` | `crates/iyakki-ui-preview` |

SDK change beyond a new module: `iyakki-ui-sdk` now depends (optional, in the `uikit` feature) on the pure model crate `iyakki-inbox-model` (the notes, tasks, kinds, levels and states; its file store is not used); the machine-access test lists it. The cluster, document and approval shapes are the facade's plain data, which the SDK already depends on.

## The ports

* **MESH**: the app hands the port an `Ask` and takes `Loaded` answers on every beat; the shell port runs each request on a thread over the older tile's `ShellClient`, so the two screens read a cluster the same way. `save_connection` does the old tile's whole save (administrators only, address check, token into the vault, save, audit line) and says whether the address (shown in the form) or something else refused.
* **RAG**: `start_index`, `start_search`, `start_research` and `answers()`; the shell port keeps the channels the older port hands its worker threads and gives the app the finished jobs.
* **INBOX**: the port knows the signed-in person, reads due dates typed as text in the machine's time zone (`parse_due`, `show_time`) and gives the clock, so the app holds no calendar, clock or person.

## What differs from the older tiles

* MESH: a second tap on a row opens it (a touch screen has no Enter), and the page has an Open button; the connection, a new key and a changed value are Material form dialogs; the delete question is a Material dialog; the Setup page scrolls.
* RAG: the answer is copied whole with a Copy answer button (the older tile selects text with the pointer, F-SDK-1001); a tap on a passage copies it; the question box is the SDK's `MultiLine` (it grows to three lines); Documents has a Delete button for the chosen document instead of one drawn on the row; Older and Newer buttons on the Evidence page (the arrow keys still work).
* INBOX: a slice (see below). The priority of a task is a text field of the form (`low`, `normal`, `high`) because a Material form's choice field leaves the pane at text 3x on a phone (KI-1300); the task list has no group headings (the status word is on each row); a group of notes is one row and says its list opens in the usual screen.

## Not done, written down

F-SDK-1000 MESH chat tools; F-SDK-1001 selecting part of the RAG answer; F-SDK-1002 INBOX groups, calendar, trusting devices, pictures; F-SDK-1003 INBOX secret requests and browser questions; F-SDK-1004 INBOX chat tools. No WASM tile for any of the three; no parity test against the older tiles (the ported tests use the same data and the same sentences). The old tile crates stay and stay the default.

## What was run (Mac M4 Pro, 2026-11-28)

`iyakki-app-mesh` 23 lib tests and 1 touch; `iyakki-app-rag` 20 and 1; `iyakki-app-inbox` 16 and 1; the SDK modules' tests (mesh 2, rag 2, inbox 2); `iyakki-apps` `mesh_sdk`, `rag_sdk`, `inbox_sdk`, `sdk_apps` and `chat_themes` tests; `iyakki-shared` `sdkapps`; the preview crate builds. Goldens at 360x740, 800x480, 1280x720 and Material light and dark. The core ratchets (feature_matrix and the ratchets of the template) run on the AMD host outside the gate window.

Not run: a screen or device, a browser, a real Consul, a real knowledge base or model, the real inbox store beyond the shell port's one test per app, a picture comparison with the older tiles, a WASM tile.

## The browser tile host for these tiles (2026-11-29, lane J)

RAG, SYSTEM, INBOX and LEARN (and HOST FILES, REMOTE FILES and NET SCAN, F-SDK-2700 and F-SDK-2702) are WASM tiles served by the browser tile host. The chain, the same for all seven:

* the app crate has `src/core_port.rs` (the app's SDK port over the tile's one door, `call("<domain>", method, json)`; the wire is written in its header), `src/guest.rs`, the `tile` feature, `tile_caps` in `app.toml`, the committed `tile.wasm` with `tile.wasm.sha256`, `TILE_WASM` and `TILE_CAPS` in `lib.rs`, and an app constructor that reads nothing at once (`deferred`, the door opens with the first heartbeat);
* `crates/iyakki-agent/src/webservice/tile<domain>.rs` decodes the wire and runs it on the SDK port trait of the app (`RagPort`, `SystemPort`, `InboxPort`, `LearnPort`, `HostFilesPort`, `RemoteFilesPort`, `ScanPort`), so a made-up port (`MemLearn` ...) stands in for the machine in a test; `tiledomain.rs` holds the shared trait `TileDomain` (one open copy per person's tile), the readers and the test helpers (`OnThread`, `MemDomain`: a made-up SDK port is not `Send`, so it lives on a thread of its own);
* the real port of the machine is `Services*` in the same file (`ServicesLearn`, `ServicesRag`, `ServicesSystem`, `ServicesInbox`, `ServicesHostFiles`, `ServicesRemote`), made by `Extras::tile_domain` (`real.rs`); a machine without one refuses each call in words (`NoDomain`);
* the built-in tile is in `tiles::builtin()`, its capabilities are checked against `app.toml` and its module against the recorded hash by `the_sdk_edit_and_cli_tiles_are_listed_...` in `tiles_tests.rs`; `dist/scripts/wasm-guests.txt` lists the crate for `check-wasm-guests.sh`.

Build the module with `cargo --config 'build.rustflags=["--remap-path-prefix=<home>=/build"]' build --release --lib --target wasm32-unknown-unknown -p iyakki-app-<name> --features tile` (the remap keeps a builder's home folder out of the committed bytes), copy `target/wasm32-unknown-unknown/release/iyakki_app_<name>.wasm` to `tile.wasm` and record `sha256sum` in `tile.wasm.sha256`. Run the app crates one `cargo test -p` at a time: one invocation that names several crates unifies the SDK's features and a golden frame of RAG and SYSTEM then differs.

## The browser tile host, the follow-ups (2026-11-29 to 2026-11-30, lane A2)

What the earlier lanes parked is now in the chain above:

* **FLOWS** (F-SDK-3010): the `flows` domain arm (`webservice/tileflows.rs`) answers `iyakki_sdk_tile::flows::serve` over `iyakki_flows_sdkport::port::CoreFlowsPort`. The conversions that were in `iyakki-apps` (`flows_sdk.rs`, `flows_port.rs`) moved to the new crate `iyakki-flows-sdkport`, which the shell and the agent both use (the agent may not use `iyakki-apps`); the shell keeps its old module paths as thin re-exports. The built-in tile `flows` is listed in `tiles::builtin()`.
* **TALES** (F-SDK-1103) and **LAB** (F-SDK-1064): `iyakki_sdk_tile::tales` and `iyakki_sdk_tile::lab` are the tile's port and the host's `serve` of one wire (a story and its options as the model crate's serde shapes, a picture's bytes in base64), the apps have a `deferred` constructor, `src/guest.rs`, `tile_caps` and a committed `tile.wasm`; the host files are `tiletales.rs` and `tilelab.rs`. Neither domain has a real port in the agent yet (F-SDK-6001, F-SDK-6002): a machine without one refuses each call in words.
* **LEARN lessons** (F-SDK-3603): the written lessons travel as `lesson_*` calls of the `learn` domain (`iyakki_sdk_tile::lesson`); the guest carries them (`with_lessons`), the host serves them when it has a lesson port (none yet: F-SDK-6005) and refuses in words when it has not. VOICE has no WASM tile yet (F-SDK-6006).
* **SCAN** (F-SDK-2800): `ServicesScan` scans through `Os::netscan()` of the `scan` app for the person, made by the core's `OsGuard` and handed to the web service as `real::OsFor` (`assemble_with_os`, used by the core's `svc::run`); the rules that add a found model server moved to `iyakki-scan-models`, shared with the shell.
* **SYSTEM** (F-SDK-2801): the disks, the dev cluster's health, log and "what is this pod busy with", the compressed-memory, graphics and sound lines, the name and what the machine is, Mine and the hardware report are read by `ServicesSystem`.
* **INBOX** (F-SDK-2802): the assistant's browser questions are the machine's consent book; the conversions between the agent's request and the app's mirror are `iyakki_flows_sdkport::consent`, shared with the shell's dialog.
* **RAG** (F-SDK-2803, F-SDK-2807): the documents folder is the `rag.docs` line of the machine's AI configuration (`/etc/iyakki/ai.conf`), else `<data dir>/docs`; a job is started with `index_start`, `search_start` or `research_start` and asked for with `answers` on the heartbeat, so a research run of minutes never holds the tile. The plans, scans and lessons of the other tiles already poll and never blocked.

Run: the new wire modules, the app crates and the two shared crates on the Macs (the wasm32 sandbox tests on the one with the target); the agent's `webservice::` tests, the core ratchets and the build of the core on the build host.
