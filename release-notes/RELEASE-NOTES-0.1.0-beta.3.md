# IYAKKI 0.1.0-beta.3: release notes

*An OS for agents.* The release after [beta.2](https://github.com/meisync/iyakki/releases/tag/v0.1.0-beta.2) (published 2026-12-16), cut on 2026-12-20. Like the betas before it, it is a
development and test image for people who try IYAKKI on a spare computer or a spare stick. A beta here means we stopped adding big features and are fixing bugs; it does NOT mean it is
ready for your data, and it promises nothing about stability, data formats or upgrade paths (see [SECURITY.md](../SECURITY.md) and [KNOWN-ISSUES.md](../KNOWN-ISSUES.md)).
Do not put data on it that you cannot lose, and do not put the machine on the open internet. The installer erases the whole drive you choose.

**Gate status, stated plainly:** there is no single green run of one command on the final tree. The full gate of 2026-12-20 (started 17:07 on commit a7612721d, a build of the cut
line two commits earlier) covered 233 crates plus the compatibility check and the Python tests; it found 8 failing crates. Every failure was a stale test, a racy test or a real bug that
was fixed (a pod log read through a cap that kept only the head, so the last lines of a crash were lost); the failed crates were re-run on the fixed tree (19:53 to 20:21, commit
b044415bd) and are green: iyakki-agent 8250 tests, iyakki-ui-sdk 2120, iyakki-shared 1753, iyakki-core 407 and the rest. **Two tests still fail on the build computer and are not
fixed:** `pid1_namespace` (iyakki-core) and `a_linux_app_gets_its_own_root_by_real_mounts_and_sees_nothing_else` (iyakki-core-local) need unprivileged user namespaces, which that
computer forbids; they passed on earlier gates on other machines. The version bump, the notices and the removal of one private network address from tests came after the re-run; the
tests they touch were run again on their own (see "What was not verified").

**Device checks:** this beta line was not put on a real machine as a whole after the cut. The Dec 20 image (core and UI of the cut line) was started in QEMU on the build computer and
measured (see "Performance"). Earlier images of the same line ran on a Lenovo, an HP Pavilion 16, two Mac minis and a Pi 5 in the days before.

## How to read the numbers

FEATURES.md counts every feature row. We publish the numbers both ways (D-BETA-BAR-1210, `python3 dist/features/progress-stats.py`, run 2026-12-20 on the cut line):

| | rows | Impl | Test |
|---|---|---|---|
| Counted rows (168 parked rows left out) | 3319 | 97.2% | 68.0% |
| All rows, parked ones included (`PARKED=0`) | 3487 | 92.6% | 64.8% |

Impl means the code is written; Test means what was run (0 nothing, 30 parts, 50 the ceiling for fakes only, 70 against the real thing in part, 100 a real run). Most rows are at 50,
meaning fakes, scripted channels, loopback runs and a QEMU guest, not real machines. Parked rows keep status planned (never deprecated) and a note saying why.
The goal of Impl 99.7% and Test 100% for the SDK and apps was not reached; this beta does not claim it.

## What is in it

Since beta.2 (2026-12-16):

* **The screen does not wait on slow work.** A small job pool for the UI program (`Job<T>`), a polling fix in the UI link, and two screens moved onto it (Tales "Create story" and
  the Chat shortening). 197 other actions are listed in `docs/development/UI-BLOCKING-AUDIT.md` and not converted yet.
* **A quiet UI restart.** The core keeps the UI program's display handle and hands it to the next one, so a restart of the UI program does not blank the screen; a health check rolls back after 20 s; off switch
  `iyakki.uiswap=off`. Not blue-green: the old program stops before the new one starts. Device check written down, not yet run.
* **Radio and sound.** The Radio's level bars are computed off the play thread and the screen reads one snapshot per heartbeat instead of about 24 calls to the core. A built-in sound player
  (kernel playback device, no `aplay`) exists and is proven in QEMU only; it is OFF by default (Settings, Sound, Player) until it has been tried on a real card.
* **Idle cost.** Idle disk writes fell by about 30% in QEMU (about 100 to 70 KiB/s): the sharing status is not rewritten every second, tool publication and time-zone lookups are
  audited only when something changed. Per-process IO and per-thread CPU of process 1 are visible (`system_top`, `system_busy_why`, `system_processes_io`).
* **Performance measurement.** `./run.sh measure-runtime` boots an image and writes boot time, CPU, writes, RAM and app-open times; budgets are in `dist/release/runtime-budgets.json`;
  the SYSTEM app has a `performance_report` tool. Results in [PERFORMANCE-RESULTS-2026-12-20.md](../docs/development/PERFORMANCE-RESULTS-2026-12-20.md).
* **Lemonade (local models).** A model that stays loaded after use is unloaded after 5 minutes idle; Lemonade is restarted once after the GPU is restored at boot; chat tools to see and keep models loaded.
* **Stereo.** The checkerboard is found automatically (any 25 mm board of a normal size); the guided calibration refuses other square sizes. Not yet tried on the real camera pair.
* **Browser sign-in for the assistant.** When a site blocks the assistant, it asks the person to sign in in a visible tab (`browser_handoff_login`, `browser_handoff_done`); the assistant's tab and the Browser app's tabs still do not share cookies (F-BROW-116).
* **Fixes from a Pi 5 chat run.** One work folder per conversation, the first prompt carries the earlier chat, `ls` flags, `system_pod_busy` with no pod named, a search box that lets go of the keyboard.
* **Pod logs keep their last lines** in bug evidence (a 256 KiB cap that kept only the head was removed), and many stale tests were repaired.
* **Tests.** About 28 rows were raised on real runs (real loopback sockets, files, sshd and git on a Mac, and the real k3s through the Chat app); see FEATURES.md for each row's Notes.

## Performance (QEMU, the cut line's core and UI, 3 runs)

Boot to sign-in 4.0 to 5.3 s (one cold first boot took 10.4 s, over the 9 s budget, KI-54502); process 1 about 3% of a core idle; UI program about 2.7% idle; idle writes about 70 KiB/s;
idle RAM about 1850 MiB. **STEREO and RADIO cost 10.5% and 11.7% of a core while open and idle** (CAMERAS 5.9%); that is being fixed after this beta. The UI event p95 is not measured yet (KI-54500).
Real hardware, a release (LTO) build and a playing radio station were not measured.

## Known problems worth knowing (not fixed)

KNOWN-ISSUES.md on the release commit shows **BUG 625, UNPROVEN 603, LIMIT 343** (1571 open entries; 299 fixed ones are in KNOWN-ISSUES-FIXED.md). BUG is a real defect, UNPROVEN means written and
tested with fakes but never tried on the real machine, LIMIT is an intended limit. The top of the list, in plain words, is in
[docs/development/BETA-KNOWN-ISSUES-SUMMARY.md](../docs/development/BETA-KNOWN-ISSUES-SUMMARY.md). The ones most likely to matter:

* **The developer namespace's network policy is not enforced (KI-7200, related KI-6470).** If you use the developer namespace (k3s jobs), treat pods there as able to reach your local network.
* **The installer erases the drive you choose** and the data volume is not encrypted (KI-001).
* **Firewall, Outgoing: Delete removes a rule with no question** (KI-3999). **Do not install the NVIDIA CUDA driver** in the beta (KI-6471, KI-6473, KI-1051).
* **Sleep on Apple T2 MacBooks** wakes badly (KI-073); the USB-C touch monitor on the Mac mini can act as a mouse after a cold boot (KI-077).
* **No real two-computer fleet run has been done.** Fleet and everything that depends on it is tested with fakes and scripted channels.
* **The built-in sound player, the quiet UI restart, the stereo board detector and the browser sign-in hand-off have not been tried on a real device.**
* **Trusting a certificate in Settings, Developer, Git works only with the `t` key**, not by touch or chat (KI-54201).

## Security items that are disclosed, not fixed

* **H1 account binding is still deferred** (D-H1-BETA2): the first attempt locked people out of the sign-in screen on a Pi 5. Until it lands, the UI program is trusted
  to state a person's press and to ask for its own approval ticket (R-15). It is held back today only because the UI socket admits just root and its owner.
* **Open review items:** R-7, R-10, R-11, R-12 and KI-6520, R-16, KI-6521, KI-6522, KI-6523 (see the beta.1 notes for each).
* **S-4:** the firewall's remote-desktop preset opens port 8443 to local networks by default (KI-3987). **S-9:** the UI program runs as root (KI-3988).
* **KI-7500 and KI-7501:** the signed-in web session can allow a card as the person at the keyboard can; the phone, camera and app-files cards are not gated yet.
* **Not checked by anyone:** the review of 2026-12-10 was done by reading code. Nothing here is a claim that the system is secure.

## Security check

* Date: 2026-12-20. Tool: `cargo deny check advisories` on both lock files (`Cargo.lock`, `crates/iyakki-gui/Cargo.lock`); advisory database commit: 6fe4086 2026-12-20.
* workspace: 3 advisory id(s) reported, 0 yanked crate(s).
* crates/iyakki-gui: 11 advisory id(s) reported, 0 yanked crate(s).
* Not in the ignore list: 0. Every remaining advisory below is listed with its reason and the owner decision it waits for.

### Crates updated since v0.1.0-beta.1

* cranelift-assembler-x64 0.138.1 -> 0.138.2
* cranelift-assembler-x64-meta 0.138.1 -> 0.138.2
* cranelift-bforest 0.138.1 -> 0.138.2
* cranelift-bitset 0.138.1 -> 0.138.2
* cranelift-codegen 0.138.1 -> 0.138.2
* cranelift-codegen-meta 0.138.1 -> 0.138.2
* cranelift-codegen-shared 0.138.1 -> 0.138.2
* cranelift-control 0.138.1 -> 0.138.2
* cranelift-entity 0.138.1 -> 0.138.2
* cranelift-frontend 0.138.1 -> 0.138.2
* cranelift-isle 0.138.1 -> 0.138.2
* cranelift-native 0.138.1 -> 0.138.2
* cranelift-srcgen 0.138.1 -> 0.138.2
* pulley-interpreter 51.0.1 -> 51.0.2
* pulley-macros 51.0.1 -> 51.0.2
* wasmtime 51.0.1 -> 51.0.2
* wasmtime-environ 51.0.1 -> 51.0.2
* wasmtime-internal-component-util 51.0.1 -> 51.0.2
* wasmtime-internal-core 51.0.1 -> 51.0.2
* wasmtime-internal-cranelift 51.0.1 -> 51.0.2
* wasmtime-internal-fiber 51.0.1 -> 51.0.2
* wasmtime-internal-jit-debug 51.0.1 -> 51.0.2
* wasmtime-internal-jit-icache-coherence 51.0.1 -> 51.0.2
* wasmtime-internal-unwinder 51.0.1 -> 51.0.2
* wasmtime-internal-versioned-export-macros 51.0.1 -> 51.0.2
* windows-sys 0.45.0, 0.52.0, 0.59.0, 0.61.2 -> 0.45.0, 0.52.0, 0.61.2

### Advisories that remain (ignored for now, dated)

* RUSTSEC-2024-0436 (paste), listed 2026-12-09: paste 1.0.15 is unmaintained; a procedure macro used at build time only, under the netlink crates of the swarm (no run-time code). Owner decision needed: yes: whether to replace the libp2p set by our own mesh wire (Q-SECAUDIT-MESHWIRE-1209), which removes it
* RUSTSEC-2025-0141 (bincode), listed 2026-12-09: bincode is unmaintained (crates/iyakki-gui only, through the optional polars data feature of the desktop window; in no image). Owner decision needed: yes: drop the polars feature of the window
* RUSTSEC-2026-0192 (ttf-parser), listed 2026-12-09: ttf-parser 0.25.1 is unmaintained, no fix exists; it only reads the fonts we bundle, no outside font reaches it. Owner decision needed: yes: whether web fonts or person-chosen fonts are wanted (then an own parser, audit section 5.6)
* RUSTSEC-2026-0194 (quick-xml), listed 2026-12-09: quick-xml 0.39.4 (crates/iyakki-gui only): the latest object_store 0.13.2 still needs it; it comes in through polars (the optional data feature of the desktop window host program, in no image). Owner decision needed: yes: drop the polars feature of the window or wait for object_store
* RUSTSEC-2026-0195 (quick-xml), listed 2026-12-09: quick-xml 0.39.4 (crates/iyakki-gui only): same as RUSTSEC-2026-0194. Owner decision needed: yes: same decision
* RUSTSEC-2026-0206 (rustybuzz), listed 2026-12-09: rustybuzz 0.20.1 is unmaintained, no fix exists; it only shapes text with the fonts we bundle. Owner decision needed: yes: same decision as RUSTSEC-2026-0192
* RUSTSEC-2026-0370 (zvariant), listed 2026-12-09: zvariant is declared unmaintained (crates/iyakki-gui only, same as zbus_names). Owner decision needed: yes: same decision as RUSTSEC-2026-0371
* RUSTSEC-2026-0371 (zbus_names), listed 2026-12-09: zbus_names is declared unmaintained (crates/iyakki-gui only, the desktop window's D-Bus use; in no image). Owner decision needed: yes: whether the window keeps zbus
* RUSTSEC-2026-0372 (zvariant_derive), listed 2026-12-09: zvariant_derive is declared unmaintained (crates/iyakki-gui only, same as zbus_names). Owner decision needed: yes: same decision as RUSTSEC-2026-0371
* RUSTSEC-2026-0542 (humantime), listed 2026-12-09: humantime is declared unmaintained (crates/iyakki-gui only, through polars; in no image). Owner decision needed: yes: same decision as RUSTSEC-2025-0141
* RUSTSEC-2026-0543 (chrono), listed 2026-12-09: chrono is declared unmaintained (crates/iyakki-gui only, through polars; in no image). Owner decision needed: yes: same decision as RUSTSEC-2025-0141
* RUSTSEC-2026-0555 (chrono-tz), listed 2026-12-09: chrono-tz is declared unmaintained (crates/iyakki-gui only, through polars; in no image). Owner decision needed: yes: same decision as RUSTSEC-2025-0141

## Licences and personal data

`./run.sh licence-check` on the source tree: 1149 dependencies checked, 3 reviewed exceptions, 0 failures; notices and SBOM regenerated for this version. The image-content and the
GPL source-offer checks (legal-info) are run on the images and reported in the release page. The public tree was built by `dist/release/export-public.sh`, which scans for home
paths, key blocks, tokens and the private denylist; it refused the first export (a private network address in tests and notes), the address was replaced by another private
range of the same size, and the export was repeated.

## What was not verified

* No real-hardware run of this exact tree; no run of the images on a Pi 5 or a KV260 board; no fleet run; no real sound card with the built-in player; no real stereo rig.
* The two namespace tests named above fail on the build computer.
* After the gate re-run, these were changed and their own tests were run on their own: the version, the notices, the doc comments of three SDK docs, and a private address in
  17 files (the discover, firewall and agent tests were run again on their own; the full gate was NOT repeated on the final commit).
