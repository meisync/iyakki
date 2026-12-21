# Live core push: a dead-man switch outside the new program (built, unit-tested, not yet proven in QEMU)

Status 2026-12-16: lane pairtest wrote the design; lane coreswap built it (liverestart::probe_program, deadman_script, spawn_deadman; unit tests only, NOT yet run in QEMU). Differences: the sentinel is `sh -c` (no new binary), it acts at 35 s on phase exec or starting with no healthy file, and before the exec the new program must answer `--version` within 5 s (a stub that exits or hangs is refused). No per-boot counter: a sentinel belongs to one push, and a push needs a person or the dev client, so there is no reboot loop. It answers KI-28400.

## What the QEMU pair test showed

Guest of the gate image (0.1.0-beta.1, core 3a66e50a81a8), new core 196b8ae50dab and new UI d0b0a1f50b5d pushed with `dev push-apps --layer live-ui` and `--layer live-core --shell`.

| Case | Result |
|---|---|
| good core, 1 clean and 1 with data (a calendar entry, a chat, the 12 hour clock) | healthy 3 to 4 s after the request, vaults handed over, user stays signed in, data identical |
| new core that runs but never reports healthy (health file made unwritable) | the new program's watchdog started the old core again 20.6 s after the exec, `state.json` phase `rolled-back`, file `reboot-needed`, further live pushes refused until a restart |
| new "core" that sleeps forever (hang before any watchdog thread) | NO rollback: phase stays `exec`, dev port closed for the 250 s watched, kernel and sshd alive. Same picture as the Lenovo push |
| new "core" that exits | kernel panic `attempted to kill init`; with `panic=-1` the machine restarts into the image's own core |

The hole: the watchdog (`liverestart::watchdog`) is a thread of the new program. If the new program never reaches the line that spawns it, nobody is left to go back.

## Design: a sentinel child of the old program

1. `prepare()` already keeps the old program as `/run/iyakki/live-restart/previous` and removes `healthy`. Add one step before the exec: start a **sentinel**, a separate small process (a copy of a tiny static helper in `/run`, or `busybox sh` with a three line script), detached from PID 1 (own session, so the exec does not touch it, and the old program's children list already survives the exec).
2. The sentinel waits for `/run/iyakki/live-restart/healthy` for `HEALTH_SECONDS + 15` s (35 s). The new program's own watchdog fires at 20 s, so in the normal failure case the sentinel never acts.
3. When `healthy` is missing at the deadline AND `state.json` is not `rolled-back`: the sentinel cannot exec PID 1, so it does the one thing any process may do as root: write a line to the data volume (`live-restart-deadman.log`: time, phase read from `state.json`, new program sha) and call `reboot(RB_AUTOBOOT)` (`echo b > /proc/sysrq-trigger` works too). The device comes back with the image's own core; a push that was never reported healthy is never committed (`live::commit_real` only runs after `healthy`), so the broken core is not laid over the root at the next start.
4. The sentinel stops by itself as soon as `healthy` exists or the phase is `rolled-back` (the old program is running again).
5. Guard rails: only when the flag file exists; never reboot while an update or a data migration is staged (`update_interrupted`); at most one deadman reboot per boot (a file in `/run`, plus a counter on the data volume so two in a row stop and leave the device for a person); the reason shown on the sign-in screen after the restart.

Cost: about 60 lines in `iyakki-core` and a 20 KB helper. Cheaper variant with no new binary: the old program forks before the exec, the child `exec`s `/bin/sh -c 'sleep 35; [ -e healthy ] || reboot -f'`.

## What it does not cover

A new program that starts and is healthy but wrong (the deadman sees `healthy`). A kernel hang. A device with no working `reboot` (use sysrq). The Lenovo: its own `state.json` (phase `exec` means the program never started, `starting` means the watchdog did not fire) and the serial or journal of the hang decide whether the cause is the same.

## Also found in this test (not part of the dead-man)

KI-28401: the web service on port 8443 is not started again by a live restart (also after a rollback). KI-28402: a cancelled approval request leaves its card on the screen.
