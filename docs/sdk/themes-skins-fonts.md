# Themes, skins and fonts

What the person chooses (a Look, a skin, a font, a text size) must change your app without a line of your code. That works only if you draw with what the SDK hands you. This page is the short form of `docs/development/UI-SDK.md` (section "Themes, skins and fonts") and `LOOK-DESIGN.md`.

## Colours, tokens, type: ask, never write

| You need | Ask | Never |
|---|---|---|
| a colour | `cx.colors()` (`th.text`, `th.muted`, `th.accent`, `th.card`, `th.border`, ...) | `rgb(..)`, `[12, 34, 56, 255]` |
| a text size | `m.size(TypeRole::Body)` (Caption, Small, Body, Label, Large, Title, Heading, Display) | `14.0` |
| a gap or padding | `m.gap(Space::Md)` (Xxs, Xs, Sm, Md, Lg, Xl), `m.gutter()` | `8.0`, `12.0` |
| a corner radius | `m.radius(Radius::Md)` (Sm, Md, Lg), `m.tokens.radius_for(r, height)` | `6.0` |
| a border width | `m.line(Line::Normal)` (Hair, Normal, Thick) | `1.0`, `2.0` |
| a card or panel | `widgets::surface(c, th, &m, rect, fill, Radius::Md, raised)` | your own rounded rectangle and shadow |
| a target size | `m.min_target()` (44 on touch, 24 with a pointer) | `40.0` |
| a font | a role: `FontRole::Body / Ui / Mono / Display`, `m.text_style(role, TypeRole::Body)` | a font file or name |
| an accent of your own | `cx.accent(wanted)` (fitted to contrast; says if it was `adjusted`) | drawing your accent unchecked |

Numbers under 3 (halves, doubles, ratios such as `size * 1.5`) are fine; so is a `const` line that names a proportion or a count. A divisor such as "three tabs" trips the lint (`/ 3.0`): write `const TABS: f32 = 3.0;` and divide by `TABS`.

## The style-literal lint

`iyakki_ui_sdk::lint::style_literals(source)` returns the lines that hold a decimal number of 3.0 or more outside comments, strings, `const` lines, `em(` arguments and test modules. The generated app has the test `no_styling_numbers_in_the_drawing_code`. When it fails the message lists `line N: <code>` and the fix: replace the number by the step it stands for (the table above). Before and after:

```rust
// before: fails the lint, ignores the skin and the person's text size
c.text(g, y, 14.0, th.text, "Hello", TextStyle::Regular);
let gap = 8.0;
// after
c.text(g, y, m.size(TypeRole::Body), th.text, "Hello", TextStyle::Regular);
let gap = m.gap(Space::Md);
```

## Size classes

`cx.size_class()` is `Compact` (under 600 units wide: a phone or a narrow pane, one column), `Medium` (under 900: a side panel may appear) or `Expanded`. The pane can change size at any moment (`UiEvent::Resized`); `view` asks again each frame. Test at 360x740, 800x480 and 1280x720.

## Text at 3x and contrast

The person's text size runs from 0.5x to 3x; `m.size` and `m.font` apply it. At 3x your layout must still fit: nothing outside the pane, every target at least the minimum, text shortened with an ellipsis (`canvas::fit`) rather than overflowing. Test it with `host.text_scale = 3.0`. Contrast: text on a surface is at least 4.5 to 1 and an accent against its card 3 to 1; use the theme's colours and `cx.accent` and you inherit that. The SDK's own `type_tests` run the widgets at Dark, Light, High contrast and the Paper skin, three size classes, text 1x, 2x and 3x, both font families.

## Skins

A skin is a Look file (`crates/iyakki-uikit/skins/*.look`): the colours plus shape, spacing, glass and motion. The person picks one in Settings, Appearance (or by chat: `display_look_set`); the shell calls `Host::set_look` and the next `view` draws in it, with no restart. Shipped: Paper, Glass night, Blueprint, Calm, the four Material flavours and Neon HUD (a dark skin of near-black blue-green glass, thin teal outlines, mint folders, warm cream labels and one violet accent for the chosen item, with the futuristic chrome; `skins/neon-hud.look`). To see your app in each, loop over `skins` in a test and call `set_look`.

## Themes and skins

Two independent choices: a **theme** is colour (Dark, Light, High contrast, or a custom palette) and a **skin** is chrome (everything that is not colour). Any theme goes with any skin; `skin::compose(&look, &theme, Chrome::Futuristic)` gives the Look with both, and `Host::set_look` shows it on the next frame in every open widget (no restart).

**Themes.** A custom theme is plain data: a theme file of the Look format (`name`, `base`, `ring` and any of the 20 colour keys as `#rrggbb`; keys left out come from `base`). `skin::parse_theme(text)` returns the `Theme` or every reason it was refused. The contrast limits are the SDK's own: text and muted text 4.5 to 1 on every ground (page, card, field, panel), dim text and the accent and the state colours 3 to 1, the border 1.3 to 1 against the card, the label on the accent 4.5 to 1. `skin::SAMPLE_THEME` is a worked one ("Dusk"). In code, `skin::check_theme(&theme)` runs the same check.

**Skins.** The numbers (corner radii, border widths, spacing density, shadow, glass and blur, glyph size) are the Look's `[shape]`, `[spacing]` and `[effects]` and reach a widget as `Tokens`; the rest is `skin::Skin` (read as `m.skin`): button style (solid, outline, ghost, pill), header and footer bar (plain, rule, band), accent glow, panel alpha, icon weight and per-class overrides. Three ship: `Skin::classic()` (what the widgets drew before skins; every golden is unchanged), `Skin::compact()` (denser) and `Skin::futuristic()` (round glass panels, thin luminous borders, accent glow, a tinted header band; no animation unless the Look allows motion). A Look chooses one with `chrome = classic|compact|futuristic` in `[effects]`; `Skin::surface(chrome, &old_surface)` gives the numbers a preset sets.

A skin is plain data too: `Skin::to_text` and `Skin::from_text` use `key = value` lines (`base = futuristic`, `button = ghost`, `glow = 2`, `dialog.radius = sm`). A bundle ships one as a file; an app applies it with `cx.metrics().with_skin(skin)`. An app that wants one widget class different overrides it in one place: `Skin::of(cx.look()).with_class(Class::Button, ClassStyle { button: Some(ButtonStyle::Ghost), ..Default::default() })`.

A skin change never changes layout beyond its declared density: the same dialog has the same button rectangles in Classic and Futuristic, and Compact is only ever denser. The tests draw every footer and dialog state at five sizes and text 1x and 3x in every built-in theme and the custom one with every skin, and check names, targets, containment and the contrast of text on the (glass) panel.

## Effects and the CSS-like text

The futuristic skin has real effects, and they are data in the skin (`iyakki_ui_sdk::effects`, `stylesheet`): a **rule** is a widget class (`dialog button card tab row toast picker menu bar`), an optional weight (`.primary`, `.danger`, buttons only) and a state (`:hover :press :focus :selected`; no state is the rest look) that sets a `glow` (0 to 4 focus widths), a `shadow` (0 to 4 steps), a `radius` (`sm md lg` or 0 to 32 pixels) and a `fill: linear(top, bottom)` (or `linear(to right, left, right)` for a fill that runs across). A `@media (max-width: 480) { ... }` or `@media (min-width: 900) { ... }` block applies only at that pane width (`stylesheet::parse_for(text, Some(width))`; `parse` reads for a wide screen) and is put in place on reading. A colour is a colour of the theme with a shade (`accent`, `accent+12` lighter, `card-8` darker, `self` for a bar's own colour) or `#rrggbb`. A skin holds at most 16 rules; the cascade goes class, class and weight, class and state, class and weight and state (the later one wins, field by field).

```text
/* a skin and a theme, as text */
theme { name: Dusk; base: dark; accent: #b79cff; }
skin  { base: futuristic; glow: 1; transitions: on; pair: cyan, magenta; }
button.primary:hover { glow: 0.6; radius: 8; fill: linear(accent+10, accent-10); }
bar { glow: 0.5; fill: linear(self+18, self-12); }
```

`stylesheet::parse(text)` returns the theme and the skin, or every mistake with its line and column (`line 4, column 3: ...`); it refuses a fill whose text would read below 4.5 to 1 (checked at both ends, in the sheet's theme or in Dark and Light) and a theme below the SDK limits. `stylesheet::to_css(&skin)` and `Skin::to_text` write every effect back, so a skin survives both texts unchanged. At most 8192 bytes.

**What an app does.** Nothing for the stock surfaces: `widgets::surface_class` already draws the rest fill of a card, dialog, picker, toast or menu from the rules. For a control of your own in a state, ask `effects::visual(m, th, class, variant, state, own_colour, base_glow)` and draw it with `effects::paint`; for a meter, draw each bar with `effects::bar` and take the two ends of the colour from `effects::accent_pair(m, th)` (the Radio app does this). To ease a hover or a selection, keep an `effects::Transitions` and ask `level(key, on, cx.now_ms, effects::motion_ms(m, th))` every frame, then `Visual::mix(rest, hover, level)`; it needs no sleep or timer, only the host's clock.

**It degrades.** With no rule (classic, compact) the canvas gets exactly the operations it always got; a canvas without shadow or blur ignores them; in High contrast every effect is off (plain colours, no gradient, no glow of a rule) and nothing eases; with reduced motion the duration is 0 and the state changes at once. The bench shows all of it: WIDGETS, Dialogs, state "Effects sheet" (classic, futuristic and a skin read from text, with a live hover).

### Variables and the skin file a person keeps

A sheet may name values: `:root { --brand: #b79cff; --lit: 1.5; }`, then `var(--brand)` stands for the value in every later value (the `skin`, `theme` and selector blocks and later variables; at most 32 variables of 64 characters; a name that is not defined yet is an error with its line and column). They are put in place when the text is read, so `to_css` writes values.

A person keeps one skin text as a file in their profile (`<data>/themes/<person>/skin-<person>.css`, `iyakki_ui_sdk::skinfile`). The shell reads it strictly each time it reads the person's Look (sign-in, and when Settings or the assistant says the Look changed) and every SDK app then draws with its skin (`Skin::of` returns it) and its theme block; High contrast overrules it; a file that does not read is said in the access log with its lines and changes nothing. Settings, Appearance says what the file is and takes it away; the chat tool `display_skin_set` keeps a text (or, with an empty text, takes the file away) and always asks first; `display_skin` says whether the file reads.

## The Material-style dialog and its tokens

`modal::Dialog` is one dialog in the Material design language (the look only; the code is the SDK's own): a scrim, a rounded raised surface, a headline, supporting text that scrolls, and an actions row at the right. Nothing in it is a literal: the **radius, shadow and glass** are the skin's tokens (`Tokens`, and `Class::Dialog` for a per-class radius), every **colour** is the theme's (the confirm is `accent`, a destructive confirm is `err`, the scrim is `bg_top`), and the numbers a dialog needs beyond that are `skin.dialog` (`skin::DialogTokens`, plain `Copy` data with defaults, so a skin that says nothing keeps them):

| token | default | meaning |
| --- | --- | --- |
| `scrim_alpha` | 170 | strength of the scrim over the page |
| `fullscreen_below` | 480 | a `full_screen()` dialog fills the pane when the pane is narrower than this (logical pixels) |
| `scale_from` | 0.9 | the size an entry starts (and an exit ends) at, as a share of the final size |
| `scroll_divider` | true | a rule above and below the body while it scrolls |

The three button weights are `widgets::ButtonVariant`: `Text` (the label in the accent colour; the default of a cancel), `Tonal` (on the button face) and `Filled` (accent, or the error colour for a destructive one; the default of the main button). A skin with its own button styles (the futuristic one: outline and pill) keeps them unless a button chooses a weight with `FooterButton::with_variant`. The transition is driven by the host clock (`Dialog::tick`, `dismiss`, `is_closed`); with reduced motion (`Motion::Reduced`) and in the High contrast theme there is none. The dialog tokens are keys of the skin text (`scrim_alpha` 60 to 255, `fullscreen_below` 0 to 1200, `scale_from` 0.5 to 1, `scroll_divider` on or off; in a sheet `scrim-alpha: 200;`), written back only when they differ from the default.

**The old API.** `Dialog::new`, `notice` and `confirm` build the same dialog and still answer `Button(i)`. What differs from before F-SDK-811: a long message scrolls in the body (it was cut with an ellipsis), the buttons use the Material weights, the header and footer follow the skin, and a tap on the scrim stays harmless (the new constructors cancel on it unless `modal_strict()`).

## The Material family

Material is a **skin family**, not a dialog style (F-SDK-817). A person picks a flavour in Settings, Look, the same place as the other skins; from then on every widget that reads the skin draws in it, with no `if material` in any widget. The family is the chrome word `chrome = material` (`Skin::material()`), and a **flavour** is a shipped Look file that says nothing else but colours: `crates/iyakki-uikit/skins/material-light.look`, `material-dark.look`, `material-green.look` and `material-gold.look`. The shipped skins pass the same checks as every skin (`skins::validate`: the Look rules, the accent against the card and the page at 3 to 1, a label that reads at 4.5 to 1 on it) and the family's own test adds the text on every ground (page, card, selected card, panel, field, well, button) at 4.5 to 1, dim text at 3 to 1, and the label on the main button under its hover and press layers. **A new flavour is data only**: one more `.look` file in `skins/`, one more name in `skins::SHIPPED` and `skins::MATERIAL_FLAVOURS`; the family's tests then run on it.

What the family sets, all as skin tokens (so it reaches the widgets through `m.skin` and `m.tokens`, never through a name):

| token | Material | what a widget does with it |
| --- | --- | --- |
| `chrome` | `material` | the Look says it; `Skin::of(&look)` is `Skin::material()` |
| shape, edge, elevation (Look `[shape]`, `[effects]`) | `round`, `thin`, `low` | corners, borders and shadow of every surface |
| `button` / `primary` | `text` / `pill` | a text button is the label alone in the accent colour; the main button is a fully round filled face; `tonal` (a round face on the button colour) is a third weight |
| `field` | `filled` | `widgets::input_box`: a fill with a rule under it that thickens and takes the accent colour with the keyboard; the other skins keep the outlined box. Every text input (`widgets::field`, `ModalForm`, the picker, `MultiLine`) draws its box with it |
| `dialog.radius`, `shadow` (rules) | 28 px, 3 steps | a dialog is large, rounded and raised; a card is 12 px with a soft shadow, a menu and a toast 8 px, a picker 16 px |
| `dialog.scrim_alpha` | 130 | the scrim over the page |
| `button.primary:hover`, `:press` (rules) | accent +8, +12 | the state layer of the main button |
| `row:selected` (rule) | the selected-card colour, 8 px | the selected row |
| `transitions` | on | state changes ease over the Look's fast motion time (none with reduced motion or in High contrast) |

A skin text file can say all of it (`base = material`, `field = filled`, `button = tonal`), and `Skin::to_text` writes it back. The default skin is untouched: `Skin::default()` is Classic with outlined boxes and solid buttons, and nothing changes until a person picks a Material flavour. In the widgets bench the sample's skin chooser (WIDGETS, Dialogs, Options) lists the four flavours after Classic, Compact and Futuristic, and the Theme x skin grid has a Material column.

**How a chosen flavour reaches an app (KI-1093).** The Settings Look page saves the choice and tells the shell; at its next heartbeat the shell reads the Look, lays the flavour colours over the saved theme (every place that puts the saved theme back goes through `apply_look_colours`, so the colours survive) and publishes the whole Look with `look_registry::set_active`. Every SDK tile builds its frame with that Look (`look_now`), so the palette, the shapes, the elevation and `chrome = material` all arrive in the next frame; a Material skin owns the accent (`Skin::owns_accent`: an app's own accent such as Radio's cyan does not replace the flavour's) and its accent pair is the flavour accent. The shell chrome and the pixel-toolkit dialogs follow it too (next paragraph). The path is tested in `iyakki-shell::shell::look_live_tests` (every flavour, Radio and Settings, a golden for gold).

**The Material roles of a flavour (KI-1294).** A flavour file is a full token set: `bg_top`/`bg_bottom` are the surface, `card`, `card_hover`, `panel`, `field` and `well` the surface containers (a light or dark neutral tinted by the flavour, never a saturated fill), `text` the on-surface colour, `muted` and `dim` the on-surface-variant steps, `accent` the primary (filled buttons, selection ink, focus ring, sliders, bars, the second end of the accent pair is moved towards `text` until it reads on the card), `button` and `card_sel` the secondary container (a pale tint of the primary; the label on it is `text` or the accent at 4.5 to 1), `border` the outline, `err` and `ok` the state colours. Light, green and gold are light-surface flavours, dark is the dark one. The pixel canvas draws an SDK app's colours exactly as the theme gives them (`theme::raw_scope`): the toolkit's palette mapping is for colours written in the Dark palette by older drawing code and must not run a second time on a finished theme (it painted a pale gold card in the deep brown ink of its hue). The tests read the picture, not the palette: `DisplayList::text_pairs` finds the ground really drawn under each text, and Radio, the Appearance form, the widgets, a dialog and a form are held at WCAG AA in all four flavours (`iyakki-app-radio::material`, `iyakki-app-settings-look::material_tests`, `iyakki-ui-preview::material_shots`).

The tests (`iyakki-ui-sdk::material_family_tests`): the flavours are shipped data of one chrome that differ only in colour, every flavour passes the contrast rules, every flavour draws the same shapes and only the colours change (for the core widgets and a dialog), the family is tokens (text buttons have no face, the main button is round-ended, boxes are filled with a rule and have no outline, the dialog is large and raised), the default skin is untouched, no widget source names the family, and golden pictures of the core widgets, a dialog and a form dialog in the light and the dark flavour (`crates/iyakki-ui-sdk/tests/golden/material/`; delete one and run the test to write it again, then read it). The green and gold flavours are held by the contrast and shape tests, not by golden pictures.

**Not yet in the family** (planned rows F-SDK-813 to 816): switches, sliders, tabs and chips, app bars and menus with their own state layers, a state layer on a text button (the widgets do not know the pointer's state yet), a ripple, the pixel-toolkit dialogs that draw their own panel (KI-1440).

**The shell chrome and the pixel-toolkit dialogs (F-SDK-815, F-SDK-816).** The shell and the older apps draw with the pixel toolkit (`iyakki-uikit` `Gfx`), not the SDK widgets, so the family reaches them through one painter, `iyakki-uikit::chrome`, keyed on the active Look (`look_registry::material_chrome()`, true when `chrome = material`). The shared helpers in `fx` ask it first (`modal`, `modal_panel`, `modal_title`, `pill` and so `Gfx::button`, `field_frame`, `toast`, `card`, `panel`, `well`, `row_at`, `glass`, `tile`, `chrome_button`, `app_header`, `bar_hover`), so a screen that draws through them changes with the flavour and carries no branch of its own; `appicon::island` and the shell's top bar, sign-in bar, dock plate, Home cells, approval banner, lock and sign-in glow ask `chrome::on()` at the one place they draw. What it draws, from the flavour's theme tokens: the panel container for bars (one rule, a soft shadow, no bevel), the card container for the dock, Home plate, cards and dialogs, a 28 px rounded dialog at elevation 3 over a 130 alpha scrim, a filled main button, a filled error button for a destructive confirm, a tonal bar button, plain text buttons for Cancel and quiet answers (`fx::Variant::Secondary`), a filled field with a rule under it. The painters draw inside `theme::with_raw` (the flavour colours are final) and hand a label colour back as a Dark-palette token (`DARK.text`, `DARK.bg_top`, `DARK.accent`), which the toolkit's mapping turns into exactly that flavour colour when the caller draws the text. With any other Look nothing changes (a test hashes the old drawing). Tests: `iyakki-uikit::chrome::tests` (pixels per flavour, AA for every ink on every ground, the default look unchanged) and `iyakki-shell::shell::chrome_tests` (the real shell frame: app bar, Home, consent, approval, sign-in, sign-out). `IYAKKI_SHOTS_DIR=<folder>` makes the shell tests write `chrome-<flavour>-<screen>.png`. Still on the old drawing: KI-1440.

## Dialogs in the apps

Every Settings area and the Calendar app ask and collect through the Material dialog. A question is `Dialog::ask(base, title, text, confirm_label, danger)` and answers `confirm` or `cancel` by id (Esc and a tap on the scrim are `cancel`; a destructive confirm is in the error colour and the keyboard starts on Cancel). A form is `ModalForm`, which now draws as the same dialog: the title is the headline, the note is the first lines of the body, the fields scroll under the title when the pane is short (`ModalForm::wheel` and `pointer` move the body, and the keyboard's field is brought into view), and the footer is Cancel on the left of the filled main button with the form's own action numbers (`base + 1` Cancel, `base + 2` the main button). A body of the app's own that is built afresh each frame keeps its scroll place with a `DialogMemory` (`Dialog::remember`, `reveal`, `body_size_hint`; the Calendar form is the example). A chooser with its own list (the model and voice pickers in Settings) uses `dialogparts::Panel` and `ButtonRow` under `modal::scrim_alpha`, so it looks like every other dialog.

## What is not available

No CJK font and no dyslexia-friendly font is bundled, so neither is offered. A skin file cannot carry type settings. The pixel canvas draws the person's one family; a single run cannot switch family there.
