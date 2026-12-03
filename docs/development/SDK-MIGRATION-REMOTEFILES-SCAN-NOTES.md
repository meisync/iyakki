# REMOTE FILES and NET SCAN on the UI SDK: migration notes (2026-11-28)

Owner decision 2026-11-26: every app moves onto the UI SDK. Method: [SDK-MIGRATION-TEMPLATE.md](SDK-MIGRATION-TEMPLATE.md). Rows: F-SDK-922 (remote files), F-SDK-923 (scan), F-SDK-927 (the tool bar with More).

| Piece | Remote files | Net scan |
|---|---|---|
| Port, plain data, made-up fake (additive modules in the SDK) | `iyakki_ui_sdk::remotefiles` (`RemoteFilesPort`, `MemRemote`) | `iyakki_ui_sdk::scan` (`ScanPort`, `MemScan`) |
| App crate | `crates/iyakki-app-remotefiles` | `crates/iyakki-app-scan` |
| Shell port | `apps/remotefiles_sdk.rs` (`CoreRemoteFilesPort`, over the person's manager) | `apps/scan_sdk.rs` (`CoreScanPort`, over the old adapter's bridge) |
| Tile and switch | `sdk_apps::RemoteFilesTile`, policy id `remote`, `display_sdk_apps_set` app `remote` | `sdk_apps::NetScanTile`, policy id `scan`, app `scan` |

Shared and new: `iyakki_ui_sdk::toolbar` (`button_flow_more`: a tool bar that keeps to a share of the pane and puts the rest behind a More dialog). Files outside the two apps that were edited: `iyakki-shared/src/sdkapps.rs` (two ids) and the strings that name the ids (`sdk_apps.rs` tests, `chat_themes.rs`), `iyakki-ui-sdk/src/lib.rs` (three module lines), `FEATURES.md`, the ceiling files, `crate-layers.txt`, root and apps `Cargo.toml`, `gen-widget-docs.py` and the generated reference pages (`formrows.md` was stale already).

## Differences from the old tiles

| Difference | Why | Open? |
|---|---|---|
| Remote files: a tap on a file chooses it (Download or `d` saves it); Enter on a file still downloads | the list gives a tap and Enter the same event, so the app tells them apart by the key | Cosmetic |
| Remote files: the upload file is chosen with the SDK file chooser over the person's files (relative paths) or typed, not the old file picker | the old picker is a toolkit widget | Improvement |
| Remote files: sorting by chips (or three rows of More on a narrow pane); the order marker is the word (up, down) not an arrow | no glyph set promised | Cosmetic |
| Remote files: the connection form has eight fields; "Sign in with" is chosen by picking a vault key | a Material form holds eight fields at most | Cosmetic |
| Remote files: questions are Material dialogs with buttons; y, n and f still answer them | Material Dialog rule | Improvement |
| Remote files: the drop of a file on the window is not ported | needs the window's drop route (F-SDK-2701) | Open: F-SDK-2471 |
| Scan: a machine opens its own screen with its services (Enter or a tap); the old tile showed machines and services side by side with Left and Right | one list on a pane (phone first) | Improvement |
| Scan: "Add to models" and "Copy address" are buttons on the machine's screen; `a` and `c` act on the first service from the list | same | Cosmetic |
| Scan: the tooltip that showed the whole of a cut row is not ported; the address always stays at the front of the row | no hover tip widget in the SDK | Cosmetic |
| Both: a pane too small for the whole tool bar shows the first buttons and More | no scroll container for a tool bar | Improvement |
| Both: the Settings -> Appearance page row | exists (`remote` and `scan` are in `iyakki_shared::sdkapps::IDS`); the chat tool `display_sdk_apps_set` switches them too | No |
| Both: chat tools of their own | done 2026-11-29 (F-SDK-922, F-SDK-923): `remotefiles_*` and `scan_*` (`tool_specs`, `run_tool`), free reads and asking changes | No |

## Tests

Remote files: the twelve tests of the old tile ported one by one (`iyakki-app-remotefiles::tests`), and more for the upload chooser, the download folder, taps, the unavailable manager, edit, the heartbeat; touch, names, bounds and 44-high targets at three sizes and text 1x and 3x, source rules, golden frames at three sizes and three skins, one scroll test over an 80-entry folder. Scan: the tile's tests ported (`iyakki-app-scan::tests`), same rules, one scroll test over 60 machines. In the shell crate: the real chain (loopback SSH server for remote files; a local fake Ollama and the real scanner for scan). Run on a Mac with `mcargo`; not on a screen or another machine.
