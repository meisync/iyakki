# DOCTOR on the UI SDK: migration notes (2026-11-28)

Owner decision 2026-11-26: every app moves onto the UI SDK. DOCTOR is the first app of lane 1 of 2026-11-28 (the others of the lane, SYSTEM, CHECKUP, DEVTOOLS, MESH, RAG, INBOX, LAB and STORE, are planned rows F-SDK-910 to F-SDK-917 and were not started). Method: [SDK-MIGRATION-TEMPLATE.md](SDK-MIGRATION-TEMPLATE.md).

## What was built

| Piece | Where |
|---|---|
| The port `DoctorPort` and `MemDoctor` over the tile API's plain data | `crates/iyakki-ui-sdk/src/doctor.rs` (additive; one `pub mod` line in `lib.rs`, one page entry in `dist/sdk/gen-widget-docs.py`) |
| The app `DoctorApp: UiApp` | `crates/iyakki-app-doctor` |
| The shell's port over the usual screen's readers (`Bridge`, `CxPort`, the slow reads on a thread) and the tile | `crates/iyakki-apps/src/apps/doctor_sdk.rs`, `sdk_apps.rs` (`DoctorTile`, `tile_for`) |
| The person's choice: `doctor` is the tenth id of `iyakki_shared::sdkapps` (`display_sdk_apps_set`) | `crates/iyakki-shared/src/sdkapps.rs` |
| Browser preview `iyakki-ui-preview --app doctor` | `crates/iyakki-ui-preview` |

## What differs from the older tile

* The Manual tests tab is not on the SDK: the button and key `m` say where it is (the usual screen). Row F-SDK-905.
* The share dialog is a Material `Dialog` with a scrolling list of the bundle lines. A dialog holds four buttons, so the sticks are reached through an "Another place" chooser (keys 1 to 5 still pick a place). The long privacy sentence of the older preview is in the help, the dialog says "Exactly what will be saved. Nothing is sent anywhere."
* Each card writes its severity word (problem, warning, note) beside the coloured dot.
* The tile accent is the Look's error colour, not a literal.
* A control that is mostly scrolled out of the window is not a hit region (it is reached by scrolling or the keys).

## The port

The older port lends a job to a thread; the SDK port is `slow_start` and `slow_answer`, asked on every tick. The shell's port runs the thread itself. A machine where no thread can be made answers with the cheap findings as the whole answer.

## What was run (Mac, 2026-11-28)

`iyakki-app-doctor` 27 lib tests, 2 parity tests, 1 touch test; SDK doctor module 3; `iyakki-apps` doctor_sdk, sdk_apps, chat_themes 31; `iyakki-shared` sdkapps; the preview builds. Core ratchets (feature_matrix, hardcoded_colours, dependency_ratchet, boundary, kernel_single_reader, ui_agent_uses, layer_split) on the AMD host outside the gate window.

Not run: a screen or device, a browser, a picture comparison with the older tile, the WASM tile.
