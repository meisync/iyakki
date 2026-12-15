# Slow and hanging tests (the slow bucket)

Like the flaky-test ratchet, but for tests that run very long or hang. Row F-REL-15.

## The list

`dist/release/slow-tests.txt`, one test per line: `package::test_path | reason | YYYY-MM-DD`. `#` lines and empty lines are ignored; a bad line, a duplicate or a missing reason/date is an error with its line number (`python3 dist/release/slow_tests.py check`).

## What the gate does

1. `test-layer.sh` names its layer to `test-with-rerun.sh`, which adds `-- --exact --skip NAME ...` for the listed tests of that layer's crates (`slow_tests.py skip-args core|apps`). The skip is exact, and libtest applies it to every crate of the run, so a name listed once is skipped wherever it occurs in that layer.
2. After both layers, `release-green.sh` runs `dist/release/slow-layer.sh`: the packages are built first (outside the timeout), then each test runs as `cargo test -p PKG --locked -- --exact NAME --test-threads 1` under `timeout` (default 900 s, `--slow-timeout S`), one at a time (the script allows at most 2).
3. Results go to `slow-result.tsv`, a `slow` line in `PROGRESS.txt` and a separate block in `RESULT.txt`. Status: `ok`, `failed`, `hung` (hard timeout; not counted as failed), `stale` (the name ran no test: renamed or deleted, clean the list).
4. The bucket is shown but does not block `PASS`. `./run.sh release-green --slow-blocks` makes failed, hung and stale entries a FAIL. `--no-slow` turns the bucket off (nothing skipped, nothing run separately).

Not covered: `--distributed` (the shard runner has no skipping; there the bucket would only be an extra layer, and the listed tests run in the shards as before).

## Proposing entries

`python3 dist/release/find-slow-tests.py --repo . --date YYYY-MM-DD LOG...` reads cargo test logs (`test NAME has been running for over 60 seconds`; `test NAME ... ok <75.2s>` when `--report-time` was used), counts in how many logs each test appears, resolves the package from `fn NAME(` under `crates/` (unique hit only, else it prints a `# unresolved package` comment), and prints lines in the file format. Nothing edits the list for you. `--min-seconds N` filters.

The first seed (2026-12-14) came from the 44 `*.progress.log` files under `~/iyakki-work/green`: a test is listed when libtest printed its 60 s line in at least 10 logs or in the newest apps run. The `app-event-sources` and `phone-link` thread floods are not listed: no log names a test for them.

## Tests

`python3 -m unittest dist/release/test_slow_tests.py` (parser, skip builder, log parser, classifier, report, `slow-layer.sh` and the skip wiring over a fake cargo).
