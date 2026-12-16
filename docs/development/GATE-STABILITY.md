# Gate stability: a gate should fail for the code, not for the machine or the paperwork

**For:** whoever launches a release gate, merges lanes into the gate line, or works a lane that will be gated.
**You will get:** what to run before a gate, how the gate tells a failure of the machine from a failure of the code, and how to find the tests a changed default can break. Row F-REL-16.

## Why (the gates of 2026-12-13 to 2026-12-15)

Most failed gates of those days did not fail for a bug in the product:

| Cause | What happened | What stops it now |
|---|---|---|
| Full disk | The gate worktree grew to 90-200 GB and its temp folder to about 45 GB; the disk filled mid-gate (`No space left on device`) and the layer ran on, failing test after test | `preflight.sh` before the gate; the full-disk stop during it |
| Long temp path | `release-green --commit` put the temp folder under a longer worktree path; about 30 Unix-socket tests failed (`SUN_LEN`) | `preflight.sh` (48 characters); the `[ENVIRONMENT SUN_LEN]` tag |
| Temp folder under `.cache` | `gdrive_door_tests` skipped every file whose path had a `.cache` part, and the gate's temp folder is `~/.cache/...`: "0 files" | fixed in the test (it looks below its own folder only); `pre-gate.sh` runs it |
| Paperwork | `BOUNDARY.md` row, `FEATURES.md` totals, the partial ceiling, the KNOWN-ISSUES format, a ratchet table, the branch tracker, a stale lock file: each seen only at the end of an hour | `pre-gate.sh`, minutes |
| A changed default | browser data protected by default put a `browser-profile` key in every vault; tests that count vault names failed days later | `tests-touching.py` |
| Load | tests that pass alone and fail in a parallel run (a port number taken again, a fixed delay) | fixed where found; the rerun-alone rule stays; flakes carry their kind |

## 1. Before a lane is handed over, and before a gate: `dist/release/pre-gate.sh`

```
dist/release/pre-gate.sh --mac          # cargo on a Mac build host (use this while a gate runs on the main machine)
dist/release/pre-gate.sh                # cargo here
dist/release/pre-gate.sh --mac --quick  # without the agent crate; exit 3, "not a full pass"
```

About 2 minutes on a warm Mac target (99 s measured 2026-12-15), longer the first time. It prints one line per check, `PASS`, `FAIL` (with the fix and the command that repeats it) or `NOT RUN`, and keeps the logs under `~/iyakki-work/pre-gate/`:

- without cargo: the branch tracker has no `MISSING` line; `docs/development/partial-ceiling.txt` equals the partial rows of `FEATURES.md` and its totals line; `dist/scripts/test-ratchets.py --check`;
- with cargo: both lock files match their manifests; the rule tests of `iyakki-core` (`feature_matrix`, `test_ratchets`, `flaky_pattern_ratchet`, `release_version`, `boundary`, `dependency_ratchet`) and `iyakki-relcheck` (`known_issues`); `gdrive_door_tests` of the agent.

A test program that ran no test is a `FAIL`. Exit 0 all passed, 1 a failure, 3 nothing failed but a check was not run. It does not replace the gate: it runs the cheap checks that have failed gates. When a new paperwork rule fails a gate, add its test to the list in the script and a case to `dist/release/test-pre-gate.sh`.

## 2. Before the first build: `dist/release/preflight.sh`

`release-green.sh` runs it by itself; run it by hand before you launch (`dist/release/preflight.sh --wt WORKTREE`). It only reports. It refuses when:

- **space**: the volume of the build folder holds less than 150 GB for a build that starts empty, 50 GB when `target/` is already built; the temp volume less than 60 GB; the short socket folder's volume less than 10 GB; the home volume less than 20 GB. Needs that land on one volume are added up. The numbers are from real gates (worktree 90-200 GB, temp about 45 GB); change them with `IYAKKI_GATE_MIN_BUILD_GB`, `IYAKKI_GATE_MIN_BUILD_WARM_GB`, `IYAKKI_GATE_MIN_TMP_GB`, `IYAKKI_GATE_MIN_SHORT_GB`, `IYAKKI_GATE_MIN_HOME_GB`;
- **tmpdir**: the temp folder's path is over 48 characters and `IYAKKI_SHORT_TMP` names no folder of at most 20 characters (or names a longer one, which the tests ignore);
- **stale**: finished gate worktrees (`~/iyakki-work/green-wt-*`) and what is left in the temp folder hold more than 5 GB together. Each is listed with its size and the command that removes it. Nothing is removed for you: look, then remove what is yours;
- **gate**: another `iyakki-gate*` unit is active.

A refusal ends the gate with `RESULT: REFUSED (ENVIRONMENT ...)` and exit 4 before anything is built. `IYAKKI_PREFLIGHT_SKIP=1` skips it and the result says so.

## 3. During the gate: the machine or the code?

- **Names at once.** `PROGRESS.txt` says `FAILED SO FAR: 2 (a::one, b::two)`; `OUT/<layer>.failed-so-far.txt` holds every name with its test program from the moment libtest prints `FAILED`; `OUT/RESULT-SO-FAR.txt` holds the verdict of the finished layers. These are first-run names: a test counts only when it also failed alone.
- **A full disk stops the gate.** `gate-progress.py` watches the free space of the temp folder, the target folder and the short socket folder. Under 2 GB (`IYAKKI_GATE_FLOOR_GB`), or `No space left on device` in the output while one of them is under 10 GB, it writes `OUT/ENVIRONMENT.txt`, ends the test run's process group and the layer exits 28. The later layers are not run and the verdict is `RESULT: FAIL (ENVIRONMENT: the gate was stopped, the machine and not the code: ENOSPC ...)`. `IYAKKI_STOP_ON_ENOSPC=0` turns the stop off.
- **Each failure has a class.** A test that failed in the parallel run is still run again alone, and only "also failed alone" fails the gate. Its output section then decides the class: `CODE`, or `ENVIRONMENT` with the kind `ENOSPC`, `SUN_LEN`, `ADDR_IN_USE`, `FD_LIMIT` or `NO_MEMORY`. A timeout of a test that ran alone is `CODE` (alone there is no load). A load flake (failed in parallel, passed alone) gets its kind too, and there `TIMEOUT` counts. `RESULT.txt` shows the tag after the name; when every failure is the machine's the first line says `RESULT: FAIL (ENVIRONMENT: all N failure(s) ...)`. The first line always starts with `RESULT: FAIL`, so the tools that read it are not changed.
- An `ENVIRONMENT` verdict means: fix the machine and run the same commit again. It is never a pass.

## 4. Fragile tests: what was fixed, what is still open

Fixed in this lane (each run on a Mac before and after, five times with `--test-threads 4`):

- `iyakki-agent gdrive_door_tests::the_whole_files_app_path...`: failed whenever the temp folder was below a `.cache` folder (reproduced with such a `TMPDIR`); the scan now skips `.cache` only below the test's own folder.
- `iyakki-agent foldershare_tests` (`the_real_share_stops_by_itself_after_many_wrong_passwords...`, the FTPS stop check): "nothing listens on the port" is wrong in a parallel run, another test takes the freed number at once. The check is now "our share no longer takes its own login" (`ftps_share_is_gone`), with a test that puts a foreign listener on the port.
- `iyakki-dash a_late_lookup_is_polled_until_it_answers...`: the fake cluster answered after a fixed 400 ms and the wait counted tries; now the fake answers when the test opens a gate and the wait has a wall-clock bound.
- `dist/scripts/flaky-patterns.py` runs in a copy with no git, so `flaky_pattern_ratchet` can run on a Mac build host.

Seen in the gate logs and not fixed here (cause not known, or it needs a real Chrome, which the Mac hosts do not have):

- `webservice::tests::tiles_tests::the_real_web_ui_in_a_real_chrome_signs_in...` (a load flake in 5 gates: "timed out waiting for the typed line in the tile");
- `apps::ide_tests::tasks_tests::ide_a_workspace_asked_for_through_the_core...` (2 gates: `bg_waiting` is 1 where 0 is expected);
- `story_tests::the_silence_around_the_speech_is_measured...` (1 gate: "lit at 1860 ms, the timing says 1600");
- `pack::tests::two_processes_that_add_different_entries_keep_both`, `lane_h_real_tests::without_the_limiter...`, `script_order_and_what_scripts_see_match_a_real_chrome` (1 gate each).

When you verify a fix on a Mac: `mcargo` copies the worktree and then builds. A build of the copy that was started after you edited a file but before that edit was copied leaves a binary that is newer than your edit, and the next copy does not rebuild it. Edit, then `mcargo`, in that order; when in doubt `touch` the file and run again, and check for a `Compiling` line.

## 5. A changed default: `dist/scripts/tests-touching.py`

Before you change a default or a setting, list the tests that name it, and the names through which its effect is seen:

```
python3 dist/scripts/tests-touching.py browser-profile user_names
python3 dist/scripts/tests-touching.py --runner "dist/buildhost/mcargo WORKTREE_DIR" browser-profile user_names
```

It prints the tests per crate (`file:line  test_name`, and "through the helper" when the test calls a helper of its file that names the word) and one command per crate that runs exactly those tests. Run them before and after the change. It is a text search over test code: fast, no build, no git needed. It cannot see a test that reaches the default through product code only, so for a default that changes what product code does also run the crates that depend on the changed crate (`./run.sh release-green --smart`, on a machine where no gate runs). A word that no test names is exit 3, not a pass.

## 6. Self-tests of these scripts

```
dist/release/test-preflight.sh           # fake df, du, systemctl
dist/release/test-pre-gate.sh            # a throwaway tree and a fake cargo
dist/release/test-gate-environment.sh    # a fake cargo through test-with-rerun.sh, a fake run.sh under release-green.sh
python3 -m unittest dist/release/test_gate_progress.py dist/scripts/test_tests_touching.py
```

Not proven: a real gate with these scripts (they were written while a gate ran, so only fakes and the read-only preflight were run on the gate machine). Look at `RESULT.txt`, `PROGRESS.txt` and `preflight-local.txt` of the first real gate.
