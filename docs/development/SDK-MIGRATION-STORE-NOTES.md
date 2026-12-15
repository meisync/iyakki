# STORE on the UI SDK: migration notes (2026-11-28, lane 9), first slice: Discover

Method: [SDK-MIGRATION-TEMPLATE.md](SDK-MIGRATION-TEMPLATE.md); structure copied from [SDK-MIGRATION-LEARN-VOICE-NOTES.md](SDK-MIGRATION-LEARN-VOICE-NOTES.md). Rows F-SDK-917 (updated), F-SDK-1080 to F-SDK-1083 and F-SDK-1085.

The old tile is about 10000 lines in five areas (Discover, Installed, Publishers, Settings, Setup). This is the first slice only: browse the catalogs, the item page, the install review and the install, remove. The rest is split into rows and still lives on the usual screen.

## What was built

| Piece | Where |
|---|---|
| Port and in-memory fake `StorePort` / `MemStore`, plain data `CatalogItem`, `ReviewCard`, `Trust`, `Standing` (no model crate: the SDK stays free of the store model's dependencies) | `crates/iyakki-ui-sdk/src/store.rs` (additive) |
| The app `StoreApp` | `crates/iyakki-app-store` |
| The shell's port `CoreStorePort` over the same `StoreEngine` the usual screen uses (the agent's `StoreApi`, the person's policy, `review_item`, `install` with `Confirm::all()`, the audit lines `store.install`, `store.approve`, `store.remove`, `store.check`) | `crates/iyakki-apps/src/apps/store_sdk.rs` |
| The tile `StoreSdkTile` and the person's choice (`store` is the 25th id of `iyakki_shared::sdkapps`) | `crates/iyakki-apps/src/apps/sdk_apps.rs`, `crates/iyakki-shared/src/sdkapps.rs` |
| Browser preview `iyakki-ui-preview --app store` | `crates/iyakki-ui-preview` |

## The rule that matters

**Nothing is installed without the review.** The port's `install(kind, name)` installs exactly the item reviewed last and refuses otherwise (`MemStore` and `CoreStorePort` both); the app shows the review page (who vouches, checks, what it asks for, warnings) and only its Install button calls `install`. A review that refuses (paid app without licence, made-up example, tampered package, expired catalog) has no install button and Enter on it installs nothing. Remove is asked first in a Material dialog.

## What differs from the older tile

* No Featured / New / All apps headings: featured items come first and carry a "Featured" or "New" tag in the card (F-SDK-1085).
* The review is a page with its own Back, not a modal; the buttons are named (`Install`, `Install anyway`, `Install and allow these`, `Update`, `Cancel`).
* Search is the list's own field (type to narrow; Esc clears it and then leaves); the one-letter commands of the older Discover (`f`, `t`, `k`, `g`, `s`, `c`) are the chips and buttons (`Price`, `Kind`, `Trust`, `Store`, `Check for news`). Categories and publishers as filters are not here (F-SDK-1082).
* One row button (`Install`) on the card at the cursor: two did not fit a phone-width card at the largest text size (the touch test said so). A tap on the card opens the page.
* The catalog and package reads run on the heartbeat thread (the usual screen uses a thread and shows a progress line): F-SDK-1085.
* No Buy button, no licence entry, no own titles, tags or groups, no chosen store remembered per person.
* Colours and sizes are the Look's; Material skins draw the same screens (goldens at 800x480 for light and dark).

## What was run

* Mac (M6, `mcargo`): `iyakki-app-store` 27 lib tests and 1 touch test; `iyakki-ui-sdk` store module (3 tests). Goldens at 360x740, 800x480, 1280x720 and Material light and dark are in `crates/iyakki-app-store/tests/golden`.
* Build PC (`rcargo`): `iyakki-apps` with `--features testing`: the shell port tests and the id-list sentences (`sdk_apps`, `chat_themes`), `iyakki-shared` `sdkapps`, the SDK docs freshness and machine-access tests, `iyakki-ui-preview` build.
* Not run: a screen or device, a real catalog or package download, a browser, a picture comparison with the older tile, parity tests, a WASM tile, the old tile's Installed, Publishers, Settings, Setup, drivers and firmware tests.

## Installed and Settings (2026-11-29, lane A): rows F-SDK-1560, 1561, 1564 (rest: 1562, 1563)

* The app has three tabs (a tap, or Tab): Discover (as before), Installed (`installed.rs`) and Settings (`settings.rs`). The Discover frames changed only by the tab strip above them (goldens regenerated).
* Installed: cards by type with the status, an item's page, Update (a card of versions, new permissions, warnings; "Update anyway" when something needs a yes), Update all (a dialog listing what it does and what it skips), go back a version (dialog, then pinned there), pin, turn off and on, remove (dialog with the removal plan; with data there are three buttons and deleting the data needs the item's name typed in a form).
* Settings: catalogs (add by address or folder in a form, switch, remove after a question), catalog switch, daily check, licence from a file, trusted publisher keys, release keys, revocation line. Non-administrators read it; the buttons are left out and the port refuses anyway.
* Port: 18 additive methods on `StorePort` (SDK `store.rs`), `MemStore` fake with the same rules (an update needs its card; deleting data needs the name; settings changes need an administrator). `CoreStorePort` calls the engine's `lifecycle`, `plan_update`/`apply_update` (the plan shown is the one applied), `rollback`, `pin`, `toggle_installed`, `plan_remove`/`remove_item`, the config calls and the update-check setting, with the same audit lines as the usual screen.
* Chat tools (agent crate `store/tools_manage.rs`, hooked from `tools.rs`): `store_settings` free; `store_pin`, `store_enable`, `store_setting_set` ask; `store_source_add`, `store_source_set`, `store_trust_key` always ask.
* Differences: no own titles, tags or groups, no Updates or Drivers chips (F-SDK-1563); no private-store key check when adding a catalog (KI-1722, F-SDK-1562); download and apply run on the drawing thread (KI-1721). An SDK form is taller than a phone pane at text 3x (KI-1300): the form screen is not in the 3x pane check.
* Run: `iyakki-app-store` 45 lib + 2 touch tests, SDK store tests, 6 shell port tests (Mac); agent store tests 431 plus the new ones, `iyakki-shared` 1246 (Mac); `feature_matrix` (AMD). Not run: real packages through update, rollback or removal, a device, a browser.

## Lane C2 (2026-11-29): own titles, tags and groups, jobs, key check, Drivers, Publishers, the rest of Settings

Rows F-SDK-917, 1081, 1082, 1085, 1560 to 1563 (Setup, F-SDK-1083, is in part: see the last section). Four tabs now: Discover, Installed, Publishers, Settings.

* New app files: `org.rs` (titles, tags, groups, rating, Buy), `jobs.rs` (jobs, the work line, the key check page), `publishers.rs`, `drivers.rs`, `chat_tools.rs`. SDK, all additive: `storex.rs` (plain types), 30 new `StorePort` methods with `MemStore` rules, `ListView` heading items with a colour mark. Model: `Org.store`.
* Shell port: `Work` holds the store work that does not touch the port's state so a job's thread can run it; `Watched` is the reader that keeps the progress line and stops at Cancel. The arrangement and the ratings are the usual screen's per-account files.
* Differences from the usual screen: no drag between groups and no in-group order; no data snapshots or platform services; Setup stays there; the progress line is per request.
* Run: `iyakki-app-store` 78 lib tests, 3 touch tests; `iyakki-ui-sdk` 808 lib tests; `iyakki-apps` `store_sdk` 12 tests (a Mac, `mcargo`). Not run: any device, a real catalog, package or signed store, a browser.


## Setup page (row F-SDK-1083, lane G, 2026-11-29)

A fifth tab, **Setup**, there only when the port has one (`StorePort::setup()` returns a `SetupPort`; `MemStore::with_setup` gives the in-memory one). Three sub-pages: Software (the system's building blocks as cards by section), Hardware (graphics, camera, Mac firmware, the firmware the machine asks for) and Services (the managed k3s node, start and stop).

* SDK, additive: `crates/iyakki-ui-sdk/src/setup.rs` (`SetupPort`, `SetupCard`, `SetupPage`, `SetupPlan`, `SetupLicence`, `SetupStep`, `SetupHardware`, `SetupServices` and the in-memory `MemSetup`). App: `crates/iyakki-app-store/src/setup.rs`. Shell: `crates/iyakki-apps/src/apps/setup_sdk.rs` (`CoreSetupPort`, which drives the usual Setup tab's engine `iyakki_tile_store::store::setup::Setup` behind `CxPort`, so the cards, the jobs beside the clock and the audit lines are the same).
* **Nothing is installed without a plan the person has read.** The usual screen's card button starts a job at once; here every install button shows the steps in order with sizes (what it needs first) and waits for Install. A firmware pack asks for the vendor's licence in a form first and starts nothing before "I accept"; a restart that finishes a firmware install is asked in a dialog. Everything that changes the machine is for administrators, in the usual screen's words.
* Chat tools: `storeapp_setup` (free: cards, hardware, services), `storeapp_setup_details`, `storeapp_setup_filter` and `storeapp_setup_remove_plan` (free), `storeapp_setup_cancel` (free), and asking tools `storeapp_setup_extra`, `storeapp_setup_press`, `storeapp_setup_plan`, `storeapp_setup_confirm`, `storeapp_setup_licence`, `storeapp_setup_k3s`, `storeapp_setup_restart`, `storeapp_setup_camera_download`, `storeapp_setup_remove` (only for the item whose review is on the screen) and `storeapp_setup_ai_all`.
* Removing software (F-SDK-3400): a Remove button on an installed card opens a review (what goes, what stays, what the data holds, what needs it); the data is kept unless chosen and deleting it asks once more; what needs the item is removed first only on the person's word. Search, the Show and Section chips and Show all AI tools (F-SDK-3401) are on the Software page.
* Also on the page: a Details page per card with Choose another cluster, the page read again every second while something installs (F-SDK-3402); extra buttons of a card (the toolkit's self-test and upgrade, moving a host Ollama into the cluster, the voice pack's Undo, the browser add-on's build, removing the extra firmware), the full web engine's package card read on a thread while its plan is open, and the hardware firmware's routes and NVIDIA option (F-SDK-3403).
* Not on the SDK page yet: a cluster switcher inside the page (F-SDK-3404), and the proof on a device and the decision to make it the default (F-SDK-3405).
* Run: `iyakki-ui-sdk` 18 setup tests, `iyakki-app-store` 32 setup tests plus 1 touch test and 36 golden frames (a Mac, `mcargo`); `iyakki-apps` `setup_sdk` 21 tests over the real services of a test folder (the build PC, `rcargo`). Not run: a screen, a device, a real install to its end.
