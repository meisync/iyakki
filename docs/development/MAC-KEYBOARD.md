# Mac keyboard behaviour (owner 2026-12-16: "he wants to work like a Mac")

On an Apple keyboard the kernel delivers Command as Super/Meta (evdev 125/126) and Option as Alt (56/100); the driver option `swap_opt_cmd` swaps the two. The key reader (`crates/iyakki-apps/src/input.rs`) and the input profile (`crates/iyakki-shared/src/inputprofile.rs`, state in `crates/iyakki-apps/src/inputprofile.rs`) already exist: Settings -> Keyboard -> Input profile is Automatic (Mac when an Apple keyboard or trackpad is listed in `/proc/bus/input/devices`, vendor 05ac/004c or an Apple name), Mac or PC, saved per person as `keyboard.profile` (F-KBD-19). The "Mac keyboard behaviour" switch of the brief IS this profile: no second switch was added. Automatic is the default ON for Apple keyboards, PC elsewhere; the chat tool and the page are the existing keyboard settings ones.

## The map (Mac profile; PC profile changes nothing)

| Keys | Result | State |
| --- | --- | --- |
| Cmd+letter | Ctrl+letter for the tile: C X V A Z F S N T W L R ... (Cmd+Shift+letter is Ctrl+Shift+letter, so Cmd+Shift+Z is redo) | done (F-KBD-19) |
| Cmd+Q | dropped: nothing quits (and never signs out) | done; closing the app tile instead is planned (F-KBD-9990) |
| Cmd+Left / Right | line start / end (Home / End) | done |
| Cmd+Up / Down | document start / end (Ctrl+Home / Ctrl+End) | done |
| Cmd+Backspace | delete to line start | done |
| Option+Left / Right | word jump | done |
| Option+Backspace | delete word before | done |
| Option+Delete | delete word after | new 2026-12-16 |
| Cmd+Tab, Cmd+Shift+Tab | pane ring (same as Ctrl+Alt+Tab) | done |
| Cmd+` , Cmd+Shift+` | same ring | new 2026-12-16 (one ring: windows of one app are not a separate ring yet) |
| Ctrl+Cmd+Q | LOCK the screen (as macOS) | new 2026-12-16 (was sign out) |
| Ctrl+Shift+Cmd+Q | sign out (confirm card) | new 2026-12-16 |
| Ctrl+Cmd+L | lock (also Ctrl+Option+L when the swap does not reach the keyboard) | done |
| Ctrl+Cmd+S | screen saver now | done |
| Cmd+L | the browser's address bar (never the lock chord) | done |
| Gemini voice start | Ctrl+Alt+V (Control+Option+V) while the stored key is the default; a key picked in Settings always wins | new 2026-12-16 |

PC profile: Super+L lock, Ctrl+Win+Q sign out, Super+V voice start (unchanged). The Home hint line shows the names of the profile in use.

## The voice start key

Command is Super on an Apple keyboard, so the default Super+V would start the assistant when a Mac user presses Cmd+V to paste. The stored default (`Super+V`) therefore means "the keyboard's default": `iyakki_shared::geminilive::effective_key` turns it into `Ctrl+Alt+V` while the profile is Mac. In the Mac profile the voice chord is compared with Command/Option by their print (the driver swap is undone), and any Super-only chord (with or without Shift) never fires there: Cmd+V and Cmd+Shift+V stay paste. Settings -> Gemini voice lists Super+V, Super+G, Ctrl+Alt+V, Ctrl+Alt+G, Super+Shift+V and Ctrl+Shift+Space (no Super), and the row says why the default differs on a Mac keyboard. No microphone key is offered: the kernel keymap has KEY_MICMUTE (mute), not a "start" key.

## Not done in this slice (planned, F-KBD-9990)

Cmd+, (open Settings), Cmd+Space (launcher), Cmd+Q closing the app tile, Cmd+1..9 (tabs), Cmd+Shift+3/4 (screenshot tool), Ctrl+A / Ctrl+E line start/end, Fn+Backspace forward delete, Cmd+Delete, Cmd symbols in the hints inside apps, Option+Up/Down. Each needs a shell or app event the key reader does not have yet (Settings open, launcher open, close tile, tab index), so the design is: add `Out::Shell(ShellKey)` to the table, one test per line in `iyakki-agent::inputprofile::tests`, one reader test per line in `input::profile_tests`.

Natural scrolling is its own switch already (Settings -> Keyboard, "Trackpad natural scrolling", `trackpad_natural`; the Mac profile starts with it on). Media, brightness and volume keys (F-KBD-01..04) are untouched.

## Try on the MacBook Pro 14,1 (`mbp-14-1`) after the next pack

1. Settings -> Keyboard: Input profile Automatic shows "Mac (Automatic: an Apple keyboard ...)".
2. In a text field: Cmd+V pastes, Cmd+C copies, Cmd+Shift+V does not start the assistant.
3. Settings -> Gemini voice (answer the consent card, switch on): Control+Option+V starts a session; the row says Ctrl+Alt+V and why. Press with Option swapped (Settings -> Keyboard swap) too.
4. Ctrl+Cmd+Q locks; Ctrl+Shift+Cmd+Q asks to sign out; Option+Delete deletes the next word; Cmd+` moves to the next pane.
