# UI polish audit of the SDK apps (2026-12-17)

Why: the owner saw the VOICE tile on the Lenovo and said it "looks like a school project". The VOICE pages are redesigned in lane `voiceui` (three tabs, cards, one big button, state with icon, icon tools with hover hints). This list is what the same eye finds in the other SDK apps, from reading the sources (a count over `crates/iyakki-app-*/src`, not a look at a screen), with one shared SDK fix for each so one change helps every app. It is a list for the owner to steer a wider pass; nothing here is built yet except where it says "done in VOICE". The checklist for the pass is `docs/development/UX-CHECKLIST.md`.

Numbers below were counted on the lane branch before the VOICE change: `ButtonSpec` mentions per app (store 46, lab 36, cameras 35, dash 34, inbox 30, k8s 25, board 21, files 19) and `icon: Some` in only one app (VOICE), `Tooltip` in two (tales, widgets demos), `empty_state` in six (doctor, disks, pdf, scan, remotefiles, widgets).

## 1. Rows of equal labelled buttons ("pill rows")

Where: store, lab, cameras, dash, inbox, k8s, board, files, learn, doctor. `button_flow` is called with 10 to 20 `ButtonSpec` of the same weight and no icons, so a page reads as a strip of words.
Fix, shared:
* A `Toolbar` widget in the SDK that takes `primary`, `secondary` and `tools` groups: one filled button, a few quiet text buttons, and the rest as icon-only buttons with names, with a "More" menu when the room is short (`toolbar::button_flow_more` already exists and is used by almost nobody: make `Toolbar` the front door and have `app-check` warn when a flow of more than 6 buttons has no icon in it).
* A lint `pill-row`: more than six `ButtonSpec` with `primary == false` and no `compact` in one flow.

## 2. Flat status lines

Where: store, runlog, checkup, system, runs, radio, linuxwin, flows paint an answer as one coloured text line (`th.ok` or `th.err`) above the page, which is the only signal, and a person with weak colour sight cannot tell success from failure.
Fix, shared: a `StatusLine` widget in `cards.rs` (icon + plain words + optional hint line + optional dismiss, tone from `Tone`) so an app writes `status(c, th, m, rect, &Status { tone, words, hint })`. The version written in VOICE (`crates/iyakki-app-voice/src/design.rs`, `status`) is the model: move it into the SDK and use it for every app's last-action message. Lint: a text drawn with `th.ok` or `th.err` and no icon in the same row is `colour-only-status`.

## 3. Missing icons and hover hints

Where: every app but VOICE has `icon: Some` in no button. Only tales and the widgets demos have a `Tooltip`. Picture-only buttons (if any are added) would have no hint.
Fix, shared:
* A `ButtonSpec::tip: Option<&str>` and a `Tooltip` kept by the host (`Host`/`UiCx`) rather than by each app, so setting `tip` is enough; compact buttons default the tip to their name. VOICE keeps its own `Tooltip` and registers each hint by action number: that is the part to delete when the host owns it.
* A small icon table per verb the apps use (open, save, copy, paste, delete, refresh, filter, add) in `icons::NAMES` documentation, so apps choose the same picture for the same verb. (`folder`, `spark`, `globe` are used by VOICE and are not in `icons::NAMES`: check they draw.)

## 4. Spacing and grouping

Where: pages are one gap-separated pile of text, buttons and boxes with no sense of which belongs to which (dash, lab, cameras, inbox, k8s).
Fix, shared: a `Card` helper in the SDK (`surface` + padding + a measured height). VOICE needed a "draw twice, first on a canvas that only measures" helper (`design::card`, `Dry`) to know the height before the background is drawn; the SDK should offer it once (`cards::card(c, th, m, rect_w, |c, inner_w| -> height)`), and name the two spacings (inside a card, between cards) as `Space` aliases so every page has the same rhythm (4, 8, 16, 24 already exists as tokens, the audit's rhythm).

## 5. Page heading and purpose

Where: most apps start with a bare title or none at all; a first-time person cannot tell what the page is for.
Fix, shared: `cards::page_head(title, purpose)` (title in `Large`, one muted line under it, wraps, hit named by the title) used at the top of every tab page. Copy rule in the checklist: purpose in one line, no apology.

## 6. Primary action not visible

Where: store, lab, inbox, k8s: the thing a person came to do is one of many same-size buttons.
Fix, shared: `widgets::big_button` (filled, taller, up to 16 text sizes wide, fills a narrow pane), one per page; `app-check` warns for two `primary` buttons in one frame. VOICE: `design::big_button`.

## 7. Live state shown as text only

Where: recording, reading, running and loading states are a word ("Not recording", "Running") with no icon, no ring, no meter beside it (runs, runlog, cameras, k8s, flows).
Fix, shared: `cards::state_line(icon, tone, words)` (VOICE `design::state_line`) and a `meter` for levels and progress (VOICE `design::meter`, with the peak line); a ring for a one-of-N state (VOICE My IYAKKI). Motion: the meter is the one live animation; honour reduced motion.

## 8. Empty states

Where: empty lists in store, inbox, lab, k8s, cameras draw nothing or a grey line; only doctor, disks, pdf, scan and remotefiles use `empty_state`.
Fix, shared: make `empty_state_icon` the default of `listview` and `table` when the list is empty, with a `.empty(title, body, action)` on the list widgets, and add a lint `empty-list-silent`: a list with no rows and no empty text drawn.

## 9. Tabs against buttons that open pages

Where: VOICE had buttons that opened other pages (Dictate, Recorder, My IYAKKI) with a Back button on each; the shape appears in other apps whose "pages" are a stack.
Fix, shared: `TabStrip` with icons (`with_icons`) is the pattern; document "tabs for peers, a back button only for a detail". A `TabbedApp` helper (strip + F-key map + the busy guard "stop the recording first") would remove the glue VOICE wrote (`strip`, `tab_event`, `switch_tab`).

## 10. Counts and small facts

Where: a text box with no count, a list with no total, a field with no limit.
Fix, shared: `cards::label_row(left, right)` (a muted label with a value at the right edge: "Text" and "13 words · 55 characters") and `counts(text)`.

## Suggested order

1. Move the VOICE helpers (`card`, `status`, `state_line`, `meter`, `big_button`, `head`, `label_row`) into the SDK with tests (one lane, small). 2. `ButtonSpec::tip` and the host-owned tooltip. 3. The `pill-row`, `colour-only-status` and `two-primary` lints in `app-check`, as warnings first. 4. Walk the apps in this order, by how often people open them: Chat, Files, Settings, Store, Terminal, then the rest.

What was not looked at: no screen of any other app was viewed for this list.
