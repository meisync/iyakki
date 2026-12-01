# LAB on the UI SDK: migration notes (2026-11-28, lane 8)

Method: [SDK-MIGRATION-TEMPLATE.md](SDK-MIGRATION-TEMPLATE.md); earlier example [SDK-MIGRATION-LEARN-VOICE-NOTES.md](SDK-MIGRATION-LEARN-VOICE-NOTES.md). Rows F-SDK-916 and F-SDK-1060 to F-SDK-1064; known issue KI-1360. BOARD (F-SDK-966) was not started in this lane.

## What was built

| Piece | Where |
|---|---|
| Port and in-memory fake `LabPort`/`MemLab` (one job at a time: `start`, `poll`, `cancel`, `consent`, `save_picture`, `refresh_models`, `log`) | `crates/iyakki-ui-sdk/src/lab.rs` (additive: one `pub mod` line, one optional dependency on the pure `iyakki-lab-model`, one name on the `runs` page of `dist/sdk/gen-widget-docs.py`, one prefix in the machine-access test) |
| App `LabApp` (PICTURE and VISION tabs) | `crates/iyakki-app-lab` |
| Shell port and tile | `crates/iyakki-apps/src/apps/lab_sdk.rs` (`CoreLabPort`: worker thread per job over the same backends, file scope, camera, screen and audit lines as the usual screen), `sdk_apps.rs` (`LabTile`, one arm of `tile_for_in`) |
| The person's choice: `lab` is id 25 of `iyakki_shared::sdkapps` | `crates/iyakki-shared/src/sdkapps.rs` |
| Browser preview `--app lab` | `crates/iyakki-ui-preview` |

## What differs from the older tile

* Only PICTURE and VISION. Compare (two models), VIDEO, the clipboard source, the file browser (the path is typed in a Material form), the thumbnail strip, the seed Reuse / New buttons, copying the prompt or the answer and the streamed answer text are not here (rows F-SDK-1060 to F-SDK-1062); the usual screen stays the default and has them.
* A picture is drawn at most 512 on a side (the SDK's limit for one image is 1 MB; the older tile drew 1024), see KI-1360. The port keeps the original bytes and Save writes those.
* The model is chosen in a Material list dialog, the options (width, height, steps, seed) in a Material form, the consent for a provider on another computer and the use of the camera or the screen in Material dialogs. The camera and the screen are asked about every time, a provider on another computer once per session; the port refuses to send to one that was not agreed to.
* The size, steps and seed fields are in the Options form (a number field is checked 64 to 2048 for the sides); steps and seed may be left empty.
* Every colour is the Look's (the tile's violet is the Look's magenta), every size the skin's; the page and the three text boxes scroll by wheel, trackpad, a finger and keys (`ScrollRoute` sends the wheel to a box that has more lines than rows, else to the page).
* The log is the last six lines of the session's calls, written by the port (the older tile had a scrolling log box with Copy and Clear).

## What was run (Mac M4 Pro, `mcargo`, 2026-11-28)

`iyakki-app-lab`: 17 lib tests (five of the older tile's six ported by name, the rest new: styles and options, stop, camera and screen asked every time, older and newer pictures, any chat model, the picture's name for a screen reader, every control named, inside the pane and 44 high on touch at three sizes and text 1x and 3x on nine screens, source rules, no styling numbers, golden frames at three sizes and Material light and dark, the shared scroll harness) and 1 touch test. `iyakki-ui-sdk`: the two `lab` tests, the machine-access test, `docs_fresh`. `iyakki-shared`: the `sdkapps` tests. The preview crate builds.

Not run: a screen or device, a real picture or vision provider, a real camera or screen grab, a browser, a picture comparison with the older tile (the preview was not looked at), parity tests, a WASM tile, the older tile's sixth test (every tab draws at the sizes: replaced by the touch and pane test).
