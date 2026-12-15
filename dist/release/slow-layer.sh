#!/usr/bin/env bash
# The slow layer of the gate: the tests listed in dist/release/slow-tests.txt, run one by one after the normal layers (docs/development/SLOW-TESTS.md).
#   dist/release/slow-layer.sh OUT_DIR [--file LIST] [--timeout SECONDS] [--jobs N]
# Each test runs as `cargo test -p PKG --locked -- --exact NAME --test-threads 1` under `timeout` (default 900 s per test, then a kill after 10 s more). The
# build of each package comes first and is NOT under the timeout. --jobs is how many tests run at once (default 1, at most 2: these are the tests that
# exhaust the machine). OUT_DIR gets slow-result.tsv (`status<TAB>package::test<TAB>seconds`; status ok|failed|hung|stale), slow/NN.log per test and
# .progress-slow.line (the line PROGRESS.txt shows for this layer). A timeout is `hung`, not `failed`; a test that ran nothing (renamed or deleted) is `stale`.
# The exit status is 0 whatever the results: release-green.sh decides what they mean (--slow-blocks).
set -uo pipefail
OUT="${1:?usage: slow-layer.sh OUT_DIR [--file LIST] [--timeout SECONDS] [--jobs N]}"; shift
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
LIST="$HERE/slow-tests.txt"; TMO=900; JOBS=1
while [ $# -gt 0 ]; do case "$1" in
  --file) LIST="$2"; shift ;; --timeout) TMO="$2"; shift ;; --jobs) JOBS="$2"; shift ;;
  *) echo "slow-layer: unknown option $1" >&2; exit 2 ;; esac; shift; done
[ "$JOBS" -ge 1 ] 2>/dev/null || JOBS=1; [ "$JOBS" -le 2 ] || JOBS=2
mkdir -p "$OUT/slow"; : > "$OUT/slow-result.tsv"
cd "$(git rev-parse --show-toplevel 2>/dev/null || echo .)"
mapfile -t ENT < <(python3 "$HERE/slow_tests.py" entries "$LIST") || { echo "slow-layer: cannot read $LIST" >&2; exit 2; }
N="${#ENT[@]}"
if [ "$N" = 0 ]; then echo "slow-layer: no slow tests listed in $LIST"; echo "slow  none listed" > "$OUT/.progress-slow.line"; cat "$OUT"/.progress-*.line > "$OUT/PROGRESS.txt" 2>/dev/null; exit 0; fi
echo "slow-layer: $N listed test(s), timeout ${TMO}s each, $JOBS at a time"
progress() { # DONE
  local ok failed hung stale
  ok=$(grep -c '^ok' "$OUT/slow-result.tsv"); failed=$(grep -c '^failed' "$OUT/slow-result.tsv"); hung=$(grep -c '^hung' "$OUT/slow-result.tsv"); stale=$(grep -c '^stale' "$OUT/slow-result.tsv")
  echo "slow  $1/$N listed tests: $ok ok, $failed failed, $hung hung, $stale stale (separate bucket, ${TMO}s hard timeout each)" > "$OUT/.progress-slow.line"
  cat "$OUT"/.progress-*.line > "$OUT/.PROGRESS.tmp" 2>/dev/null && mv "$OUT/.PROGRESS.tmp" "$OUT/PROGRESS.txt"   # the layer lines gate-progress.py wrote, plus this one
}
progress 0
# A package that has a `testing` feature needs it for its tests: in the normal layers other crates of the same build turn it on, but one `-p PKG` build does
# not (gate 2026-12-15: 33 iyakki-apps slow tests failed to compile, "no field test_backend").
feat() { # PACKAGE: prints --features testing for the packages whose tests need it (only iyakki-apps today: the others passed without it)
  case "$1" in iyakki-apps) echo "--features testing" ;; esac
}
declare -A BUILT=()
for e in "${ENT[@]}"; do
  p="${e%%$'\t'*}"
  if [ -z "${BUILT[$p]:-}" ]; then BUILT[$p]=1; cargo test -p "$p" $(feat "$p") --locked --no-run >"$OUT/slow/build-$p.log" 2>&1 || echo "slow-layer: the build of $p failed (see $OUT/slow/build-$p.log); its tests will be reported failed" >&2; fi
done
run_one() { # INDEX PACKAGE TEST
  local i="$1" p="$2" t="$3" log rc t0 passed st
  log="$OUT/slow/$(printf '%02d' "$i").log"; t0=$SECONDS
  timeout -k 10 "$TMO" cargo test -p "$p" $(feat "$p") --locked -- --exact "$t" --test-threads 1 >"$log" 2>&1; rc=$?
  passed=$(grep -E '^test result: ok\. [0-9]+ passed' "$log" | sed -E 's/^test result: ok\. ([0-9]+) passed.*/\1/' | paste -sd+ | bc); passed="${passed:-0}"
  st="$(python3 -c "import sys; sys.path.insert(0, '$HERE'); import slow_tests as s; print(s.classify(int(sys.argv[1]), int(sys.argv[2])))" "$rc" "$passed")"
  printf '%s\t%s::%s\t%s\n' "$st" "$p" "$t" "$((SECONDS - t0))" >> "$OUT/slow-result.tsv"
  echo "slow-layer: $st $p::$t ($((SECONDS - t0))s, exit $rc; $log)"
}
i=0
for e in "${ENT[@]}"; do
  i=$((i + 1))
  while [ "$(jobs -rp | wc -l)" -ge "$JOBS" ]; do wait -n; done
  run_one "$i" "${e%%$'\t'*}" "${e#*$'\t'}" &
  progress "$(wc -l < "$OUT/slow-result.tsv")"
done
wait
progress "$N"
echo "slow-layer: done: $(cat "$OUT/.progress-slow.line")"
exit 0
