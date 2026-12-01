# LINUX WINDOW on the UI SDK: migration notes (2026-11-28)

Owner goal (2026-11-26, reconfirmed 2026-11-28): every app moves onto `iyakki-ui-sdk`. This is the template's pass over LINUX WINDOW (`crates/iyakki-tile-linuxwin`, 1850 lines plus the shell's adapter). Method: [SDK-MIGRATION-TEMPLATE.md](SDK-MIGRATION-TEMPLATE.md).

## What was made

| Piece | Where | What |
|---|---|---|
| The port | `crates/iyakki-ui-sdk/src/linuxwin.rs` | `LinuxWinPort`: plain calls, no threads (a start and an install are begun with one call and asked for with another), a window is named by its slot. `MemLinuxWin` is the in-memory sandbox (clones share state; `paint`, `push_update`, `end`, `finish_start`, `fail_start`, `sent`, `calls`). The data types are the older tile's (`iyakki-tile-api::linuxwin`), so both share one model. |
| The app | `crates/iyakki-app-linuxwin` | `LinuxWinApp`: a page (not installed, no access, the program list, starting, ended) and the window view (a strip with the buttons, a row of buttons for the other windows, the remote picture). Up to four windows. Keys with their modifiers, the pointer, a drag, a right click and the wheel go to the program. The picture is cut into bands of at most one image each (a display-list image is at most 1 MB). |
| The shell's side | `crates/iyakki-apps/src/apps/linuxwin_sdk.rs` | `CoreLinuxWinPort` over the old adapter's own `CxPort` (policy, install job, audit) and `ShellRig` (sandbox, spawner, RFB screen, process table), with the threads. `sdk_apps::LinuxWinSdkTile` mounts it under the same title, icon and accent; the choice is `display_sdk_apps_set` with app `linuxwin`. |
| Small additive SDK changes | `app.rs`, `event.rs`, `raster.rs`, `host.rs` | `UiApp::wants_pointer` (the raw pointer over a region of the role `Image`: press, drag, lift, right button as `Pointer::id == event::SECONDARY`), `UiApp::wants_alt`, `RasterCanvas::with_pointer_surface`. Defaults change nothing for any other app. `SdkAppTile` forwards `AreaAt`, `MouseUp`, `MouseRight` and moves for an app that asks. |

## Differences from the old tile

| Difference | Why | Open? |
|---|---|---|
| The picture is drawn 1:1 in the app's units, not in screen pixels, so on a screen with scale above 1 the program is drawn larger (sharp text only at scale 1). | The SDK has no device-pixel size in `UiCx`. | Open |
| A window wider or taller than 4096 is not drawn (the picture is never asked larger than 4096 each way). | One display-list image side. | Closed |
| The list is a page of rows and buttons that scrolls as a whole (wheel, trackpad, finger, keys, bar); the old tile showed as many rows as fit. | The shared scroll area. | Closed |
| The buttons wrap in two rows on a phone and a long status line is cut with a dot; the old strip dropped the buttons that did not fit. | Every control stays reachable. | Closed |
| Right click and drag come from `wants_pointer`; the shell sends the pointer to the app only over the picture. A touch screen's drag over the picture is the shell's mouse path (a tap is a click; a long press and a two-finger gesture are not forwarded). | The shell's touch path is the gesture recogniser. | Open |
| No hover highlight on the program rows. | F-SDK-222. | Open |
| No chat tool for starting, listing, stopping and typing into a window. The old tile had none either. | Needs an agent tool and an approval card from the core. | Open (F-SDK-961) |
| No WASM tile and no browser host (`CoreLinuxWin` in `iyakki-sdk-tile`, a core arm). | The remote screen over the tile ABI is a new facet. | Open (F-SDK-962) |
| The SDK picture is sent in bands through the display list; a browser preview of a live window needs the screen over the core's socket. | Same. | Open (F-SDK-962) |

## Tests run (Mac mini 2018, Linux job, `devbuild.py`)

See the rows F-SDK-960 to F-SDK-962 for the counts. Not run: a real sandbox with a real display (the old tile's own tests run the fake RFB server; the new one is proven against `MemLinuxWin` and a fake rig only), a real screen, a touch screen, a browser.
