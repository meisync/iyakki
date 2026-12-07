# FIREWALL on the UI SDK: migration notes (2026-11-27)

Owner decision 2026-11-26: every app moves onto the UI SDK. FIREWALL (350 lines, the third of the pilots after USAGE and CALENDAR) was moved by the method of [SDK-MIGRATION-TEMPLATE.md](SDK-MIGRATION-TEMPLATE.md). These are the findings, written from what was built and run.

## What the old tile did (the list the migration started from)

One screen, status page `status`, title `Firewall`, accent a rose (222, 64, 100), icon Lock, hint `s open the rules in Settings · r read again · Esc back`.

* Two buttons: **Open the rules** (action 1) and **Read again** (action 2); the second goes to its own row when they do not fit side by side.
* Keys: `s`, Enter and the first button ask the shell to open Settings on the Firewall tab (request `("settings", "tab:firewall")`, once; audit `firewall.tile.open_settings`); `r` and the second button read the facts again (audit `firewall.tile.read` with the headline `ON`, `OFF` or `NOT PROTECTED`); Esc goes back. Every other key does nothing. The tile reads once when it is made and then only on `r`: it never polls.
* The lines (`summary`): the state in one sentence (good, bad or plain tone), "Incoming: N rules allowed.", the outgoing part (default, rules, forwarding rules, port forwards) or "not filtered", the last problem, at most three warnings, "N connections blocked lately." Colours: green for good, red for bad, muted for plain. Lines are wrapped; what does not fit is cut off.
* Permissions and approvals: **none**. The tile only reads the engine; it changes nothing. The rules change on the Settings page (60-second Keep/Undo, approvals for opening everything or removing SSH), which the tile only opens. So the SDK app has no change to ask about, and it stays read-only.
* Tests (7): `the_words_follow_the_state_and_say_bad_news_plainly`, `the_outgoing_part_and_the_blocked_count_are_counted_in_words`, `problems_are_listed_and_warnings_stop_at_three`, `the_headline_is_what_the_audit_records`, `the_tile_reads_only_and_asks_for_the_settings_page_on_s`, `read_again_picks_up_a_new_state_and_asks_for_a_redraw`, `it_draws_its_two_buttons_and_the_words_at_every_standard_size`; and the shell adapter's three (`firewall_tile::tests`, over the real engine type with a fake backend). All ten are ported (see below).

## What was built

| Piece | Where |
|---|---|
| The port `FirewallPort { facts, open_rules }`, the plain facts (`FwFacts`, `FwStatus`, `FwOutgoing`), the words (`summary`, `Line`, `Tone`) and the in-memory port `MemFirewall` | `crates/iyakki-ui-sdk/src/firewall.rs` |
| The app `FirewallApp: UiApp` | `crates/iyakki-app-firewall/src/lib.rs` |
| The shell's port over the engine, the block log and the audit log (`CoreFirewallPort`, `facts_of`) | `crates/iyakki-apps/src/apps/firewall_sdk.rs` |
| The shell tile `FirewallTile` (title, icon, accent, hint of the old tile), mounted in `shell.rs` in place of the old adapter | `crates/iyakki-apps/src/apps/sdk_apps.rs` |
| The browser preview (`iyakki-ui-preview --app firewall`) | `crates/iyakki-ui-preview/src/bin/iyakki-ui-preview.rs` |

The model types are the SDK's own (`iyakki_ui_sdk::firewall`), not `iyakki-tile-api`'s: the old tile never had its model in the facade (it defined `FwFacts` itself), so the migration put them where the port is. The old tile keeps its copy until it is deleted; `tests/parity.rs` converts between the two and compares the words line by line.

Two choices that differ from USAGE: the **port writes the audit lines itself** (inside `facts` and `open_rules`, as the Calendar notes recommended), so no app can forget one; and the **request to open Settings with a tab** goes through the tile's request slot (`take_jump`, the app id and the detail separated by a tab), because the dock port's `open` carries no detail. `SdkAppTile` got an optional second maker that hands the slot to the port (`make_asked`); the plain maker stays for every other tile.

## Why no ListView

The task said to use `ListView` where the tile lists rules. This tile lists **none**: it shows counts ("Incoming: 2 rules allowed") and three to seven sentences. A `ListView` is one-line rows with a search field that takes every printable key, which would swallow `s` and `r`, and it does not wrap a sentence. The sentences are drawn by the app as wrapped, scrollable text. The rules themselves are listed on the Settings -> Firewall page (not part of this migration); when that page moves onto the SDK, its rule list is the place for a `ListView`.

## Parity with the old tile

**Same (by test, `tests/parity.rs` and `src/tests.rs`):** the words and their tones for nine kinds of facts (every status, outgoing on and off, blocked counts of 1 and 3, a problem, five warnings cut to three); the audit lines for the same key script (`s r x enter r 9 s`) and the number of times the settings page is asked for; the names of the two buttons and the actions they carry (1 and 2); the hint, the title, the accent; Esc goes back; no polling.

**Differences:**

| Difference | Why | Open? |
|---|---|---|
| The buttons are filled buttons of the skin (the first in the accent), at least 44 high on touch; the old ones were text-coloured pills | `widgets::button` | Cosmetic |
| The lines scroll with Up, Down and the wheel when they do not fit and say so in a last row; the old tile cut them off | no scroll container (gap 2 of the template), done by hand here | Improvement |
| Each line is a named control (role Text) for a screen reader; the old lines were pixels | SDK rule | Improvement |
| A program that is not given the firewall engine says "The firewall state is not available now." in red | the port can refuse | Improvement |
| Help (F1) lists four lines; the old tile had none | `UiApp::help` | Improvement |
| `wants_redraw` has no counterpart | the SDK host draws on every event | None |
| The jump to Settings goes through `take_jump` (shell: `open_linked` and `store_launch`) instead of `take_request` (`open_linked_from_app`); for an app id the second does the same as the first, except that the shell also remembers Settings as the last opened | the dock port's route | None the person sees (not run on a screen) |
| The page background is the Look's gradient; the old tile drew on the shell's backdrop | SDK rule | Cosmetic |
| The pending countdown ("keep it within 42 seconds") is not refreshed while the screen is open; only `r` reads again | the same as the old tile | Open on both; see the row F-SDK-263 |

**Tests of the old tile: all ten ported.** The four pure ones live with the port (`iyakki-ui-sdk::firewall::tests`, same names); the three tile tests are `tests::the_app_reads_only_and_asks_for_the_settings_page_on_s`, `read_again_picks_up_a_new_state_and_records_the_read` (one change: `wants_redraw` is not asserted; the audit lines are, through the port) and `it_draws_its_two_buttons_and_the_words_at_every_standard_size`; the three shell adapter tests moved to `firewall_sdk::tests` (two unchanged, the third now checks the port and the request slot).

## Not done

* **WASM tile**: no `CoreFirewall` port in `iyakki-sdk-tile`, no `--features tile` build, no `firewall` domain in the browser tile host (row F-SDK-262). The app runs in the shell and in the browser preview.
* **Chat tool**: the screen has no switch, so there is nothing to change; a read tool for the headline (`firewall_status`) does not exist yet, only the outgoing, counters and VPN-local tools of Settings (row F-SDK-261).
* The old tile and its adapter were deleted on 2026-12-03 (owner yes, row F-SDK-7909): `crates/iyakki-tile-firewall`, `apps/firewall_tile.rs`, and the parity and picture tests that compared the two (`tests/parity.rs`, `tests/pictures.rs`). The SDK app was already the shell's FIREWALL; its `ACCENT` moved to `apps/firewall_sdk.rs`.
