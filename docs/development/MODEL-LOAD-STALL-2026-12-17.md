# UI not responsive while a local model runs (lane modelload, 2026-12-17)

Report: on the HP (lean image on a USB SSD) with the local Lemonade `lemonade-local (this computer)` and Gemma-3-4b-it-GGUF used from LAB > Vision, the UI goes NOT RESPONSIVE while the model runs, perhaps while it loads from the USB SSD. Read-only evidence just after a restart: 31 GB RAM, load 0.85, I/O pressure `full` avg60 6.4 percent (12 s total since boot), memory pressure 0. The shell once showed "no screen is being drawn" after Tales (KI-37906, unproven).

Result: code search only, no device. No single proven cause. One real draw-thread wait on the server was found and fixed; the rest is marked so the next HP run names the cause.

## Where the draw thread can wait on model work (findings)

The draw loop is `iyakki-shell::backend::run_fb`: it handles events and the 33 ms tick, then draws. Anything an app does synchronously inside an event or tick holds the screen.

| Path | Waits on | Verdict |
|---|---|---|
| LAB Refresh: `CoreLabPort::refresh_models` -> `Services::refresh_lemonade` (GET `/models?show_all=true` and `/health` per server) | the model server, no short timeout | BLOCKING, FIXED (KI-37991): now a worker thread |
| LAB > Vision Describe: `start` -> `rig()`, `model_remote()` (catalogue, twice), `read_path`, audit lines | calls into the core (a socket call when the UI program is split from the core) | not blocking on the model server (the catalogue is the cached list), but each is a core call on the draw thread; MARKED (KI-37993) |
| The vision call itself (`VisionBackend::ask`, file read, camera, screen) | the model server, large files | already on a worker thread (`tab::spawn`); partial text comes back through a mutex |
| `check_vision` | `lemonade_model` from the cached list | no network |
| Chat/LAB model choosers, `vision_candidates`, `vision_model` | settings and `lemonade_cached` | cache only |
| Settings > Models: detect, save, read lists, load/unload | the server | already run as jobs (`self.job.start`) |
| Tales picture check `lemonade_live_model` | the server | inside the picture worker, not the draw thread |
| `lemonade::local_get` / `probe_local` (400 ms connect, 1.5 s read, 0.5 s write) | local server | used from the agent (voice pack, quick install, RAG tools) and the STT detect worker, none on the draw loop; worst case 2.4 s per port |
| Per-frame or per-page-open probes | | none found |
| Reading model files, starting or waiting on the model server from the shell | | none: the server runs as a k3s pod, the shell never starts it |
| Sync disk I/O on the draw thread (large reads, fsync, logs) | the USB SSD | no large read found in LAB; the per-round log and audit writes are small. If the USB SSD is saturated by the model load, any small write can still wait (see below) |

Server side: `quickinstall::lemonade_manifest` ran the pod with CPU request 500m, CPU limit 6 and no I/O limit, and no priority class. On a 4 to 8 CPU laptop a loading or answering model could take nearly every CPU, and a model read from the USB SSD saturates the one disk the shell, the core and the logs also use. The load average of 0.85 and the 6.4 percent I/O pressure read after the restart do not show the stall itself (the machine had just restarted), so they neither prove nor clear this.

## What is fixed

1. LAB Refresh no longer waits for the server on the draw thread (KI-37991, row F-SHELL-73). Test: `refresh_returns_within_a_frame_budget_while_the_server_is_stuck_loading_a_model` (fake read blocked until released; the call must return within 200 ms; a second press says "Still reading"). Red first: the function did not exist and the old `refresh_models` made the reads inline, so the same fake would have held the caller for its whole wait.
2. UI stall diagnostic (KI-37990, row F-SHELL-72): `iyakki_shared::stallmark`. Each round of the draw loop is timed; a round of 500 ms or more writes one log line (`shell: ui stall 812 ms; cause: lab.catalogue 790 ms`) and one audit line `ui.stall`. Port calls on the draw thread are marked with `stallmark::scope("label")` when they take 100 ms or more: `lab.catalogue`, `lab.check_vision`, `lab.start`, `external.hand_over`. A stall with no marked slow call says `cause: unlabelled`, which means the time went into drawing, the screen write or an app's own work. Only the single-display loop is timed; the multi-display loop (`backend_kms`) is not yet.
3. The Lemonade pod CPU limit is now all but two CPUs of the machine (1 to 6) instead of a fixed 6 (KI-37992, row F-INST-39). Applies to a new install; an installed pod keeps its old limit until it is applied again.

## What only an HP run can prove

1. Pair the HP (developer mode on). Read first: `dev info`, `dev state`.
2. Select the local model in LAB > Vision (`lemonade-local`, Gemma-3-4b-it-GGUF) with a file picture, press Describe.
3. While it loads and runs, every few seconds: `dev state` (does it answer, which app) and `dev screenshot` (does the screen change, does the pointer move). Note the time to the first answer.
4. Read the cause: `dev logs --system` and search for `ui stall`; the audit log for `ui.stall`. A label names the draw-thread call; `unlabelled` points at drawing or at a starved machine.
5. In parallel (read-only) capture `cat /proc/pressure/io /proc/pressure/cpu` and the pod's cgroup `cpu.stat` and `io.pressure` during the load.
6. Repeat with the AMD PC Lemonade as the remote model (same picture and question). If the remote run does not stall and the local one does, the cause is local CPU or disk starvation, not UI code waiting on the server.
7. Press LAB Refresh while the model loads: the screen must answer at once with "Reading ... in the background".
8. Then close KI-37990 to 37993 by what the lines showed.

## Recommendation for process priorities

- Keep the CPU limit below the machine size (done). For an installed pod, apply the manifest again (Settings > Apps).
- Disk I/O is the likely weak point on a USB SSD: give the Lemonade pod a low I/O weight (cgroup v2 `io.weight`, for example 10 against the default 100) through the container runtime's per-pod setting, or load models from a separate disk when one is present. Not implemented: it needs a measured run first (KI-37992).
- Give the shell and the core a higher CPU weight than the kubepods slice (cgroup `cpu.weight`) or run them with a mild negative nice; the model pod already has a low CPU request (500m), so under contention it shares by weight, but nothing keeps a limit of several CPUs from filling idle ones.
- If the stall line names `lab.catalogue`, `lab.check_vision` or `lab.start`, the core socket is the wait: keep a cached catalogue in the UI program and call the core from a worker (KI-37993).
