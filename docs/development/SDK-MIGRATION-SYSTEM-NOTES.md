# SYSTEM, CHECKUP and DEV TOOLS on the UI SDK: migration notes (2026-11-28, lane 1b)

Method: [SDK-MIGRATION-TEMPLATE.md](SDK-MIGRATION-TEMPLATE.md); earlier example [SDK-MIGRATION-DOCTOR-NOTES.md](SDK-MIGRATION-DOCTOR-NOTES.md). Rows F-SDK-910 to F-SDK-912 and F-SDK-980 to F-SDK-983.

## What was built

| Piece | Where |
|---|---|
| Ports and in-memory fakes `DevToolsPort`/`MemDevTools`, `CheckupPort`/`MemCheckup`, `SystemPort`/`MemSystem` | `crates/iyakki-ui-sdk/src/{devtools,checkup,system}.rs` (additive) |
| `HitClip`, a canvas that keeps hit regions inside a scroll window | `crates/iyakki-ui-sdk/src/hitclip.rs` (additive) |
| Apps `DevToolsApp`, `CheckupApp`, `SystemApp` | `crates/iyakki-app-devtools`, `iyakki-app-checkup`, `iyakki-app-system` |
| Shell ports and tiles | `crates/iyakki-apps/src/apps/{devtools,checkup,system}_sdk.rs`, `sdk_apps.rs` (`DevToolsTile`, `CheckupTile`, `SystemTile`) |
| The person's choice: `devtools`, `checkup`, `system` are ids 12 to 14 of `iyakki_shared::sdkapps` | `crates/iyakki-shared/src/sdkapps.rs` |
| Browser preview `--app devtools|checkup|system` | `crates/iyakki-ui-preview` |

SDK change beyond a new module: `iyakki-ui-sdk` now depends (optional, in the `uikit` feature) on the pure leaf crate `iyakki-devtools-engine`; the machine-access test lists it.

## What differs from the older tiles

* DEV TOOLS: the picture is saved through `save_picture(name, bytes)` (the port owns the Pictures folder); the page scrolls as a whole (list on the left, one `ScrollArea`), the QR kinds are always buttons (the older tile collapsed them on a short window), a narrow pane has a Tool button with a Material chooser dialog.
* CHECKUP: the test bars use the light card, error, ok and accent tokens, so the prompt no longer names white, red, green and blue; the recording and the picture are polled through the port instead of lent to the tile.
* SYSTEM: the port runs the older tile's state machine for the readings and hands the app one `Snapshot`; not in the app: processes grouped by service, "what is this pod busy with", the cluster log window (F-SDK-981).
* Every hit region is cut to its scroll window (`HitClip`), so the pane check holds at text 3x.

## What was run (Mac M4 Pro, 2026-11-28)

`iyakki-app-devtools` 27 lib tests, 3 parity, 1 touch; `iyakki-app-checkup` 28 lib, 1 touch; `iyakki-app-system` tests as listed in the report; the SDK modules' unit tests; `iyakki-ui-sdk` full lib run (748 at the time). Goldens at 360x740, 800x480, 1280x720 and Material light and dark.

Not run: a screen or device, a browser, a picture comparison with the older tiles, a WASM tile, parity for CHECKUP and SYSTEM, real ping and port check, a real camera or microphone.
