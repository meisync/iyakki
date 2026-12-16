#!/usr/bin/env bash
# Self-test of dist/release/pre-gate.sh over a throwaway tree and a fake cargo (docs/development/GATE-STABILITY.md): a clean tree passes; a ceiling file
# that differs from the partial rows, a stale totals line, a ratchet count that rose or fell, an untracked branch, a stale lock file, a failed rule
# test, a rule test that ran nothing and a failed gdrive door test each FAIL with the fix in words; --quick is "not a full pass" (exit 3).
set -uo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
w="$(mktemp -d)"; trap 'rm -rf "$w"' EXIT
fails=0
tree() { # a small clean tree in $w/t
  rm -rf "$w/t"; mkdir -p "$w/t/dist/release" "$w/t/dist/scripts" "$w/t/docs/development" "$w/t/crates/iyakki-gui"
  printf '%s\n' '**Totals:** <!-- summary:start -->done 1 · partial 2 (impl open 0 · unproven 2) · planned 1 · total 4<!-- summary:end -->' \
    '| ID | Feature | Phase | Status | Pri | Impl/Test | Manual | Tests | Notes |' '|---|---|---|---|---|---|---|---|---|' \
    '| F-A-1 | one | P1 | done | P1 | 100/100 | none | `a::b` | partial in the notes does not count |' \
    '| F-A-2 | two | P1 | partial | P1 | 100/50 | none | `a::b` | x |' '| F-A-3 | three | P1 | partial | P1 | 50/30 | none | `a::b` | x |' \
    '| F-A-4 | four | P1 | planned | P1 | 0/0 | none | | x |' > "$w/t/FEATURES.md"
  echo 2 > "$w/t/docs/development/partial-ceiling.txt"
  printf '#!/usr/bin/env bash\necho "tracked   1  alpha.17/x"; exit 0\n' > "$w/t/dist/release/branch-tracker.sh"
  printf 'import sys\nprint("test ratchets: ok (sleep 1)")\nsys.exit(0)\n' > "$w/t/dist/scripts/test-ratchets.py"
  chmod +x "$w/t/dist/release/branch-tracker.sh"
  ( cd "$w/t" && git init -q . ) || exit 1
}
# the fake cargo: FAKE_BAD names what goes wrong (lock, boundary, empty, gdrive, or nothing)
cat >"$w/cargo" <<'F'
#!/usr/bin/env bash
run() { printf '     Running tests/%s.rs (target/debug/deps/%s-0123456789abcdef)\n\nrunning 1 test\n' "$1" "$1"; }
okay() { run "$1"; printf 'test a_rule ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 ignored\n\n'; }
case "$*" in
  metadata*) [ "$FAKE_BAD" = lock ] && { echo "error: the lock file needs to be updated but --locked was passed" >&2; exit 101; }; echo '{}'; exit 0 ;;
  *gdrive_door_tests*)
    [ "$FAKE_BAD" = gdrive ] && { printf 'test gdrive_door_tests::the_whole_files_app_path ... FAILED\ntest result: FAILED. 0 passed; 1 failed\n'; exit 101; }
    [ "$FAKE_BAD" = gdrive0 ] && { printf 'test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 7000 filtered out\n'; exit 0; }
    printf 'test gdrive_door_tests::the_whole_files_app_path ... ok\ntest result: ok. 5 passed; 0 failed\n'; exit 0 ;;
  *known_issues*) okay known_issues; exit 0 ;;
  *iyakki-core*)
    rc=0
    for t in feature_matrix test_ratchets flaky_pattern_ratchet release_version boundary dependency_ratchet; do
      if [ "$t" = boundary ] && [ "$FAKE_BAD" = boundary ]; then run boundary; printf 'test only_the_listed_files_touch_the_base_os ... FAILED\n\ntest result: FAILED. 2 passed; 1 failed\n\n'; rc=101
      elif [ "$t" = release_version ] && [ "$FAKE_BAD" = empty ]; then run release_version; printf 'test result: ok. 0 passed; 0 failed; 0 ignored\n\n'
      elif [ "$t" = feature_matrix ] && [ "$FAKE_BAD" = nobuild ]; then echo "error: could not compile"; rc=101
      else okay "$t"; fi
    done; exit $rc ;;
esac
F
chmod +x "$w/cargo"
n=0
# run NAME WANT_RC PATTERN [ENV=VALUE ...] [-- args]
run() {
  local name="$1" want="$2" pat="$3"; shift 3
  local envs=() out rc
  while [ $# -gt 0 ] && [ "$1" != "--" ]; do envs+=("$1"); shift; done; [ "${1:-}" = "--" ] && shift
  n=$((n + 1))
  out="$(env IYAKKI_PREGATE_ROOT="$w/t" IYAKKI_PREGATE_CARGO="$w/cargo" FAKE_BAD= "${envs[@]}" "$here/pre-gate.sh" --out "$w/out-$n" "$@" 2>&1)"; rc=$?
  if [ "$rc" != "$want" ] || ! grep -qE "$pat" <<<"$out"; then fails=$((fails + 1)); echo "FAIL $name: exit $rc (wanted $want), no line like /$pat/ in:"; sed 's/^/    /' <<<"$out"; else echo "ok   $name"; fi
}
tree; run "a clean tree passes every check" 0 '^pre-gate: PASS$'
tree; run "all eleven checks are listed" 0 '^PASS +gdrive door +5 passed'
tree; echo 3 > "$w/t/docs/development/partial-ceiling.txt"
run "a ceiling file above the partial rows fails" 1 '^FAIL +partial ceiling +FEATURES.md has 2 partial rows, its totals line\(s\) say 2, .*partial-ceiling.txt says 3'
tree; sed -i 's/partial 2 (/partial 5 (/' "$w/t/FEATURES.md"
run "a stale totals line fails" 1 '^FAIL +partial ceiling .*totals line\(s\) say 5.*migrate-impl-test.py'
tree; printf 'import sys\nprint("demo sleep 3 > 2")\nsys.exit(1)\n' > "$w/t/dist/scripts/test-ratchets.py"
run "a ratchet count that rose fails" 1 '^FAIL +test ratchets +a count rose'
tree; printf 'import sys\nsys.exit(2)\n' > "$w/t/dist/scripts/test-ratchets.py"
run "a ratchet count that fell fails until the table is lowered" 1 '^FAIL +test ratchets +a count fell below the table: lower it with .*--write'
tree; printf '#!/usr/bin/env bash\necho "MISSING   2  alpha.17/new  (no line)"; exit 1\n' > "$w/t/dist/release/branch-tracker.sh"
run "an untracked branch fails and is named" 1 '^FAIL +branch tracker +1 MISSING .*alpha.17/new'
tree; run "a stale lock file fails" 1 '^FAIL +lock files ' FAKE_BAD=lock
tree; run "a failed rule test fails with its test name and the command" 1 '^FAIL +boundary +only_the_listed_files_touch_the_base_os; repeat: .* test -p iyakki-core --test boundary' FAKE_BAD=boundary
tree; run "the other rule tests of that run still pass" 1 '^PASS +dependency_ratchet +1 passed' FAKE_BAD=boundary
tree; run "a rule test that ran nothing fails" 1 '^FAIL +release_version +0 tests ran' FAKE_BAD=empty
tree; run "a rule test that was not built fails" 1 '^FAIL +feature_matrix +the test program did not run' FAKE_BAD=nobuild
tree; run "a failed gdrive door test fails" 1 '^FAIL +gdrive door +exit 101: gdrive_door_tests::the_whole_files_app_path' FAKE_BAD=gdrive
tree; run "a gdrive filter that matches nothing fails" 1 '^FAIL +gdrive door +0 tests ran' FAKE_BAD=gdrive0
tree; run "--quick is not a full pass" 3 '^pre-gate: no failure, but 1 check\(s\) were NOT RUN' -- --quick
tree; rm -rf "$w/t/.git"; run "a copy without git says the branch tracker was not run" 3 '^NOT RUN +branch tracker '
[ "$fails" = 0 ] || { echo "pre-gate self-test: $fails FAILED"; exit 1; }
echo "pre-gate self-test: ok"
