# UX checklist for SDK apps

A short list to use before and after the screens of an SDK app are written. It was made for the VOICE redesign (2026-12-17, owner feedback "looks like a school project") and is
written from our own experience; the look itself always comes from the SDK tokens and widgets (`docs/sdk/README.md`), never from new colours or numbers.

## Before the code: a plan of one page

1. Write the plan in the row's notes or the pull request, before any drawing code:
   * the colours as token names (`th.accent` for the one thing that matters, `th.err` only for recording or a failure, `th.muted` for help text, `th.card` for a group),
   * the type roles used (title `Large`, text `Body`, help and counts `Small`, buttons `Label`) and nothing outside the SDK scale,
   * a wireframe in ASCII with the alignment (left edge, one gutter, one gap between groups),
   * the three sizes it must hold at (360x740, 800x480, 1280x720) and what moves when it gets narrow.
2. Read the plan against the owner's sentence. Anything generic (a row of equal buttons, a flat list of text) is revised before it is built.

## While building

3. **Lead with the characteristic element.** Each page has one thing a person came for and it is the largest thing on the page: for VOICE the big primary button with its live state (level meter, reading progress), not a toolbar. One filled button per page; the rest are quiet.
4. **Structure must carry information.** A card, a divider, a label or a number is there because it says what belongs together or what comes next. No border for decoration, no label above content that already says it, no row of identical pills (group them: primary, secondary, icon tools), no identical cards with one shadow everywhere (state changes the tone: ring, icon colour).
5. **Copy is design.**
   * actions are verbs in the active voice and say what happens: "Start reading", "Start recording", "Copy and clear", not "Submit" or "OK";
   * the same action has the same name on every tab and in the chat tool;
   * sentence case, no full stops on labels;
   * an empty state or an error says what to do next in plain words and does not apologise ("No recordings yet. Press Start recording, speak, then Stop.");
   * a status has an icon and words, never one coloured line alone, and the colour is never the only signal.
6. **Motion is sparing.** The one meaningful motion is the live one (recording level, reading progress). What answers a press may move; nothing moves for decoration. Honour the SDK's reduced-motion setting if the skin has one.
7. **Quality floor.** Every control has a name and a role; visible keyboard focus on every control and an order that follows the page from top to bottom; contrast from the theme only (the SDK lint checks it); targets of at least `m.min_target()` on touch; nothing leaves the pane or overlaps at the three sizes and text 1x and 3x; a hover hint (`Tooltip`) on every control that is a picture alone.

## At the end

8. **Self-critique.** Read the display list (or a screenshot) as a stranger: what is the first thing the eye lands on, is it the right one? Then remove one element that does not earn its place, and run the tests again.
9. `./run.sh app-check PATH`, and list what was not looked at on a real device (a layout change without a device view is Test 50 at most).

## Worked example: VOICE, 2026-12-17

Tokens: `th.accent` (Voice cyan) for the reading and the primary button, `th.err` only while the microphone is open, `th.card` for the three cards of a page, `th.muted` for purposes and counts.
Type: page title `Large` bold, state line `Large` bold, text `Body`, purpose, counts and hints `Small`.

```
 [ Read aloud ][ Dictate ][ My IYAKKI ]            <- tab bar (icons + names), F1 F2 F3
 Read aloud                                          <- title and one line of purpose
 Paste, type or open a text, then hear it ...
 +--------------------------------------------+
 | Text                       13 words 55 ch. |      <- card 1: the text
 | [ the box .................................]|
 | (open) (paste) (clear)                      |      <- icon tools with hover hints
 +--------------------------------------------+
 +--------------------------------------------+
 | (spk) Reading · sentence 2 of 3             |      <- card 2: state with icon, then the sentence and progress
 | ======----------   [ Pause ]  (stop) ( < )( > )|      <- the one big button, quiet controls beside it
 +--------------------------------------------+
 +--------------------------------------------+
 | Voice and speed   [ Voice: Kokoro ]  speed  |      <- card 3: voice chip and speed
 +--------------------------------------------+
```

Dictate: a record card (state line, level meter, big Start recording, cancel and options), a transcript card (count, box, copy tools), the assistant card. A segmented switch "Speech to text / Record only" sits under the tab bar.
My IYAKKI: a state ring (colour and picture by state) with the words, the microphone sign always visible at the top right (red when open), the big Talk button, then listening time, the conversation, approval cards and a short list of what it can do.
