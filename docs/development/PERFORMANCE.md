# Performance as a measured, budgeted, tested property (F-PERF, written 2026-12-20)

Owner request 2026-12-20: the Lenovo and the Pi 5 felt laggy (slow mouse with apps open, process 1 busy, idle disk writes, 7 GB of model memory, Radio stutter). A graph can lie (docs/development/NEVER-BLOCK-THE-UI.md), so the figures that matter are measured the same way every time and judged against written ceilings.

## The pieces

| What | Where |
|---|---|
| One measurement run in QEMU | `./run.sh measure-runtime IMAGE_DIR ROOT_KEY --client BIN` (`dist/release/measure-runtime.sh`, driver `dist/qemu/measure-runtime.py`) |
| The ceilings | `dist/release/runtime-budgets.json` (each says what it was measured on) |
| The checker (same exit codes as `check-budgets.py`: 0 ok, 1 over, 2 bad files; `--strict` fails on unmeasured) | `dist/release/check-runtime-budgets.py`, test `sh dist/release/test-runtime-budgets.sh` |
| The same figures on a real machine | chat tool `performance_report` (free, administrators) of the SYSTEM app, `crates/iyakki-app-system/src/perf.rs`; a test keeps its table equal to the JSON |
| p95 and longest event of the UI | `iyakki_ui_sdk::host::event_stat` (histogram per app) and the log line `iyakki-ui: event stats: app=... p95=... max=...` every 30 s |

## What is measured

`boot_to_sign_in_s`, `pid1_idle_cpu_pct`, `pid1_top_thread_cpu_pct` (per-thread table in the results file), `ui_idle_cpu_pct`, `idle_write_kib_s_total`, `idle_write_kib_s_top_process`, `idle_ram_mib`, `app_open_ms_max` (five apps, click to first state, includes one dev round trip), `ui_cpu_pointer_pct`, `ui_event_max_ms` (from the 50 ms `slow tick|event in APP` lines, so 0 means none reached 50 ms) and `ui_event_p95_ms` (only an image that prints the stats line).

A figure that could not be read is `unmeasured`, never `ok`. A ceiling of `null` is `no budget`. QEMU is not a real machine: a budget labelled `measured on QEMU <date>` is a regression guard, not proof that the Lenovo or the Pi 5 is fast.

## Rules

* A ceiling is raised only in a commit that says why. Measure again after a fix and lower it.
* Run on an image whose public key is in `/etc/iyakki/authorized_keys` (the root door); one QEMU at a time, 8 GB RAM free, `TMPDIR` on the data disk.
