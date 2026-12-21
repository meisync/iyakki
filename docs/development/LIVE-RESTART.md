# Live restart: a new program without a device restart

Owner 2026-11-15: no device restart for an apps change or a core change. Only the **device layer** (kernel, modules, base image, boot files, first stage) may need a reboot. Status (2026-11-27): the module, its wiring into PID 1 and the request path are built, and a hot push
(`iyakki dev push-apps`, section "Hot push" at the end) applies a new core program and a new UI program without a device restart, proven in a QEMU guest; the real-device proof is **Manual needed**. It is
**off by default**: nothing acts unless `/etc/iyakki/live-restart.enabled` exists, and no image ships that file (`iyakki dev patch live-enable` creates it through a patch, no root needed).

## 1. Which layer decides what

| Changed | Verdict | Route |
|---|---|---|
| ui/apps crates (`iyakki-apps`, `iyakki-shell`, `iyakki-uikit`, tile crates, ...) | `live-ui` | the shell is a thread of the core program, so today this is the same as `live-core` (see 2) |
| core/base crates (`iyakki-core`, `iyakki-agent`, libraries below them), `Cargo.toml`/`Cargo.lock` | `live-core` | in-place re-exec of PID 1 (section 3) |
| kernel config, modules, boot files, first stage (`iyakki-stage1`), image recipe (`dist/buildroot` recipes, `layers.txt`), `iyakki-boot` | `reboot` | staged update (`quick-push.sh` / `nightly-push.sh`, `iyakki dev update`) and `iyakki dev reboot` |
| docs, scripts | `nothing` | |

`./run.sh fast` (`dist/scripts/fast-loop.py`) prints the verdict before it builds or sends anything and stops on `reboot`. `iyakki dev push-apps --layer VERDICT` says the same on its side and
refuses `reboot`. The rule is a function with a test (`dist/scripts/test-fast-loop.py`).

## 2. Tile programs: there is nothing to restart

Finding of this round: the `iyakki-tile-*` crates are **libraries** linked into the one `iyakki` program (`iyakki-shell` depends on `iyakki-tile-host`; the apps in `iyakki-apps` adapt the
tile crates). A tile is not a process, so "restart only that tile's process" does not exist today; it would exist only after the process split (`iyakki-ui`, F-SPLIT-03). The tile apps that
*are* separate (WASM tiles from the store, `iyakki dev push DIR --watch`) already reload without a restart. Therefore every change to a built-in tile goes through section 3.

## 3. The in-place re-exec of the core (PID 1)

Like `systemd daemon-reexec`. The kernel keeps the process id; the program image is replaced.

1. **Request** (built 2026-11-16, tested with a fake exec only): `iyakki live-restart PROGRAM` leaves a request file (refused unless the flag file exists and PROGRAM is an executable program file; good for 60 s); the running program looks every two seconds (a thread started only when the flag file exists) and carries out a fresh one with `perform`. Run it through `dev shell` (one approval card per command, shown on the device) or a chat tool with an approval card. Refused unless the flag file exists, the
   device is not in the "reboot needed" state, and no sign-in or vault operation is half done.
2. **Prepare** (`liverestart::prepare`, built): check the new file (regular, over 1 KB, ELF header); copy the *running* program to `/run/iyakki/live-restart/previous` (memory, 0755);
   list the core's children with pid, name and start tick (`/proc`); write `state.json` atomically (phase `exec`). No secret goes in it.
3. **Secrets** (`hand_over`/`take_over`, built): what must stay unlocked (the vault key of the signed-in sessions) goes into a `memfd`: RAM only, never a disk, close-on-exec switched off so the
   new program inherits it; only the descriptor number is in the state file. `take_over` does not close it, so a rollback can pass it on again; `mark_healthy` closes it.
4. **Exec** (`perform` + `RealExec`, built): `exec()` of the new program with the same arguments. Same pid, same parent (the kernel), same children, same open memory files. Rust's own
   descriptors (screen, input, sockets) are close-on-exec and are opened again by the new program.
5. **Start** (`liverestart::begin`, built; the call in `main` is not): first thing in the new program. It sees phase `exec`, writes `starting`, and `adopt` compares the listed children with
   `/proc`: same pid **and** same start tick **and** still our child = adopted; a pid reused by another process, or a child that ended, is reported as lost so its owner starts it again.
6. **Health** (`mark_healthy`, built; the call site is not): the new program reports healthy when the shell has drawn its first frame and the services answer. It does this where it confirms the
   start to the boot loader (`bootconfirm`).
7. **Watchdog and rollback** (`watchdog`, `rollback`, built): a thread of the new program waits `HEALTH_SECONDS` (20) for the report. Without it: write `reboot-needed`, set phase `rolled-back` and
   `exec()` the kept `previous` program. That program sees `rolled_back` in `begin`, adopts the children again, and refuses another live restart until the device restarts (`/run` is memory, a
   reboot clears the block). If even that exec fails the message says "restart the device".

## 4. What is not built, and why it is the hard part

* **Re-entry of the start sequence.** `serve` as PID 1 does one-time work (mount `/proc`, early boot, driver loading) and starts background threads (late boot, hotplug, storage watching, the
  web service, the supervisor threads). After an exec the one-time work must be skipped (the `/proc/self` check already treats it like a container start) and the **thread starts must be
  repeated**. That needs the start sequence split into "once per boot" and "once per process", a refactor of `main.rs`/`boot.rs` that is best done with a QEMU run at every step. Until then a
  re-exec would leave the new program without its watchers. This is why the module is not wired in.
* **Signed-in sessions.** The shell holds sessions in memory. Handing over the vault key is built (3); serialising the sessions (who is signed in, which app is open) into the state file is not.
* **Zombies and signals.** The new PID 1 must reap children that ended during the exec (the first `waitpid(-1)` loop does); the signal mask and dispositions are inherited and must be reset at start.
* **A crash of the new program** before the watchdog thread exists is a kernel panic (PID 1 died). Covered only by the existing guard (`patches/boot-count`, the loader's try counter): the device
  reboots and the stored patch is switched off after repeated failures. A live restart therefore never leaves a device that cannot start by itself, but a crash costs one reboot.
* **A change of on-disk or socket formats between the old and the new program.** Both programs must read the state file (`format`), the data folder (the existing migrations are two-phase) and
  the socket protocols they share with the children (k3s, audio helpers). A change that breaks that is a `reboot` change by hand; the loop cannot tell.

## 5. Test status

| Part | Test | Proof |
|---|---|---|
| state file, refusal when off, ELF check, no state left after a refusal | unit tests in `liverestart.rs` | run here |
| adoption with a reused pid, lost children | unit tests with a fake `/proc` | run here |
| health in time, no health: rollback exec, block until reboot, failed rollback exec | unit tests with a fake `Exec` and clock | run here |
| secret in a memory file (not in the state file, readable twice, closed when healthy) | unit test | run here |
| real `exec()`: same pid, running child still alive, secret and state read by the new program | unit test with a child process and `/bin/sh` as the "new program" | run here |
| the whole in a booted guest (PID 1 re-exec, shell drawn again, k3s kept) | QEMU: `dist/buildroot/qemu-test.sh` boots a real image, but the wiring in 4 must exist first | **not run** |
| on a real device (screen, input, audio, k3s, signed-in session) | Manual needed | **not run** |

## 6. Safe fallback order

1. Refused before anything changes (flag off, bad file, reboot-needed state): nothing happened.
2. exec fails: the old program keeps running, state removed.
3. New program does not report healthy in 20 s: the old program is started again, live restart is blocked until a reboot.
4. Old program cannot be started: "restart the device"; the boot loader's own try counter and the stored patch guard protect the next start.

## Vault key hand-over (2026-11-16: built, tested without a guest)

Built as designed, with two differences: the descriptor number travels in the environment variable `IYAKKI_LIVE_KEYS_FD` (set by a `before_exec` hook, read once by the new program's `build_shell_env`) and not in the state file, and the keys are packed by `iyakki-agent::livekeys` (JSON, hex). `LocalVault::unlock_material` and `unlock_with_material` are in `iyakki-agent::vault`; `Services::export_session_keys` and `import_session_keys` in `services.rs`; `on_resume` reports a vault that was handed over as open. Tests: a vault exported and imported into a second `Services` over the same files opens without the password, a wrong key opens nothing, an invalid name or kind is ignored, and no key is found in any file of the data folder. Not run: the exec with the descriptor surviving on a booted guest.

1. **What is handed over.** For each signed-in person, the unlocked key material of the personal vault and, for an administrator, of the system vault: 32 bytes each, never the password. New in `iyakki-storage::vault` (the vault module): `LocalVault::unlock_material() -> Option<Zeroizing<[u8; 32]>>` (only while unlocked) and `LocalVault::open_unlocked(path, slot, material)` (checks the material against the vault's own check value, so a wrong or stale key is refused and the vault stays locked).
2. **Who packs it.** `Services::export_session_keys() -> Vec<SessionKey { user, kind, material }>` and `Services::import_session_keys(...)`. Neither writes to disk or to the log; the audit line says only how many were handed over.
3. **The channel.** `perform` is given the memory file from `hand_over("session-keys", json)` as `secret_fds` (close-on-exec off for it only). The state file names the descriptor number, never the content. The new program calls `take_over(fd)` first thing in `main`, before the shell exists, imports the keys, and closes the descriptor when it reports healthy (the existing release rule).
4. **Rules.** Only a live restart hands keys over: a crash resume (F-SHELL-65) never does. Only people who are signed in at that moment. If the new program fails to start, `perform` closes the descriptor and the old program still holds its own keys. The memory file is sealed against writes after it is filled and has mode 0600.
5. **Tests that can run without a guest.** A vault unlocked with a password, exported, imported into a second `Services` over the same files, opens without the password; a wrong key is refused; nothing readable lands in the data folder or in `state.json`; a failed exec leaves the old vault open.
6. **What cannot be shown here.** The exec itself with the descriptor surviving (`/bin/sh` as the new program is already the pattern of the existing unit test) and a real signed-in session on a booted guest.

## What the new program reports, and what the old one does before the exec

* The new program reports healthy from the shell thread right where the first frame (the sign-in screen) is about to be drawn (`report_healthy_soon`), after two seconds. Before this round it was a timer in `main`.
* Before the exec the running program runs the registered hooks (`before_exec`): the shell loop is told to leave so the screen is let go, then the disks are synced. Threads that are still running die with the exec; children are adopted by pid and start tick.

## Hot push: `iyakki dev push-apps` without a device restart (2026-11-27)

**2026-12-20:** a restart of the UI program (a live push of it, a crash) no longer runs the boot display sequence: see
[UI-RESTART-DEVICE-CHECK.md](UI-RESTART-DEVICE-CHECK.md) (quiet start, kept card handle, 20 s first-frame rule; KI-50700; device check pending).

Owner demand: "we used to do hot deployments when there is no kernel change involved". What a real Lenovo showed the same day (measured, not a guess): the first push after a stock image is stored for the next start
(the stock program has no live-restart code); a second `push-apps` was refused ("a patch called push-apps is live already ..."); a whole-file push is refused above 64 MB (the core is 148 MB); a hand-made patch
under another id is accepted but "PID 1 files are never applied by patch apply"; and `iyakki live-restart PROGRAM` run through `dev shell` fails with "Permission denied" because the dev shell is an unprivileged
user and `--root` is only honoured for a computer that acts as `root` (the paired computers act as `admin`). So the documented "run it through dev shell" could not work for a normal pairing.

**The fix keeps root out of the picture.** The CORE (process 1, root) takes the request through the authenticated developer API and writes the request file itself. No computer is granted root and no rule of
trusted-computer mode changed: the new route needs the scope `update` and the patch approval card (a trusted computer answers it like any patch; the core program is a PID 1 file, so the shell scope and its approval
count too, exactly as for every other patch of that file), and every request is an audit line.

| Piece | Where |
|---|---|
| `POST /v1/dev/patch/live?id=ID` (scope `update`, patch card): turn the staged pack into the new program, keep it for the next start, ask the core to run it | `iyakki-agent::devmode::patch_live::push`, route in `api.rs` |
| `GET /v1/dev/patch/live/status` (scope `update`): process id, uptime, sha256 of the program that runs, build note, UI program and its pid, flag, block, last error | `patch_live::status` |
| `iyakki dev push-apps --bin FILE [--target /usr/bin/iyakki-ui] [--against OLD] [--next-boot]` | `cli_push_apps.rs`: plan and stage as before, then ask the core, wait until it answers with the new program, print the time |
| `iyakki dev patch live-enable` (the flag file by a patch, live) and `iyakki dev patch live-status` | `cli_patch.rs` |
| the core's side: flag, block, request file, UI restart | `iyakki-core::livehost`, `uiprocess_live` |

**One push, step by step (core program).**

1. The client builds the delta against the program the device runs (`--against` the first time, then the program it pushed last) and sends it through the existing plan and stage calls. `plan` accepts a delta
   whose old sha256 is the file in the system OR the program that runs now (after a live restart these are different files).
2. `POST /v1/dev/patch/live`: the core refuses unless the flag file exists, no earlier restart was rolled back, and no sign-in or vault operation is half done (a counter held by `unlock_user_vault` and
   `reset_user_vault`). It makes the new program in `/run/iyakki/live/core-SHA12/iyakki` (a folder per program, the file keeps its name: the kernel names the process after the file) (memory; the delta is applied against whichever of the two files has the recorded sha256; size and sha256 of the result are
   checked against the pack) and keeps a copy as a patch layer for the next start under `push-apps-core-a` or `-b`, whichever is not in use by the running system (a layer in use cannot be replaced; this is why a repeat
   push no longer meets "live already"). The older copies stay active until the new program reports healthy; `pending.json` names them.
3. The core writes the request (`liverestart::write_request`: flag, block, an executable file, good for 60 s). A thread of the core takes it within 250 ms (it now runs whether or not the flag existed at start, so the
   flag can be created later by a patch) and calls `perform`: copy the RUNNING program (`/proc/self/exe`, which also works when its file was replaced) to `previous`, write `state.json`, hand the vault keys of the
   signed-in people over in a memory file, stop the shell loop, sync, `exec`. Same process id, same children.
4. The new program starts as process 1 with `/proc` mounted: `liverestart::begin` finds the state, the boot steps are skipped, the per-process steps run. The UI program of the old core is still running (adopted by
   process 1) and its socket is gone: the new core stops it (`uiprocess_live::stop_children`) and the supervisor starts a fresh one.
5. The new program reports healthy when the shell is about to draw (2 s later); a thread then commits the copy for the next start (`patch_live::commit`: the older copies go). If it does not report in 20 s the
   watchdog starts `previous` again, the block `reboot-needed` is written (a restart of the device clears it, `/run` is memory) and the new copy for the next start is dropped (`discard`). If the exec itself fails the
   old program keeps running, the copy is dropped and the status says why; the client stops waiting at once.
6. The client polls the status until the program sha256 is the new one, then prints the time from the request to the answer and from the push to the answer, and the process id before and after.

**A push of the UI program only** (`--target /usr/bin/iyakki-ui`, the image default since alpha.11; no shell scope needed, a normal path): the core does not exec. It stops `iyakki-ui` and the supervisor starts the new
file (`uiprocess_live::request_restart`, taken by the watch thread within 200 ms); if the pushed program keeps crashing the supervisor gives up on it and the program of the image is started again before the shell
falls back to a thread. The core keeps its process, its program and its uptime. With `iyakki.ui=thread` there is nothing to restart and the push is refused with that hint (push the core program).

**Order the owner follows.**

```
# once per image that does not carry this code: stored for the next start, then restart the device (iyakki dev reboot)
iyakki dev push-apps --bin target/.../iyakki --against /path/to/the/iyakki/of/the/image --layer live-core
# once after that start: the flag file by a patch (no root, no restart)
iyakki dev patch live-enable
# every change of the core program from now on, no restart
iyakki dev push-apps --bin target/.../iyakki --layer live-core
# every change of the UI program, no restart of the core
iyakki dev push-apps --bin target/.../iyakki-ui --target /usr/bin/iyakki-ui --layer live-ui
# what runs now
iyakki dev patch live-status
```

A push to a device where the flag is off, or whose program has no such route, is stored for the next start as before and the output says why. `--next-boot` forces that.

**What was shown in a QEMU guest** is in FEATURES.md (rows F-SPLIT-02 and F-SPLIT-06) and `dist/qemu/session-checks.list` (profile `ui_live`). **What is not shown:** a real device (display, touch, sound, k3s, a signed-in session
with a vault), children other than the UI program (the new core does not look at what else it adopted), and the person at the sign-in screen with the UI program: the signed-in session lives in the UI program, so
a restart of the core takes the person back to the sign-in screen unless the developer-mode resume ticket (F-SHELL-65) is on. See KNOWN-ISSUES.md.

## First real hot push on a device, 2026-11-29 (Mac mini 2018, one run)

Image first, hot pushes after (KI-1590): a device whose image does not carry `/usr/bin/iyakki-ui` (alpha.10 and older) cannot take the UI program by a push (a patch file is at most 64 MB, `iyakki-ui` is about 100 MB, and a delta needs the file it is made against). So the order is:

1. Build the alpha.11 image: `nightly-push.sh --no-cargo --version 0.1.0-alpha.11-ui1` with the core, the store server, the audio decoder and `iyakki-ui` built first (`--bin`, `--ui-bin`, `--base`, `--kernel-from` after `--`); signed (`IYAKKI_SB_KEY`, `IYAKKI_SB_CERT`), pack 477 MB (`ROOT.SFS` 479 MB, signed `bzImage` 14 MB). A pack for a single-root lean install, not a layered one.
2. Boot it in QEMU (lean image through UEFI, GRUB, kernel and first stage; then `session-checks.py` on the repacked image: `ui_default_tree`, `ui_default_socket`, `ui_default_restart`, `ui_last_resort`, `shared_folders`, `media_samples`, `firewall_presets` all PASS; the three checks that need a root door want `IYAKKI_QEMU_ROOT_KEY` and an `authorized_keys` laid over the test initrd).
3. `iyakki dev update PACK` (22.7 s, 8 files), `iyakki dev reboot`, sign in (about 60 s to the sign-in screen), `dev status`: `UI program running`.
4. `iyakki dev patch live-enable` (0.3 s).
5. UI only: `push-apps --bin NEW --target /usr/bin/iyakki-ui --against IMAGE_FILE --layer live-ui`: 4 KB delta, push exit 0 in 4.4 s, UI answers with the new program 1.0 s after the request, process id changed, core uptime continuous, the open app came back (resume).
6. Core: `push-apps --bin NEW --against IMAGE_FILE --layer live-core --shell`: the base file for `--against` must be the image's own `usr/bin/iyakki` (extract it from `root.sfs`; the cargo output has another sha256 and the push is refused, nothing changed). Exit 0 in 9.7 s, new program 4.5 s after the request, same process id 1, no restart.

Not shown on this run: a real code change (the pushed programs were the image's own files with 4 KB appended), the watchdog rollback on a device, the vaults after a push (they stay locked after the resume), and the 'dev cluster stopped and was restarted' alert after the core exec. After a core push the UI program is the image's file again, not the one pushed earlier. Cleanup used: `dev patch remove push-apps-ui-a`, `push-apps-core-a`, then `dev reboot`; the device came back on the image's programs. Evidence: `~/iyakki-work/hotpush/` (logs, screenshots).

### What the first real run showed, and what was done about it (2026-11-29, rows F-SDK-1370 to F-SDK-1372, KI-1600 to KI-1602)

Found by reading the code and the tests; each one needs a device run to close (Manual needed).

1. **The vault after a restart of the UI program (KI-1600).** The audit line 'the vaults stay locked' was fixed text. The core's services keep the unlocked vault key in the core's memory, and nothing locks it when the UI connection closes, so a restart of the UI program alone leaves an open vault open. After a restart of the core the keys are handed over (`export_session_keys` / `import_session_keys`, section 3). The person's password never crosses the UI socket and is never written. What was wrong: (a) the words, now measured (audit `login.resumed` says 'kept open' or 'locked'; the welcome says 'Your vault stayed open'; a locked vault gets a toast and an inbox entry naming Settings, Vault, Unlock my vault, never silence); (b) the core bound any account for a resume with no check. Now `on_resume` and `AccountsApi::resume_session` on a connection nobody is signed in on are refused unless the core's own resume ticket (F-SHELL-65: developer mode on, the switch on, this boot, 90 s fresh) names that account; the refusal is audited as `ui.resume.refused`. A password sign-in is unchanged. Without developer mode nobody is put back: after a crash the person signs in with the password; the core's vault stays open in memory until sign-out (unchanged).
2. **'Dev cluster stopped and was restarted' after a core push (KI-1601).** A bug. The new core process started a second k3s because it has no handle on the old one's process (the children stay, section 3). It now finds its own k3s server (child of this process, its program the installed k3s) and watches it by process id (audit `devcluster.adopted`); Stop ends it; if it really ends, the usual back-off restart and alert apply.
3. **The UI program after a core push (KI-1602).** Not documented and not intended: the core always began from `/usr/bin/iyakki-ui`. The path of a pushed UI program is now kept in `/run/iyakki/live/ui-program` (memory, gone with a restart of the device) and the next core process starts that file; if the file is gone, outside the live folder, or the program is given up on, the image's file runs. After a reboot the stored patch layer applies as before.

### Second device run, with REAL code changes (2026-11-29, Mac mini 2018, image 0.1.0-alpha.11-ui2 at commit 08ad465c6 plus the QEMU checks)

Built from HEAD incrementally (core 214 s, `iyakki-ui` 137 s more, pack and QEMU boot test 111 s; signed), pack `~/iyakki-work/packs/alpha11-ui2`, scripts and evidence in `~/iyakki-work/hotpush2/` (`c/` holds the device run: screenshots, push logs, audit). QEMU first: `ui_default_tree`, `ui_default_restart`, `ui_default_resume`, the new `ui_default_resume_vault` (the vault read from the core's doctor report, not from an audit line), `ui_last_resort`, the new `live_core_keeps_ui_program`, `shared_folders`, `media_samples`, `firewall_presets` all PASS (the guest has no k3s). Then `dev update` (22.8 s), `dev reboot`, sign in with the password at the sign-in screen.

| Step | Result |
|---|---|
| UI change: the SAMPLE tile's sub-line "Built on the UI SDK" changed to "..., hot push 2" in a scratch edit (not kept), `iyakki-ui` built in 17 s | `push-apps --target /usr/bin/iyakki-ui --against FILE_FROM_root.sfs --layer live-ui`: 1533 KB delta, exit 0 in 4.7 s, UI program answers 1.0 s after the request, new process id (381 to 13060), screenshots before and after show the new text in the header of the open Widgets app (`d1-before.png`, `d2-after-ui.png`); no sign-in screen: the session came back at the same app; audit `login.resumed ... the vault the core kept open stays open`; the core's doctor report has no locked-vault finding before and after |
| Core change: the live-status build note edited in a scratch edit (not kept), core built in 109 s | `push-apps --against FILE_FROM_root.sfs --layer live-core --shell`: 7 KB delta, exit 0 in 8.3 s, "the core answers with the new program 3.0 s after the request", pid 1 kept, up 258 s without a restart; the pushed UI program kept running (`/run/iyakki/live/ui-107e8fd6311e/iyakki-ui`, new process id; F-SDK-1372, KI-1602 fixed); screen and open app unchanged; vault still open (doctor report) |
| Dev cluster after the core push | **NOT fixed (F-SDK-1371, KI-1601):** the audit shows `devcluster.alert The dev cluster stopped and was restarted` 3 s after the request, there is no `devcluster.adopted` line, and the doctor report says "The dev cluster is stopped, although it is set to start by itself", while k3s (pid 2147, one server, same process id) kept running and no second k3s started. No `devcluster.start`, `.start.refused` or `.autostart.failed` line is audited. The cause is not found (the unit tests call `start` directly; the real path is `autostart` in the new process). |
| Cleanup | `dev patch remove push-apps-ui-a push-apps-core-a`, `dev reboot`, sign in: the device runs the image's programs again (core 96cb55047672, UI 4aecd60f8a49), the live-restart flag stays as it was |

Still not shown on a device: the watchdog rollback, a locked vault and its notice, the k3s adoption.

## Lane V 2026-11-29: staying signed in, helpers once, every sign-in waited for

* **Stay signed in (F-SDK-760).** After the exec the new core reads the vault keys (`take_over`), then `livekeys::hand_over_session` writes the resume ticket for the first person whose personal vault was open and `live-handover.json` (this boot, 120 s, mode 600, no secret): inside that window `SessionResume::allowed` is true whatever the developer switch says. The UI program the new core starts asks `who()` and is put back at the desktop without the sign-in screen. Open apps come back only if the old ticket was fresh (F-SHELL-65). One person only (F-SDK-4900); apps without the switch (F-SDK-4901).
* **Helpers once (F-SDK-761).** `helpers::keep_running` calls `livechildren::reconcile` before its first round: a child of the core with the file name and arguments of a helper about to be started is stopped; everything else is left alone. Not adopted: F-SDK-4902.
* **Waits for every sign-in step (F-SDK-762).** `iyakki-sec::livebusy` is the one counter; `patch_live::busy_now` reads it. Held by the services' login, resume, password change, vault unlock and reset and by the account store's authenticate, create, delete and set-password. Not yet: the encrypted-home forms and Disks unlock (F-SDK-4903).
* **Owner runs on a device or image (Manual needed).** Checks in `dist/qemu/session-checks.list`, profile `ui_live`, with `IYAKKI_LIVE_BUILDS` set (`./run.sh test-qemu`): `live_hot_stays_signed_in`, `live_hot_children_once`, `live_hot_kept_for_next_start` (layered image only), `live_tile_walk_record` (twice: as booted and with `iyakki.ui=thread`, then `python3 dist/qemu/tilewalk.py compare tilewalk-program.json tilewalk-thread.json`).
