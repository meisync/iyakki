# Test raise plan: from 63.2 towards 75 without relabelling

**For:** the owner and the agents that write proofs. **You will get:** every row with Test 30 or 50 (and Impl 70 or more) grouped by the cheapest real harness that could prove it, the biggest groups, an honest estimate of how far Test can go in a week, and the next batches. Generated 2026-11-27 by `python3 dist/features/test-raise-plan.py --write` from `FEATURES.md`; regenerate when the matrix changes. The section `Batches` at the end is written by hand and kept by the generator.

## The rule that does not bend

A row's Test goes up only for what was actually RUN against the real thing (skill `iyakki-feature-rows`): 70 is a real run in part, 100 a real run of the whole row; tests with fakes stop at 50. Nothing here relabels a row. The levers are (1) a QEMU guest with a real Linux kernel and the real core and shell, driven by scripts (`dist/qemu`, `dist/devtest`), and (2) real in-process integration tests on loopback. One boot proves many rows, each with a named evidence line.

## Where the Test column stands

2039 rows that are not deprecated, average Test **63.2**. Distribution: 0: 92, 30: 89, 50: 846, 70: 580, 100: 432. To reach 75 the sum of Test must rise by about 24155 points: 1208 rows from 50 to 70 (or 604 rows from 30 to 70).

Candidates (Test 30 or 50, Impl 70 or more): **928 rows** (844 at 50, 84 at 30).

## The harnesses

| Code | Harness | Candidate rows | Honest yield for a week (share of the rows that can reach 70) |
|---|---|---|---|
| a | QEMU session checks | 61 | 15% to 30% (about 9 to 18 rows) |
| b | device-UI scenarios in a QEMU guest | 220 | 20% to 35% (about 44 to 77 rows) |
| c | real integration tests (real core or service on loopback) | 80 | 10% to 25% (about 8 to 20 rows) |
| d | needs hardware | 242 | out of reach |
| e | needs the internet, a cluster or a vendor service | 96 | out of reach |
| f | library only (needs a consumer) | 229 | 2% to 6% (about 4 to 13 rows) |

## How far can Test honestly go in a week

Rows that can reach 70 honestly in one week: **about 65 to 129**. Each gains 20 points (50 to 70), a few gain 40 (30 to 70), so the overall Test rises by about **0.6 to 1.3 points**: from 63.2 to **about 63.8 to 64.4**. (For comparison: 70 overall would take about 698 rows, 75 about 1208.)

**75 is NOT reachable honestly in one week.** It would take about 1208 rows moved from 50 to 70; the harnesses above can prove at most about 129 of them for what the rows say. The rest is pure library code with no program to run, hardware, a cluster or a vendor service. Relabelling them would be dishonest and is not done. The honest number for the end of the week is the upper figure above, with three or more parallel agents each taking a batch from `Batches`. Anything beyond it needs one of: a real consumer for the library rows (the SAMPLE app or a tile that exercises each widget in the guest), a real k3s in the guest image, or hardware runs by the owner.

## Per family: candidates by harness

| Family | a session | b UI | c integration | d hardware | e internet or cluster | f library | total |
|---|---|---|---|---|---|---|---|
| F-SDK | 2 | 24 | 17 | 21 | 8 | 84 | 156 |
| F-BROW | 2 | 19 | 2 | 9 | 7 | 11 | 50 |
| F-CLOUD | 11 | 3 | 7 | 4 | 4 | 5 | 34 |
| F-VOICE | 0 | 0 | 0 | 27 | 0 | 0 | 27 |
| F-CORE | 2 | 6 | 5 | 2 | 0 | 10 | 25 |
| F-LAUNCH | 0 | 18 | 0 | 3 | 0 | 4 | 25 |
| F-FLOW | 0 | 9 | 3 | 4 | 0 | 5 | 21 |
| F-SHELL | 2 | 9 | 0 | 6 | 0 | 3 | 20 |
| F-LIFE | 0 | 0 | 3 | 3 | 0 | 13 | 19 |
| F-DRIVERS | 0 | 0 | 0 | 19 | 0 | 0 | 19 |
| F-GEMVOICE | 0 | 0 | 0 | 0 | 18 | 0 | 18 |
| F-NET | 0 | 0 | 0 | 17 | 0 | 0 | 17 |
| F-BROX | 0 | 8 | 2 | 0 | 0 | 7 | 17 |
| F-CAM | 0 | 0 | 0 | 16 | 0 | 0 | 16 |
| F-BOOT | 2 | 2 | 0 | 10 | 0 | 1 | 15 |
| F-K8S | 3 | 1 | 0 | 0 | 9 | 1 | 14 |
| F-ROUTER | 2 | 1 | 9 | 2 | 0 | 0 | 14 |
| F-SND | 0 | 0 | 0 | 13 | 0 | 0 | 13 |
| F-IDE | 0 | 5 | 0 | 1 | 2 | 5 | 13 |
| F-KBD | 0 | 1 | 0 | 11 | 0 | 0 | 12 |
| F-INST | 0 | 3 | 1 | 2 | 4 | 2 | 12 |
| F-FLEET | 0 | 4 | 0 | 0 | 0 | 8 | 12 |
| F-SETUP | 4 | 1 | 0 | 3 | 3 | 0 | 11 |
| F-TCFG | 0 | 0 | 4 | 0 | 4 | 3 | 11 |
| F-LINAPP | 4 | 2 | 0 | 1 | 4 | 0 | 11 |
| F-ASSIST | 0 | 5 | 0 | 0 | 1 | 4 | 10 |
| F-UPD | 4 | 2 | 1 | 1 | 0 | 2 | 10 |
| F-GIT | 0 | 6 | 0 | 0 | 4 | 0 | 10 |
| F-DISP | 0 | 4 | 0 | 4 | 0 | 1 | 9 |
| F-RADIO | 0 | 0 | 0 | 0 | 9 | 0 | 9 |
| F-WEBDEV | 0 | 4 | 0 | 4 | 0 | 1 | 9 |
| F-AI | 0 | 1 | 1 | 1 | 2 | 3 | 8 |
| F-RAG | 0 | 0 | 1 | 0 | 0 | 7 | 8 |
| F-TALES | 0 | 3 | 0 | 0 | 1 | 4 | 8 |
| F-HOTSPOT | 0 | 0 | 0 | 8 | 0 | 0 | 8 |
| F-CLIENT | 0 | 3 | 1 | 2 | 0 | 1 | 7 |
| F-DASH | 0 | 4 | 0 | 0 | 1 | 2 | 7 |
| F-APPS | 2 | 2 | 0 | 1 | 2 | 0 | 7 |
| F-APPSTORE | 1 | 5 | 0 | 0 | 0 | 1 | 7 |
| F-DEVMODE | 1 | 3 | 0 | 0 | 0 | 3 | 7 |
| F-SKIN | 0 | 1 | 1 | 0 | 0 | 5 | 7 |
| F-WEB | 0 | 5 | 1 | 0 | 0 | 0 | 6 |
| F-QA | 2 | 2 | 0 | 1 | 1 | 0 | 6 |
| F-ARCH | 0 | 3 | 1 | 0 | 0 | 2 | 6 |
| F-WEBSVC | 1 | 2 | 3 | 0 | 0 | 0 | 6 |
| F-VPN | 1 | 1 | 3 | 0 | 0 | 1 | 6 |
| F-SPLIT | 3 | 1 | 2 | 0 | 0 | 0 | 6 |
| F-PKG | 0 | 0 | 0 | 3 | 1 | 1 | 5 |
| F-VAULT | 0 | 1 | 0 | 0 | 0 | 4 | 5 |
| F-EXTA | 0 | 2 | 0 | 1 | 1 | 1 | 5 |
| F-RPI | 0 | 0 | 0 | 5 | 0 | 0 | 5 |
| F-INBOX | 1 | 1 | 1 | 1 | 0 | 1 | 5 |
| F-PDF | 0 | 4 | 0 | 0 | 0 | 1 | 5 |
| F-MEDIA | 1 | 1 | 1 | 0 | 1 | 1 | 5 |
| F-DOCTOR | 0 | 1 | 0 | 2 | 1 | 1 | 5 |
| F-LOOK | 0 | 1 | 1 | 0 | 0 | 3 | 5 |
| F-A11Y | 0 | 4 | 0 | 0 | 0 | 0 | 4 |
| F-DEV | 2 | 1 | 1 | 0 | 0 | 0 | 4 |
| F-BOOTARM | 0 | 0 | 0 | 4 | 0 | 0 | 4 |
| F-REL | 0 | 0 | 0 | 1 | 0 | 3 | 4 |
| F-DOMAIN | 0 | 2 | 2 | 0 | 0 | 0 | 4 |
| F-GPU | 0 | 0 | 0 | 4 | 0 | 0 | 4 |
| F-MODELHOST | 0 | 2 | 0 | 1 | 1 | 0 | 4 |
| F-LINWIN | 1 | 1 | 0 | 0 | 1 | 1 | 4 |
| F-LAB | 0 | 3 | 0 | 1 | 0 | 0 | 4 |
| F-MSG | 0 | 1 | 1 | 0 | 1 | 1 | 4 |
| F-STUDY | 0 | 2 | 1 | 0 | 0 | 1 | 4 |

Families with fewer than four candidates (36 families, 70 rows) are not listed.

## The biggest groups (surface and harness), ranked

| # | Surface | Harness | Rows | At 30 |
|---|---|---|---|---|
| 1 | UI SDK widgets and ports | f | 84 | 13 |
| 2 | shell, launcher, look, keys | b | 37 | 1 |
| 3 | browser engine and web service | b | 36 | 1 |
| 4 | fleet, model router, assistants | f | 26 | 0 |
| 5 | UI SDK widgets and ports | b | 24 | 5 |
| 6 | browser engine and web service | f | 19 | 4 |
| 7 | fleet, model router, assistants | b | 17 | 0 |
| 8 | UI SDK widgets and ports | c | 17 | 0 |
| 9 | network, VPN, firewall, sharing, life | f | 14 | 1 |
| 10 | core contract, client protocol, split | b | 13 | 2 |
| 11 | core contract, client protocol, split | f | 13 | 0 |
| 12 | shell, launcher, look, keys | f | 13 | 1 |
| 13 | cluster, IDE, git, toolchain | b | 13 | 0 |
| 14 | boot, install, update, developer mode | b | 13 | 1 |
| 15 | boot, install, update, developer mode | a | 13 | 0 |

## The factory

* `dist/qemu/row-proofs.list`: one line per proof, `ROW[,ROW] | PROOF | profile | what it proves`; the proof's guest script and expectations are in `dist/qemu/proofs.d/PROOF.proof`.
* `dist/qemu/row-proofs.py`: boots the image ONCE per profile, runs every proof, writes `results.json` with PASS, FAIL or SKIP per row and the evidence line, and a `NAME.txt` per proof.
* `dist/features/propose-raise.py RESULTS.json`: proposes the FEATURES.md raise (Test to 70 with a Notes sentence naming the date, the guest and the proof) for rows whose proofs all passed; it prints a diff and applies it only with `--apply`, and only for a results file written by a real row-proofs run; a FAIL never lowers a row and is printed as a draft KNOWN-ISSUES entry.
* tests of the factory: `python3 -m unittest discover dist/features/tests`.

## Batches

This part is written by hand and kept when the generator runs.

### Batch 1, 2026-11-27 (done)

Image: the folder `~/iyakki-work/qemu-current-fc96e3a47` (the program built from commit fc96e3a47, the shared `pc-x86_64` kernel), one boot per run, two runs for the rows below (the rule for 70 is two passing boots). Result files: `~/iyakki-work/row-proof-runs/run1`, `run2` (all proofs but the Home one) and `home1`, `home2` (the Home proof, rewritten after its first two runs failed on an animation that was not waited for and a regex that needed `(?m)`).

* 16 proofs, 26 rows raised from Test 50 to 70: F-CLOUD-07, F-CLOUD-09, F-CLOUD-25, F-TCFG-16, F-SDK-01, F-QA-11 (shell proofs on the real `iyakki`), F-VPN-12, F-WEB-15, F-LAUNCH-13, F-SKIN-06, F-FLEET-09, F-FLEET-10, F-FLEET-14, F-FLEET-15, F-DEV-11, F-DEVMODE-17, F-DEVMODE-21, F-DEVMODE-23, F-BROW-79, F-BROW-92, F-ASSIST-46, F-ASSIST-47, F-MSG-07, F-DISP-14, F-LAUNCH-01, F-LAUNCH-05 (screen proofs: the page or screen opens in the real shell and shows what the row names).
* Average Test went from 62.9 to 63.2 on 2039 rows (Test column of `dist/features/test-percent.py`). That is what 26 rows are worth: 0.25 points. The 80 to 150 rows asked for were not reachable in this batch: the rows that name a program were raised in earlier rounds, so what is left are rows whose proof needs a page, a tile or a service to be driven, one at a time.
* What a screen proof does and does not prove is written in each row's Notes: that the page opens and lists its controls in the real shell, not what the controls do. The rows that describe behaviour (a card appearing, a rule changing) stay at 50 until a proof drives them.
* Not done and why: `vault serve` and `cloud listen` (F-CLOUD-10, 16, 43: need a TLS client and a backend in the guest; a loopback proof is a half day), `cloud reconcile` (F-CLOUD-19: needs a cluster; the first dry run on a host found it calls `kubectl` at once), the Settings pages of the Models, System update and Git screens (their rows describe provider or update states the guest does not have).

### Batch 2, 2026-11-28 (done in part): 16 rows raised 50 to 70, Test 63.2 to 63.3

Image `~/iyakki-work/qemu-current-fc96e3a47`; result files `~/iyakki-work/row-proof-runs/b2-run1`, `b2-run1b` (three proofs fixed after run 1: their own expectations were wrong, no product fault), `b2-run2`. New screen steps for proofs: `pixel`, `swatch` (a colour from the shell's screenshot), `ocr` (text of a box, for engine-drawn tiles) and the expectations `times` and `distinct`. Rows raised: F-LAUNCH-06, -10, -11, -19, F-LOOK-05, F-FLOW-17, -18, F-GIT-06, F-IDE-01, F-BROW-01, -41, -76, F-BROX-25, F-SHELL-28, F-APPSTORE-23, F-DEVMODE-30. Not raised on purpose: the `b` rows marked "API and rule part" (the screen is their sibling row), TALES, DASH, PDF, LAB, LEARN (the guest has no story, board, file or provider to show what the rows name), and the SDK Settings panels (the experimental SDK Settings answered a search for VPN, Domains, Shared folders and SSH tunnels with "Nothing here yet"). Honest yield of this family is about 16 rows, not 60 to 90: most remaining rows describe behaviour (a card, a rule, a run) that a page cannot show.

### Batch 2: screen proofs for the other pages and tiles (about 60 to 90 rows, one agent)

The 220 candidates of harness b. Take the families in this order: F-BROW (19), F-LAUNCH (18, the dock, icons, wallpaper and the Look rows: use `dev screenshot` and a pixel check as `dist/qemu/session_checks_ui_defs.py` does), F-SHELL (9), F-FLOW (9, the FLOWS tile and its templates are already proved by `flows_templates_and_runs`), F-BROX (8), F-GIT (6, the GIT tile with no connection), F-ASSIST, F-IDE, F-TALES. One `--- ui` proof per page or tile, the list line saying what is not covered; run twice; `propose-raise.py run1 run2 --apply`.

### Batch 3: real core and service proofs on loopback (about 15 to 30 rows, one agent)

Group c (80 rows): F-ROUTER (9: the strategy plugin and the router by `dev config`), F-CLOUD (7: `vault serve` with `vault keygen` and `enroll` and a TLS client; `cloud listen` with a backend started by `iyakki serve --web`; the cloud web profile `iyakki serve --profile cloud --check`), F-TCFG (4), F-WEBSVC (3: `iyakki user add`, then the web service's sign-in refusals with `wget`). Start the service in the proof with `setsid ... &` and kill it at the end (see `dist/qemu/session_checks_defs.py` STORE for the pattern); the proof script can be long.

### Batch 4: a consumer for the library rows (about 30 to 60 rows, needs a design decision)

Group f (229 rows, 85 of them F-SDK widgets): a widget or a port has no program to run. The honest way up is the SAMPLE app and the other SDK apps in the guest: for each widget, one screen in SAMPLE that uses it, and a `--- ui` proof that opens it and reads it. That is an app change plus a proof per widget, and it is the biggest lever left. Without it the 229 rows stay at 50 and the overall number cannot pass about 65.

### Rows that cannot be raised without the owner

Group d (242, hardware: camera, GPU, Bluetooth, audio, Apple, touch, boards) and group e (96, an internet service, a cluster or a model provider) are out of a QEMU guest. Group e could move into reach by putting a k3s in the guest image (about 14 F-K8S and F-CLOUD rows) or by running a local stand-in for a service the row names, which would make the run honest only for the stand-in. Neither is done here.
