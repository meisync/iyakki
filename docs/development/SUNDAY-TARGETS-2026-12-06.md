# Targets for Sunday 2026-12-06, 06:00 (set by the owner on 2026-12-01)

"Bring features closer to 99.7 and tests 80%, core and SDK tests by 100%. By Sunday 6am."

## REVISED 2026-12-01 (owner, later the same day)

"96% Impl is fine. Keep core and SDK 99% tested, using tests, the DOCTOR and the widget apps. 70% on the apps." The first targets below (99.7 / 80 / 100) are kept for the record
and replaced by these:

| Group (`progress-stats.py`) | Rows | Impl now | Test now | Target by Sunday 06:00 |
|---|---|---|---|---|
| All rows | 2495 | 91.0% | 58.4% | **Impl 96%** (allowed shortfall 99.8 row-equivalents; now 225.5) |
| CORE | 37 | 100% | 61.4% | about **99% tested** |
| SDK building blocks (widgets, ports, tokens, tile host) | 614 | 76.3% | 39.5% | about **99% tested** |
| APPS (rows "<APP> on the UI SDK", "The full <APP> screen as ...") | 85 | 67.8% | 33.4% | **Test 70%** |

What "tested" counts: a row's Test is what was RUN (30 fakes, 50 the ceiling for fakes, 70 against the real thing in part, 100 a real run). The evidence the owner named:

* **Unit and real-socket tests** (the gate runs them; they take a row to 50 or 70 when they run the real code, not a fake).
* **The DOCTOR** (the self-check report of the device: its checks run the real thing on the real machine; a core row that a DOCTOR check exercises cites the check).
* **The widget apps** (SAMPLE and the per-component panes: one run on the Mac mini that draws every widget at three sizes and checks it is the evidence for the widget rows that cite it).

A bulk evidence runner is the lever: one script on the Mac mini (and the gate image in QEMU) that runs the DOCTOR and visits every SAMPLE pane, writes a result file per
check, and rows cite the script and the check id in their Tests column. It must say what it ran and what it could not (hardware that is absent), and a row's Test is set
only from a result that exists.

## More machines (owner 2026-12-01: "we have 5 to 6 days; I will add more IYAKKI machines; a Raspberry Pi can join for just testing")

The window is 5 to 6 days from 2026-12-01 (Sunday morning, with Monday as the slack). Every machine the owner adds is a source of REAL-run evidence. Names and addresses stay out of the repository.

* **Pairing:** each machine gets developer mode and is paired (`iyakki dev pair`); the lead records only its role below, never its address or code.
* **What each one proves:** the runner (`dist/autotest/evidence-run.py`, one device name per run, results in one folder per device) runs the DOCTOR and the widget panes on every machine, so one row can cite several machines. A row that needs particular hardware (touch, GPU, a camera, audio, Bluetooth, USB-C) cites the machine that has it; a check that cannot run there is `could-not-run` with the reason, never a pass.
* **Raspberry Pi (testing only):** the aarch64 image (the Pi 5 boot path of 2026-11-24). It exercises the aarch64 build of the core and the screen program, the SD card install and the ARM-specific rows. Roles: aarch64 smoke run of the gate scenarios, the ARM boot rows, no feature work on it.
* **Roles in the test farm:** Mac mini 2018 (the work machine: builds, publishes to the private store, real-socket tests, the first target for every scenario); the Lenovo (GPU, NVIDIA/AMD, blank-screen diagnosis; booted only with the diagnostic image); further machines as added (each with its hardware listed in the evidence results, read from the device itself).
* **Rules:** one driver per screen at a time (pause other drivers before typing a secret); reboot or reinstall a machine only with the owner's go-ahead (the Mac mini and the Lenovo are already delegated); never store a password or a key in the repository or in a result file.

## How it is measured

`python3 dist/features/progress-stats.py` (overall and per area; `--gap` lists the rows under Impl 100). Rows that are `deprecated` do not count. Impl is how much of
the row's behaviour is code written; Test is what was RUN (0, 30, 50, 70, 100; never raised for something that was not run: see the skill `iyakki-feature-rows`).

| | 2026-12-01 baseline | target | what it takes |
|---|---|---|---|
| Impl, all rows (2480) | 90.9% | 99.7% | the shortfall is 225.5 row-equivalents and 99.7% allows 7.4: 195 planned rows and 130 partial rows (251 in the SDK) written |
| Test, all rows | 58.5% | 80% | 53,270 more points: for example 1,065 rows from 50 to 100, or 2,663 rows from 50 to 70 |
| CORE + SDK rows (721) | Impl 76.0%, Test 40.1% | "tests by 100%" (read as: every core and SDK row at Test 100, and every core and SDK test passing) | the SDK carries almost all of it: 684 rows at Test 38.9% |

## The honest forecast

* Impl is possible only by writing a lot of code in parallel: the 195 planned rows are mostly SDK apps on the UI SDK and served facets. A forecast with four to six
  parallel lanes, each reviewed before merge, is about 96 to 97% by Sunday; 99.7% needs every planned row coded, which five days will not do unless rows are split
  and the unbuilt part is parked with a written reason (a row split off stays planned and counts).
* Test cannot be raised row by row. The lever is bulk evidence: a scenario that runs the real thing (a QEMU scenario on the gate image, the Mac mini 2018, a real
  socket test) and is cited by many rows. About 650 rows sit at Test 70 and 1,060 at 50: moving the 50s to 70 is 21,000 points, a quarter of what 80% needs.
  A forecast is about 65 to 70% by Sunday.
* Test 100 for the whole core and SDK means a real run on real hardware for each row: the Mac mini 2018 is the only machine that boots the image today (the Lenovo
  does not yet, see KNOWN-ISSUES and docs of 2026-12-01). It will not reach 100 for 700 rows by Sunday.

## Lanes (each: an agent on its own branch, a reviewer, a merge only after the diff is read; Mac mini 2018 for Linux-only tests, the build machine for the rest)

1. **SDK apps, Impl** (about 34 rows: STORE, LAB, BOARD, CHAT, TALES, PDF, RUNS) and **served facets** (about 17: "The core serves…", real shell ports, skeleton).
2. **VOICE, FLOWS and the long tail** of the 325 rows (about 270 single rows): triage each as write now, split (the unbuilt part stays planned), or park.
3. **Bulk test evidence**: scenarios on the gate image and the Mac mini that real-run what many rows cite; every row that cites one is re-rated with the scenario named.
4. **Core and SDK tests**: every core and SDK test passes in the gate (it does today); add the missing real-socket tests and SDK pane tests; list the rows that cannot reach
   Test 100 without hardware.
5. The lead: reviews, merges, runs the layer gate on the merge commit, keeps the ceiling files honest, reports the numbers every six hours.

## Rules that stay

Park, never deprecate. Test only for what ran. A gate (both layers) on the merge commit before a push; the public push waits for the owner and for the Lenovo to boot.
