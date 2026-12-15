# Settings UX guide

How a Settings page is built so it looks and works like the others. The widgets are in `iyakki-ui-sdk::settingrows` (the rows and the slider) and `iyakki-settings-panel::cards` and `::rows` (the card and the group used by the area crates). The checks are in `crates/iyakki-app-settings/src/tests_sweep.rs`: a new page is drawn by them automatically (put its panel in its area crate's `panels()`).

## The page

* One sentence at the top says what the page is for. No other paragraph on the page: longer words go in a row's one quiet line, a card's details or a question.
* Plain settings are **groups**: a bold heading, then ONE rounded group, and in it one row per setting. A switch may sit on the heading itself when it switches the whole group.
* Things with a state of their own (an account, a provider, a paired computer, an install, a request) are **cards**.
* Never a wall of buttons. At most four loose buttons side by side (the sweep fails a page that draws more, `MAX_LOOSE_IN_A_ROW`). More actions are rows (a chevron each) or the menu of a card.

## A row

* The title in bold and one quiet line (one sentence, about 90 characters) at the left; ONE control at the right: a switch, a choice (the value and a chevron), a number or a slider, a chevron (opens a sub-page, a form or a chooser) or only words.
* The whole row is the control for a switch, a choice and a chevron, so a finger never misses. The name of the control is the title (`Auto-hide the dock`). A switch is role `Switch`, a slider role `Slider`; the state is in the control's state and value, not in the name.
* A choice opens its options in place (one row per option, a tick on the chosen one) or in a chooser; it never draws all its options as radio buttons at once.
* A slider shows its value, drags by pointer and finger (`Control::Slider`, `group_tracks`, `SliderDrag`, `fraction_to_value`), moves one step on Left and Right (`slider_key`) and has minus and plus as the fallback (`Decrease <title>`, `Increase <title>`). Use it for a range, a plain number row (minus, plus) for a counter with units.
* At 360 wide or 3x text the words take more lines and a slider's track moves to its own line. A value too long for the right side wraps in full under the title: nothing the person needs to read is cut with an ellipsis.
* One spacing rhythm: 4, 8, 16 and 24 (`Space::Xxl`, the gap under a group). One control height: `Metrics::control_h()`, never `min_target()` for a control that holds text.

## A card

* The name, small badges (the kind, `default`, `experimental`), the state in words with a sign (never colour alone), a switch where one fits, ONE main button that follows the state (Install, Sign in, Test, Open), and a `⋮` menu for the rest. Remove and other dangerous items are in the menu, in red, and ask first.
* Details open on a tap of the name or the state (Right and Enter); they hold the long words, the address, the version. A secret is never in the details.
* A card with no menu items has no `⋮`. A button of a card is named `<Action> (<card name>)`, the switch `<card name> on/off`, the menu `More (<card name>)`; two cards on a page must not share a name.

## Keys and walk

* Tab and F6 walk every control in the order drawn (buttons, links, tabs, switches and sliders). Up and Down choose a card or a row; Right and Left open and close details or step a slider; Enter does the main button or flips a switch; Delete removes (after the question).
* **Esc closes an open menu first**, then a form or question, and only the next Esc leaves the page.
* The old letter keys may stay as shortcuts, but no sentence tells the person to press one (`no_sentence_of_a_page_tells_the_person_to_press_a_key_letter`): the control is on the screen.

## Words

* Plain words: no internal names (`system_url`, `sdk`, `DOCTOR`), no `[x]`, no `(tap to change)`.
* An empty state says what to do next and offers ONE button. A failed read says "the core did not answer" and offers Retry; it never says "none".
* A secret is typed in a masked field, travels once, and is never in an audit line, a frame or a sentence. Audit lines name the thing, never its value.
* Every setting has a chat tool; a change asks first on the person's screen. Experimental things say so in words and are off by default.

## Sizes and checks

* Every page is drawn at 1280x720, 800x480 and 360x740, text 1x and 3x, with no overlap, nothing off the side and no control under a finger (`assert_laid_out`). A page also has its own test of its behaviour over the in-memory fake port (test first).
* A new page needs: the panel in its area crate, a row in `FEATURES.md`, the chat tool, and a place in the sweep (nothing to write: it is picked up from the registry).
