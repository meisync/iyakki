# Calendar on the UI SDK: pilot notes (2026-11-26)

Owner decision 2026-11-26: every native tile moves onto the UI SDK (`iyakki-ui-sdk`: `UiApp` with `event` and `view`, drawing through `Canvas`, ports for everything outside the app), so one app runs as a desktop app, in a browser and as a window app. Calendar is the pilot (the Usage tile was done at the same time; its template is `SDK-MIGRATION-TEMPLATE.md`). These are the findings of the Calendar pilot, written from what was built and run, not from what was planned.

## What was built

| Piece | Where |
|---|---|
| The app: `CalendarApp: UiApp` (month, a day's plan, clock and alarms, new event and alarm forms, delete question) | `crates/iyakki-app-calendar/src/lib.rs` (draw) and `form.rs` (the small form the SDK does not have) |
| The port `CalendarPort` and its in-memory fake `MemCalendar` (UTC, a clock you set, repeats, a refusal switch, an audit list); `SharedCalendar` keeps a test handle | `crates/iyakki-app-calendar/src/port.rs` |
| The shell's port over the real store, zone and audit log | `crates/iyakki-apps/src/apps/calendar_sdk.rs` (`CoreCalendarPort`, reusing the old adapter's `OwnedCalendar`) |
| The shell tile `CalendarTile` and the person's choice (`calendar` is a third id of `iyakki_shared::sdkapps`, set by the chat tool `display_sdk_apps_set`) | `crates/iyakki-apps/src/apps/sdk_apps.rs` |
| The port over a WASM tile's `call("calendar", ...)` and the wasm32 export (feature `tile`) | `src/core_port.rs`, `src/guest.rs` |
| The browser preview of the app (`iyakki-ui-preview --app calendar`) | `crates/iyakki-ui-preview/src/bin/iyakki-ui-preview.rs` |

The old tile (`crates/iyakki-tile-calendar`, `apps/calendar.rs`) stays in the tree and stays the default until the parity gaps below are closed and the owner says so. The data model (`Occurrence`, `Alarm`, `Local`, `Repeat`, the date and time parsers) is not copied: the app uses `iyakki-tile-api`'s `calendar` module (without its toolkit part), the same code the old tile uses.

## Parity: what is the same, what differs

Same: the screens (month with a day's plan, clock with alarms, the two forms, the delete question), the keys (arrows, T, N, A, D, Space, Enter, Tab, Esc), the form walk (Tab/Down/Up, Enter on the last field saves, Left/Right on a choice), the texts of the plan ("all day", "until 10:00", "repeats weekly", "reminder 10 min before", "planned by the assistant", "set by the assistant"), the audit lines (`calendar.add`, `calendar.delete`, `alarm.add`, `alarm.delete`), the store written (the same keys on the old and the new screen leave the same entry), the layout rules (the plan hides under 180 units, the buttons take their own row when they do not fit beside the tabs, the weekday names shrink to one letter).

Differs (known, listed so nobody finds them by surprise):

1. **Page Up and Page Down** (change the month) are not keys of the SDK (`UiKey` has no PageUp, PageDown, Home, End). The month buttons and Today are on screen; the keys are not.
2. **The accent is not painted as the old tile's fixed colour.** The app asks `cx.colors_with_accent(ACCENT)`; the Look may move the accent for contrast.
3. **No hover highlight** (`Canvas` has no pointer position).
4. **No radial glow** behind the clock face and **no icon** in the empty-state card (`Canvas` has no radial gradient, the SDK has no icon set): the face is a flat disc, "Nothing planned" has no calendar picture.
5. **The tab strip** is two rounded tabs drawn by the app (no tab widget); the underline is kept.
6. **The app draws its own backdrop** (a gradient of the theme) where the old tile drew on the shell's animated backdrop.
7. **Form**: the SDK has no form or text-field model, so `form.rs` is the app's own (caret, Left/Right, Delete, Backspace, paste as `Text`). Ctrl+S (save) and BackTab (previous field) do not exist as keys (`UiKey` has no modifiers); Up goes to the previous field and the form has a **Save** and a **Cancel** button instead. A form taller than the pane scrolls to the field that has the keys (the old form overflowed at 800x480).
8. **New, because a screen without a keyboard needs them**: Save and Cancel in the forms, Delete and Cancel in the question, a full-pane "Dialog backdrop" so a tap beside a dialog does not reach the month under it. The old tile had none of these (Enter, Esc, y). Delete of an entry still has no button on the plan itself (D only), as before.
9. **The day cells are named** "26 November" (the old name was the bare number), the switch of an alarm is named "Wake up alarm switch" (the old name was "switch").
10. **Help (F1)** is the header hint split into its parts; the old tile had its own seven-line help.
11. The old tile's alarm list is not drawn on a narrow pane (under 200 units beside the clock); the SDK version keeps that rule, so at 360 wide the clock tab shows the clock and no alarm list. That is an old limitation, not a new one.

## What the SDK lacks (the list that matters for the other tiles)

Each line is a thing this tile needed and had to build or give up.

| Missing | What the Calendar did instead |
|---|---|
| **Keys**: PageUp, PageDown, Home, End, BackTab, Ctrl+letter, Alt+letter, function keys (`UiKey` has ten variants; the shell's mapping `SampleTile::map` drops the rest) | buttons; Up for the previous field |
| **A form / text-field model** (caret, selection, choice field, error line, walk by Tab and Enter) and a widget to draw it | `form.rs` and `draw_form` (about 250 lines every form tile will write again) |
| **A modal / dialog widget** (scrim, panel, buttons, Esc and Enter rules) | `modal()` and `draw_confirm` |
| **Tab strip, switch (toggle), chip, status line, empty state** widgets | drawn by hand with `surface`, `rrect`, `text` |
| **Role for a switch or a toggle** (`Role` has Button, Link, ListItem, Tab, Field, Text, Image): the screen reader says "button", with `Hit::CHECKED` as the only sign | Role::Button with the CHECKED state |
| **Circle, ring, radial gradient** primitives (`rrect` with half the size, `outline` and `path` do) | `circle()` and `ring()` helpers |
| **Pointer position / hover** | none |
| **Icons** (`Icon::Calendar` and the rest are the toolkit's, not an SDK item) | none |
| **The wall clock and the zone** in `UiCx` (`now_ms` is for pacing, never for the date) | the port: `now_unix`, `local`, `local_to_unix` |
| **A scroll container** | a form shows the fields around the focus; the plan shows what fits and "+N more" |
| **A way to name a control apart from its placeholder** (`widgets::field` uses one string for both) | `draw_form` draws the field itself |
| **A calendar facet in the core** (`iyakki-core-api` has none; the old tile reaches the store through `iyakki-tile-api::CalendarSource`, an interface of the shell, not of the core) and a **`calendar` namespace in the tile `call` table** (like `storage` and `dock`) | the shell port is written over the old adapter (`OwnedCalendar`); the tile port (`core_port.rs`) speaks a `calendar` namespace that no core answers yet. The run of the WASM tile uses a scripted core |
| **Audit in the port**: the app tells the port what the person did (`audit(action, subject)`); the core should write the line inside `add_event`, `remove_event` and so on, so no app can forget | the app calls `audit` after each change, as the old tile called `cx.audit` |
| **Public `Shared::call`** in `iyakki-sdk-tile`: an app crate cannot write its own tile port (it was private; this pilot made it `pub`) | one word changed in `ports.rs` |
| **A standard "model crate" rule**: the app-development rule 1 says an SDK app depends on `iyakki-ui-sdk` and nothing else from IYAKKI. The pilot depends on `iyakki-tile-api` (no default features) so the model is shared, not copied. `app-check`'s `manifest-dependency` will flag it | decision needed: allow model crates (as `tile_crate_deps.allow` does for tiles) or move the model into the SDK |

## What the migration of a tile looks like (for the template)

1. **Port first**: list every call the tile makes through its `TileCx` and write one port trait with the same calls minus `user`; add `now`/clock if the tile draws time. Write the in-memory fake with a refusal switch.
2. **Move the state machine unchanged** (`handle` -> `event`, `Event::Tab(n)` numbers -> `UiEvent::Action(n)` numbers, `Key::X` -> `UiKey::X`); keep the old private methods so the old tests port line by line.
3. **Re-express the drawing** with `Metrics` and the theme. Every old pixel constant becomes a named proportion (`const X: f32 = 24.0;`, used as `m.font(X)`) so the layout is the old layout and still follows the person's text size; the lint (`style_literals`) lets `const` lines through. Prefer tokens (`m.gap`, `m.size`, `m.radius`) where the old number was a gap, a text size or a radius; the proportions are the honest remainder.
4. **Tests**: port every behaviour test onto `Host` (`event`, `record`, `mouse`), add the port-refusal tests, three-size name/bounds/touch tests, the lint test, the machine-access scan, the manifest test, golden display lists at three sizes.
5. **Shell**: one `SdkAppTile<A>` alias, a `make_*` over the core's handles, a `tile_for` arm, an id in `iyakki_shared::sdkapps::IDS`; update the three strings that list the ids (`describe`, the error, the chat tool text).
6. **Parity test in `iyakki-apps`**: draw old and new over the same real store at three sizes, compare where the controls are, run the same keys on both and compare what lands in the store and the audit file.

## What was run (2026-11-26)

- Native, `Host` over `MemCalendar`: 20 unit tests of `iyakki-app-calendar`, all pass (goldens written on the first run, compared on the second).
- Shell (`iyakki-apps`, feature `testing`): `calendar_sdk` (2), `sdk_apps` (5, one updated), `chat_themes::the_sdk_version...` (1, updated) pass: 9 of 9. Same keys on the old and the new tile leave the same entry in the real store; at 360x740, 800x480 and 1280x720 every old control has a new one near it (48/48, 2/2, 53/53, 7/7, 53/53, 7/7 for calendar and clock).
- Browser: `iyakki-ui-preview --app calendar` served in real headless Chrome (screenshot read), the form opened and the tab changed by posting input lines.
- WASM tile: built for wasm32 and run through the tile host: it only runs with budgets far above the defaults (default: "used too much computing time for one step"; generous: 3.5 s for init, one event and one frame, 461 drawing operations, 1759 calls to the core, mostly `measure_text`). The core there is scripted.
- Not run: a real screen or device, touch, the Settings page, the other hosts (Macs, AMD gate). The `feature_matrix` test fails on citations of the missing `iyakki-boot` submodule, not on these rows.
- The shared build lock `~/iyakki-work/.cargo.lock` was held by a leaked file descriptor of a `k3s` process (nothing was compiling), so the last runs were made without the lock, under the memory cap.
