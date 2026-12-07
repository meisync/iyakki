# LINUX WINDOW as a tile on the UI SDK: design (F-SDK-962)

Status: design only, written 2026-12-03 (lane DSN). Nothing is built. The owner reads this, says go or changes it, then the build starts.

## 1. What it is

A Linux program with a screen (for example xterm or a text editor from the Linux apps sandbox) already runs in an IYAKKI window today. The shell tile and the SDK app (`iyakki-app-linuxwin`, F-SDK-960) show it. What is missing is the **WASM tile** version and the **browser** version: a tile that runs as a sandboxed module of the UI SDK, and a page in a browser that shows the same window.

For that, the core carries the remote screen to the tile. The tile draws the picture below its status strip, and sends keys and mouse back. The tile never touches the sandbox itself. Only the core does.

## 2. Who can do what

* **Who sees the window:** a person with the full command-line permission (administrators and operators, as today). Nobody else gets a frame.
* **Who starts and stops a program:** the same people, through the tile's Start and Stop, or the chat tools (`window` start and stop). Each one is audited.
* **Who installs the display packages:** an administrator only, one click, as today.
* **Browser viewers:** the same person only. A page in a browser gets the picture by a view token that is unguessable and bound to the person who opened the window, the way the remote page frame does it. Another person with a copy of the link gets nothing.
* **The core:** the one place that holds the socket to the sandbox. It checks the person, the window and the size before it passes a frame or a key on.

## 3. What asks a person

| Action | Asks? | Why |
|---|---|---|
| Install the display packages | Yes (administrator's click) | Downloads from the network, as today |
| Start a program in a window | Yes, the Start button or a chat-tool card | A program of the person's choosing runs |
| Stop a program | No | Stopping is always allowed |
| Keys and mouse into the program | No, per key | Asking per key would make the tile unusable |
| Paste text into the program, copy text out | Yes, each use (the two buttons) | Clipboard stays explicit, text only |
| Sandbox network switch on | Yes (Linux apps page) | Unchanged |

The rule: a key is only sent while the window is the one on screen and the tile holds the focus. Leaving the tile releases every key that is held down, so nothing stays stuck in the program.

## 4. What can go wrong, and what stops it

* **The program or the sandbox dies.** The frame stops. The tile shows "ended" with the reason, and the core closes the session. Nothing restarts itself.
* **The display server does not answer.** A timeout ends the session with a clear sentence. No retry loop in the background.
* **A flood of keys or pointer moves.** The queue holds at most 1024 events; pointer moves are merged. Already in the RFB client.
* **A huge screen.** Screen size is capped (8192 a side, 4096 by 4096 pixels), as the RFB client already enforces. The tile asks the core for a size that fits its area, never more.
* **A bad frame from the server.** Refused, and the session closes. The tile never panics on odd input (already tested with random and corrupted streams).
* **A frame or key crossing to the wrong window.** Each window has its own slot and its own socket inside the runtime folder (mode 0700). The core names the slot in every call; a tile can only reach the slot it started.
* **A browser viewer after the person has gone.** The view token dies with the session, and the frame closes after the idle timeout (the same ten minutes as the remote page frame).
* **Clipboard leak.** Text only, only by the two buttons, at most 64 KB. Pictures and files are never bridged.
* **Stronger choice:** a browser viewer gets the picture only, and no keys, until a second decision says keys from a browser are wanted. The first build sends keys from the tile only.

What stops all of this: the core checks the person, the slot, the focus and the size on every call; a failed check is refused with a code and an audit line, never a silent drop.

## 5. The smallest first build

1. **The core arm, read only.** One window, the picture travels from the RFB client through a new core arm to the tile over the tile ABI. The tile shows the picture. No keys yet. Tested with a fake screen.
2. **Keys and pointer.** The tile sends key and pointer events through the arm, with the focus rule and the key release on leaving. Still only the tile.
3. **The browser view.** Only after 1 and 2 are green, a page in a browser gets the same picture by a view token, read only.

Each step starts with a failing test (TDD rule), then the smallest code.

## 6. The tests it needs

* Frame: a picture within the size cap arrives intact; one over the cap is refused; a rectangle outside the screen closes the session.
* Keys: a key reaches the program only with the focus and the window on screen; leaving the tile sends a release for every key held down.
* Roles: a person without the command-line permission gets a refusal and no frame; the refusal is audited.
* Slots: two windows of two people never cross; a tile cannot name another person's slot.
* Ended sandbox: the tile shows "ended" with the reason; the core releases the socket.
* Bounds: no panic on random bytes at the arm (fuzz-style, as the RFB client has).
* Browser view (step 3 only): a view token from one person is refused for another; an expired token is refused.
* Real run: on a device with the display packages (the Lenovo or the Mac mini 2018), xterm drawn in the tile, one key typed, the picture changes, Stop leaves no process. Not needed for the fake-level build.

## 7. Open questions (at the end, with my pick)

1. **Should a browser viewer be able to type?** My pick: no, not in the first build. Picture only. Keys from a browser come after a separate decision.
2. **Should the Start button ask every time, or only the first time per program?** My pick: every time, because a program of the person's choosing runs each time.
3. **Should two windows be allowed to a browser viewer at once?** My pick: yes, up to the existing limit of four, each in its own slot.
4. **Does a sandbox with the network on need its own ask in the window?** My pick: no new ask; the existing network switch on the Linux apps page stays the only ask. The tile shows "network on" in its strip so the person can see it.
5. **Is a real device run needed before step 1 is called done?** My pick: no. Fake-level tests for step 1 and 2; the real run waits for step 3 so the owner sees one real window at the end.
