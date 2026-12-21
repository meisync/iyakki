# Home swipe: moving between the groups with a swipe

A sideways swipe moves Home to the next or previous group (the tabs: Ask & Create, Build, Media, ...), with a short slide.

## What reads the swipe

* Touchpad: raw multi-touch from evdev (`ABS_MT_*`, per slot), read by the one shared input module (`iyakki-apps/src/touchpad.rs`; the kernel gives no libinput-style gesture events here). With exactly the chosen number of fingers down (three by default, two when chosen), the fingers' mean movement is summed. A swipe is sent once per touch when the sum is at least 18 % of the pad's width sideways and at least twice as far sideways as up or down. A touch that turns vertical (3 % of the width and more vertical than sideways) is a scroll for good, a different number of fingers is another gesture, and the swipe is never sent twice for one touch. Three fingers do not swipe while three-finger drag is on (the drag wins; pick two fingers).
* Touch screen: one finger, in the same touch code that already scrolls (`iyakki-apps/src/touchscreen.rs`): a quick drag at least 140 pixels sideways and twice as far as up or down sends the swipe with the point where the finger landed.

Both become `Event::Swipe { back, at }` (`back` = the fingers moved right; `at` = the start point for a finger, `None` for a pad).

## What takes it

Only the shell, only on Home (`Shell::swipe_event`, `shell_home.rs`), and no app ever sees the event, so apps keep their own gestures. It is refused when: another screen or an app is open (so lists, the model picker and every app dialog are untouched), a menu, dialog, card or pane layout is up, a text field has focus, the volume slider or the dock has the keyboard, the screen is locked or nobody is signed in, or the setting is off. A finger swipe (a touch screen) counts when it began anywhere on Home that is not a control of its own: on the group area (the island, tiles included: a press that travels sideways past the tap slop is a sweep and does not open the tile) or on the empty background up to the very edge; one that began on a control outside the group area (the top bar, the dock, the page dots and arrows) is that control's (owner 2026-12-06, KI-4811; before, only the island counted). The slide is about 0.2 s and is off with reduced motion.

## A new touch is a new gesture (KI-4810, 2026-12-06)

Two things turn the group from a pad: the pad's own sweep (the chosen number of fingers) and, since F-KBD-9985, the sideways two-finger scroll (once per gesture, after 50 scroll pixels). The scroll's "gesture" used to end only after a third of a second without a scroll step, and the momentum after a lift (up to 1.5 s of steps after a fast stroke) counted as steps. So a second stroke that began within about 1.8 s of the first was taken as the rest of the first and did nothing; touching the pad with one finger (a pointer move, a click) stopped the momentum, and after that the next stroke worked. That is the owner's report on the HP ("first sweep works, then I have to move the mouse or click"). It happens whenever the pad counts two contacts while the hand moves: with a two-finger stroke, with three fingers of which the pad counts two, and with three fingers that land more than 40 ms apart.

Now:

* the pad announces a new touch after one that scrolled sideways (`PadOut::ScrollStart`, sent in the stream of the scroll steps as `Event::ScrollPxX(0)`, which the engine never sends as a step), and the shell starts a new gesture there, however soon it follows;
* the two fingers left when a sweep of three lifts unevenly do not scroll (they turned a second page and left momentum behind);
* a third finger landing on a two-finger scroll ends it without momentum (`PadOut::ScrollCancel`);
* when the two-finger part of a touch has turned the page, the pad's own sweep of the same touch the same way is the same movement, not a second page.

A finger kept on a touch screen sweeps back and forth like fingers on a pad: travel back by the swipe distance is a swipe the other way.

## The mouse-like interface of a touch monitor (KI-4811, KI-077)

A USB-C touch monitor whose controller is left in mouse mode after a cold boot speaks only through its mouse-like interface (an absolute pointer with a left button). It used to be a bare mouse: a press when the finger landed, no scroll, no sweep. It is now read as the single-finger touch screen it is (`Device::as_touch`, `poll_devices`): a tap clicks when the finger lifts, a drag scrolls, a held finger drags like a mouse, and a sideways stroke over Home turns the group. While the panel's multi-touch interface speaks, the mouse-like one stays muted as before.

## The sweep trace

`iyakki dev pad trace` (scope `debug`, read only) prints the last 64 decisions, oldest first: the time, what the pad counted (fingers, direction, travel in percent of the pad; for a touch screen in percent of the screen's width), the states of the pad's state machine, and `turned the page` or `ignored: <the exact reason>` (which state of the shell refused, or why the pad sent no sweep: too short, the wrong number of fingers counted, a contact left out as a palm, up-and-down travel). No positions, no keys. The shell (framebuffer and KMS) writes it to `/run/iyakki/ui/pad-trace.json` at most twice a second; the ring is `iyakki-core-local/src/padtrace.rs`.

## The setting

Settings, Keyboard: `A` turns the swipe on or off, `C` picks two or three fingers. The assistant: `keyboard_set` with `home_swipe` (boolean) and `home_swipe_fingers` (2 or 3); it asks the person first like every keyboard change, `keyboard_status` tells the state. Saved as `keyboard.home_swipe` and `keyboard.home_swipe_fingers` (on and three by default; old files load unchanged).

## How an app can opt in later

Not built yet (no app needs it). The plan: a default method on `App` such as `fn swipe(&mut self, back: bool, cx: &AppCx) -> bool { false }`. The shell would offer the swipe to the open app first (not while a dialog is up) and only when the app declares it in its manifest or tile table; an app that returns `true` takes the swipe, anything else is ignored (Home's own swipe never runs over an app). The app must say what it does in its own screen, and a vertical-dominant movement must still reach it as a scroll. Until then an app that wants sideways paging uses the touch screen's two-finger swipe (Ctrl+Left/Right) or its own keys.

## Not proven

Tests use made-up event streams (since 2026-12-06 through a model of the whole path with one clock: a fake kernel, the input thread's pass with the scroll engine, the channel, the main loop and the real shell: `shell_home_realpad_tests.rs`, `shell_home_touchsweep_tests.rs`). The distance, the dominance rule and the slide's feel need a real trackpad (the Lenovo and the MacBook Pro have one) and a touch screen.

Pinch (F-KBD-24): the same trace also gets two lines for a two-finger pinch on the touch screen or the touchpad, `pinch: started on browser` when the fingers begin and `pinch: zoom 1.4x on browser` when they lift (the scale since they landed, the app in front; never a position).

## Two and three fingers on a touch screen (2026-12-17)

Two or three fingers whose middle moves sideways by at least 10 percent of the screen's width (and 160 pixels) turn the groups of Home like one
finger does (rows F-DISP-16 and F-DISP-17; the setting is Settings, Keyboard, "Two and three fingers swipe on a touch screen", or the chat
tool `keyboard_set` with `touch_multi_swipe`, on by default). Fingers that move the same way are never a pinch; a pinch needs the spread to
change by 10 percent and by 5 percent of the screen's width. `iyakki dev pad trace` says `touch screen, two fingers right, N% of the screen's
width: turned the page`, or why a swipe did not turn it. The one-finger distance is unchanged (KI-37980: the owner judges by feel).
