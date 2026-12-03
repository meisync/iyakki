# Switch between mini PCs from one master PC (plan, 2026-12-01)

Status: plan, from the owner's request: "connect multiple IYAKKI mini PCs to a master IYAKKI PC, so the user on the master PC with a display can switch between the
mini PCs that have no display." Answer to the owner's follow-up: **only the display is shared in the first version; the keyboard and the mouse are the master's and are
sent to whichever machine is shown.** Matrix rows: `F-FLEET-19` to `F-FLEET-23`, all `planned`.

## 1. What the person sees

A Machines switcher on the master (a key chord and a tile): the master itself and each paired mini PC, each with a name, a state (up, asleep, refused, not reachable) and a
small live preview. Picking one shows that machine's own screen (its own sign-in, its own apps) in a pane or full screen on the master. A chord returns to the master. The
master's keyboard and mouse drive the shown machine; nothing else leaves the master.

## 2. How it is built from what exists

| Need | Reused | New |
|---|---|---|
| Pairing and trust | fleet pair group and signed records (F-FLEET-01), developer-mode pairing keys | a role: `display-host` (the mini PC) and `display-viewer` (the master); a mini PC accepts a viewer only from its pair group, and only after a card on the mini PC's own first pairing |
| The picture | pixel stream of `iyakki-ui` (REMOTE-CLIENT-MODES-PLAN.md, mode 2: shared-memory frame plus damage rectangles) | a viewer client on the master that draws the frames in a pane (a `RemoteScreen` in the SDK, over the core, never a socket in the app: the core rule) |
| Input | `session.input` messages (key, text, mouse, wheel, touch, size, clipboard) | the master's input router: the shown machine gets the input; a secret field on the mini PC is typed on the master's keyboard but never logged or previewed |
| Previews | frame_ready at a low rate | one small frame per machine, only while the switcher is open |
| Approvals and audit | core approvals, audit by names only | a hard-ask card on the mini PC for the first view of each master, and an audit line on both ends: `display.view.start/stop` (names, never the picture) |

## 3. Rules

* The core asks for the permission and logs; the SDK page never opens the network (UI-BOUNDARY.md).
* A mini PC with nobody signed in shows its sign-in screen; the master's person signs in with the password there. The password is typed, never remembered by the master.
* Only a machine of the pair group can be shown; unpairing removes it from the switcher at once and ends a running view.
* Idle: a view that nobody looks at (switcher closed, another machine shown) stops sending frames.
* Never a silent failure: a machine that does not answer shows why (asleep, not reachable, refused, the link is too slow) and a button to try again.
* No keyboard or mouse hardware of a mini PC is shared in version 1 (the owner's answer); no sound, no clipboard, no files (later, each its own hard ask).

## 4. Slices (test first, each its own row)

1. **F-FLEET-19 roles and the card.** A pair-group member takes the role `display-host`; a viewer must be a member and be approved once on the host. Tests: a non-member is refused, an approval is audited, unpairing ends the role (pure state tests, then a real-socket test on loopback).
2. **F-FLEET-20 the frame link.** A host serves its session frames to one approved viewer over the paired encrypted channel; the viewer reassembles damage rectangles. Tests: golden frames through a real local socket; a dropped link is reported, not frozen.
3. **F-FLEET-21 input routing.** The master sends key, text and pointer events to the shown machine; chords that belong to the master (switch back) are never forwarded. Tests: a table of chords, a secret-field test that nothing is written to the audit or the preview.
4. **F-FLEET-22 the switcher on the SDK.** The Machines pane (list, state, preview, switch, back), touch and keyboard, three sizes. Tests: widget goldens at three sizes with the in-memory port, finger tests; a chat tool `machines_list` and `machine_show` (the second asks).
5. **F-FLEET-23 a real run.** Two machines (the Mac mini 2018 as host, the Lenovo or the AMD PC as master): switch, type, return, unpair, pull the cable. Test 100 only after this run.

## 5. Open questions for the owner

1. Is the first host a headless machine (no monitor at all)? A machine with no GPU output needs the headless draw target of mode 2; a machine with a monitor can mirror it. (Plan: headless first.)
2. How many mini PCs at once on one master (plan: 8, one shown full size, the rest as previews)?
3. Should a signed-out mini PC be shown at all, or only after someone signed in on it earlier? (Plan: shown, because the sign-in is the point.)
