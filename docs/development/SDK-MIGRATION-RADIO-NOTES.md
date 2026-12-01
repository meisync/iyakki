# Radio on the UI SDK: migration notes (2026-11-27)

Owner decision 2026-11-26: every app moves onto the UI SDK. RADIO is the third app after the pilots USAGE and CALENDAR, and the first one that uses the new `ListView` (F-SDK-228). Method: [SDK-MIGRATION-TEMPLATE.md](SDK-MIGRATION-TEMPLATE.md) step by step. These are the findings, written from what was built and run.

## What was built

| Piece | Where |
|---|---|
| The app `RadioApp: UiApp`: language list or tabs, player card (dial, what is on, transport, volume, level display), tuner scale, status and notices, buttons for the chosen station, the station list (a `ListView`), the add and find forms, the remove, speaker and certificate questions | `crates/iyakki-app-radio/src/lib.rs`, `form.rs` |
| The port `RadioPort` and its in-memory fake `MemRadio` (a player that plays at once, a log of every call, holder of the speaker, stop result, search answer, add refusal, certificate problem, add-on switch); the model types are the older tile's (`iyakki-tile-api` radio module, re-exported) | `crates/iyakki-ui-sdk/src/radio.rs` |
| The shell's port over the real player, the person's station files, the directory search, the speaker registry and the audit log | `crates/iyakki-apps/src/apps/radio_sdk.rs` (`CoreRadioPort`, over the old adapter's own `CxPort`) |
| The shell tile `RadioTile` and the person's choice (`radio` is the fourth id of `iyakki_shared::sdkapps`, set by the chat tool `display_sdk_apps_set`) | `crates/iyakki-apps/src/apps/sdk_apps.rs` |
| The browser preview `iyakki-ui-preview --app radio` | `crates/iyakki-ui-preview/src/bin/iyakki-ui-preview.rs` |
| A new trait method `UiApp::take_request` (the app asks the shell to open another app on one thing; Radio uses it for the Store's Setup page on the audio add-on) | `crates/iyakki-ui-sdk/src/app.rs` |

The old tile (`crates/iyakki-tile-radio`, `apps/radio.rs`, `radio_port.rs`) stays in the tree and stays the default.

## How the list is used

The station list of every tab (My stations, each language, the search results) is one `ListView` (`Select::Single`, search filter over the name and the dimmed detail). A row's id is its index in the tab's stations. The detail says `on air`, `trusted certificate`, `in My stations` and `needs audio add-on` (or the host when there is nothing to say). The language list of a wide pane is a second `ListView` (no search field) whose chosen row is the tab. The list swallows every printable key for its filter, which the radio's one-letter keys cannot allow: the filter only gets the keys after `L` or a tap on its Search field, and Esc (clear, then give the keys back) leaves them. Enter or a tap on a row activates it, which plays the station.

## Parity with the older tile

**Same, by test (`src/tests.rs`, `tests/parity.rs`, driven with the same data and the same keys):** the ten tests of the old tile's `fake_tests.rs` are ported one by one; the older tile and the new app, each over a player of its own with the same data, make the same calls on it in the same order (play, stop, pause, resume, volume, add, keep, remove, step, audit lines) for a 25-key script, show the same tab, the same stations and say the same words after every key; the speaker question (Keep, Stop it, Esc) and the certificate question (Cancel, Esc, Trust) make the same calls and audit lines; the form adds the same station and refuses the same address; every old control has a control of the same name but the ones listed below; the hint is the old hint with the filter key added; the same accent.

**Same, against the real services (`apps/radio_sdk.rs`, the old shell tests ported onto the SDK tile):** the port over the real player, station files and search; a station added, played in the background through the shared player, stopped, with volume by key and by bar; the speaker question with the process's own registry (Keep, Cancel, Stop it, mixer on); media keys on the app; the chat tools and the app use one player and one station list; the directory search with no internet (results as the last entry, played, kept, audited); a certificate trusted only after the person confirms, forgotten, and one that cannot be trusted. Not ported: the AAC add-on test with the real decoder factory (the app side is tested with the fake port: the button, the one request, the retry) and the old picture test.

**Differences (closed = decided and tested; open = a gap with a row):**

| Difference | Why | Open? |
|---|---|---|
| A tap on a station row plays it (the old tile chose the row and Enter played it). | The owner's spec for the list: activation plays. Enter and the arrow keys are as before. | Closed |
| New: a search filter over the list (`L`, or a tap on the Search field), beside the `Search (/)` button. Updated 2026-11-28 (F-SDK-812): the stations are cards again (number or level display, bold name, full address, detail, `Keep (a)` / `Remove (d)` / `Forget trust (f)` on the chosen card) through `ListStyle::Cards`, the languages are a panel with a LANGUAGES heading, counts and `+ Add station (n)` (`ListStyle::Nav`). | The list widget, now with two more styles. | Closed |
| The buttons keep the old names with their keys: `Search (/)`, `+ Add station (n)`, `Keep (a)`, `Remove (d)`, `Forget trust (f)`; `Review certificate…` and the remove question's `Yes, remove` are as before. The volume bars are named `Volume N%` (the old: `volume`). | A control's name is its meaning; the SDK names are checked to be unique. | Closed |
| The player card glows in the accent pair (`effects::glow_card`) and the page paints no background, so the wallpaper shows (2026-11-28). A simpler dial halo and no radial gradient remain. | `Canvas` has no radial gradient. | Cosmetic, open |
| A narrow pane has pill tabs with named `‹` `›` buttons that step the language (old: plain text arrows); the form and the dialogs have buttons (Add or Find, Cancel; Stop it, Keep it, Cancel; Cancel, Trust this certificate) so a touch screen needs no key. A short pane (under 600 units) drops the level display and the tuner scale to keep the list. | Touch and size classes. | Closed |
| The forms have no Ctrl+S (`UiKey` has no modifiers): Enter on the last field or the button saves. | SDK keys (calendar notes). | Open (F-SDK-227 names the keys) |
| **The shell's media keys do not reach the app**: `RadioApp::media_key(MediaKey)` exists and is tested (play or pause, next, previous, stop, ignored while a question is open), but `UiApp` has no media key and `SdkAppTile` cannot call it, so the shell's global handler answers (pause, resume, stop; next and previous through its own list), not the open list. | The SDK has no media key in the app contract. | Open (F-SDK-233) |
| The wheel over the language list scrolls the stations (the old tile scrolled the list under the pointer). | No pointer position in an SDK app (F-SDK-222). | Open until hover |
| No hover highlight on rows and buttons. | F-SDK-222. | Open until hover |
| The "Install audio add-on" button asks the shell through the new `UiApp::take_request` (the Store's Setup page on the media tools), the same request the old tile made. The app still names the `quickinstall` route. | The core rule says an app names no route; there is no port call for "open the installer" yet. | Open (F-SDK-233) |
| The choice between the two screens is a chat tool only (`display_sdk_apps_set`, app `radio`); Settings -> Appearance has rows for EDIT and CLI only (as for CALENDAR). | Not in this migration. | Open (F-SDK-233) |
| No WASM tile and no `radio` namespace in the browser tile host. | The template's step 7c; needs a `CoreRadio` in `iyakki-sdk-tile` and a core arm. | Open (F-SDK-232) |

## What the SDK lacks (found by Radio)

1. **A list that does not swallow the keys.** `ListView` types every printable key into its filter. An app with one-letter commands needs a "filter has the keys" switch inside the widget (the radio keeps the switch itself and forwards only then). Planned: a `ListView::focus` flag (F-SDK-233).
2. **A media key in `UiApp`** (above).
3. **A way to ask the host to open another app on one thing** is now `take_request`, but the id of the route (`quickinstall`) is still the app's own word.
4. **A form and a dialog widget**: the radio carries a second copy of calendar's `form.rs` and `modal()` (calendar notes already list them).
5. **Circle, glow, radial gradient, icons**: the dial is drawn with `rrect` and lines.

## Where it ran (2026-11-27, this PC, one build)

See the report that came with the commit and the Test column of F-SDK-230 and F-SDK-231: the numbers there are from the run, not from this file.
