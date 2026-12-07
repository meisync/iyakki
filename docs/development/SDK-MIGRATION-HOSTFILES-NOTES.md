# HOST FILES on the UI SDK: migration notes (2026-11-28)

Owner decision 2026-11-26: every app moves onto the UI SDK. HOST FILES (the dialog `iyakki-tile-hostfiles`, ~1,050 lines with its nine tests) was moved by the method of [SDK-MIGRATION-TEMPLATE.md](SDK-MIGRATION-TEMPLATE.md). Row: F-SDK-920 (finishing: F-SDK-921).

## What the old dialog did

A wizard of list screens (`Picker`) and one name form, opened over DATA, the chat and Settings: first-use consent; a menu (Import, Share, one row per shared folder); the host browser in three modes (import with ticked files, share, save); link-or-copy for a folder; keep both or replace; a copy with progress; options of a share (read-write, browse, convert to a copy, stop sharing); save with a plain name that never replaces; the drop overlay.

## What was built

| Piece | Where |
|---|---|
| The port `HostFilesPort`, the plain data (`Mount`, `Listing`, `Stats`, `PlanInfo`, `CopyState`), the rules for a save name and the made-up computer `MemHostFiles` (additive: a new module `hostfiles.rs` and one line in `lib.rs`, a page in `gen-widget-docs.py`) | `crates/iyakki-ui-sdk/src/hostfiles.rs` |
| The app `HostFilesApp: UiApp` | `crates/iyakki-app-hostfiles/src/lib.rs` |
| The shell's port over `iyakki_shared::hostfiles` and the person's data folder (`CoreHostFilesPort`) and the tile `HostFilesTile` | `crates/iyakki-apps/src/apps/hostfiles_sdk.rs`, `sdk_apps.rs` |

The port writes the audit lines (as in FIREWALL). Lists are `ListView`s (search field off), the questions (consent, link or copy, files exist, notices) are Material `Dialog`s, the save name is a `ModalForm`, the copy shows `cards::progress_bar`.

## Differences from the dialog

| Difference | Why | Open? |
|---|---|---|
| Rows are plain words ("Documents", "Shortcut", `[x] a.csv`), not the glyphs of the dialog (star, tick, box) | no glyph set promised by the SDK fonts | Cosmetic |
| The accent is the shell's main accent, not the dialog's pale yellow | the hard-coded-colours ratchet allows no colour in an app | Cosmetic |
| Questions are dialogs with buttons (Link read-only, Copy into IYAKKI, Keep both, Replace) not list rows | Material Dialog rule | Improvement |
| Back button and Close button on every list screen, touch-sized | SDK rule | Improvement |
| Scrolling by wheel, trackpad, finger and keys (the dialog had keys only) | `ListView`, shared scroll harness | Improvement |
| The drop overlay | done 2026-11-29: the SDK widget `drop_overlay`, told by the shell through `App::drag_hover` and `UiApp::drop_hover` (the shell draws none for this app); the drop itself still goes to the older dialog | Open: F-SDK-2701 |
| No app id in the policy | done 2026-11-29 (F-SDK-921): `App::HostFiles` | No |
| Chat tools for browse, import and save | done 2026-11-29 (F-SDK-921): asking tools that never replace a file; the core words the card | No |

## Tests

The nine tests of the old dialog are ported one by one onto `Host` and `MemHostFiles` (`iyakki-app-hostfiles::tests`), the real port is tested over a real folder (`iyakki-apps::apps::hostfiles_sdk::tests`, the old test world: dot folder, link out, eight songs), plus names/bounds/touch targets at three sizes and text 1x/3x, golden display lists at three sizes for six screens, three skins (classic, futuristic, Material), the source rules, and one scroll test over a long folder list. Run on a Mac (macOS) only.
