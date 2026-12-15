# DISKS and PDF on the UI SDK: migration notes (2026-11-28)

Owner decision 2026-11-26: every app moves onto the UI SDK. Method: [SDK-MIGRATION-TEMPLATE.md](SDK-MIGRATION-TEMPLATE.md). Rows: F-SDK-924 (disks), F-SDK-925 (pdf, reader slice), F-SDK-997 (disks chat tools for mount, unmount, eject), F-SDK-998 (the rest of the PDF tile).

| Piece | Disks | PDF |
|---|---|---|
| Port, plain data, made-up fake (additive modules in the SDK) | `iyakki_ui_sdk::disks` (`DisksPort`, `MemDisks`, `Job`) | `iyakki_ui_sdk::pdf` (`PdfPort`, `MemPdf`, `PdfEvent`) |
| App crate | `crates/iyakki-app-disks` | `crates/iyakki-app-pdf` |
| Shell port | `apps/disks_sdk.rs` (`CoreDisksPort`, over the core's `DiskEngine`) | `apps/pdf_sdk.rs` (`CorePdfPort`, the older tile's reader worker) |
| Tile and switch | `sdk_apps::DisksSdkTile`, policy id `disks`, `display_sdk_apps_set` app `disks` | `sdk_apps::PdfSdkTile`, policy id `pdf`, app `pdf` |

Both ports are polled: the app starts work and takes the answers on its heartbeat, so the same app runs where there is no thread. The SDK gained one dependency for DISKS (`iyakki-disks-model`, plain data and logic with no I/O, optional under the `uikit` feature, listed in the SDK's own dependency test); the SDK's source test forbids a device path, so the made-up machine writes it in pieces.

Files outside the two apps that were edited: `iyakki-shared/src/sdkapps.rs` (two ids) and the strings that name the ids (`sdk_apps.rs` tests, `chat_themes.rs`), `iyakki-ui-sdk/src/lib.rs`, `Cargo.toml` (SDK, apps, root), `dist/scripts/crate-layers.txt`, `dist/sdk/gen-widget-docs.py` and its generated pages, `FEATURES.md` and the ceiling files, `apps/mod.rs`.

## Differences from the old tiles

| Difference | Why | Open? |
|---|---|---|
| Disks: one column (the drives, then a drive's screen) at every width; the old tile had two panes on a wide window | phone first, like the other migrated apps | Cosmetic, could be added |
| Disks: the filter reads name, size, type and serial (not partition labels) | the list's filter reads the card's own words | Cosmetic |
| Disks: the eject button of each row is the Eject button of the tool bar | one tool bar | Cosmetic |
| Disks: the typed name and the plan are one Material form (the plan scrolls in its note); the cancel window is a Material dialog with Cancel | Material Dialog rule | Improvement |
| Disks: the system drive's Eject and Unmount are refused by the app before the engine is asked (the engine refuses too) | clearer words | None |
| Pdf: only the reader is moved (see F-SDK-925); the old tile stays the default | selection, highlights, forms and saving are F-SDK-998 | Yes |
| Pdf: the page picture is named in window-high parts | a region must stay inside the pane | None |
| Both: the Settings -> Appearance page has no row for them; the chat tool `display_sdk_apps_set` switches them | the page's key map is shared | Yes |

## Tests

Disks: the app crate (34 tests, one touch test, 24 golden frames) over `MemDisks`, and four tests in the shell over the real engine on the made-up machine. Pdf: the app crate (22 tests, one touch test, 18 golden frames) over `MemPdf`, and two tests in the shell with the real reader. Run on a Mac with `mcargo`; the feature matrix and the ratchets with `rcargo`. Not run: a real drive, a real protected or scanned PDF, a screen.
