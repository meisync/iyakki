#!/usr/bin/env bash
# Runs ONE test many times to say whether it is deterministic, instead of a blind rerun (docs/development/TEST-FRAMEWORK.md, rule 5b).
#   dist/release/test-stress.sh "CARGO_ARGS" TEST [RUNS] [PARALLEL] [OUT_DIR]
#     CARGO_ARGS  what selects the test programs, one string: "-p iyakki-agent --lib --features testing", "-p iyakki-web --test page" or "--workspace"
#     TEST        the exact test name as libtest prints it (module path included)
#     RUNS        how many runs (default 50); PARALLEL how many at a time (default 8)
# The programs are built once; every program that lists TEST is started RUNS times, PARALLEL at a time, each run with its own seed
# (IYAKKI_TEST_SEED) and with IYAKKI_STRESS unset (the runs are whole processes here, so a test that is not on the kit's `run` is covered too).
# Prints "N of RUNS passed"; the first failing run's output and its seed are kept in OUT_DIR/stress-first-failure.txt.
# Exit 0: every run passed. Exit 3: some runs failed. Exit 1: the build broke or no program lists the test.
set -uo pipefail
ARGS="${1:?usage: test-stress.sh \"CARGO_ARGS\" TEST [RUNS] [PARALLEL] [OUT_DIR]}"; TEST="${2:?the exact test name}"
RUNS="${3:-50}"; PAR="${4:-8}"; OUT="${5:-$(mktemp -d "${IYAKKI_SHORT_TMP:-${TMPDIR:-/tmp}}/stress.XXXXXX")}"
case "$RUNS$PAR" in *[!0-9]*) echo "test-stress: RUNS and PARALLEL are numbers" >&2; exit 1;; esac
mkdir -p "$OUT/runs" || exit 1
read -r -a CARGS <<<"$ARGS"
if ! cargo test "${CARGS[@]}" --locked --no-run --message-format json >"$OUT/stress-build.json" 2>"$OUT/stress-build.log"; then
  echo "test-stress: the build failed (see $OUT/stress-build.log)" >&2; exit 1
fi
mapfile -t EXES < <(python3 -c '
import json, sys
for line in open(sys.argv[1], encoding="utf-8", errors="replace"):
    try: m = json.loads(line)
    except ValueError: continue
    if m.get("reason") == "compiler-artifact" and m.get("profile", {}).get("test") and m.get("executable"): print(m["executable"])
' "$OUT/stress-build.json")
HAVE=()
for exe in "${EXES[@]}"; do
  if "$exe" --list --exact "$TEST" 2>/dev/null | grep -qxF "$TEST: test"; then HAVE+=("$exe"); fi
done
if [ "${#HAVE[@]}" = 0 ]; then echo "test-stress: no test program built by '$ARGS' lists '$TEST'" >&2; exit 1; fi
export STRESS_TEST="$TEST" STRESS_OUT="$OUT"
unset IYAKKI_STRESS
one() { # one RUN EXE: a whole process per run, its seed is the run number
  local i="$1" exe="$2"
  if IYAKKI_TEST_SEED="$i" "$exe" --exact "$STRESS_TEST" --test-threads=1 >"$STRESS_OUT/runs/$i.log" 2>&1 && grep -q '^test result: ok\. 1 passed' "$STRESS_OUT/runs/$i.log"; then rm -f "$STRESS_OUT/runs/$i.log"; else echo "$i" >>"$STRESS_OUT/stress-failed.txt"; fi
}
export -f one
: >"$OUT/stress-failed.txt"
total=0
for exe in "${HAVE[@]}"; do
  seq 1 "$RUNS" | xargs -P "$PAR" -I{} bash -c 'one "$1" "$2"' _ {} "$exe"
  total=$((total + RUNS))
done
bad=$(wc -l <"$OUT/stress-failed.txt" | tr -d ' ')
echo "test-stress: $TEST: $((total - bad)) of $total passed ($PAR at a time)"
if [ "$bad" = 0 ]; then rm -rf "$OUT/runs"; exit 0; fi
first=$(sort -n "$OUT/stress-failed.txt" | head -1)
{ echo "=== $TEST: run $first failed (replay: IYAKKI_TEST_SEED=$first) ==="; cat "$OUT/runs/$first.log"; } >"$OUT/stress-first-failure.txt"
echo "test-stress: the first failing run (seed $first) is in $OUT/stress-first-failure.txt" >&2
exit 3
