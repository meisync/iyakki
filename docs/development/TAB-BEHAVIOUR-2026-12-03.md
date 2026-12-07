# Tab behaviour on the SDK screens (2026-12-03)

Decision record for F-SDK-7495. The owner left the picks to the model (ALPHA-8-DECISIONS.md, 2026-12-03 night, item 3).

## The rule used

Keep what a screen does with Tab today, unless one of these holds:

* **Trap**: after Tab the keyboard has no way on or out (no Tab path, and Esc does not leave or return either).
* **Hidden**: a control has no Tab path and no key of its own, so only a pointer reaches it.
* **Surprising for a form**: Tab inserts a character, or does something other than move focus, where a form expects focus to move.

"Verified" below means the code path was read in this lane. Test names are the harness tests that exercise that Tab path today.

## The 13 screens that do not use the keyboard walk

The walk (`UiApp::wants_walk`, F-SDK-284) is host-level and is only offered while the app does not want the keyboard (`wants_keyboard`). These 13 screens do not ask for it, so for them Tab is the app's own key.

| Screen (crate) | Today (verified in code) | Harness test | Pick | Why |
|---|---|---|---|---|
| CHAT (`iyakki-app-chat`, `ChatView` in `iyakki-ui-sdk/src/chatview.rs`) | In the message field, Tab released the field (the old `Esc \| Tab` arm). With no walk, nothing gave it back by keyboard: typing did nothing until Ctrl+V or a tap. In the model chooser Tab steps the vendor chips (`chat/lib.rs` near 1806, F-SDK-5700). | `chatview_tests::tab_does_not_take_the_focus_off_the_message_field` (new, red then green). The chooser's Tab is covered by the chat lib suite (158 passed). | **Change (done here)**: Tab in the field is the app's; the field keeps the keyboard. Chooser Tab unchanged. | A trap for typing. Tab is not a form's focus move in a chat box, so ignoring it is the smallest fix. Esc still releases the field, as before. The SDK change also applies to EDIT's chat pane, which uses the same `ChatView`. |
| TERMINAL (`iyakki-app-terminal`, `TerminalView`) | Command line: Tab and Esc both released the line (the old `Esc \| Tab` arm); a tap on the field was the only way back, and the Run, Full and Clear buttons had no Tab path. Full session (the Full button): every key, Tab and Esc included, goes to the program. The Leave button is the only way out and it is a pointer button. | `terminalview_tests::tab_keeps_the_command_line_focused_so_typing_goes_on` (new, red then green). Full session keys: `terminalview_tests::a_full_terminal_asks_once_then_shows_the_cell_grid_and_sends_every_key_and_the_size`. | **Change (line mode, done here)**: Tab is the app's on the command line. **Change (Full session, follow-up F-SDK-7520)**: no keyboard exit. | Line mode was a trap for typing and hid its buttons. In a full session Tab must reach the program (a shell completes with it), so Tab stays; the exit needs a chord no program uses, which is an owner choice. |
| LINUXWIN (`iyakki-app-linuxwin`) | A window is a Linux program: every key goes to it, Tab (and Shift+Tab as back-tab) and Esc included (`lib.rs` near 266 to 283). The way out is pointer only. | `keys_become_keysym_sequences_with_modifiers_around_the_key` (key mapping only). | **Change, follow-up F-SDK-7520**: keyboard exit chord. Tab stays the program's. | Same trap as a full terminal session. Needs the chord decided by the owner. |
| SETTINGS (`iyakki-app-settings`) | `wants_keyboard` is always true (`lib.rs` 332), so the walk is never offered. Tab goes to the tree (ignored there) or, on a page, to the panel. Page buttons with no key of their own cannot be reached by Tab. | none names Tab. | **Change, follow-up F-SDK-7521**: decide when the search has the keyboard, then walk the page buttons. | The search line makes every letter a search, so the fix changes typing. That is a design choice for the owner, not a small code change. |
| CALENDAR (`iyakki-app-calendar`) | Outside a form, Tab flips the Calendar and Clock tabs (`lib.rs` near 532). Inside a form, Tab and Down move to the next field (`form.rs` 118), Shift+Tab goes back a field (`lib.rs` near 421), Ctrl+S saves. Buttons keep keys: `n` (new), `a` (alarms), Page Up and Page Down (month). | `ctrl_s_saves_a_form_and_shift_tab_goes_back_a_field`; `the_calendar_can_show_or_hide_the_alarm_schedule_and_alarms_are_set_switched_and_deleted_on_the_clock_tab`. | **Keep**. | Forms expect Tab to move fields, and the two tabs are reached by Tab. Buttons have keys of their own. |
| RAG (`iyakki-app-rag`) | On the Search page Tab toggles Ask and Search mode (`lib.rs` 501), while the query line has the keyboard. The mode button shows the key hint "Tab" (`lib.rs` 819). | `ask_mode_without_the_research_loop_shows_the_answer_and_a_failure_in_plain_words`; `the_agentic_switch_runs_the_research_loop_and_the_evidence_page_shows_the_run`. | **Keep**. | The query is a single search line, not a form, so Tab does not move a field here. The switch is labelled on the button, and nothing traps. |
| RADIO (`iyakki-app-radio`) | Browse: Tab does nothing (no branch); the filter and language boxes are reached by `L` and `G` (hint, `lib.rs` 62 and 63). Form: Tab and Down move to the next field (`form.rs` 84). Trust dialog: Tab toggles Cancel and OK (`lib.rs` near 864); Esc cancels. | `adding_a_station_goes_through_the_port_and_its_refusal_stays_in_the_form`. | **Keep**. | Forms expect Tab to move. The F-SDK-7495 note said Tab is how the filter boxes are reached; the code shows `L` and `G` do that, so no change is needed. |
| DEVTOOLS (`iyakki-app-devtools`) | Tab cycles list, input, aux (when the tool has one), then buttons (`cycle`, `lib.rs` 544 and 576). Esc steps back to the list, then leaves (`lib.rs` 577). | `the_keyboard_walks_the_buttons_and_enter_presses_the_one_it_is_on`; `typing_ctrl_enter_and_the_keys_of_the_list_work_from_the_keyboard`. | **Keep**. | Tab reaches every zone including the buttons, and Esc is a way out. |
| EDIT (`iyakki-app-edit`, `EditorView`) | In the code editor Tab indents (`editorview.rs` 287). Esc gives the focus back to the file list (`edit/lib.rs` near 471). The chat pane is the `ChatView` above. | none names Tab in the editor. | **Keep**. | A code editor expects Tab to indent. Esc is the way out. Note: the editor's own buttons are not on a Tab path (the editor keeps the keyboard while open); their keys were not re-checked in this lane. Left for a later walk decision, not listed as a row. |
| FLOWS (`iyakki-app-flows`) | Graph mode in the editor: Tab, Page Up and Page Down step the nodes (`editor.rs` 1135); Esc leaves the editor (`editor.rs` 1121) unless a connection is being drawn; `g`, `t`, `l` switch views. Run view, graph: Tab selects the next step (`lib.rs` 1059). | `every_control_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size_on_every_screen` (names the controls, not Tab). | **Keep**. | Esc is always a way out, and stepping nodes is the point of the graph. |
| LAB (`iyakki-app-lab`) | Tab moves the focus through the prompt, negative prompt (picture model only) and question boxes, then to no box (`lib.rs` 882). Esc leaves a box, then the app. Buttons keep keys: `g` go, `m` model, `o` options, `s` save, Ctrl+Enter. | none names Tab. | **Keep**. | Tab is the way into the boxes and it wraps out. The buttons have keys of their own. |
| STORE (`iyakki-app-store`) | Tab moves to the next page of the tabs and wraps (`lib.rs` 961). The global Tab handler runs before the Setup search box handler, so `setup.rs` 747 is not reached while it runs. Esc clears the Setup search. | `the_tabs_switch_the_pages_by_a_tap_and_by_tab_and_installed_lists_what_is_installed_with_how_each_stands`; `installed_and_settings_hint_and_help_name_their_keys`. | **Keep**. | Tab is the page switch the screen names in its hint ("Tab next page"), and it wraps. Nothing traps. |
| WIDGETS (`iyakki-app-widgets`) | Wide layout: Tab moves focus between the component list and the sample page (`lib.rs` 919 and 952). A sample that uses Esc for its own state owns Tab and Esc while that state is open (`page_owns_keys`, `lib.rs` 304). The anatomy dialog's Tab, Left and Right toggle its two buttons (`demos/anatomy.rs` 99). | none names Tab. | **Keep**. | Esc gives the page back to the list once the sample's own state is closed, so no permanent trap. Not audited: every sample's state path. Recorded here, not as a row. |

Count for the 13: **keep 9** (EDIT, CALENDAR, RAG, RADIO, DEVTOOLS, FLOWS, LAB, STORE, WIDGETS); **change 4**: CHAT and TERMINAL line mode (small, done with tests here), TERMINAL full session and LINUXWIN (follow-up F-SDK-7520), SETTINGS (follow-up F-SDK-7521).

## The 18 screens that already use the walk (decided in their own rows, not re-read here)

The walk is on in these, so Tab moves a focus ring over their buttons, links and tabs, and Enter or Space press it. Each decision is in its own row and test:

* F-SDK-3803 / USAGE: `the_keyboard_walk_reaches_every_button_and_tab_and_enter_presses_it`.
* F-SDK-7487 (four screens): FIREWALL, CHECK-UP, MARKDOWN, HOSTFILES.
* F-SDK-7495 earlier lanes (U3 and W4-W2): BOARD, CAMERAS, DASH, DISKS, DOCTOR, K8S, LEARN, PDF, REMOTEFILES, RUNLOG, SCAN (U3); MESH, INBOX, SYSTEM, GIT, VOICE, TALES, SAMPLE (W4-W2).

## Follow-ups (rows added)

* **F-SDK-7520**: keyboard exit from a full terminal session (TERMINAL) and from a Linux window (LINUXWIN). An owner-chosen chord that no program uses.

### The exit chord that was picked and built (F-SDK-7520, 2026-12-03, `iyakki-ui-sdk` `exitchord.rs`)

The owner left the key to the model. **Chord: hold Esc for two seconds.** A held key repeats (about half a second, then fast), and a program never needs a second and a half of Esc. It counts when at least six Esc presses come, each at most 1.2 s after the one before, over at least 1.5 s, with no other key between (any other key or a longer pause starts the count again).

* TERMINAL, the whole session (the Full button): `TerminalView::key_at(key, now_ms)` counts the presses; the chord closes the session like the Leave button. The status line says "Hold Esc for two seconds, or press Leave, to close it."
* LINUXWIN, a running window: the same count in the app's event arm; the chord does what the Stop button does. The hint line and the help name it.
* Every key still goes to the program, the Esc presses of the hold too (the screens cannot know the chord is coming): the program sees a few Esc and then the session or window ends. A program that wants Esc gets a normal press or a few quick ones and nothing happens.
* Why not Ctrl+Alt+Esc or another combination: those keys reach an app only when it asks for every key (`wants_all_keys`), which would change what Ctrl+letter means to the terminal. The held Esc needs only the clock the app already has.
* Tab itself stays the program's. The older LINUXWIN tile (`iyakki-tile-linuxwin`) is not changed (it is on the removal list).
* Not run on a real keyboard (the auto-repeat of a real keyboard and of the shell's key path is assumed from the usual 500 ms delay; the count tolerates a delay up to 1.2 s). Tests: `exitchord::tests::*`, `terminalview_tests::a_held_esc_leaves_the_whole_session_and_a_few_quick_ones_and_other_keys_do_not`, `iyakki-app-linuxwin tests::a_held_esc_stops_the_window_and_a_few_quick_ones_and_other_keys_go_to_the_program`.
* **F-SDK-7521**: SETTINGS page buttons on the keyboard walk, which needs the search focus rule decided first.

### SETTINGS: the rule that was picked and built (F-SDK-7521, 2026-12-03, `iyakki-app-settings`, tests `tests_walk.rs`)

The owner left the picks to the model; the stricter and least surprising choice was taken: typing still searches, as before.

* The search box has the keyboard when Settings opens, after a tap on the list or the box, after `/`, after Esc and after any typed letter. `wants_keyboard` is true then, so the on-screen keyboard shows on a touch screen as before.
* **Tab leaves the search box.** The host's walk (F-SDK-284) is offered from then on: the next Tab and Shift+Tab move the ring over the buttons of the screen (the left list's rows and the page's buttons, the classic page's "Open this page"), Enter or Space presses the focused one, and `wants_keyboard` is false (no on-screen keyboard).
* **Esc and `/` return to the search.** While the ring is on, the first Esc takes the ring away (the host's rule), the next Esc gives the search the keyboard, and only a third Esc leaves Settings (it still clears a search first, then goes back). `/` returns to the search without typing a slash. Any other letter typed while the walk has the keyboard goes to the search and is not lost.
* A page that has the keys (a panel opened with Enter, `page_focus`) keeps them as today: Tab goes to the panel's own keys and the walk is off there; Esc returns to the list, and Tab then leaves the search for the walk over that page's buttons. A classic page (the "Open this page" line) never holds the keys, so the walk reaches its button.
* Not done: the first Tab only leaves the search (the host moves the ring on the next one); a screen reader announces the change from the focus ring, not from a spoken "search left". Not run on a real keyboard.

## Not done

* No screen was run on a real keyboard. Every check is an in-memory harness.
* The full-session and Linux-window exits, and the SETTINGS walk, need an owner decision (rows above).
* The buttons of EDIT and the demos of WIDGETS were not audited key by key.

## The second walk key and the 13 screens (F-SDK-7495, 2026-12-05, lane sdk-decided)

Lead decision: Ctrl+Tab and F6 (Shift goes back) are the second keyboard-walk key. `UiApp::wants_walk_keys` (default no) opts a screen in; the SDK host takes the key before the app, also while a text field has the keyboard, so the app is never told it. With the ring on, Enter uses the focused control and Esc takes the ring away first; Space and Tab stay the field's. The shell gives F6 only (its key reader has no Ctrl+Tab), the tile ABI and the browser give both.

| Screen | Second key | Why |
|---|---|---|
| CHAT, EDIT, SETTINGS, CALENDAR, RAG, RADIO, DEVTOOLS, FLOWS, LAB, STORE, WIDGETS | yes | Tab keeps what it did; none of them uses F6 or Ctrl+Tab; each has a per-screen test (`the_second_walk_key_reaches_every_button_and_esc_takes_the_ring_away`) |
| TERMINAL | on the command line only | in a whole session every key is the program's (`TerminalView::in_full_session`) |
| LINUXWIN | no | every key, F6 included, is the Linux program's; the hold-Esc exit (F-SDK-7520) stays |

Not run on a real keyboard. F6 in a web page may be taken by the browser itself (address bar).
