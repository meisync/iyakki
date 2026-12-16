#!/usr/bin/env bash
# Runs the workspace tests, then runs only the tests that failed again, one at a time, and says which kind of failure each was.
#   [IYAKKI_TEST_PACKAGES="-p a -p b"] dist/release/test-with-rerun.sh OUT_DIR       writes OUT_DIR/test.log, test-rerun.log, test-flaky.txt (names that failed in parallel and passed alone)
# Exit 0: everything passed the first time. Exit 3: some tests failed in parallel and passed alone (races or shared state: each is listed and counts as a
# flaky test; since the owner decision of 2026-12-13 every such test is tolerated and listed). Exit 1: a test also failed alone (a real failure), or the build broke.
# For each flaky test the first run's output (the `---- X stdout ----` section: panic message, assert left/right) is kept in OUT/test-flaky-first-run.txt, so the cause
# is visible after the run (release-green.sh copies it next to core.log/apps.log and names it in RESULT.txt).
# A retry never turns a failure into a pass silently: the names are printed and kept.
# Exit 28: the run was stopped because the disk is full (docs/development/GATE-STABILITY.md): gate-progress.py watches the free space of TMPDIR, the target folder and
# the short socket folder, writes PROGRESS_DIR/ENVIRONMENT.txt and ends the test run's process group; that is the machine, not the code, and nothing is re-run.
# IYAKKI_STOP_ON_ENOSPC=0 turns the stop off. The class of each failure is kept: OUT/test-failed-classes.tsv (tests that also failed alone: CODE, or
# ENVIRONMENT ENOSPC|SUN_LEN|ADDR_IN_USE|FD_LIMIT|NO_MEMORY) and OUT/test-flaky-classes.tsv (failed in parallel only; here a TIMEOUT counts as load too).
# While the run goes on, PROGRESS_DIR/<layer>.failed-so-far.txt names every test that has failed so far.
set -uo pipefail
OUT="${1:?usage: test-with-rerun.sh OUT_DIR}"; mkdir -p "$OUT"
cd "$(git rev-parse --show-toplevel)"
KNOWN="dist/release/known-flaky.txt"
# Names of the failed tests in a cargo test log. Three sources, joined: the `test X ... FAILED` line (when a test or its child printed to stderr in between,
# libtest's line is split and FAILED lands on a line of its own), the `---- X stdout ----` headings and the `failures:` name lists. A failed test is never lost to a split line.
failed_names() {
  { grep -E '^test .* \.\.\. FAILED$' "$1" | sed -E 's/^test (.*) \.\.\. FAILED$/\1/'
    grep -E '^---- .* stdout ----$' "$1" | sed -E 's/^---- (.*) stdout ----$/\1/'
    awk '/^failures:$/ {f=1; next} f && /^    [^ ]/ {sub(/^    /, ""); print; next} f && !/^    / {f=0}' "$1"; } | sort -u
}
# IYAKKI_TEST_PACKAGES="-p a -p b" limits the run to those crates (one test layer, dist/release/test-layer.sh); the default is the whole workspace
if [ -n "${IYAKKI_TEST_PACKAGES:-}" ]; then read -r -a PKGS <<<"$IYAKKI_TEST_PACKAGES"; else PKGS=(--workspace); fi
# first_run_output LOG NAME...: the `---- NAME stdout ----` section of each named test (up to the next heading or the `failures:` list); a name with no section says so
first_run_output() {
  local log="$1" n; shift
  for n in "$@"; do
    echo "=== $n ==="
    awk -v h="---- $n stdout ----" '$0 == h {f=1; found=1; next} f && (/^---- .* stdout ----$/ || /^failures:$/) {f=0} f {print} END {if (!found) print "(no output section for this test in the first run: libtest prints one only for a test that panicked)"}' "$log"
    echo
  done
}
: > "$OUT/test-flaky.txt"; : > "$OUT/test-flaky-first-run.txt"
# the first run is APPENDED to test.log by gate-progress.py (open mode "a"): a log left by an earlier gate run made failed_names re-run those old
# failures and list them as FLAKY (gate N2 2026-12-10: 13 "flaky" tests, 11 of them fixed days before; gate 2 had shown old assertion texts and
# was blamed on stale binaries). Start every run with empty logs.
: > "$OUT/test.log"; : > "$OUT/test-rerun.log"
# the first run streams through dist/release/gate-progress.py: every line reaches test.log and PROGRESS_DIR/<layer>.progress.log as it arrives, and
# PROGRESS_DIR/PROGRESS.txt shows the bar and any stall (IYAKKI_PROGRESS_DIR / IYAKKI_PROGRESS_LAYER are set by release-green.sh; default OUT and "test")
PDIR="${IYAKKI_PROGRESS_DIR:-$OUT}"; PLAYER="${IYAKKI_PROGRESS_LAYER:-test}"; mkdir -p "$PDIR" "${IYAKKI_GREEN_HOME:-$HOME/iyakki-work/green}/counts"
# the slow/hanging-test bucket (dist/release/slow-tests.txt, docs/development/SLOW-TESTS.md): test-layer.sh names the layer in IYAKKI_SLOW_LAYER, and the
# listed tests of its crates are skipped here and run later by slow-layer.sh under a hard timeout. IYAKKI_SLOW_SKIP=0 turns the skipping off.
SKIP=()
if [ -n "${IYAKKI_SLOW_LAYER:-}" ] && [ "${IYAKKI_SLOW_SKIP:-1}" != 0 ]; then
  mapfile -t SKIPARGS < <(python3 dist/release/slow_tests.py skip-args "$IYAKKI_SLOW_LAYER")
  if [ "${#SKIPARGS[@]}" -gt 0 ]; then SKIP=(-- "${SKIPARGS[@]}"); echo "test-with-rerun: skipping $(( (${#SKIPARGS[@]} - 1) / 2 )) listed slow test(s) of layer $IYAKKI_SLOW_LAYER (they run in the slow layer)"; fi
fi
TOTAL=0
if cargo test "${PKGS[@]}" --locked --no-run --message-format json >"$OUT/test-list.json" 2>/dev/null; then TOTAL="$(python3 dist/release/gate-progress.py --dir "$PDIR" --count-json "$OUT/test-list.json" 2>/dev/null || echo 0)"; fi
[ "${TOTAL:-0}" -gt 0 ] 2>/dev/null || TOTAL="$(grep -o -e '-p' <<<"${PKGS[*]}" | wc -l)"   # no listing: the crate count (the bar then counts programs against crates)
# the test run gets its own process group (setsid, where the system has it) so that a full disk can end all of it at once; the group id is in OUT/.test-run.pgid
rm -f "$PDIR/ENVIRONMENT.txt" "$OUT/.test-run.pgid"; : > "$OUT/test-failed-classes.tsv"; : > "$OUT/test-flaky-classes.tsv"
STOPARGS=()
if [ "${IYAKKI_STOP_ON_ENOSPC:-1}" != 0 ]; then
  STOPARGS=(--stop-on-enospc --min-free-gb "${IYAKKI_GATE_FLOOR_GB:-2}" --watch-free "${TMPDIR:-/tmp}" --watch-free "${CARGO_TARGET_DIR:-$PWD/target}" --watch-free "${IYAKKI_SHORT_TMP:-/tmp}")
  command -v setsid >/dev/null 2>&1 && STOPARGS+=(--kill-group-file "$OUT/.test-run.pgid")
fi
end_group() { local g; g="$(cat "$OUT/.test-run.pgid" 2>/dev/null)"; [ -n "$g" ] && kill -TERM -- "-$g" 2>/dev/null; return 0; }
trap 'end_group; exit 130' INT TERM
if command -v setsid >/dev/null 2>&1; then
  setsid bash -c 'echo $$ > "$0"; exec cargo "$@"' "$OUT/.test-run.pgid" test "${PKGS[@]}" --locked --no-fail-fast "${SKIP[@]}" 2>&1
else
  cargo test "${PKGS[@]}" --locked --no-fail-fast "${SKIP[@]}" 2>&1
fi | python3 dist/release/gate-progress.py --layer "$PLAYER" --dir "$PDIR" --total "$TOTAL" --log "$OUT/test.log" --log "$PDIR/$PLAYER.progress.log" --tests-file "${IYAKKI_TEST_COUNTS:-${IYAKKI_GREEN_HOME:-$HOME/iyakki-work/green}/counts/$PLAYER.tests.json}" --every "${IYAKKI_PROGRESS_EVERY:-30}" "${STOPARGS[@]}"
ST=("${PIPESTATUS[@]}"); rc=${ST[0]}; prc=${ST[1]}
trap - INT TERM; rm -f "$OUT/.test-run.pgid"
if [ "$prc" = 28 ]; then
  echo "test-with-rerun: ENVIRONMENT failure, the run was stopped (the machine, not the code): $(sed -n 's/^ENVIRONMENT: //p' "$PDIR/ENVIRONMENT.txt" 2>/dev/null | head -1); see $PDIR/ENVIRONMENT.txt" >&2
  exit 28
fi
[ "$prc" = 0 ] || echo "test-with-rerun: gate-progress.py ended with $prc: the progress files may be incomplete (the test result is not affected)" >&2
if [ "$rc" = 0 ]; then echo "test-with-rerun: all passed in the first run"; exit 0; fi
if grep -q '^error\(\[E[0-9]*\]\)\?: could not compile\|^error: failed to' "$OUT/test.log"; then echo "test-with-rerun: the build failed (see $OUT/test.log)" >&2; exit 1; fi
mapfile -t FAILED < <(failed_names "$OUT/test.log")
if [ "${#FAILED[@]}" = 0 ]; then echo "test-with-rerun: cargo test failed but no failed test was found (see $OUT/test.log)" >&2; exit 1; fi
echo "test-with-rerun: ${#FAILED[@]} test(s) failed in parallel; running them again one at a time"
cargo test "${PKGS[@]}" --locked --no-fail-fast -- --exact --test-threads=1 "${FAILED[@]}" >"$OUT/test-rerun.log" 2>&1
mapfile -t STILL < <(failed_names "$OUT/test-rerun.log")
if [ "${#STILL[@]}" -gt 0 ]; then
  python3 dist/release/gate-progress.py --dir "$PDIR" --alone --classify "$OUT/test-rerun.log" "${STILL[@]}" > "$OUT/test-failed-classes.tsv" || echo "test-with-rerun: the failures could not be classified (see $OUT/test-rerun.log)" >&2
  echo "test-with-rerun: REAL failure (also failed alone):" >&2; printf '  %s\n' "${STILL[@]}" >&2
  echo "test-with-rerun: class of each (CODE, or ENVIRONMENT kind: the machine):" >&2; sed 's/^/  /' "$OUT/test-failed-classes.tsv" >&2
  exit 1
fi
# passed alone: a race or shared state. Make sure the rerun really ran them (a name that matches nothing would "pass" by running nothing).
# the sum of the `test result: ok. N passed` lines: a `... ok` line can be split by a child's stderr output (then no line ends in `... ok`)
ran=$(grep -E '^test result: ok\. [0-9]+ passed' "$OUT/test-rerun.log" | sed -E 's/^test result: ok\. ([0-9]+) passed.*/\1/' | paste -sd+ | bc)
ran=${ran:-0}
if [ "$ran" -lt "${#FAILED[@]}" ]; then echo "test-with-rerun: only $ran of ${#FAILED[@]} failed tests ran again (see $OUT/test-rerun.log)" >&2; exit 1; fi
printf '%s\n' "${FAILED[@]}" > "$OUT/test-flaky.txt"
first_run_output "$OUT/test.log" "${FAILED[@]}" > "$OUT/test-flaky-first-run.txt"
python3 dist/release/gate-progress.py --dir "$PDIR" --classify "$OUT/test.log" "${FAILED[@]}" > "$OUT/test-flaky-classes.tsv" || echo "test-with-rerun: the flaky tests could not be classified (see $OUT/test.log)" >&2
echo "test-with-rerun: the first run's panic/assert output of each flaky test is in $OUT/test-flaky-first-run.txt"
echo "test-with-rerun: FLAKY (failed in parallel, passed alone; fix the cause):" >&2; printf '  %s\n' "${FAILED[@]}" >&2
# IYAKKI_RERUN_STRESS=N (off by default): each flaky test is run N more times, a process per run, by test-stress.sh; "N of N passed" or the first
# failing run with its seed is kept in OUT/test-flaky-stress.txt. It informs, it does not change the exit code (docs/development/TEST-FRAMEWORK.md).
if [ "${IYAKKI_RERUN_STRESS:-0}" -gt 0 ] 2>/dev/null; then
  : > "$OUT/test-flaky-stress.txt"
  for t in "${FAILED[@]}"; do
    bash dist/release/test-stress.sh "${PKGS[*]}" "$t" "$IYAKKI_RERUN_STRESS" "${IYAKKI_RERUN_STRESS_PARALLEL:-8}" "$OUT/stress-$(printf '%s' "$t" | tr -c 'A-Za-z0-9_' '_' | tail -c 80)" >>"$OUT/test-flaky-stress.txt" 2>&1
    echo "test-with-rerun: stress of $t ended with $? (0 all runs passed, 3 some failed, 1 not run)" >>"$OUT/test-flaky-stress.txt"
  done
  echo "test-with-rerun: the stress outcome of each flaky test is in $OUT/test-flaky-stress.txt"
fi
# owner decision 2026-12-13: a test that failed in the parallel run and passed alone is green for the gate whether or not it is in the known list (it is still listed in the result as a flake and must be fixed); only a test that also fails alone fails the gate
unknown=()
for t in "${FAILED[@]}"; do grep -qxF "$t" "$KNOWN" 2>/dev/null || unknown+=("$t"); done
if [ "${#unknown[@]}" -gt 0 ]; then echo "test-with-rerun: flaky and NOT in $KNOWN (owner decision 2026-12-13: a test that fails in the parallel run and passes alone counts as green in the gate; it is listed in the result and must still be fixed):" >&2; printf '  %s\n' "${unknown[@]}" >&2; fi
exit 3
