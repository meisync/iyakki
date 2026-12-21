# Performance results, cut candidate 2026-12-20 (commit b044415bd)

Lane perf-z4, measured on 2026-12-20 on the AMD PC in QEMU (KVM, 2 CPUs, 4096 MiB, 30 s windows). Method and budgets: [PERFORMANCE.md](PERFORMANCE.md), `dist/release/runtime-budgets.json`.

## What was run

- Image: the old `qemud20-test` image (built 2026-12-19) repacked with the program and UI program of this commit (`iyakki` and `iyakki-ui`, cargo profile `device`, no LTO: slower than a release build). Only `usr/bin/iyakki` and `usr/bin/iyakki-ui` changed; kernel, modules and overlays are the baseline's. Unsigned test image, zstd -3, the QEMU root door's test key appended as before. Nothing was built other than the two programs.
- `./run.sh measure-runtime` three times (z4-1..3, 30 s windows) and once with a 60 s window (z4-4): `~/iyakki-work/measure-runtime/z4-*.json`. Baseline: base3..5 (same image, older programs).
- The apps run: `z4-apps.json` (one guest, `modprobe vivid n_devs=2` for two virtual cameras, then CAMERAS, STEREO and RADIO opened through `dev` one after the other, 30 s idle sample each).
- `dist/qemu/sound-player-test.sh` on the new image (30 s of tone).

## Table: baseline (base3, base4, base5) against the new image (z4-1, z4-2, z4-3; z4-4 with a 60 s window)

| Figure | Budget | base3 | base4 | base5 | z4-1 | z4-2 | z4-3 | z4-4 (60 s) |
|---|---|---|---|---|---|---|---|---|
| Boot to sign-in (s) | 9 | 6.17 | 4.33 | 5.01 | **10.42** | 5.25 | 4.76 | 4.01 |
| Process 1 CPU idle (%) | 6 | 3.55 | 3.39 | 3.06 | 3.06 | 2.92 | 2.89 | 2.91 |
| Process 1 busiest thread (%) | 3.5 | 1.69 | 1.73 | 1.66 | 1.76 | 1.69 | 1.73 | 1.68 |
| UI program CPU idle (%) | 5 | 2.82 | 2.89 | 2.69 | 2.76 | 2.69 | 2.62 | 2.68 |
| Idle disk writes, total (KiB/s) | 150 | 96.8 | 111.1 | 102.0 | 71.1 | 71.0 | 69.1 | 67.7 |
| Idle disk writes, top writer (KiB/s) | 40 | 25.0 | 25.5 | 24.8 | 12.4 | 12.8 | 12.4 | 12.5 |
| Idle RAM used (MiB) | 2200 | 1832 | 1837 | 1843 | 1850 | 1848 | 1848 | 1844 |
| App open, slowest of five (ms) | 600 | not measured | not measured | 326 | not measured | not measured | 397 | 401 |
| UI CPU, pointer moving (%) | 45 | 27.0 | 27.6 | 4.5 | 28.5 | 28.5 | 6.4 | 3.4 |
| UI event, longest (ms, slow lines only) | 50 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| UI event p95 (ms) | none | not measured | not measured | not measured | not measured | not measured | not measured | not measured |

The top writer is process 1 (`init`, the core) in every run; the journal thread `jbd2` writes about 1.8 KiB/s.

Reading:

- Idle disk writes fell by about 30 %: total from 97 to 111 down to 69 to 71 KiB/s and the top writer from about 25 down to 12.4 KiB/s. This is the effect of F-PERF-05 and F-PERF-06 (idle audit writes) in the new core. Process 1 CPU is a little lower (3.1 down to 2.9 %), idle RAM about 10 MiB higher (the `device` profile binary is larger than a release one; the figure is inside the budget by 350 MiB).
- Nothing is over budget except the first boot of the first run (10.4 s). Three later boots took 4.0 to 5.3 s, the baseline 4.3 to 6.2 s. See KI-54502 (cold host file cache likely, not proven).
- "Pointer moving" depends on which app is left on screen. When the DOCTOR tile opens (z4-3, z4-4, base5) the figure is 3 to 6 %; when it does not open in the script's 20 s (z4-1, z4-2, base3, base4) the MEDIA app is on screen and the UI program uses 27 to 28 %, still under the 45 % budget. The baseline shows the same split, so this is not a regression. KI-54501.
- App open times are 171 to 401 ms in every run (budget 600 ms); the slowest of the five was 397 and 401 ms when all five opened, against 326 ms in base5.
- p95 of event times could not be measured (KI-54500): the image holds the statistics line, but no line reached the log in a pointer window of 30 s or of 60 s.

## Cameras, stereo, radio (z4-apps.json, same guest, one after the other, 30 s idle sample each)

| State | UI CPU (%) | UI busiest thread (%) | Process 1 CPU (%) | Process 1 busiest thread (%) | Idle writes (KiB/s) | Top writer (KiB/s) | RAM used (MiB) |
|---|---|---|---|---|---|---|---|
| Home, no camera device | 2.66 | | 2.92 | | 69.7 | 12.5 | 1853 |
| Home, two virtual cameras loaded | 2.69 | | 2.89 | | 70.3 | 12.2 | 1860 |
| CAMERAS open and idle | 5.91 | 5.12 | 4.65 | 2.26 (`iyakki-main`) | 57.1 | 9.7 | 1874 |
| STEREO open and idle | 10.50 | 9.10 | 3.62 | 2.16 | 69.6 | 12.4 | 1866 |
| RADIO open and idle (no station playing) | 11.69 | 10.27 | 3.49 | 2.36 | 67.0 | 12.9 | 1875 |

What was possible in QEMU and what not:

- Cameras: QEMU 10 has no camera device, but the image's kernel has the `vivid` test driver as a module. `modprobe vivid n_devs=2` made `vivid-000-vid-cap` and `vivid-001-vid-cap` (plus meta, sdr, touch, vbi nodes); the core's log lists `video0` as "takes pictures" and the other nodes as not. So the apps ran with a camera device present. It is a single virtual camera pair of two separate devices, not a calibrated stereo rig: STEREO was opened and idled, but no depth, calibration or stream was run, and no picture was checked for content. The CAMERAS figure is the idle app, no live view was started.
- Radio: no internet station was played (the guest has no route to a station and the lane did not add one). The RADIO figure is the open, idle app. The UI program costs 11.7 % in it, against 2.7 % on Home: that is the open app's own redraw (bars, animations) with nothing playing, and it is the figure to watch on real hardware (KI-51100 describes the owner's Lenovo case with `aplay` and process 1 at 97 %, not reproduced here).
- Built-in player against `aplay`: not compared. The built-in player was measured by `sound-player-test.sh` only (30 s of a 440 Hz tone, emulated Intel HDA card): no underrun, 1499 wake-ups for 1499 periods of 20 ms, mixer thread 1.30 % of a core (mixing 1.26, whole process 1.78, limit 25). The test has no `aplay` mode and the old image's core has no such self-test, so there is no `aplay` number; the test ended 8 of 9: `card-volume` failed (the emulated card has no output control, KI-54503).
- STEREO at 10.5 % and RADIO at 11.7 % of a core while idle are the highest app figures here and have no budget in `runtime-budgets.json`. They are recorded, not judged.

## Budgets (`dist/release/check-runtime-budgets.py` as printed by each run)

- z4-1: 8 ok, 1 over (boot 10.4 s), 2 unmeasured (app open, p95). z4-2: 9 ok, 0 over, 2 unmeasured. z4-3: 10 ok, 0 over, 1 unmeasured (p95). z4-4: 10 ok, 0 over, 1 unmeasured (p95).

## Known issues filed

KI-54500 (p95 not measured), KI-54501 (DOCTOR open and the pointer figure depend on the app left on screen), KI-54502 (first boot 10.4 s), KI-54503 (sound self-test `card-volume` in QEMU).

## Not measured

Real hardware, a release-profile (LTO) build, a signed image, any live camera stream or stereo depth, a playing radio station, `aplay` against the built-in player, event p95.
