# Switch between mini PCs from one master PC (plan, 2026-12-01)

Status: plan, from the owner's request: "connect multiple IYAKKI mini PCs to a master IYAKKI PC, so the user on the master PC with a display can switch between the
mini PCs that have no display." Answer to the owner's follow-up: **only the display is shared in the first version; the keyboard and the mouse are the master's and are
sent to whichever machine is shown.** Matrix rows: `F-FLEET-19` to `F-FLEET-23`, `F-FLEET-32`, `F-FLEET-33`, `F-FLEET-44` to `F-FLEET-46` (their state is in FEATURES.md; the real run F-FLEET-23 has not been done).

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

4. (2026-12-06, lane machines-host) A key or a tap that came from the master never answers a hard-ask card ON THE HOST: it is handled as input
   from another computer, the rule developer-mode input already follows. A person who drives a host from a master can sign in, type and click,
   but a hard ask of the host (pairing, who may see its screen, an SSH login, a restart card) is answered at the host. Should the master's person
   count as "the person at the device" once the host approved that master? (Built: no. A host with no screen of its own cannot answer its first
   card at all: that case needs an owner decision and is row F-FLEET-45.)

## 6. Built on 2026-12-05 (lane fleet-switch, owner: "let us try") and what is left

Slices 1 to 4 are written and tested on fakes and on a real loopback socket between two cores in one process; slice 5 is a run on two machines and has NOT been done.

| Slice | Where | What runs in tests |
|---|---|---|
| 1 roles and the card | `crates/iyakki-agent/src/fleet_hub/display.rs` (`display_host_set`, `display_approve`, `display_revoke`, `display_prune`), tools `machine_host` | host role off refuses; first view waits for approval on the host (card with name and fingerprint); approval kept across a restart; unpairing, leaving or the role off end the view at once |
| 2 frame link | `fleet_display.rs` (tiles, `Framebuffer`, `TileQueue`, `LinkMonitor`) and `display_pull` | tiles through a real loopback socket, sealed with the group key and bound to the request nonce; a dropped link is `Lost` with words and the last picture is kept; idle view stops after 30 s |
| 3 input routing | `fleet_display.rs` (`InputRouter`, `InputEvent`) and `display_input` | master chords Ctrl+Alt+Home (back) and Ctrl+Alt+S (switcher; M was the shell's next-display chord) are never forwarded and release the held keys; typed text never reaches an audit line, a `Debug` text or a preview |
| 4 switcher | `iyakki-ui-sdk` `machines.rs` + `machinesview.rs`; tools `machines_list`, `machine_show`, `machine_back`, `machine_host` in `fleettools.rs` | widget tests at four sizes with the in-memory port; the tools on two assistants |

### Built on 2026-12-05 by lane fleet-core (second pass, still fakes and loopback only)

| Piece | Where | What runs in tests |
|---|---|---|
| Real host screen and input | `crates/iyakki-remote/src/fleet_screen.rs` (`SessionScreen`, `SessionInput`, `attach`) | the picture file of an `iyakki-ui` session read as damage rectangles; the master's events as the session's `Op::Input` through the broker (its account rules hold); a real two-hub loopback run with the program played by the test (`tests/fleet_screen_real.rs`); a typed canary is in no audit line and no `Debug` text; a program that ended is "no picture", never a frozen last frame |
| Pull thread | `Hub::display_lease` / `display_poller_running` | runs only while a screen asks for the picture (lease of 3 s, renewed by each ask); a closed pane costs the network nothing |
| What the screens are handed | `FleetApi::machines_data/act/picture/send/preview` and the five `ServicesHandle` calls of the same names (served over the UI socket, `gen_services.py`) | every change asks the core with the same words as the chat tools; back and the lease never ask; typed text is in no audit line |
| The pane | `iyakki-ui-sdk` `MachinesView` (picture fills the pane, keys, pointer and wheel go to the shown computer, the card for a master that asks to see THIS computer), `iyakki-apps` `CoreMachinesPort` (holds the master's `InputRouter`), SAMPLE pane `Machines` | widget, port and SAMPLE tests on the in-memory port and on real hubs |

**Chords, checked against the shell (2026-12-05).** Ctrl + Alt + M is the shell's own "move the app to the next display" (`panes::chord_from_name`), so the proposal clashed. The master's chords are now **Ctrl + Alt + Home** (back to this computer; the shell has no Home chord) and **Ctrl + Alt + S** (the list of computers; `S` is reserved by `iyakki_shared::views::custom_key_ok`, so a person cannot pick it as their own view-step key either). `iyakki-compose::fleet_chords_free` fails if either ever clashes.

### Not built (the lead builds and delivers these)

**Update 2026-12-06 (lane machines-host): items 1 and 2 are built except a host with no display (F-FLEET-45) and the tile (F-FLEET-33); of item 4 a finger works as the first mouse button; item 3 is row F-FLEET-44; item 5 is still a guess. Section 7 says what exists now and how to run it.**

1. The program side of the host: the session whose picture and input `fleet_screen::attach` is given. A headless host needs the headless draw target of mode 2 (open question 1), and the host's own sign-in screen is not a session: until the program draws one, a host with nobody signed in says "no picture to show right now". Protected-field rectangles are not reported by the program yet (`SessionScreen::with_secrets` takes the probe), so no rectangle is blank in a preview and the master does not draw the lock.
2. The core calling `fleet_screen::attach` at start (it needs the session id and account of the signed-in person) and installing the poll lease; the Machines pane as its own tile (it is the tab Machines of the SAMPLE tile today: `apps/sample.rs` builds `SampleApp::with_machines(CoreMachinesPort)`).
3. **Compression**: tiles are raw RGBA (16 KiB each, three per batch). Measure on the real LAN and add a codec if a full frame takes more than a second.
4. Touch input, the right button's drag, key repeat, a layout other than US for the key names (`fleet_screen::key_name` maps the physical key to the US key).
5. The wheel direction (`Scroll(dy)` with the SDK's "positive = towards older content" turned into a negative `dy`) is a guess until a real run.

### Checklist for F-FLEET-23, the real run on two machines (Manual needed; Test stays below 100 until it is done)

Machines: host = Mac mini 2018 (or any paired mini PC), master = the Lenovo or the AMD PC. Both on the same build with the items above delivered. Never run `dev` commands against a device without the owner's go-ahead.

1. Pair the two (`fleet_pair`), check `fleet_status` shows both `up`. On the host: `machine_host on` (card), on the master `machines_list` shows the host `up`.
2. `machine_show <host>` on the master: the card asks; the answer says the host has to approve. On the host a card names the master and its fingerprint (compare with `fleet_status`); approve. Show again: the host's screen appears on the master within two seconds; the host's own sign-in screen is shown when nobody is signed in.
3. Type the host's password on the master's keyboard at the sign-in: it must be accepted, must NOT appear in `session_log`, the audit lines of either machine or the Machines preview of the host (the field is black in the preview).
4. Type and click in an app on the host; check the keys go to the host only. Press Control + Alt + Home: the master's own screen returns, no key stays stuck on the host (hold Shift while pressing the chord and check).
5. Open the switcher (Control + Alt + S): the preview of the host is small and live only while the switcher is open (the host's view stops after 30 s with no pull).
6. Pull the network cable of the host for 10 s: the master says in words that the host is not answering and keeps the last picture marked old; reconnect: it comes back by itself, or after Try again.
7. Unpair (`fleet_pair remove` on the master or `fleet_leave` on the host): the host drops the approval and the view at once; the master's list no longer shows it.
8. Record the machine names, the image number and what took how long (first frame, full frame on the LAN) in the F-FLEET-19..22 notes, then Test may rise to 70 per row and F-FLEET-23 can take Test 100 only if every step passed.

## 7. How to run it for real (built 2026-12-06, lane machines-host; the run itself is still open: F-FLEET-23)

### 7.1 What changed so two real machines can do it (F-FLEET-32)

| Piece | Where | What it does |
|---|---|---|
| The tap of the host's own screen | `crates/iyakki-shell/src/screentap.rs`; two calls in each display loop (`backend.rs` framebuffer, `backend_kms.rs` several displays) | after the loop put a picture on the machine's screen, exactly that picture goes into the picture file the core named (`iyakki_websession::frame`, mode 0600), with the rectangles of the protected fields beside it (`frame::Note`, written between the two sequence numbers). At most 15 pictures a second, 1 for a preview, and only while the core renews a 3 second lease; 10 seconds after the last look the file is emptied. It is the finished frame of the real screen: the sign-in screen when nobody is signed in, a locked screen as locked, a password box as its dots. |
| The mirror session | `iyakki-websession` (`Op::Mirror`, `Op::MirrorRate`, `Broker::open_mirror`, account `@display`, which no person can have) and `iyakki-ui-bin/src/websessions.rs` (`mirror_command`) | the core queues "mirror your own screen" with a single-use token; the program's worker redeems it, starts the tap, and hands it the rate and the master's input. One mirror at a time; not counted as a browser window; nobody is signed in by it. |
| The core's screen source and input sink | `crates/iyakki-remote/src/fleet_screen.rs` (`HostScreen`, `HostInput`, `attach_host`) and `iyakki_core::fleetboot::attach_host_screen` (called by the core's start-up) | the mirror is opened when an APPROVED master first looks (never for a master that still waits for the card), opened again by itself after the program restarted, and told the rate about once a second. A look that finds an old picture waits (bounded) for a fresh one; no program or no drawing is "no picture to show right now", never a frozen one. The picture file is read once per new picture, not once per tile. |
| Input | `HostInput` -> broker -> `screentap::push_input` -> `Shell::handle_remote` | the master's keys, text, pointer, wheel and finger (a finger is the first mouse button: taps and drags) reach the host's REAL screen, only while the lease runs. They are handled as input from another computer: they never answer a hard-ask card. What was typed is held until the next beat of the display loop and nowhere after; a view that ends lets go of every modifier and mouse button the viewer held (`InputSink::release_all`), also when its link died. |
| Audit | `fleet_hub/display.rs` | `display.input.start viewer=NAME` once per view and `display.input.stop viewer=NAME events=N` when it ends (and the same with `host=NAME` on the master): names and one number, never a key, a text or a line per key. `display.screen.open` for each mirror. |
| Never trapped | `Hub::display_send_queued`, `display_back`, `display_peek_cached`, `FleetApi::machines` | nothing on the path of a key waits for the network: input is queued and sent by a thread of the view, a lost link refuses input at once with a sentence that names the chord, coming back tells the other computer in the background, the list and the previews are read from what the hub holds. Control + Alt + Home is decided in the port before anything is sent. |
| The size on the wire | `fleet_display::Tile::pack`, `fleet_screen::changed_parts` | a tile is packed as runs of one colour when that is smaller (a flat 1080p screen: under 64 KiB instead of 8 MiB) and a batch carries up to 96 tiles; damage is the parts that changed, cell by cell, not one rectangle around all of it (the sign-in screen draws a moving ring on every frame: one rectangle around it was most of the screen, every frame). |
| Coming back by itself | `Hub::display_poll` | a view the host dropped (idle, or the host restarted) is opened again once per failure when the host still approves this master; the last picture stays on the master until the new one arrives. A withdrawn approval is NOT asked again by itself. |
| Who decides | `Hub::display_approve` | while a master is shown this screen no further master is approved (a computer that watches cannot widen who watches). The "Trusted dev computer" switch has no say in the first view (a test pins it). |
| The master's own session | hook `machines-view` (`sessionend_hooks.rs`) | a sign-out on the master ends the view, so the next person never finds it. |
| The page | `iyakki-ui-sdk` `MachinesView` | the person's own switch `Share this screen` / `Stop sharing this screen`, the line "NAME sees this computer's screen now and can type on it", a finger or button let go outside the picture is still released on the shown computer. |

**Chords (kept, checked 2026-12-05 and again 2026-12-06).** Control + Alt + Home returns to the master; Control + Alt + S opens the list. Both are decided on the master (`iyakki_shared::fleetdisplay::InputRouter` in `CoreMachinesPort`), are never sent, and work with a dead link. `iyakki-compose::fleet_chords_free` fails if either clashes with a shell chord.

**Tested how (2026-12-06).** Fakes, a real shell drawn into memory, the real UI socket and real loopback sockets, all in one process on the build host: `iyakki-shell::shell::screentap_tests` (3: the file is the shell's own sign-in screen pixel for pixel, the password box is reported and shows dots, rate and lease, sign-in typed through the tap), `iyakki-ui-bin/tests/socket_shell_hostscreen.rs` (the whole chain with a real shell: the master holds one of the pictures the host's sign-in screen showed a moment ago, pixel for pixel, the sign-in is typed from the master, the master then holds the host's desktop, the password is in no audit line, no file and no frame), `iyakki-remote/tests/fleet_screen_real.rs` (the program played by a thread: a mirror only after the approval, a restart of the program, the role given up), `iyakki-agent::fleet_hub::display::tests` (dead link, lost link, trusted dev, input audit, preview cache, sign-out), `iyakki-agent::fleet_display::tests` (packed tiles), `iyakki-apps::apps::machines_port::tests` (the keyboard returns within a second on a link that swallows everything; red on the old code after 27 seconds). NOT tested: a framebuffer or a KMS display (the two calls in each loop are compiled, never run on a display), two machines, a LAN, a real keyboard, touch on a real panel.

### 7.2 What the lead delivers, in this order

1. One build of this branch for both computers (the core AND the program `iyakki-ui` are both changed: `Op::Mirror` is a new command, so an old program beside a new core would not understand the core's queue). Boot-test the image in QEMU first (the rule for every image).
2. Deliver to the Lenovo (host) first, then the Mac mini 2018 (master). After each: `iyakki dev info` and `iyakki dev state` answer, the sign-in screen is drawn, SAMPLE opens and its tab Machines draws the list.
3. Both in developer mode and paired with this PC as `lenovo-ssd` and `macmini-disk` (or pass other names to the kit). Both on the same switch; the fleet channel's port open between them (Settings, Fleet shows the address; the firewall rule of the Lenovo was still open on 2026-12-01).
4. A person at each computer for the first run: the host's card is pressed AT THE HOST.

### 7.3 The run

`dist/devtest/machines-run.sh` prints the checklist (nothing is sent). `dist/devtest/machines-run.sh --go [--master NAME --host NAME] [--steps 2,6]` runs it: the kit reads `dev info`, the screen state and screenshots of both computers, opens SAMPLE and its Machines tab, waits for what each step expects, times it, scans `dev logs --system` of both for a test string the person typed, and writes `~/iyakki-work/machines-run/<time>/report.md`, `results.json` and the screenshots. It never presses Allow, Deny, Show, Share this screen or Stop sharing, never types into the shown computer and never types a password; those are printed as the person's steps and the kit waits. Its pure parts have unit tests (`python3 -m unittest dist/devtest/tests/test_machines_run.py`).

The steps are the checklist of section 6, with these differences since 2026-12-06:

* Step 1: the host role is the button `Share this screen` on the host's Machines page (the chat tool `machine_host on` still works).
* Step 2: nothing of the host's screen is drawn or sent before the card on the host is answered. The host's page then says "NAME sees this computer's screen now and can type on it".
* Step 3: the password box of the host shows dots on both screens; the audit of the host has `display.input.start viewer=MASTER` and, after the view, `display.input.stop viewer=MASTER events=N`, and nothing else about the keys.
* Step 4: hold Shift while pressing Control + Alt + Home, then type on the host: no capitals. A hard-ask card on the host cannot be answered from the master: the host says it needs a press at the device.
* Step 6: with the cable pulled the master says the host is not answering within about 6 seconds, keeps the last picture, refuses keys with a sentence that names the chord, and Control + Alt + Home returns at once. After the cable is back the picture returns by itself; if the pull lasted more than 30 seconds the host has dropped the view and the master opens it again by itself (no new card).

What to write down: the first picture time and the time of a full frame at 1920 x 1080 and at the Lenovo's panel size (flat parts are packed as runs; a part that does not pack is raw: a wallpaper of 1080p is about 500 tiles; F-FLEET-44 if it is too slow), the wheel direction, the touch behaviour, anything that does not look like the host's own screen.

### 7.4 Not built (new rows, 2026-12-06)

* F-FLEET-44: a codec or scaling for parts of a screen that do not pack as runs (photographs, video, wallpapers), decided after the times of the real run.
* F-FLEET-45: a host with NO screen of its own: a draw target without a framebuffer for the program's main shell, and how its first card is answered (owner decision, section 5 question 4).
* F-FLEET-46: the state "asleep" (a member that announces it goes to sleep, and waking it from the master); today a sleeping computer is "not reachable".
* F-FLEET-33 (existing): Machines as its own tile and the chord from anywhere; touch scrolling with two fingers, key repeat checked on hardware, a non-US layout for chord keys.
