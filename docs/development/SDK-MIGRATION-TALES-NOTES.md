# TALES on the UI SDK, the WRITE AND LISTEN slice: migration notes (2026-11-28, lane 10)

Method: [SDK-MIGRATION-TEMPLATE.md](SDK-MIGRATION-TEMPLATE.md); closest example [SDK-MIGRATION-LEARN-VOICE-NOTES.md](SDK-MIGRATION-LEARN-VOICE-NOTES.md). Rows F-SDK-967, F-SDK-1100 to F-SDK-1103; known issue KI-1400.

The older TALES tile is 7344 lines in 16 files (`crates/iyakki-tile-tales`): a story view with a cover, pictures and a player, a form pane, a conversation that revises a story, picture models, the built-in cartoon composer, saved sound, external coding agents, hints read from the idea. That does not fit one lane, so this is **one complete, honest slice** (about 1000 lines of app, 330 of port module, 230 of shell port): write a story from an idea, keep it, list it, open it, read it aloud, make a PDF. Everything else is the planned row F-SDK-1101.

## What was built

| Piece | Where |
|---|---|
| The port `TalesPort`, `Writing`, `reading_text` and the in-memory fake `MemTales` (a pretend model that writes a paragraph at a time, a library of two stories, a log of every call, a refusal, a server voice that needs a yes) | `crates/iyakki-ui-sdk/src/tales.rs` (additive) |
| The SDK now depends (optional, in the `uikit` feature) on the pure leaf crate `iyakki-story-model` (the story, its options and enums, the library entry; no I/O); the machine-access test lists it | `crates/iyakki-ui-sdk/Cargo.toml`, `src/tests.rs` |
| The app `TalesApp: UiApp`: Write and Library tabs, the story page, the language and delete and consent dialogs | `crates/iyakki-app-tales` |
| The shell's port `CoreTalesPort`: the person's story store, the PDF writer, the model chosen in Settings (else the chat's), one request with no tools streamed on a thread, the reading voice of `CoreVoicePort` | `crates/iyakki-apps/src/apps/tales_sdk.rs` |
| The tile `TalesTile`, `tales` as the 25th id of `iyakki_shared::sdkapps` (set by `display_sdk_apps_set`), preview `--app tales` | `sdk_apps.rs`, `sdkapps.rs`, `iyakki-ui-preview` |

The old tile stays the default.

## What differs from the older tile

* Only the slice above. No pictures, picture models, cartoon composer, chat that revises a story and its versions, saved sound, external agents, model chooser, idea hints (F-SDK-1101).
* The form is a tab, the story its own page (the older tile showed both side by side on a wide screen). Who it is for, kind, length and tone are segmented controls (`TabStrip`), the language a Material dialog list.
* A written story is **not** saved until Save story (the older tile had an autosave preference, default on). The page says so in words.
* The sentence being read is shown under the player with a progress bar, not lit inside the text. The voice is the first reading voice of Settings, Voice (no chooser here); speed is 1.0.
* PDF is of a saved story only and has no pictures; it goes to `Stories/<id>/story.pdf` as before.
* The older tile's own keys (Ctrl+S, Ctrl+P, Ctrl+G and so on) are not kept; the keys are in the hint and the help.
* A frame is drawn from the skin's tokens: colours, sizes and shapes come from the Look; the Material skins draw the same pages (goldens at Material light and dark).

## What the SDK lacks (found by Tales)

1. **Dialog lists with many rows list the rows they scrolled out of sight too.** `Dialog::choose` with the 14 languages puts all 14 rows in the accessibility list with rectangles below the pane (KI-1401). The pane test skips those rows for that one screen, with a comment.
2. Same as Voice and Learn: no modifier-key info for plain keys, no form or dialog widget for a long form (the options use segmented strips).

## What was run

* Mac (M4 Pro, `mcargo`): `iyakki-app-tales` 23 lib tests and 1 touch test, the goldens compared on a second run.
* The build PC (`rcargo`, outside the gate window): `iyakki-apps --features testing --lib` filtered to `tales`, `sdk_apps`, `chat_themes`; `iyakki-shared` `sdkapps`; `iyakki-ui-sdk` `tales`, the machine-access test and `docs_fresh`.
* The Mac mini 2018 job (`devbuild.py macmini-disk`) failed to load on this day (`kubectl get namespace` answered with the namespace's JSON and the tool stopped), so the shell tests were run on the build PC instead.

Not run: a screen or a device, the browser preview by eye, a picture comparison with the older tile, parity tests (the older tile's fake port is a different shape), a WASM tile, a real model writing a real story, a real speech engine.
