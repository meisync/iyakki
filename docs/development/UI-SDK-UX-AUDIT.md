# UI SDK UX audit (WIDGETS bench, 2026-11-28)

**For:** the people who build and review the UI SDK components (`iyakki-ui-sdk`) and the apps on them.
**You will get:** what was measured on the real shell in a QEMU guest, a verdict per component and rubric line, the fix suggested, and the known issues opened (KI-1070 to KI-1077 for the components, KI-1078 to KI-1081 for the split and the old scenarios).
**Status:** audit of the images built from tree `a4983277d` (release/alpha.11, 2026-11-28; the later `4ae59e913` changed only `KNOWN-ISSUES.md`). Written by the test agent; no product code was changed. The first pass of this audit ran on `d683af8ad`, before the dialog anatomy commit; its pictures were thrown away and every picture quoted here is from `a4983277d`.

## How it was done

* The image: the DEFAULT image (the UI program `iyakki-ui` beside the core), core and program built from the tree above, laid over the base root of an earlier build as `dist/devtest/qemu-current.sh` does. One QEMU guest per size, 4 GB, 2 vCPU, KVM, display set with `-global VGA.edid=on -global VGA.xres=W -global VGA.yres=H`, so the real pane size is the one asked for (the screen says so in every `.json` next to a picture).
* The bench was switched on in the guest through Settings, Appearance, key B, opened in place of SAMPLE, and walked page by page by `dist/qemu/bench-audit.py` through `iyakki dev input` and `iyakki dev screenshot`. For every page: three looks (the sample's own switch: dark, light, high contrast) at text 1x and 3x, so six pictures per page and size; at the first look and text one picture per state of the page (empty, long text, error, ...), the Steps and Log tabs, and one picture per dialog or menu the page can open.
* Sizes: laptop 1280x800 (the guest default), small phone 360x740, large 1920x1080. The guest has a mouse, not a touch screen, so the 44 px touch rule could not be measured (see "What this audit does not prove").
* Measures: `dist/qemu/bench-audit-measure.py` reads each picture and its state: the size of every button in the sample, texts the screen says end in an ellipsis, and the contrast of the text lines against their background (WCAG ratio, from the picture, approximate: the text colour is the colour farthest from the commonest colour in a window under the line).
* Legend: P pass, W warn (works, but a person would notice), F fail (a person cannot do or read something), - not exercised in this audit
* Rubric columns: **a** dialogs (title header, content, footer with the standard buttons in one order, default focus on the safe choice, Esc and Enter, a destructive action looks different); **b** every control has a visible focus state and a name, targets large enough; **c** text never clipped without a way to read it; **d** contrast; **e** empty, loading, error and long-content states exist and read well; **f** consistent spacing, alignment, icon and button styles; **g** a keyboard-only walk is possible; **h** wording is plain English and consistent. Column a is judged only for components that open something modal.
* Screenshots are kept under `~/iyakki-work/ux-audit/` (outside the repository, 1,324 pictures that were measured, each with its `.json`), named below as `FOLDER/SIZE/LOOK-TEXT/PAGE-TAB.png`; the folders are `default-1280x800`, `default-360x740`, `default-1920x1080` (every page) and `dialogs-1280x800`, `dialogs-360x740`, `dialogs2-1280x800` (the dialog pages again after the harness fix).

## Findings in one screen

| # | Severity | Finding | KI |
|---|---|---|---|
| 1 | High | Esc does not reach an open dialog when the list has the keys (Enter was not probed): on a wide pane a dialog opened with the mouse stays open after Esc, and the list behind it reacts instead. A second Esc leaves the app. | KI-1070 |
| 2 | High | At text 3x the rows and tool bars of ListView, TreeView, Picker, Files, Chat, Editor, Terminal, Browser and Audio views are cut or overlap: the row height is a constant (21 px) and does not follow the text size. Labels become `Pau...`, `U...`, `Err...` with no way to read them. | KI-1071 |
| 3 | Medium | The danger confirm of the old `Dialog` draws Delete in the same green as Send; only the keyboard starts on Cancel. The three-region dialog does it right (red Delete, safe main button). | KI-1072 |
| 4 | Medium | At 360 px wide the controls are 11 to 17 px high (the SDK's pointer minimum is 24, touch 44); at 1280 wide the rows are 21. Touch was not measurable in the guest. | KI-1073 |
| 5 | Medium | On a phone the Cards badge row runs off the right edge at 3x and the Slider and Stepper minus and plus stay 13 px at 3x. | KI-1074 |
| 6 | Medium | Rich text links on the light look measure 3.0 to 3.2 to 1 (need 4.5 to 1); stat numbers 3.55 to 1 (large text, passes 3 to 1). | KI-1075 |
| 7 | Low | No component of the bench has a loading state except Refresh and Cards (Busy); lists, tables, pickers, the Files view and the embedded views have Empty, One, Many, Long and Error at most. | KI-1076 |
| 8 | Low | The pad of the Gestures page, hover tooltips and the context menu have no keyboard way in the sample, so the keyboard-only walk stops there. | KI-1077 |

Counts: **2 High, 4 Medium, 2 Low, 8 in all**; 8 KI entries opened. Components with at least one F: 14 of 32 (ListView x2, TreeView, Picker, Dialog, Form rows, Rich text, Cards, Files, Chat, Browser, Terminal, Editor, Audio view). The three-region dialogs, the modal form, the context menu, Table and Multi-line field have no F.

## Verdict per component

Every row below is one of the 32 component pages of the bench; the verdicts are across the three looks and both text sizes at the three pane sizes, the worst case. Where a cell is `-` the page has nothing of that kind or it was not exercised.

| Component | a dialogs | b controls | c text | d contrast | e states | f consistency | g keyboard | h wording | Screenshots (names under `~/iyakki-work/ux-audit/`) | Fix suggested |
|---|---|---|---|---|---|---|---|---|---|---|
| ListView (one choice) | - | W | F | P | W | P | - | P | `default-1280x800/1280x800/dark-3x/listview-try`; `default-1280x800/1280x800/dark-1x/listview-state-long-text` | row height from the text size (leading), not a constant; a cut label needs its full text as a tooltip or on focus; add a loading state to the bench |
| ListView (many choices) | - | W | F | P | W | P | - | P | `default-1280x800/1280x800/dark-3x/listview_multi-try`; `default-360x740/360x740/dark-3x/listview_multi-try` | same as ListView; the count line stays readable at 3x |
| TreeView | - | W | F | P | W | P | - | P | `default-1280x800/1280x800/dark-3x/treeview-try` | same as ListView; rows grow with the text size |
| ScrollArea | - | W | P | P | W | P | - | P | `default-1280x800/1280x800/dark-1x/scrollarea-try` | Tap buttons in the rows are 21 px high at 1x; give them the pointer minimum |
| Gestures (tap, press, drag, swipe, pinch) | - | - | W | P | W | P | W | P | `default-1280x800/1280x800/dark-1x/gesture_pad-try` | the pad is pointer-only: offer keys for tap, long press and drag so a keyboard-only person can test it; the caption is cut at 3x |
| Refresh heartbeat | - | W | P | P | P | P | - | P | `default-1280x800/1280x800/dark-1x/refresh-try` | Ask now is 21 px high; the text is plain and has the Busy state |
| Form rows (switch, check, radio, slider, stepper) | - | F | W | P | P | P | - | P | `default-360x740/360x740/high-3x/formrows-try`; `default-1280x800/1280x800/light-3x/formrows-try` | the slider and stepper minus and plus stay 13 to 14 px at 3x on a phone; scale them with the text and give them the touch minimum |
| Tab strip and segmented control | - | W | W | P | P | W | - | P | `default-1280x800/1280x800/dark-3x/tabs-try`; `default-360x740/360x740/high-3x/tabs-try` | a selected tab is cut to "Overvi..." at 3x on a laptop pane; wrap or scroll the strip, and say when it does; the two strips use different styles |
| Dialog (notice, confirm, danger) | F | W | W | P | W | P | F | P | `dialogs-1280x800/1280x800/dark-1x/dialog-open-danger-confirm`; `dialogs-1280x800/1280x800/dark-1x/dialog-open-notice-after-esc`; `dialogs2-360x740/360x740/dark-3x/dialog-open-danger-confirm`; `default-360x740/360x740/dark-1x/dialog-open-danger-confirm` | the danger confirm draws Delete in the same green as Send: give it the error colour; Enter and Esc must reach the open dialog whatever has the keys behind it; the old constructors still cut a long message with no way to read it (KI-1062) |
| Dialogs of three regions (footers, sizes, skins) | W | W | P | P | P | P | W | P | `dialogs2-1280x800/1280x800/dark-1x/dialogs-yes-no`; `dialogs2-1280x800/1280x800/dark-1x/dialogs-delete-keep-danger`; `dialogs2-1280x800/1280x800/dark-1x/dialogs-tall-body`; `dialogs2-1280x800/1280x800/dark-1x/dialogs-busy`; `dialogs2-1280x800/1280x800/dark-1x/dialogs-long-title`; `dialogs2-1280x800/1280x800/dark-1x/dialogs-error-line`; `dialogs2-360x740/360x740/dark-3x/dialogs-delete-keep-danger`; `dialogs2-360x740/360x740/dark-3x/dialogs-tall-body` | good: at 3x on a phone the footer stacks with the main button on top, the key hints (Enter, Esc, Tab) are in the buttons and nothing is cut; title header with a close button, body (scrolls when tall), footer; the safe choice is the main button, Delete is red and sits left of Keep; Busy shows progress and keeps Cancel; the error line is red under the body; warn: no divider above the footer, a long title is cut to two lines with the full text only as the region's name, the keyboard leak of finding 1 was not probed here (same routing), the 3x pictures are in dialogs3-1280x800 and dialogs2-360x740 |
| Modal form (text, secret, path, number, choice) | W | W | W | P | P | P | P | P | `dialogs-1280x800/1280x800/dark-1x/modalform-open-the-form` | good: Cancel left, Save right, focus in the first field, hints under each field, Save refused with a line; warn: the choice field minus and plus are small (KI-1066) and Esc leaks like the dialog |
| Context menu | - | W | P | P | P | P | - | P | `default-1280x800/1280x800/dark-1x/ctxmenu-try` | the menu only opens by a press-and-hold or the Open menu button; a Delete item is red (good); the items are 21 px high |
| Picker (drop-down with search) | - | W | F | P | W | P | - | P | `default-1280x800/1280x800/dark-3x/picker-try` | at 3x the box, the Choose line and the result line overlap; the box height follows the text size |
| Path field (browse the person's folders) | - | W | W | P | P | P | - | P | `default-1280x800/1280x800/light-1x/pathfield-try` | the placeholder Save to is the only label; give the field a visible name |
| Multi-line text field | - | W | P | P | P | P | - | P | `default-1280x800/1280x800/light-1x/multiline-try` | none beyond the 21 px counter line |
| Rich text (links, selection) | - | W | P | F | P | P | - | P | `default-1280x800/1280x800/light-1x/richtext-try`; `default-360x740/360x740/light-1x/richtext-try` | link colour on the light look measures 3.0 to 3.2 to 1 (need 4.5 for body text); underline stays, but darken the link colour in the light look |
| Toasts | - | W | W | P | P | P | - | P | `default-1280x800/1280x800/light-1x/toasts-try`; `default-360x740/360x740/light-3x/toasts-try` | the sample's own buttons read "Err..." and "In..." (cut); toasts should name their kind in words |
| Status line | - | W | P | P | P | P | - | P | `default-1280x800/1280x800/dark-1x/statusline-try` | good: the line keeps its room when empty; the four buttons are 17 px on a phone |
| Tooltip and hover | - | W | W | P | P | P | - | P | `default-1280x800/1280x800/dark-1x/tooltip-try` | hover has no touch or keyboard equivalent in the sample; show the tooltip on keyboard focus too |
| Cards: badges, chips, progress, stats, legend, empty state | - | W | F | W | P | P | - | P | `default-360x740/360x740/high-3x/cards-try`; `default-1280x800/1280x800/light-1x/cards-try` | at 3x on a phone the Warning badge runs off the right edge with no way to see it; wrap the badge row; the stat number in the light look is 3.55 to 1 (large text, passes 3 to 1, fails 4.5 to 1) |
| Icons | - | - | W | W | P | P | - | P | `default-1280x800/1280x800/light-1x/icons-try` | the icon names under the icons are tiny; the light look measures 4.45 to 1 at 360 wide |
| Table | - | W | W | P | W | P | - | P | `default-1280x800/1280x800/dark-3x/table-try`; `default-360x740/360x740/dark-1x/table-try` | good: a column hidden by the width is said ("2 columns hidden"); warn: Open and Delete sit side by side in 21 px rows and Delete acts without a question |
| Files view (the sample home) | - | W | F | P | P | P | - | P | `default-1280x800/1280x800/dark-3x/filesview-try`; `default-360x740/360x740/dark-1x/filesview-try` | the tool bar (Up, Home, New folder, Rename, Delete) is cut in half at 3x and its labels are cut to R... at 360 wide; wrap the bar into two rows |
| Chat view (a scripted assistant) | - | W | F | P | P | P | - | P | `default-1280x800/1280x800/dark-3x/chatview-try`; `default-360x740/360x740/dark-1x/chatview-try` | the Model and Role header, the input line and Send are cut at 3x; the layout reserves 21 px rows |
| Browser view (sample pages) | - | F | F | P | P | P | - | P | `default-1280x800/1280x800/dark-3x/browserview-try`; `default-360x740/360x740/dark-1x/browserview-try` | the tool bar buttons Back, Fwd, Reload, Go are cut at 3x and show as ..., Re... at 360 wide; the buttons are 11 px high on a phone |
| Terminal view (a scripted shell) | - | W | F | P | P | P | - | P | `default-1280x800/1280x800/dark-3x/terminalview-try` | the input line and the Full and Run buttons are cut at 3x |
| Editor view (a sample file) | - | F | F | P | P | P | - | P | `default-1280x800/1280x800/dark-3x/editorview-try`; `default-360x740/360x740/dark-1x/editorview-try` | Undo, Redo and Save are cut at 3x and read U..., R..., S... at 360 wide, 14 px high; wrap or scroll the tool bar |
| Audio view (a sample player) | - | F | F | P | P | P | - | P | `default-1280x800/1280x800/dark-3x/audioview-try`; `default-360x740/360x740/dark-1x/audioview-try` | the transport buttons read Pau..., -1..., Mu..., V..., St... (cut) and are 17 px high on a phone; names exist for a screen reader (Pause, -10s, Mute) but the visible label is gone |
| Camera view (sample cameras) | - | W | W | P | P | P | - | P | `default-1280x800/1280x800/dark-3x/cameraview-try` | the camera rows are 21 px; the Show button is a full bar (good) |
| Pointer monitor | - | - | W | P | P | P | - | P | `default-1280x800/1280x800/dark-3x/pointers-try` | a diagnostic page: text cut at 3x |
| Key monitor (keys and modifiers) | - | - | W | P | P | P | - | P | `default-1280x800/1280x800/dark-3x/keys-try` | a diagnostic page: text cut at 3x |
| Text input monitor | - | - | W | P | P | P | - | P | `default-1280x800/1280x800/dark-3x/textin-try` | a diagnostic page: text cut at 3x |

Systemic observations that sit in more than one row:

* **Names pass everywhere.** 0 of 1,324 measured pictures has a button without a name (`iyakki dev state` lists a name for every control). Where the label on the screen is cut (`Pau...`), the name is still complete, so a screen reader is fine and a sighted person is not.
* **Focus is visible** on lists, trees, tabs, chips, buttons and dialog buttons in all three looks (a ring in the accent colour; thicker in high contrast).
* **High contrast is the best looking of the three** and has no contrast fault. The light look is the one with measured faults (links, stat numbers).
* **Text 3x** works for the pages that wrap their text (Form rows, Cards on a laptop, Table, Tabs on a phone) and fails for the pages that keep fixed-height rows or a one-line tool bar (see finding 2). The bench says "Too little room at this text size" nowhere: the check never triggered.
* **A large pane (1920x1080) is mostly empty.** The samples keep their 1x size and sit in the top left of a pane about five times as large, so a 1920 screen shows a small component and a wide black area; the clipping of finding 2 is the same at 1920 as at 1280. Nothing is wrong with it, but a bench that wants to test a "large pane" needs the sample to fill it (the width switch only narrows).
* **Wording** is plain English in all dialogs and forms (Cancel, Save, Yes, No, Delete, Keep, Confirm, OK). Two small inconsistencies: the old dialog page says "Send"/"Delete" where the three-region page says "Confirm"/"Delete / Keep"; the bench's own status words use "chosen" and "showing" for the same idea.

## Dialogs in detail (rubric a)

| Check | Old `Dialog` (page "Dialog (notice, confirm, danger)") | Three-region dialog (page "Dialogs of three regions") | Modal form |
|---|---|---|---|
| Title header | title only, no close button | title, subtitle line and a close button (x) | title and a note |
| Content | message; a long message is cut with an ellipsis, no scroll (KI-1062) | body; the Tall body state scrolls (scroll bar seen) | fields with hints |
| Footer | buttons side by side at the right, no divider | buttons at the right, no divider | Cancel and Save at the right |
| Standard pairs and order | Cancel left, main right (Cancel/Send, Cancel/Delete, OK) | No/Yes, Cancel/Save, Cancel/Confirm, Close, OK, Delete/Keep: negative left, main right; Delete/Keep puts the destructive one left | Cancel/Save |
| Default focus on the safe choice | danger starts on Cancel (ring seen); others on the main button | safe choice is the main button; Delete is not the default | first field |
| Esc and Enter | Esc works on a narrow pane (the page has the keys); **Esc does not reach the dialog on a wide pane** (finding 1) | same routing, not probed | same routing, not probed |
| Destructive looks different | **no**: Delete is the same green as Send (finding 3) | **yes**: red Delete | n/a |

The dialogs page of the other agent's commit (`bdd23a463`, F-SDK-800 to 805) was in the tree for this audit (the head moved to it while this audit ran, so the images were built again and every page walked again); its pictures are `dialogs2-1280x800/1280x800/*/dialogs-*.png` (every footer, size and state, three looks) and `dialogs2-360x740`, `dialogs3-1280x800` (text 3x).

## Keyboard-only walk (rubric g)

The Options and Report forms of the bench were driven by keys only (Tab, Right, Enter) for 6 looks and sizes: they work, and the focused choice shows a ring. The list is reached with Tab and the arrow keys. The walk of every sample by keyboard was **not** done for all 31 pages: the harness drives pages by the pointer after the search box. Rows marked `-` in column g say so. The measured stopper is finding 1.

## What this audit does not prove

* **Touch.** The QEMU guest has no touch screen; the 44 px rule is judged only from the SDK's own minimum (24 px for a pointer) and the sizes measured. A phone run on a real device is Manual.
* **Pane sizes.** The guest's framebuffer was set to 360x740, 1280x800 and 1920x1080, and the shell draws its own scale on each; a real phone has a different pixel density than this simulation.
* **Contrast** is measured from pictures with a window per text line; lines that meet two backgrounds can read low, so the five worst lines of every picture are kept in `measures.json` next to the pictures for a person to look.
* **The three looks of the bench** are the sample's own switch (dark, light, high contrast), not the host's; the host stayed dark. The skins (classic, compact, futuristic) of the other agent's commit were seen only on the Dialogs page grid.
* **The Widgets bench was walked on the default build, and on the old way (`iyakki.ui=thread`) only for the control of JOB 1.** The pictures of this audit are all from the default build; the thread way was not compared page by page, because the bench could not be switched on by the default build before F-SDK-723 and the two builds draw the same SDK code (the bench is an SDK app: its pixels come from the same crate in both ways).

## Known issues opened

See `KNOWN-ISSUES.md`, KI-1070 to KI-1077, each with its screenshot path.

## Re-running

`python3 dist/qemu/bench-audit.py BUILD_DIR --size 1280x800 --states --steps --out DIR` walks the bench (flags in its header; `--pages` takes page ids from `crates/iyakki-app-widgets/src/model.rs`), `python3 dist/qemu/bench-audit-measure.py DIR` writes `DIR/measures.json`. Both need the guest tools of `dist/qemu/session-checks.py` (qemu, Pillow, tesseract for the pairing code).

## Fixes after the audit (2026-11-28, recording canvas only)

Not re-walked in QEMU; the pictures above are the state before the fixes. What changed and what proves it:

| KI | Change | Proof that ran |
|---|---|---|
| KI-1070 (closed) | the bench gives every key and typed text to a dialog, menu or field of the shown sample while it is open, whatever had the focus when the mouse opened it (`WidgetsApp::page_owns_keys`) | `iyakki-app-widgets::dialogs_page_tests::esc_and_enter_reach_an_open_dialog_first_even_when_the_list_has_the_keys` |
| KI-1071 (unproven until the bench is walked again) | `Metrics::control_h` (the smallest target or the label text plus the skin's padding) for the rows and tool bars of ListView, TreeView, Picker, Files, Chat, Editor, Terminal, Audio and the Browser sample bar; `widgets::button_flow` and `button_width` wrap or stack a bar instead of cutting a label; the list search row puts All, None and Clear under the field when the field would be too narrow | `ux_audit_tests` (nine components, three pane sizes, text 1x, 2x, 3x) |
| KI-1072 (closed) | `Dialog::confirm(.., true)` draws the main button with the error colour | `ux_audit_tests::the_danger_confirm_draws_its_main_button_in_the_error_colour_in_every_look` |
| KI-1073 (open) | the SDK never gives a control less than the smallest target and grows it with the text; the 11 to 17 px at 360 px wide is the shell's pane scale | `ux_audit_tests::control_height_follows_the_text_size_and_keeps_the_target_minimum` |
| KI-1074 (closed) | the badge row of the Cards sample wraps before a badge that would leave the pane (`cards::badge_width`); the Slider and Stepper buttons grow with the text | `ux_audit_tests::a_row_of_badges_wraps_before_one_that_would_leave_the_pane`, `slider_and_stepper_buttons_grow_with_the_text_on_a_phone` |
| KI-1075 (open) | no colour changed: by calculation every tone ink is at least 4.5 to 1 on every card ground in all three looks, so the picture measure is probably the thin anti-aliased text; measure again | `ux_audit_tests::links_and_stat_values_keep_4_5_to_1_on_every_card_ground_in_all_looks` |

Shared widget primitives (`widgets::button`, `field`, `row`) keep their old floor (the smallest target) so an app that gives them its own rectangle is not changed; the SDK views give them rectangles of `control_h`. KI-1076 and KI-1077 are untouched.
