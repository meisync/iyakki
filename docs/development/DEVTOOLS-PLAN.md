# Developer-mode test tooling (lane i6-devtools, 2026-12-14)

**For:** whoever writes or reviews device tests. **Rows:** F-DEV-26 to F-DEV-33. **User guide:** `DEVICE-UI-TESTS.md`, "Test gestures, sizes and row evidence".

## Why

A device test lane raised about four Test rows, because the client could not turn a wheel, pinch, drag (a `swipe` is press, ten moves and
release on one heartbeat: no hold, and a press that begins on a control clicks it), press a chord beyond Ctrl+letter, test a small screen on a big
monitor, read a heading that an SDK app draws letter by letter, or take a picture of a 4K screen in time (KI-9564, KI-9580, KI-9620, KI-1067, KI-12701).

## Rules kept

* Developer mode only: every verb is a signed call of a paired computer to the device's developer listener; nothing new listens anywhere.
* Scope: `input` for everything that drives or resizes the screen, `debug` for the state, `install` for the picture (as before). No new scope
  was added: a scope is a line on the pairing card, in three presets and in their pictures. If the owner wants one for the surface, it is one enum entry.
* Audit: every verb has its own audit name (`devmode.input.wheel`, `.pinch`, `.drag`, `.hold`, `.press`, `.move`, `.release`, `devmode.surface`,
  `devmode.screenshot` with the size and who made it small). Typed text is still never logged.
* Approval cards and password fields refuse the new inputs exactly as they refuse a tap (checked in the core, and again per event in the shell).
* Everything goes through the core's input queue to the shell, which makes its own events. Nothing is injected below the shell.
* Chat tool: none. These are commands of the developer client (`iyakki dev ...`), like `iyakki dev ssh`: exempt.

## Verbs

| Verb | Client | Wire to the device | What the UI program does |
|---|---|---|---|
| wheel | `dev input wheel X Y up\|down\|left\|right [N]` | `POST /v1/dev/input {"kind":"wheel","x","y","dy","dx"}` | pointer there, one `Scroll`/`ScrollX` notch every 16 ms; never a click |
| pinch | `dev input pinch X Y FROM% TO% [MS]` | `{"kind":"pinch","x","y","from","to","ms"}` | the real `PinchTracker`: `Pinch` steps, `Ctrl+plus/minus` every fifth, one `PinchEnd` |
| drag | `dev input drag X1 Y1 X2 Y2 [--hold MS] [--ms MS] [--finger] [--force]` | `{"kind":"drag",...,"hold","ms","finger","force"}` | button: `MouseDown` at once, moves after the hold, `MouseUp` at the end, each at its time. Finger: `Touch` down/move/up, a pixel scroll, one sideways `Swipe`, no click (what `touchscreen.rs` makes of a finger); a finger held 450 ms first becomes the mouse's drag |
| hold | `dev input hold X Y [MS]` | `{"kind":"hold","x","y","ms"}` | `MouseDown`, `MouseUp` after the time |
| press, move, release | `dev input press\|move\|release X Y` | `{"kind":"press"...}` | one step each, for a drag made by hand |
| chord | `dev input chord NAME` (also `key NAME`) | `{"kind":"key","name"}` | `Ctrl+2`, `Ctrl+Shift+l`, `Alt+2`, `Alt+Shift+f`, `Ctrl+Tab`, `Shift+Tab`, `[Ctrl+][Shift+]arrow/Home/End/Page`, the pane chords `Ctrl+Alt+1..9/0/arrow/Tab/m/s`, `Fn+VolumeUp` and the other sound, light and player keys. Refused: Shift+F-key, Ctrl+Enter, `Fn+Power/Sleep/Lock` and anything no keyboard makes here |
| set-size | `dev surface WxH [--seconds N]`, `dev surface reset` | `POST /v1/dev/surface {"w","h","seconds"}` or `{"reset":true}` | the frame is drawn on a picture of that size at the top left of the real screen, black around; state and pictures are the surface's; ends at reset, after the time (10 s to 1 h, default 10 min) or when developer mode goes off |
| state text | `dev state --text-dump`, `--widgets`, `--json` | `GET /v1/dev/state` gains `widgets`, `focus`, `dump` | letters drawn one at a time are joined; SDK regions say role, state and value; the focused SDK field is flagged |
| small picture | `dev screenshot --scale N [--region X,Y,W,H]` | `GET /v1/dev/screenshot?scale=&region=` | the UI program cuts and shrinks the frame before it crosses the socket (asked under its own name); a UI program that does not know the wish is asked for the whole frame and the core shrinks it |

Guard: a press that travels (`swipe`, a button `drag`, `hold`, `press`) is refused when it starts on a control that says it is a switch, in the
core (403 with a sentence) and in the runner (before anything is sent). A finger drag makes no press and passes; `--force` is the tester's word.

Scale: the text size is the existing setting `display.size` (`dev config set`); the runner's `set-scale` sets it and puts it back.

## How the pieces cross

The core's queue to the shell (`devmode::input`) carries the new kinds as new `InputEv` variants; over the UI socket they are new `"k"` values
(`wheel`, `pinch`, `drag`, `pointer`, `surface`, `shot`). A UI program that does not know a kind drops it (its reader ends in `_ => None`), so a new
core with an old UI program does nothing for a new verb, and says nothing either: check `dev state` after the first use. The widgets ride in the
raw frame as an optional part (`widgets`, absent when empty).

## What needs the next image, what is a UI-program hot patch

| Part | Core (next image, never a live-core push) | UI program (hot patch) |
|---|---|---|
| wheel, pinch, drag, hold, press/move/release | the route's new kinds, validation, audit, the switch guard | the events and their timing (`devgesture.rs`) |
| chords | accepting the names (`canonical_key`) | the keys they become |
| set-size | the `/v1/dev/surface` route | the surface itself |
| state text | `widgets`, `focus`, `dump` in the answer; joining letters in `build` | joining letters before the frame is sent (so `lines` are whole with an OLD core); sending the widgets |
| small picture | `?scale=` and `?region=` (works alone: the core shrinks the whole frame, which is correct but not faster) | making it small before it crosses (the part that fixes the 4K timeout) |
| runner verbs, evidence | none | none (Python on the developer's computer) |

So after a UI hot patch only (old core): whole lines in `dev state` work at once. Everything else needs the new core as well. The new client
(`iyakki` on the developer's computer) is needed for every new command.

## Tests

Fakes: the core's routes with a made-up device (`tests_devtools.rs`), the wire forms (`served_devmode_tests.rs`, `served_state_tests.rs`), the
gesture plans and the timed queue as pure functions (`devgesture_tests.rs`), the real shell with a recording app
(`shell_devgesture_tests.rs`), the screenshot over real TLS with a stand-in painter (`iyakki-remote/tests/devmode.rs`), the runner with a fake
device (`dist/devtest/tests/test_devtools_verbs.py`). Not run: any of it on a device or in QEMU; that is the lead's step after the image.

## Not done (said in the rows)

* A role for the classic (non-SDK) screens' controls: they are `button` only.
* The focused control is known for classic text fields and for the SDK's `field` and form fields; the multi-line editor and custom widgets do not flag it yet.
* Joining letters is a rule of distances (steps of at most 36 pixels, three or more letters): a row of one-letter chips closer than that would join.
* The test surface is the top left of the real screen, never bigger than it, one size for all displays; it does not change the pixel density.
* Two fingers are a pinch only (no two-finger scroll or rotate).
