# Cameras on the UI SDK: migration notes (2026-11-28)

Owner decision 2026-11-26: every app moves onto the UI SDK. CAMERAS is migrated as a slice: the live part. Method: [SDK-MIGRATION-TEMPLATE.md](SDK-MIGRATION-TEMPLATE.md).

## What was built

| Piece | Where |
|---|---|
| The app `CamerasApp: UiApp` (frame, key help, leave rule, host clock) around the SDK's `CameraView` | `crates/iyakki-app-cameras/src/lib.rs` |
| The pick list of `CameraView` scrolls (wheel, trackpad, Up and Down), additive change | `crates/iyakki-ui-sdk/src/cameraview.rs` (F-SDK-942) |
| The shell tile `CamerasTile` over the existing `CoreCameraPort` and the person's choice (`cameras` is the tenth id of `iyakki_shared::sdkapps`) | `crates/iyakki-apps/src/apps/sdk_apps.rs` |

The older tile (`crates/iyakki-tile-cameras`, `apps/cameras.rs`) stays in the tree and stays the default.

## Differences from the older tile

| Difference | Why | Open? |
|---|---|---|
| Up to four cameras in a view (the older tile showed 1, 2, 4 or 6), and every view starts with the core's question (Allow or Deny) | The SDK's `CameraView` and the core's camera facet fix both (F-SDK-163) | Closed (a rule of the core) |
| No add, edit, remove, access list, certificate card, camera sound, recordings page or motion page | The `CameraPort` has no calls for them | Open (F-SDK-945); the chat tools of the older tile still do all of it |
| The red "this computer's own USB camera is on" band is the view's live sign | The port does not say which camera is local | Open (part of F-SDK-945) |
| The list of cameras has no grid thumbnails; thumbnails appear when a view is open | Same | Cosmetic |
| No browser preview and no WASM tile | Template steps 7b and 7c | Open (F-SDK-949) |
| No parity test against the older tile | The two have different ports and different consent rules, so the same keys cannot make the same calls | Closed |

## Scroll

The only region that scrolls is the pick list; the live grid and the enlarged picture fill the pane. One scroll test (`the_list_of_cameras_scrolls_by_wheel_trackpad_and_keys`) drives it through the shared harness.

## Not migrated in this pass: K8S, GIT, DASH

Their sizes (about 4000, 4300 and 5600 lines of tile code on model crates) need a port each, new widgets (log and YAML viewers, a diff viewer, charts) and a shell port; rows F-SDK-946, 947 and 948 are planned, nothing was written.
