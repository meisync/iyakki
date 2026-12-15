# Master and host pairing: what exists, what is proven, what "world-class" needs (2026-12-07)

Status: audit written 2026-12-07 (lane fleetwc) from the owner's request: make master/host pairing world-class and let the master delegate work to hosts. Sources read: [FLEET-AND-MODEL-ROUTER-PLAN.md](FLEET-AND-MODEL-ROUTER-PLAN.md), [MULTI-MACHINE-SWITCH-PLAN.md](MULTI-MACHINE-SWITCH-PLAN.md), [FLEET-WORK-DESIGN.md](FLEET-WORK-DESIGN.md) and [FLEET-WORK-API.md](FLEET-WORK-API.md) (names only), every `F-FLEET-*` row in FEATURES.md (58 rows), KI-5920 to KI-5923, README "Linking computers".

The honest summary: nearly all of the code exists (Impl 100 on most rows) and was run only on fakes, loopback sockets and in-process harnesses (Test 50 to 70 at most). **Nothing here has ever completed between two real IYAKKI computers.** The first real attempt on 2026-12-07 (HP as master, Mac mini as host) stopped at the first step: Create fleet was refused (KI-5920). Words below that say "tested" mean fake or loopback unless "real" is written.

Test kinds used in the table: **fake** = in-memory port or fake `Os`; **loopback** = real sockets in one process on the build host; **real** = two real computers (none yet).

## 1. Capability table

| # | Capability | Coded (rows) | Tested how | Missing | World-class version needs |
|---|---|---|---|---|---|
| 1 | Pair with a 9-digit code | Create a fleet, make a one-time join code (10 minutes, works once), join with address + code + name, request waits for an administrator (F-FLEET-01, 07, 09, 09a). Settings, Fleet (experimental); chat `fleet_pair`. Code is shown only on the screen, never in the audit. | fake page (`fleet_tests`, 105 pass in the crate), loopback hubs (two real nodes). Real: **refused at the first step** on the HP (KI-5920: `denied (no_card)` when Create was pressed by `dev input`). Whether a person's own press shows the card is **not known** (needs the owner). | The first real pairing. Nothing finds the other computer by itself: the joiner types an IP address and port. | Fewest taps: the master shows the code and its address as one line (and as a QR for the phone); the host picks the master from a list found on the LAN (mDNS exists in the swarm crate but is not wired to this page: after the gate), types only the 9 digits. Plain words on every refusal (done in this lane for core refusals). Code expiry shown as a countdown. Wrong code three times: the offer closes. |
| 2 | Approve on both screens | A card on the master (`fleet.manage`, `fleet.join`: hard asks, a card per pairing) and an administrator approving the request with both fingerprints shown ("approve only if the other computer shows the same"), then the joiner accepts (F-FLEET-01, 07). Hard asks are by design answered only by a person's press at the device, never by a paired computer's input (KI-3972). | fake (cards answered by the test), loopback. Real: not run. | KI-5920: the refusal text on this path was the generic `no screen to ask on` although a screen exists; the dev-input marker is not set on the Settings page path or the card has no route there (a core question, not changed here). | Both screens show the same short words (four words or a 6-digit number, not only a hex fingerprint) so a person compares by eye; the card says which computer is asking and from which address; a decline says "nothing changed". |
| 3 | Master sees the host's screen | Roles `display-host` and viewer, approval of each master once on the host, damage-rectangle tiles pulled by the viewer, sealed with the group key; the host program mirrors its own screen incl. sign-in screen; the Machines switcher (SDK `MachinesView`), chat `machines_list`, `machine_show`, `machine_back`, `machine_host` (F-FLEET-19 to 22, 32). | fake + loopback + a real shell drawn into memory (pixel-for-pixel test of the sign-in screen through the whole chain). Real: **not run** (F-FLEET-23 still planned 0/0, Manual needed). On 2026-12-07 the Machines page was not on the test machines at all (held commits, F-FLEET-33 Impl 10). | Machines as its own tile and a shell-wide chord (F-FLEET-33); the real run; the wheel direction and touch are guesses. | One tap on the host's name in the master's list; first picture under 2 s; the last picture kept and marked old when the link breaks; keyboard stays the master's unless the host's person allows it. |
| 4 | Shared-screen notice and stop button | The host's own `Share this screen` / `Stop sharing this screen` buttons and the line "NAME sees this computer's screen now and can type on it" on the Machines page; audit lines `display.input.start/stop`. | fake (SDK view tests), loopback. Real: not run. | A notice that is visible on every screen of the host (not only on the Machines page), e.g. a top bar badge with Stop. Not a row yet (to be opened after the gate; shell change). | A coloured, always-on-top badge on the host with `NAME is watching` and a Stop button that works with one tap and a chord; the badge cannot be hidden by an app. |
| 5 | Delegate a build or test run to a host | The work ledger on the master (append, fsync before any answer), push, pull (`want_work`), DAG with required/optional/on-failure edges, limits, quiet hours, drain before update (F-FLEET-24 to 29, 34 to 37, 40, 41); jobs run as Kubernetes Jobs in the host's own namespace `dev-<computer>` after a card on the host, with the source commit as a Git bundle over the fleet channel (F-FLEET-18, 31, 42 to 44, 47). Chat `fleet_work`, `fleet_assign` (asks), `work_namespace`. Older path: task assignment with Git bundle hand-back and integration (F-FLEET-03, 05, 06, 11 to 14). | fake and loopback (`iyakki-work-model`, hub tests, a fake `KubeAccess`). Real: **not run** (F-FLEET-38 planned 0/0). On 2026-12-07 `dev work digest` answered "no fleet work to read" because no fleet could be made. | KI-5922: no `iyakki dev` command starts a run or submits an item, so the lead cannot trigger a delegation from this PC. By decision D-IDE-152 that command is built **after the alpha.15 gate**. The real run on two machines. | From the master: "Run the tests on host B" in one tap or one sentence; the host's card says what, from whom, how long; the host person can set "always for this master". Picks the host by free memory and models (the router, F-ROUTER rows, is separate). |
| 6 | Progress back | Heartbeats (disk, load, memory, tasks, models) every 10 to 30 s shown on the IDE Board strip and the Fleet page; item state in words ("Fleet work" group on the page); log bytes sent in chunks with a digest and kept on the host until the master has them (F-FLEET-02, 17, 39, 43, 45); status in `fleet_status` and `dev work status|digest|watch` (read-only). | fake, loopback, restart of the host in a test. Real: not run. | A progress bar or percent for a run (state words only); a push to the phone when it ends (notifications exist as a platform feature, not wired to fleet work). | A live line "Building on B: step 3 of 7, 2 min", a notification when done or failed with the first failing line, log one tap away. |
| 7 | Host offline or lost | A member silent for N heartbeats is "lost"; its running tasks are requeued; a late result for a finished item is dropped; leases expire and the item runs again elsewhere; a stale result is refused (F-FLEET-04, 12, 26, 38 step 7); the display link says "not answering", keeps the old picture and reconnects by itself. | fake and loopback; the cable pull is **not** tested on real machines. | The Fleet page showed only the chip `lost` and the last numbers with no explanation (fixed in this lane: item 2 in section 4). A person is not told which of their items were requeued. | Plain words: what happened, what is being done (requeued to whom), what to check (power, network), and a Try again button; the same sentence in chat. |
| 8 | Revoke and forget | A member can leave; an administrator removes another member and the group key rotates; a removed key stops working at the next message; unpair ends the display approval at once (F-FLEET-01, 19). Chat `fleet_leave`, `fleet_pair remove`. | fake and loopback. Real: not run. | A "forget this computer" for a member that is dead and can never answer (the remove path may wait on it: unproven); a clear card saying that open work on that member is cancelled. | Remove works with the other computer off; the card lists what stops (open items, display approval); the removed computer, when it returns, says plainly "this computer was removed from the fleet". |
| 9 | Audit | Every fleet action is a capability-checked core call and audited by name, never by value (a join code, an address and a key are not in it); display input start/stop with an event count; fleet audit shown by `dev logs --system`. | fake audit-log assertions (join test pins "names the action, never the code"). | A page that lists "who did what to this fleet" in words, readable by the person. Not a row yet. | A history list on the Fleet page (paired, approved, removed, work sent, screen watched, by whom and when), exportable. |
| 10 | Chat tools | `fleet_status` (free), `fleet_work` (free reads and role switches), `fleet_pair`, `fleet_assign`, `fleet_receive`, `fleet_leave` (all ask), `machines_list`, `machine_show`, `machine_back`, `machine_host`, `work_namespace` (F-FLEET-09, 22, 44). | fake tool tests (specs and asks pinned in `fleet_tests`). Real: not run. | `fleet_assign` from the page tool path answers only "sent from the page"; an agent-run command (D-IDE-152, after the gate). | Every button on the Fleet page has a tool of the same name and the same card. |
| 11 | Phone view | None found: no fleet or Machines view in `iyakki-connect` or the remote web client sources. Not a row. | none | Everything. | The phone shows the fleet list, state, progress and a Stop button, and answers cards that a person may answer remotely (never hard asks). Needs an owner decision and a new planned row after the gate. |

## 2. What is shaky even where it looks done

* The two test machines run base images alpha.12 and alpha.11 with hot-patched core and screen program (KI-5921, lead correction): a real run must start by reading the patch id, not the image name.
* KI-5923: several lanes use the same two machines through `dev input`; typed text landed in the wrong app. A pairing run needs the two machines to itself.
* All "Test 50" values here are the ceiling for fakes. No row may rise before a real run; this lane raised none.
* The Impl numbers are a statement about code written, not about it working on hardware.

## 3. Ordered work list

Marked: **before gate** = small, no core call change, no new planned row; **after gate** = anything else.

| # | Work | When |
|---|---|---|
| 1 | Plain words for a refusal of the core on the Fleet page (`no_card`, `card_declined`, `not_granted`, `revoked`) | before gate (done, section 4) |
| 2 | A member that is lost says what it means, what to check and that its work goes back to the queue; shows its last numbers labelled as last | before gate (done) |
| 3 | `refused` and "not heard yet" members explained in words | before gate (done) |
| 4 | Owner run of Create fleet at the HP: the exact tap sequence in section 5, to learn what KI-5920 really is | before gate (owner, no code) |
| 5 | Same plain words on the older page `crates/iyakki-apps/src/apps/settings_fleet.rs` (it still says `no numbers yet`) | before gate, small; not done here (the lane's four items were used) |
| 6 | Fix KI-5920: the dev-input marker on the Settings path so the refusal names a press at the device, or a card route for `fleet.manage` from the page | after gate (core call path) |
| 7 | Real pairing run on two machines (F-FLEET-23 and 38), then Test and Manual honestly | after the owner sequence and after the gate |
| 8 | `iyakki dev work submit` / agent run command (D-IDE-152) | after gate (decided) |
| 9 | Always-visible shared-screen badge with Stop on the host | after gate (shell change, new row) |
| 10 | Find the master on the LAN and pick from a list; a QR with address and code | after gate (new row) |
| 11 | History list of fleet events on the page | after gate (new row) |
| 12 | Progress lines and a notification when a delegated run ends | after gate (new row) |
| 13 | Phone view of the fleet | after gate (owner decision, new row) |
| 14 | Remove a dead member while it is off; "you were removed" on its return | after gate (core path) |

## 4. Done in this lane (test first)

On the Fleet page (`crates/iyakki-app-settings-cluster/src/fleet.rs`), no core call changed, no row added:

1. **A refusal in plain words.** `denied (no_card)` becomes "This change needs your own answer on this computer's screen. Press the button here, at this computer; a key or tap sent from another computer cannot answer it." `card_declined` becomes "You said no. Nothing was changed." `not_granted` and `revoked` point to Settings, Apps access. Other texts are shown as the core said them. The core's own text and codes are unchanged.
2. **A lost member explains itself**: "not answering: check that it is on and on the same network; work sent to it goes back to the queue", and its last numbers are shown as "last numbers: ...".
3. **A refused member** says its key does not match the one that was approved and what to do; a member with no numbers yet says "waiting for its first numbers" (was "no numbers yet").

Tests added (fake port `MemFleet`, new `set_act_error`): `a_refusal_of_the_core_is_shown_in_plain_words_with_what_to_do`, `a_member_that_went_away_says_what_it_means_and_what_to_check`, `a_member_never_heard_and_a_refused_one_are_explained`. Red run: 3 failed, 29 passed (filter `fleet`). Green run: whole crate 105 passed, 0 failed. These are fake tests: no Test number rose.

## 5. The owner's tap sequence for a real two-machine pairing test (HP = master, Mac mini = host)

Before: nobody else drives the two machines (KI-5923); both on the same wired or Wi-Fi network; both signed in at the screen with developer mode on (the lead reads `dev info` on both first for the patch id). Everything below is a press at the machine itself, with the real mouse, keyboard or touch.

On the HP (master):
1. Settings, search `fleet`, open **Fleet (experimental)**.
2. Press **Create fleet**. Fleet name `pairtest`, name of this computer `hp-test`, press **Save**.
3. A card `Create this fleet?` appears. Press the confirming button. Write down what the page says. If you see a card, press it; **if you see a red message instead, stop and tell the lead the exact words** (this is KI-5920 and is the main thing to learn).
4. Press **Make a join code** (row in the group "The fleet"), confirm the card. The page shows `Join code 123456789` (nine digits) and "This computer: fingerprint AAAA BBBB; listening on port NNNN". Write down the code, the port and the HP's IP address (the page or Settings, Wi-Fi/Network).

On the Mac mini (host):
5. Settings, **Fleet (experimental)**, press **Join a fleet**. Address `HP-IP:PORT`, the code, name `macmini-disk`, **Save**, confirm the card.

On the HP:
6. A row "macmini-disk asks to join pairtest" with a fingerprint appears. Compare the fingerprint with the one on the Mac mini's page. If equal, press the row, then **y** / the Approve button, confirm the card.

On the Mac mini:
7. The offer row `The fleet pairtest offers to take you in.`: press accept and confirm the card. Both pages now show two members, `up`, with numbers after up to 30 s.

Screen sharing (host shows its screen to the master):
8. Mac mini: open SAMPLE, tab **Machines**, press **Share this screen** (or chat `machine_host on`), confirm.
9. HP: Machines, press **Show** on macmini-disk, confirm the card; at the Mac mini press **Allow** on the card that names hp-test and its fingerprint.
10. The Mac mini's screen appears on the HP; the Mac mini's page says "hp-test sees this computer's screen now and can type on it". Press Control + Alt + Home to return, Control + Alt + S for the switcher. Press **Stop sharing this screen** on the Mac mini and check the HP stops.

Delegated work (only the part that exists today):
11. On the HP, Settings, Fleet, row of macmini-disk, send a task with `fleet_assign` (chat: "send macmini-disk the task: run the tests"); confirm the card on the HP.
12. On the Mac mini the row "Work from hp-test: ..." appears under "Waiting for you": press **Let it run** (or Refuse). Note what each page says.
13. Pull the Mac mini's network cable for 30 s: HP's page should show `lost` with the new explanation. Reconnect and note how long until `up`.
14. Remove: HP, press the Mac mini's row, **x** (remove), confirm; the Mac mini should say it left.

What the lead can check read-only through the dev connection, without typing:
* `iyakki dev info` on both (build and patch id), `dev state` (which app is open, so the owner's screen is not disturbed), `dev screenshot` of each page after every step.
* `dev logs --system` on both: `fleet.act` lines (names only, no code), `display.screen.open`, `display.input.start viewer=hp-test` and `display.input.stop ... events=N`; check the password and the join code appear nowhere.
* `dev work status|digest|watch` on the HP after the fleet exists (master ledger, host states, lease and result lines); and on the Mac mini the same for what it received.
* The lead types nothing and presses nothing; `dist/devtest/machines-run.sh` (prints the checklist; with `--go` reads state and screenshots only) can write the report. Results then go into F-FLEET-19 to 23 and 38 notes and a Manual line; any red message becomes a KI.

## 6. What this document does not claim

No pairing has run between two real computers. The plain-words changes were tested on the in-memory port only. Nothing here changes a core call, a capability or a wire message.
