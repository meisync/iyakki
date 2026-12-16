#!/usr/bin/env bash
# pre-gate.sh [--mac] [--quick] [--out DIR]    The cheap rule checks that have failed hour-long gates, in minutes (docs/development/GATE-STABILITY.md).
# Run it on a lane branch before you hand it over and on a merge line before you launch the gate. It builds only four small test programs.
#   --mac     cargo runs on a Mac build host through dist/buildhost/mcargo (use this while a gate runs on the main machine; MAC_HOST picks the host)
#   --quick   leave out the one check that compiles the agent crate (gdrive_door_tests); it is listed as NOT RUN and the result is not a full pass
#   --out     where the logs go (default: a new folder under ~/iyakki-work/pre-gate; never inside the repository)
# IYAKKI_PREGATE_CARGO="cmd args" replaces the cargo command altogether (the self-test uses it).
# Checks, each PASS / FAIL / NOT RUN with the command that repeats it:
#   without cargo (seconds):
#     branch tracker    dist/release/branch-tracker.sh prints no MISSING line (needs the git checkout)
#     partial ceiling   docs/development/partial-ceiling.txt = the partial rows of FEATURES.md = the totals line (else: python3 dist/features/migrate-impl-test.py)
#     test ratchets     python3 dist/scripts/test-ratchets.py --check (a count that fell fails too: lower the table with --write)
#   with cargo:
#     lock files        cargo metadata --locked for the workspace and for crates/iyakki-gui (2026-12-15: the licence check rewrote a stale gui lock file)
#     rule tests        iyakki-core: feature_matrix, test_ratchets, flaky_pattern_ratchet, release_version, boundary, dependency_ratchet; iyakki-relcheck: known_issues
#     gdrive door       iyakki-agent gdrive_door_tests (the files-app path through the real vault; failed two gates on 2026-12-15)
# A test program that ran no test is a FAIL (a filter that matches nothing must not look like a pass).
# Exit 0: every check passed. 1: at least one FAIL. 3: no FAIL, but a check was NOT RUN (--quick, or no git): not a full pass. 2: usage.
set -uo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="${IYAKKI_PREGATE_ROOT:-$(cd "$HERE/../.." && pwd)}"
MAC=0; QUICK=0; OUT=""
while [ $# -gt 0 ]; do case "$1" in
  --mac) MAC=1 ;; --quick) QUICK=1 ;; --out) OUT="${2:?--out DIR}"; shift ;;
  -h|--help) sed -n 2,19p "$0"; exit 0 ;; *) echo "pre-gate: unknown option $1" >&2; exit 2 ;; esac; shift; done
OUT="${OUT:-$HOME/iyakki-work/pre-gate/$(date +%Y%m%d-%H%M%S)}"
mkdir -p "$OUT" || { echo "pre-gate: cannot make $OUT" >&2; exit 2; }
cd "$ROOT" || exit 2
if [ -n "${IYAKKI_PREGATE_CARGO:-}" ]; then read -r -a CARGO <<<"$IYAKKI_PREGATE_CARGO"; HOW="$IYAKKI_PREGATE_CARGO"
elif [ "$MAC" = 1 ]; then CARGO=("$ROOT/dist/buildhost/mcargo" "$ROOT"); HOW="dist/buildhost/mcargo WORKTREE_DIR"
else CARGO=(cargo); HOW="cargo"; fi
fail=0; notrun=0; T0=$SECONDS
rec() { # name PASS|FAIL|"NOT RUN" detail
  printf '%-8s %-16s %s\n' "$2" "$1" "$3" | tee -a "$OUT/SUMMARY.txt"
  case "$2" in FAIL) fail=$((fail + 1)) ;; "NOT RUN") notrun=$((notrun + 1)) ;; esac
}
: > "$OUT/SUMMARY.txt"

# --- without cargo ---
if git rev-parse --git-dir >/dev/null 2>&1; then
  dist/release/branch-tracker.sh >"$OUT/branch-tracker.txt" 2>&1; brc=$?
  missing="$(grep -c '^MISSING' "$OUT/branch-tracker.txt" || true)"
  if [ "$brc" = 0 ] && [ "$missing" = 0 ]; then rec "branch tracker" PASS "0 MISSING ($(grep -c '^tracked' "$OUT/branch-tracker.txt" || true) unmerged branch(es) tracked)"
  else rec "branch tracker" FAIL "$missing MISSING (exit $brc): add a line to docs/development/BRANCH-TRACKER.md for: $(sed -n 's/^MISSING *[0-9]* *\([^ ]*\).*/\1/p' "$OUT/branch-tracker.txt" | head -5 | paste -sd' ' -)"; fi
else rec "branch tracker" "NOT RUN" "this copy has no git (a build host's copy): run dist/release/branch-tracker.sh in the checkout"; fi

ceiling="$(tr -dc '0-9' < docs/development/partial-ceiling.txt 2>/dev/null)"
rows="$(awk -F'|' '/^\| F-/ {s = $5; gsub(/ /, "", s); if (s == "partial") n++} END {print n + 0}' FEATURES.md 2>/dev/null)"
totals="$(grep -o 'summary:start -->[^<]*' FEATURES.md 2>/dev/null | sed -n 's/.*partial \([0-9][0-9]*\).*/\1/p' | sort -u | paste -sd' ' -)"
if [ -n "$ceiling" ] && [ "$ceiling" = "$rows" ] && [ "$totals" = "$rows" ]; then rec "partial ceiling" PASS "$rows partial rows = the totals line = the ceiling file"
else rec "partial ceiling" FAIL "FEATURES.md has $rows partial rows, its totals line(s) say ${totals:-nothing}, docs/development/partial-ceiling.txt says ${ceiling:-nothing}: run python3 dist/features/migrate-impl-test.py, then set the ceiling file to the count (a rise needs a line per new row in partial-ceiling-raises.txt)"; fi

python3 dist/scripts/test-ratchets.py --check >"$OUT/test-ratchets.txt" 2>&1; rrc=$?
case "$rrc" in
  0) rec "test ratchets" PASS "$(tail -n1 "$OUT/test-ratchets.txt")" ;;
  2) rec "test ratchets" FAIL "a count fell below the table: lower it with python3 dist/scripts/test-ratchets.py --write and commit docs/development/test-ratchet.txt" ;;
  *) rec "test ratchets" FAIL "a count rose (exit $rrc): $(grep -v '^test ratchets' "$OUT/test-ratchets.txt" | head -3 | paste -sd';' -); list the hits with --list CATEGORY CRATE" ;;
esac

python3 -I dist/sdk/gen-widget-docs.py --check >"$OUT/sdk-docs.txt" 2>&1; drc=$?
if [ "$drc" = 0 ]; then rec "sdk docs" PASS "docs/sdk is up to date"
else rec "sdk docs" FAIL "docs/sdk is stale ($(grep '^stale' "$OUT/sdk-docs.txt" | head -3 | paste -sd';' -)): run python3 dist/sdk/gen-widget-docs.py and commit docs/sdk (the_sdk_docs_are_not_stale failed the 2026-12-16 gate)"; fi

# --- with cargo ---
if "${CARGO[@]}" metadata --locked --format-version 1 >/dev/null 2>"$OUT/lock-workspace.txt" \
   && "${CARGO[@]}" metadata --locked --format-version 1 --manifest-path crates/iyakki-gui/Cargo.toml >/dev/null 2>"$OUT/lock-gui.txt"; then
  rec "lock files" PASS "Cargo.lock and crates/iyakki-gui/Cargo.lock match their manifests"
else rec "lock files" FAIL "a lock file does not match its manifest (see $OUT/lock-workspace.txt and lock-gui.txt): run cargo metadata without --locked there and commit the lock file"; fi

# rule_tests LOG CRATE TARGET...: PASS/FAIL per test program of a cargo test log; a program that is missing or ran no test is a FAIL
rule_tests() {
  local log="$1" crate="$2" t line; shift 2
  for t in "$@"; do
    line="$(awk -v t="$t" '
      /^ +Running / { cur = ""; if ($0 ~ ("tests/" t "\\.rs")) cur = t; next }
      cur != "" && /^test result: / { print; exit }' "$log")"
    if [ -z "$line" ]; then rec "$t" FAIL "the test program did not run (build error or wrong name; see $log)"
    elif grep -q '^test result: ok\. 0 passed' <<<"$line"; then rec "$t" FAIL "0 tests ran: $line"
    elif grep -q '^test result: ok\.' <<<"$line"; then rec "$t" PASS "$(sed -E 's/^test result: ok\. ([0-9]+ passed).*/\1/' <<<"$line")"
    else rec "$t" FAIL "$(awk -v t="$t" '/^ +Running / { on = ($0 ~ ("tests/" t "\\.rs")) } on && /^test .* \.\.\. FAILED$/ { sub(/^test /, ""); sub(/ \.\.\. FAILED$/, ""); printf "%s; ", $0 }' "$log")repeat: $HOW test -p $crate --test $t"; fi
  done
}
CORE_TESTS=(feature_matrix test_ratchets flaky_pattern_ratchet release_version boundary dependency_ratchet)
args=(test --locked --no-fail-fast -p iyakki-core); for t in "${CORE_TESTS[@]}"; do args+=(--test "$t"); done
"${CARGO[@]}" "${args[@]}" -- --test-threads 2 >"$OUT/rules-core.log" 2>&1; echo "exit $?" >>"$OUT/rules-core.log"
rule_tests "$OUT/rules-core.log" iyakki-core "${CORE_TESTS[@]}"
"${CARGO[@]}" test --locked --no-fail-fast -p iyakki-relcheck --test known_issues -- --test-threads 2 >"$OUT/rules-relcheck.log" 2>&1; echo "exit $?" >>"$OUT/rules-relcheck.log"
rule_tests "$OUT/rules-relcheck.log" iyakki-relcheck known_issues

if [ "$QUICK" = 1 ]; then rec "gdrive door" "NOT RUN" "--quick was given: run without it before a gate ($HOW test -p iyakki-agent --lib gdrive_door_tests)"
else
  "${CARGO[@]}" test --locked -p iyakki-agent --lib gdrive_door_tests -- --test-threads 2 >"$OUT/gdrive-door.log" 2>&1; grc=$?
  line="$(grep '^test result: ' "$OUT/gdrive-door.log" | head -1)"
  if [ "$grc" = 0 ] && grep -qE '^test result: ok\. [1-9][0-9]* passed' <<<"$line"; then rec "gdrive door" PASS "$(sed -E 's/^test result: ok\. ([0-9]+ passed).*/\1/' <<<"$line")"
  elif [ "$grc" = 0 ]; then rec "gdrive door" FAIL "0 tests ran (${line:-no result line}): the filter gdrive_door_tests matched nothing"
  else rec "gdrive door" FAIL "exit $grc: $(grep -E '^test .* \.\.\. FAILED$' "$OUT/gdrive-door.log" | sed -E 's/^test (.*) \.\.\. FAILED$/\1/' | head -3 | paste -sd';' -) (see $OUT/gdrive-door.log)"; fi
fi

echo "pre-gate: $((SECONDS - T0)) s, logs in $OUT" | tee -a "$OUT/SUMMARY.txt"
if [ "$fail" -gt 0 ]; then echo "pre-gate: FAIL ($fail check(s)): fix these before a gate is launched" | tee -a "$OUT/SUMMARY.txt"; exit 1; fi
if [ "$notrun" -gt 0 ]; then echo "pre-gate: no failure, but $notrun check(s) were NOT RUN: not a full pass" | tee -a "$OUT/SUMMARY.txt"; exit 3; fi
echo "pre-gate: PASS" | tee -a "$OUT/SUMMARY.txt"
