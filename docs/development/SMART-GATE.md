# The smart gate: test only what a change can have broken

**For:** anyone who runs or changes the release gate. **You will get:** what `release-green --smart` selects, what it never skips, how a smart pass differs from a full green gate, and what is not proven yet.

## Why

The full gate runs every test of the 160 crates (about 45 minutes on the build host). After a change to a few crates most of that run repeats results that cannot have changed. The smart gate runs the crates a change can reach and leaves the rest for the full gate that a release still needs.

## What it does

`./run.sh release-green --smart [--base REV] [--commit REV]` works like the full gate, with one difference: each layer (core, apps) tests only the crates named by `dist/release/affected-crates.py`.

* **Base.** `--base REV`, or by default the commit of the newest `RESULT: PASS` run under `~/iyakki-work/green` (a smart pass and a pass with flakes never count as a base). With no base every crate is tested.
* **Which crates.** A crate is affected when a changed file lies under its folder, or when it depends (normal, dev or build) on an affected crate. The graph comes from `cargo metadata --offline` (no build).
* **What widens the run.** A change to `Cargo.toml`, `Cargo.lock`, the toolchain, `.cargo/`, or the gate's own scripts and lists (`dist/release/known-flaky.txt`, `test-layer.sh`, `test-with-rerun.sh`, `release-green.sh`, `dist/scripts/testlayers.py`) tests every crate.
* **What always runs for a document.** A change to `FEATURES.md`, `KNOWN-ISSUES.md`, `docs/`, `legal/` or the ratchet data of `iyakki-core` adds `iyakki-core` and `iyakki-core-api` (the contract tests of the core layer, which read those files), but not their dependents.
* **Python tests.** A change under `dist/autotest/`, `dist/scripts/` or `dist/features/` runs `python3 -m unittest discover -s dist/autotest/tests` and `dist/release/test_affected_crates.py`.
* **Unmapped files.** A changed file that belongs to no crate and to none of the groups above is listed as `UNMAPPED` by `affected-crates.py`. With `--strict` it counts as a change to every crate. The smart gate does not use `--strict` yet: look at the list when a new kind of file appears.
* **The same rerun logic.** Failures are run again alone (`test-with-rerun.sh`); a flake that is not in `known-flaky.txt` still fails the run.

## What a smart pass is not

* The verdict is `PASS-SMART`, never `PASS`, and `RESULT.txt` says which crates were tested. It writes no stamp.
* `--image` refuses a smart run: an image, a tag or a cut needs a full `PASS`.
* It cannot see a test that reads a file of another crate without depending on it, or a change in the environment. Files of kinds the table does not know show up as UNMAPPED for that reason. A full run is still required for the cut and should run nightly.

## Look at the selection without running anything

```
python3 dist/release/affected-crates.py --base REV --explain      # each crate and why it is in
python3 dist/release/affected-crates.py --base REV --layer apps --p   # the `-p a -p b` for cargo
```

## Tested and not tested

* `dist/release/test_affected_crates.py`: 13 tests of the selection on a synthetic workspace (file to crate, longest folder wins, transitive dependents, cycles, document and Python changes, unmapped files).
* Run on the real workspace 2026-11-25: 43 changed files since `17d1c75fb` selected 23 of about 160 crates.
* **Not yet run end to end** on the build host: `release-green --smart` itself (the shell wiring was checked with `bash -n` and with an empty selection in `test-layer.sh`). First real run: see the row F-QA-18.

## Watching a gate run: the progress bar and the stall alarm

**For:** whoever waits for a gate. **You will get:** how far a layer is, and a warning when one test program has gone quiet.

* While `release-green` runs, `OUT/PROGRESS.txt` has one line per layer, rewritten every 30 seconds by `dist/release/gate-progress.py` (fed by `test-with-rerun.sh`):
  `core [██████░░░░] 62%  412/660 test programs  elapsed 2h10  about 1h18 left  now: iyakki-remote render_measure (14 min)`.
  The total is the number of test executables in `cargo test --no-run --message-format json`; if that listing is not available it falls back to the number of crates, and with neither it shows `?%`. The time left is the average time per finished program, so it is rough.
* The cargo output reaches `OUT/<layer>.progress.log` line by line while the layer runs (not only at the end). On a terminal the bar is redrawn in place; in a file a plain line is added when the count changes and every 5 minutes.
* **Stall alarm:** when one test program shows no new test result for 20 minutes, `PROGRESS.txt` and the log get `STALL: <program> (no test result for N min) still running: <tests libtest called "running for over 60 seconds">`. It only reports. It never stops anything; stopping a program is a person's decision.
* **Inside one long program (2026-12-13):** `now:` shows the tests the running program has finished, e.g. `now: iyakki-shell (14 min, 3120 tests done)`, so a single program with thousands of tests no longer looks stuck. When `OUT/<layer>.tests.json` (or the file named by `IYAKKI_TEST_COUNTS`; JSON `{program: tests}`) exists from the last run, the percent has one decimal and counts the finished share of the running program (`60.4%`); `gate-progress.py --tests-file` writes it at the end of every run, so the next run reads it. With no such file no fraction is invented: the percent counts whole programs and only the counter moves. The file must sit where the next gate run finds it (copy it from the previous OUT, or point `IYAKKI_TEST_COUNTS` at a fixed path). The distributed gate does not read it yet; its shards are small enough that a program is a short step. `iyakki-shell` is five shards `shell-1` to `shell-5` of the plan (about 230 tests each, `verify-split` proves every test is in exactly one) for the same reason.
* Tests: `python3 -m unittest dist/release/test_gate_progress.py` and `bash dist/release/test-gate-progress.sh` (fake cargo output, no build). Row F-REL-13.
* Per-test time budget: a test that takes more than a few minutes in a debug build should be made cheaper without weakening its assertion. Example: `render_measure::a_change_of_level_does_not_blank_what_the_phone_already_shows` scanned the whole 1920x1080 picture after each of 80,000 simulated steps; it now scans after each arrival of a message, which is the only moment the picture can change (same assertion, same steps).

## The distributed gate: shards on several hosts (`release-green --distributed`)

**For:** whoever runs the release gate. **You will get:** how the gate runs on the AMD host, the paired Linux builders and the two Macs at once, how to read it, and what is measured and what is only estimated. Row F-REL-14.

### Why

The serial gate runs the core layer (118 crates) and then the apps layer (110 crates) on one host: 3 h 20 min on the last clean run, 6 h 12 min on run 8b8279c4, where the `iyakki-agent` lib test program (about 7,500 tests) alone took 4 h 22 min and stalled. Most test programs do not need the AMD host: 235 of 236 crates compile and run on macOS, and the paired Linux builders are idle during a gate.

### How it runs

`./run.sh release-green --distributed [--image]` is the same gate with one different middle step. It runs `dist/release/gate-preflight.sh` first (a busy host stops the gate before anything runs), then `dist/release/gate-shards.py run`, which reads three checked-in files and writes the same `RESULT.txt`:

* `dist/release/gate-shards.plan`: the shards. `iyakki-agent` is four shards by module prefix (generated by `gate-shards.py suggest --list FULL --pkg iyakki-agent`, balanced by test count). Every other crate is in an `@rest:LAYER/KofN` share: a crate added to the workspace lands in a share by itself, and `gate-shards.py plan` fails when a crate is in no shard or in two.
* `dist/release/gate-hosts.txt`: the hosts and the command that runs cargo on each: `amd` (plain `cargo`, which `IYAKKI_CARGO_SHIM` turns into rcargo), the paired builders `hp-test` and `macmini-disk` (`gate-devbuild.sh`, which runs `dist/buildhost/devbuild.py`), and one `macN` per word of `MAC_BUILD_HOSTS` (mcargo). One shard at a time on each host; a free host takes the heaviest waiting shard its pool allows (`pool=linux|mac|amd|any`); a Mac prefers Mac-only shards.
* `dist/release/linux-only-tests.txt`: what cannot pass on macOS. A `crate` line keeps the whole crate on Linux hosts (`@linux-only:LAYER`); a `test CRATE FILTER` line runs the tests whose name contains FILTER on Linux only, and the Macs run the crate with `--skip FILTER` (`@linux-only-tests:LAYER`). A failure on macOS that is a real bug is not listed there: it gets a KNOWN-ISSUES entry.

### How the agent crate is split, and the proof that nothing is lost or doubled

A shard of `iyakki-agent` is `cargo test -p iyakki-agent -- <prefix>::...` (libtest runs a test when its name contains one of the filters); the last shard has `rest=1` and runs `-- --skip <every prefix of the other shards>`. Filter and skip are the same test on the same name, so a test is in exactly one shard, and a test added later (in a new module or an old one) lands in `rest` or in the shard of its prefix without anybody editing a list. Two prefixes that match inside each other's tests (`flows::` inside `webservice::flows::`) are put into one shard by `suggest`.

* Proof: `gate-shards.py verify-split --list FULL.txt --pkg iyakki-agent` simulates libtest's filter on `cargo test -p iyakki-agent -- --list`; with `--shard-dir DIR` (files `NAME.list`, each made with `cargo test -p iyakki-agent -- --list <the shard's arguments from gate-shards.py plan>`) it compares the real shard lists with the full list: no test missing, none twice.
* In the gate: a test that ran in two shards is a note in `RESULT.txt` ("ran in more than one shard"); a missing test cannot happen by construction (the `rest` shard takes everything not named).

### What you read

`$OUT/PROGRESS.txt` has one line per shard (`agent-1@hp-test [████░░░░░░] ...`), the same bar and the same `STALL:` line as the serial gate (20 minutes without a test result; it only reports). The Linux builders print their output only when the pod ends, so their bar stays at 0% until then and cannot raise a stall. `$OUT/shards/<shard>.log` and `.rerun.log` are the full output; `$OUT/shards.summary` and the `shard NAME on HOST Ns` lines in `RESULT.txt` are the times. `RESULT.txt` has the format of the serial gate.

### The rules it keeps

* A failure in the parallel run is run again alone, on the same host, with `-- --exact --test-threads=1` (the rule of `test-with-rerun.sh`): failing again is `failing tests (also failed alone)`, passing is a `load flake`, and a flake not in `known-flaky.txt` is a note that the gate is not green.
* It never kills anything. A shard that produced no test result (ssh down, a builder's claim held, exit 97) is tried once on another host of its pool, and a second miss is a FAIL; a shard no host can take is a FAIL. A bug in the runner itself is a FAIL line, not a silent thread.
* The preflight (`gate-preflight.sh`) refuses when a host has a 1-minute load above 4 (`GATE_MAX_LOAD`), leftover test processes (an `iyakki-jobs-*` folder, a `while :` loop, a pod of an earlier build) or less than 30 GB free (`GATE_MIN_FREE_GB`), or does not answer. It only reports.
* `--distributed` cannot be combined with `--smart`. The serial path is still the default.
* Fewer hosts: `GATE_HOSTS_ONLY=amd,mac1,mac2` limits the runner to those hosts (a shard whose pool then has no host is a FAIL, never skipped), and `IYAKKI_GATE_PREFLIGHT_ARGS="--only amd,mac1,mac2"` limits the preflight in the same way. A dry run of part of the plan: `gate-shards.py run --only core-a,apps-a` (the verdict then says it is not a gate result). The `amd` host runs only when `IYAKKI_CARGO_SHIM` is set (release-green.sh sets it from its environment); without it the host answers 97 and the shard goes elsewhere.
* The proof with real cargo: `python3 dist/release/gate-shards.py proof-script > proof.sh`, then run `bash proof.sh` inside the worktree on a host where cargo works (it runs `cargo test -p iyakki-agent -- --list` for the whole crate and for each shard, and prints `PROOF full=N union=N missing_or_extra=0 ...`). It was run in a builder pod on 2026-12-09: PROOF full=7629 union=7629 missing_or_extra=0 (agent-1 1863, agent-2 1901, agent-3 1873, agent-amd 90, agent-4 1902 tests).

### Linux-only tests (found by running the portable crates on both Macs, 2026-12-09)

`dist/release/linux-only-tests.txt` is the result of three Mac runs of every crate that is not `iyakki-agent`. Short version (each line there says why): the whole crates `iyakki-fw` (its example does not build on macOS, KI-6340), and `iyakki-apps` (shard `apps-sdk` has `pool=linux`; `iyakki-shell` has its own `shell-N` shards with `pool=linux`: 8 tests of iyakki-apps need what only Linux has, the shell needs TestRoots); tests of `iyakki-core` that read `/proc`, memfd, the interface name `lo`, or run a script that uses GNU `sed -i`, `install -D`, `stat -c`, or python 3.11 (`tomllib`); `iyakki-core-local`, `iyakki-devctl`, `iyakki-enchome`, `iyakki-openpgp` (real gpg), `iyakki-webview` (helper program), `iyakki-zram`, `iyakki-usb` (sfdisk, sgdisk, mkfs.fat), `iyakki-webcrypto` (openssl, a second Matrix implementation), `iyakki-shared` (`/proc`), `iyakki-relcheck` (GNU userland), and the golden-picture families of 20 app crates (text measures differently on macOS, KI-6343). One test hangs on macOS (`iyakki-audiolink` wire test, KI-6341). The tests of `iyakki-agent` that need a real Chrome or the OpenSSH sftp client (`flows::browser_tests::`, `sftp_tests::`) have their own shard `agent-amd` with `pool=amd`: the pod of a paired builder has neither.

Two things that are NOT on the list, because they are not about macOS: `the_sdk_docs_are_not_stale` (the generated `docs/sdk/reference/phone.md` was stale at 9ee7e26e8: regenerated in the same commit as this document) and `risky_test_patterns_per_crate_may_only_shrink` (iyakki-shell has 28 risky `sleep` hits against 27 allowed and iyakki-ui-rpc 1 against 0: it fails on every platform until the ratchet table or the tests are fixed).

### Dry run on the integration branch (measured 2026-12-09, commit 9ee7e26e8 plus this change)

Hosts were shared with other lanes, so the times are of a loaded machine: the Mac 107 had a 1-minute load of 18 to 30 and the Mac 104 of 3 to 8 during the runs; the builders `macmini-disk` and `hp-test` were running other pods (hp-test never became free, so only `macmini-disk` ran agent shards). The AMD host was not used (the lead runs that part).

| What | Host | Time |
|---|---|---|
| portable crates, 4 shards `core-a`, `core-b`, `apps-a`, `apps-b`, both Macs in parallel, first run to the last rerun (run 7) | 2 Macs | **852 s (14 min)**; per shard 317 s, 508 s, 192 s, 344 s |
| `apps-sdk` (iyakki-apps 4,300 tests + iyakki-shell) | Mac 107, load about 25 | 1,093 s (with 8 failures that make it Linux-only; run on Linux in the plan) |
| `agent-1` (about 1,900 tests, one process) | macmini-disk pod | test program 437 s; shard 1,140 s with the pod start, the build and the rerun pod |
| `agent-2` | macmini-disk pod | test program 488 s; shard about 19 min |
| `agent-3` | macmini-disk pod | test program 147 s; shard 707 s |
| `agent-4` (the rest) | macmini-disk pod | test program 76 s; shard 590 s |

Why `iyakki-agent` was 4 h 22 min in gate 8b8279c4: the four shards' test programs took 437 s, 488 s, 147 s and 76 s in a 6-CPU pod, so the whole lib program is about 20 minutes of test time when nothing hangs; the 4 hours were a stalled test, not the work. The split by test count (about 1,900 tests each) is not a split by time (`agent-1` and `agent-2` hold the web service, store, flows and devmode tests): rebalance by moving module prefixes when a real gate has per-shard times (`gate-shards.py suggest` is the starting point).

The pod of a paired builder (image `rust:1.99`, not root, no Chrome, no OpenSSH client or server, no real `tar` options) cannot run 10 families of agent tests: they are the `agent-amd` shard (`pool=amd`, about 90 tests) and the other agent shards skip them. They were found by running `agent-1` to `agent-4` in the pod; the failures were: the real Chrome tests of `flows::browser_tests::` and `browsertools::tests::`, `sftp_tests::`, `ssh_real_tests::`, `sshtunnel_real_tests::`, `gitagent::tests::the_real_openssh...`, `linuxapps_tests::a_root_archived_by_the_real_tar...`, and three that depend on the pod's folders (`scope::tests::explains_errors_and_creates_parents`, `extagent::tests::a_failed_agent_run_names_the_lost_drive...`, `keylesschat_tests::another_account_of_an_enabled_agent...`; cause not shown). KI-6345 records the two timing flakes seen there.

### Estimate of the whole distributed gate (an estimate from the measured shard times, not a measurement)

Work to place on the Linux hosts (AMD, hp-test, macmini-disk): four agent shards of about 19 min each, `apps-sdk` of about 15 to 20 min (the Mac time of 18 min; a Linux host is not slower), the two Linux-only shards of about 10 min together, `agent-amd` of about 5 min: about 110 to 120 min of host time over three hosts, so about 40 min on a balanced plan, plus about 3 min of pod start per shard on the builders. The Macs take the portable shards: 14 min. Estimate for the tests of the gate: **about 45 to 75 minutes** with warm target folders (against 3 h 20 min serial); a first run on a worktree that no host has built adds one compile per host (about 10 to 25 min on a builder, unknown on the AMD host). The image step of `--image` comes on top, unchanged. What can make it longer: the AMD host being slower than a builder pod, other lanes loading the Macs (the 14 minutes above ran at load 18 to 30), a builder that is not free (a held claim is retried 6 times, 60 s apart, then tried on another host), and new Linux-only failures that the Mac dry run could not show.

### Tested and not tested

* `dist/release/test_gate_shards.py` (24 tests: plan expansion and the checks, the split proof, runs with fake hosts and a fake cargo: parallel hosts, never two builds on one host, rerun on the same host, flake and real failure, a dead host, a pool with no host, `--only`, no kill call in the source), `dist/release/test-gate-preflight.sh` and `dist/release/test-gate-shards.sh`.
* Not tested: the AMD host through `rcargo` in a gate run (the lead runs it); `hp-test` as a shard host (it was never free); the agent shards `agent-3` and `agent-4` on the AMD host; that the Linux-only list is complete for the Linux hosts (it lists what failed on a Mac; a test that fails only in a builder's pod shows up in the first distributed run, as `agent-amd` did); a full green `--distributed --image` run. The golden families are skipped on the Macs, so a Mac drawing difference can only show on Linux.
* Known cost of sharding: cargo unifies features per run, so a crate whose tests need a feature that only a dependent's dev-dependencies switch on does not compile alone (`iyakki-apps`: plan key `features=`). A new crate with that property fails its shard's build with `the build failed` and is added to the plan the same day.
