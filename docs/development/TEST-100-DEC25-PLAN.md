# Test 100% by 2026-12-25

Owner decision 2026-12-16: every counted row reaches Test 100 by 2026-12-25. Not "if possible": the plan below is the work, and the numbers are reported every hour from `progress-stats.py`.

## Where we start (2026-12-16, rows not deprecated: 3280)

| Test | Rows | Meaning |
|---|---|---|
| 100 | 459 | a real run, end to end |
| 70 | 1615 | real thing in part (real core, loopback, one machine) |
| 50 | 940 | fakes only |
| 30 | 79 | parts |
| 0 | 187 | planned, nothing written yet |

SDK holds 996 of the rows below 100, then IDE 109, BROW 87, MOB 82, FLEET 71, BOOT 45, CLOUD 44, SHELL 42, VOICE 39, NET 39, SET 37.

## Milestone 2026-12-20 (owner, read as: SDK Test +20 points, APPS Test +11 points)

From 65.6 (SDK) and 74.0 (APPS) on 2026-12-16 that is about **SDK 85 and APPS 85 by 2026-12-20**. If the owner meant other numbers, this line changes and nothing else does.

## Decision 2026-12-16 (owner): QEMU counts as real for SDK and app-level rows

Since the boot and the devices work with our changes, a QEMU run of the gate image may take an SDK or app row to Test 100. Hardware rows (a part is the point of the row) still need the part. `dist/features/raise-from-run.py` allows 100 for `qemu` runs and still skips rows whose map entry needs a hardware capability.

## The rule stays

Test is raised only for what was run: machine, date and what ran go in Notes. A row that cannot be run on any machine we have stays below 100 with the reason; it is a blocker list, not a relabel. The target is met by running, not by editing numbers.

## The work, in waves

1. **50 to 70 (940 rows), 16-18 Dec.** Real-core tests on the Mac hosts (lanes real6, real7 and the next slices). Fakes-only rows get a test against the real core, real sockets and real files.
2. **70 to 100 (1615 rows), 17-23 Dec.** One scenario file per area for the dev client (`dev steps`) that runs unattended on a real device and covers many rows at once; each row names the scenario and its step in Tests. Devices: Mac mini 2018, HP, Pi 5, Lenovo (when back), MacBook Pro (no reboot), KV260 when on the network. The gate image runs the same scenarios in QEMU for the rows that need no hardware.
3. **0 and 30 (266 rows), 17-21 Dec.** Impl first (Impl before Test), then wave 1 and 2.
4. **Hardware rows**: camera, microphone, touch, Wi-Fi, GPU, Bluetooth, sound: run on the device that has the part; the machine list per row goes into the lane brief. A part no machine has is bought or borrowed on 17 Dec (owner), not skipped.
5. **24-25 Dec**: gate on the final commit, numbers, release notes.

## Capacity

Six to eight agents at a time: Mac hosts for wave 1, one agent per reachable device for wave 2, the AMD PC for QEMU and the gate. Merge each lane as it finishes; the merge line is `integration/beta.2-m3`.

## Daily report

ALL, SDK, CORE, APPS Test % each hour; rows raised per day (target about 320 a day); blockers with the machine or part needed.

## Owner commitment 2026-12-16

The parts and the machines (items 2 and 3 of the hand-over list: supplied parts, and Lenovo, Pi 5, KV260 back on the network) arrive today. Device lanes for each start the moment `dev info` answers.
