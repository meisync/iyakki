#!/usr/bin/env bash
# The whole green gate on one commit, in one command:   ./run.sh release-green [--commit REV] [--image] [--smart [--base REV]] [--out DIR]
#   1. a worktree of REV (default: the checkout you run it in, as it is: nothing is merged here)
#   2. ./run.sh test-core --no-stamps, then ./run.sh test-apps --no-stamps (the contract tests of the gate live in the core layer: boundary,
#      dependency_ratchet, ui_agent_uses, feature_matrix, kernel_single_reader, layer_split, release_version, and the iyakki-core-api tests)
#   3. a test that failed in parallel is run again alone by test-with-rerun.sh: it is listed as a FLAKE when it passes alone and as FAIL when not
#   4. with --image: after a green run, the stage1 build and dist/buildroot/nightly-push.sh (signed lean image, then its QEMU boot test inside the
#      script); --image-dry-run prints the commands without running them; missing inputs are a FAIL, never a pass
#   5. OUT/RESULT.txt (PASS or FAIL, commit, failing and flaky test names, durations, `./run.sh release-check --status`) and OUT/DONE
#   --smart: a daily check that tests only what the change since BASE (default: the newest full PASS run) can have broken: the crates whose files
#      changed, everything that depends on them (dist/release/affected-crates.py), always the contract crates when a document changed, and the Python
#      tests when dist/autotest or dist/scripts changed. A change to Cargo.toml/Cargo.lock/the toolchain/the gate's own scripts, or no base, tests every
#      crate. The verdict is PASS-SMART, never PASS: only a full run is a green gate, and --image refuses a smart run.
#   --distributed: the two test layers run as shards in parallel on several hosts (the AMD host, the paired Linux builders, the Macs) instead of one after the other
#      (dist/release/gate-shards.py, plan dist/release/gate-shards.plan, hosts dist/release/gate-hosts.txt; docs/development/SMART-GATE.md). It first runs
#      dist/release/gate-preflight.sh and does not start when a host is busy. The default stays the serial path; not combinable with --smart.
#   slow bucket: tests listed in dist/release/slow-tests.txt are skipped in the two layers and run afterwards by dist/release/slow-layer.sh, one at a time, each under a
#      hard timeout (--slow-timeout SECONDS, default 900). RESULT.txt shows the bucket on its own lines; a timeout is `hung`, not `failed`. The bucket does not
#      block PASS unless --slow-blocks is given (then failed, hung and stale entries make it FAIL). --no-slow turns the bucket off: nothing is skipped and
#      the listed tests run inside the two layers as before. See docs/development/SLOW-TESTS.md.
# preflight: before the first build dist/release/preflight.sh must let the gate start (free space on the build, temp and home volumes, a short temp path,
#      no big leftovers of earlier gates, no other gate unit). A refusal writes RESULT: REFUSED with the reasons and exit 4; nothing is built.
#      IYAKKI_PREFLIGHT_SKIP=1 skips it and says so in RESULT.txt. See docs/development/GATE-STABILITY.md.
# environment: a failure of the machine is told from a failure of the code. A full disk stops the gate at once (RESULT: FAIL (ENVIRONMENT ...), the later
#      layers are not run); a test that also failed alone carries [ENVIRONMENT kind] when its output shows SUN_LEN, a taken port, the file limit or no memory;
#      a load flake carries its kind too. OUT/RESULT-SO-FAR.txt and OUT/<layer>.failed-so-far.txt name the failed tests while the gate still runs.
# One run at a time (a lock under ~/iyakki-work); cargo goes through the build-host wrapper when IYAKKI_CARGO_SHIM names its folder.
# While it runs, OUT/PROGRESS.txt shows a bar per layer, e.g. `core [██████░░░░] 62%  412/660 test programs  elapsed 2h10  about 1h20 left  now: ...` and a
#   `STALL:` line when one test program shows no result for 20 minutes (dist/release/gate-progress.py); OUT/<layer>.progress.log is the live cargo output.
# Read only RESULT.txt: the logs are in OUT/ for after a failure.
set -uo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../.." && pwd)"
REV=""; IMAGE=0; OUT=""; SMART=0; BASE=""; DIST=0; SLOW=1; SLOWBLOCKS=0; SLOWTMO=900
while [ $# -gt 0 ]; do case "$1" in
  --commit) REV="$2"; shift ;; --image) IMAGE=1 ;; --image-dry-run) IMAGE=dry ;; --out) OUT="$2"; shift ;; --smart) SMART=1 ;; --distributed) DIST=1 ;; --base) BASE="$2"; shift ;; --slow-blocks) SLOWBLOCKS=1 ;; --no-slow) SLOW=0 ;; --slow-timeout) SLOWTMO="$2"; shift ;;
  -h|--help) sed -n 2,25p "$0"; exit 0 ;; *) echo "unknown option $1" >&2; exit 2 ;; esac; shift; done
[ "$DIST" = 1 ] && [ "$SMART" = 1 ] && { echo "release-green: --distributed and --smart cannot be combined (a smart run is a selection of crates, the shard plan covers all of them)" >&2; exit 2; }
LOCK="${IYAKKI_GREEN_LOCK:-$HOME/iyakki-work/.release-green.lock}"
exec 9>"$LOCK" || exit 2
flock -n 9 || { echo "release-green: another run holds $LOCK" >&2; exit 3; }
WT="$REPO"; MADE=0
if [ -n "$REV" ]; then
  WT="$HOME/iyakki-work/green-wt-$(git -C "$REPO" rev-parse --short "$REV")"
  [ -d "$WT" ] || { git -C "$REPO" worktree add --detach "$WT" "$REV" >/dev/null 2>&1 || { echo "release-green: no worktree for $REV" >&2; exit 2; }; MADE=1; }
fi
COMMIT="$(git -C "$WT" rev-parse HEAD)"
OUT="${OUT:-$HOME/iyakki-work/green/run-$(date +%Y%m%d-%H%M%S)-${COMMIT:0:8}}"
mkdir -p "$OUT"; rm -f "$OUT/DONE"
[ -n "${IYAKKI_CARGO_SHIM:-}" ] && export PATH="$IYAKKI_CARGO_SHIM:$PATH" IYAKKI_RCARGO_WT="$WT"
cd "$WT" || exit 2
DIRTY="$(git status --porcelain | head -3)"
FAILS=(); FLAKES=(); NOTES=(); T0=$SECONDS; DUR=""; ENVSTOP=""
# the preflight of this machine (free space, temp path, leftovers, another gate): a gate that cannot end well does not start
if [ "${IYAKKI_PREFLIGHT_SKIP:-}" = 1 ]; then NOTES+=("preflight: SKIPPED (IYAKKI_PREFLIGHT_SKIP=1): free space, the temp path and leftovers were not checked")
elif [ -x "$HERE/preflight.sh" ]; then
  PFARGS=(--wt "$WT"); [ "$MADE" = 1 ] && PFARGS+=(--fresh)
  # a smart run builds a few crates: the warm number is enough for it
  if [ "$SMART" = 1 ]; then PFENV=("IYAKKI_GATE_MIN_BUILD_GB=${IYAKKI_GATE_MIN_BUILD_GB:-${IYAKKI_GATE_MIN_BUILD_WARM_GB:-50}}"); else PFENV=(); fi
  if ! env "${PFENV[@]}" "$HERE/preflight.sh" "${PFARGS[@]}" >"$OUT/preflight-local.txt" 2>&1; then
    {
      echo "RESULT: REFUSED (ENVIRONMENT: the machine is not ready, nothing was built or tested; this says nothing about the code)"
      echo "commit: $COMMIT"
      echo "preflight (dist/release/preflight.sh; nothing was removed or stopped):"; sed 's/^/  /' "$OUT/preflight-local.txt"
    } >"$OUT/RESULT.txt"
    cat "$OUT/RESULT.txt" >&2
    touch "$OUT/DONE"; exit 4
  fi
  NOTES+=("preflight: passed (see $OUT/preflight-local.txt)")
fi
# tag NAME FILE: " [class]" of a test from a classes file of test-with-rerun.sh (name<TAB>class), nothing for CODE or an unknown name
tag() { [ -s "$2" ] && awk -F'\t' -v n="$1" '$1 == n && $2 != "CODE" {printf " [%s: the machine, not the code]", $2; exit}' "$2"; }
# so_far: the verdict as far as it is known, for a person who looks while the gate runs
so_far() {
  { echo "RESULT SO FAR (the gate is still running; $1)"; echo "commit: $COMMIT"
    echo "failing tests (also failed alone):"; if [ "${#FAILS[@]}" = 0 ]; then echo "  none so far"; else printf '  %s\n' "${FAILS[@]}"; fi
    echo "load flakes (failed in parallel, passed alone):"; if [ "${#FLAKES[@]}" = 0 ]; then echo "  none so far"; else printf '  %s\n' "${FLAKES[@]}"; fi
    echo "failed in the first (parallel) run of the layer that runs now, not yet run alone: OUT/<layer>.failed-so-far.txt"
  } >"$OUT/RESULT-SO-FAR.txt"
}
# the gate never sets IYAKKI_ALLOW_SKIP (a missing tool must fail a test); if the caller did, the verdict says so
[ "${IYAKKI_ALLOW_SKIP:-}" = 1 ] && NOTES+=("IYAKKI_ALLOW_SKIP=1 was set by the caller: tests with a missing tool were allowed to skip, so this is NOT a full pass")
SMARTN=""
[ "$SLOW" = 0 ] && export IYAKKI_SLOW_SKIP=0
layer() { # core|apps
  local t=$SECONDS rc pk
  export IYAKKI_PROGRESS_DIR="$OUT" IYAKKI_PROGRESS_LAYER="$1"   # test-with-rerun.sh streams the bar and the stall alarm into OUT/PROGRESS.txt
  if [ "$SMART" = 1 ]; then
    pk="$(python3 dist/release/affected-crates.py ${BASE:+--base "$BASE"} --head "$COMMIT" --layer "$1" --p 2>>"$OUT/smart.err")"
    SMARTN="$SMARTN$1: $(echo "$pk" | wc -w | awk '{print int($1/2)}') crate(s); "
    IYAKKI_SMART_PACKAGES="$pk" ./run.sh "test-$1" --no-stamps >"$OUT/$1.log" 2>&1; rc=$?
  else
    ./run.sh "test-$1" --no-stamps >"$OUT/$1.log" 2>&1; rc=$?
  fi
  DUR="$DUR$1 $((SECONDS - t))s; "
  # a test that skipped on purpose (IYAKKI_ALLOW_SKIP=1, iyakki_testkit::require_or_skip) prints an IYAKKI-SKIP line; a gate that skipped must say so
  SK="$(grep -c 'IYAKKI-SKIP' "$OUT/$1.log" 2>/dev/null || true)"
  [ "${SK:-0}" -gt 0 ] && NOTES+=("$1: $SK test(s) SKIPPED on purpose (IYAKKI-SKIP lines in $OUT/$1.log): the gate is not a full pass")
  if [ "$rc" = 28 ]; then
    ENVSTOP="$(sed -n 's/^ENVIRONMENT: //p' "$OUT/ENVIRONMENT.txt" 2>/dev/null | head -1)"; ENVSTOP="${ENVSTOP:-the layer $1 was stopped because of the machine (see $OUT/$1.log)}"
    FAILS+=("$1: STOPPED, ENVIRONMENT: $ENVSTOP (see $OUT/ENVIRONMENT.txt; the tests that failed before the stop are in $OUT/$1.failed-so-far.txt and are not judged)")
    so_far "stopped in layer $1"; return 0
  fi
  if grep -q '^test-with-rerun: REAL failure' "$OUT/$1.log"; then
    while read -r n; do FAILS+=("$1: $n$(tag "$n" "target/alpha-check/layer-$1/test-failed-classes.tsv")"); done < <(awk '/^test-with-rerun: REAL failure/ {f=1; next} f && /^  / {sub(/^  /, ""); print; next} {f=0}' "$OUT/$1.log")
  fi
  if [ -s "target/alpha-check/layer-$1/test-flaky-first-run.txt" ]; then
    cp "target/alpha-check/layer-$1/test-flaky-first-run.txt" "$OUT/$1-flaky-first-run.txt"
    NOTES+=("$1: the first (parallel) run's panic/assert output of each flaky test: $OUT/$1-flaky-first-run.txt")
  fi
  [ -s "target/alpha-check/layer-$1/test-flaky.txt" ] && while read -r n; do FLAKES+=("$1: $n$(tag "$n" "target/alpha-check/layer-$1/test-flaky-classes.tsv")"); done < "target/alpha-check/layer-$1/test-flaky.txt"
  so_far "layer $1 is done"
  if [ "$rc" != 0 ] && [ "$rc" != 3 ] && ! grep -q 'REAL failure' "$OUT/$1.log"; then
    if grep -q 'flaky and NOT in' "$OUT/$1.log"; then NOTES+=("$1: the layer failed only because of the flakes listed above (old wording)")
    else FAILS+=("$1: the layer did not run to the end (exit $rc, see $OUT/$1.log)"); fi
  fi
  return 0
}
distributed_layers() {
  # the preflight only reports; a refused host means the gate does not start (nothing is killed or removed)
  local t=$SECONDS
  python3 dist/scripts/testlayers.py check >"$OUT/layers-check.txt" 2>&1 || { FAILS+=("distributed: a workspace crate has no test layer (see $OUT/layers-check.txt)"); return 0; }
  if ! dist/release/gate-preflight.sh ${IYAKKI_GATE_PREFLIGHT_ARGS:-} >"$OUT/preflight.txt" 2>&1; then
    FAILS+=("preflight: a build host is not quiet, the distributed gate did not start (see $OUT/preflight.txt)"); DUR="${DUR}preflight $((SECONDS - t))s; "; return 0
  fi
  python3 dist/release/gate-shards.py run --wt "$WT" --out "$OUT" --no-result --summary "$OUT/shards.summary" >"$OUT/shards.log" 2>&1
  local rc=$?
  DUR="${DUR}distributed $((SECONDS - t))s; "
  if [ ! -s "$OUT/shards.summary" ]; then FAILS+=("distributed: the shard runner gave no result (exit $rc, see $OUT/shards.log)"); return 0; fi
  while IFS= read -r l; do case "$l" in
    "FAIL "*) FAILS+=("${l#FAIL }") ;; "FLAKE "*) FLAKES+=("${l#FLAKE }") ;; "NOTE "*) NOTES+=("${l#NOTE }") ;; "DUR "*) NOTES+=("${l#DUR }") ;; esac
  done < "$OUT/shards.summary"
  NOTES+=("distributed gate: per-shard logs in $OUT/shards/, the shard lines above are `shard NAME on HOST SECONDSs`")
}
if [ "${IYAKKI_GREEN_SKIP_TESTS:-}" = 1 ]; then NOTES+=("the test layers were SKIPPED (IYAKKI_GREEN_SKIP_TESTS=1: only for trying the --image hook)"); else
  if [ "$SMART" = 1 ] && [ ! -f dist/release/affected-crates.py ]; then FAILS+=("smart: dist/release/affected-crates.py is not in this commit"); else
  if [ "$DIST" = 1 ]; then distributed_layers; else
  layer core
  # a full disk in the first layer: the second would only fail the same way
  if [ -n "$ENVSTOP" ]; then NOTES+=("apps: not run, the gate was stopped in the core layer (environment)"); else layer apps; fi
  fi
  if [ "$SMART" = 1 ] && python3 dist/release/affected-crates.py ${BASE:+--base "$BASE"} --head "$COMMIT" 2>/dev/null | grep -q '^# python-tests: yes'; then
    if ! python3 -m unittest discover -s dist/autotest/tests -q >"$OUT/python-tests.log" 2>&1; then FAILS+=("python: dist/autotest tests failed (see $OUT/python-tests.log)"); fi
    python3 -m unittest dist/release/test_affected_crates.py -q >>"$OUT/python-tests.log" 2>&1 || FAILS+=("python: dist/release/test_affected_crates.py failed (see $OUT/python-tests.log)")
  fi
  fi
fi
# the slow bucket: after the two layers, on its own (never in the distributed shard run, which has no skipping)
SLOWCOUNTS=""; SLOWARGS=(); SLOWMODE="does not block the verdict"
[ "$SLOWBLOCKS" = 1 ] && { SLOWARGS=(--blocks); SLOWMODE="blocks the verdict (--slow-blocks)"; }
if [ -n "$ENVSTOP" ]; then NOTES+=("slow bucket: not run, the gate was stopped (environment)")
elif [ "$DIST" = 0 ] && [ "${IYAKKI_GREEN_SKIP_TESTS:-}" != 1 ] && [ "$SLOW" = 1 ] && [ -x dist/release/slow-layer.sh ]; then
  ts=$SECONDS
  dist/release/slow-layer.sh "$OUT" --timeout "$SLOWTMO" >"$OUT/slow.log" 2>&1 || FAILS+=("slow: the slow layer did not run (see $OUT/slow.log)")
  DUR="${DUR}slow $((SECONDS - ts))s; "
  while IFS= read -r l; do case "$l" in
    "FAIL "*) FAILS+=("${l#FAIL }") ;; "NOTE "*) NOTES+=("${l#NOTE }") ;; "COUNTS "*) SLOWCOUNTS="${l#COUNTS }" ;; esac
  done < <(python3 dist/release/slow_tests.py report "$OUT/slow-result.tsv" "${SLOWARGS[@]}")
  [ -s "$OUT/slow-result.tsv" ] && NOTES+=("slow bucket: per-test logs in $OUT/slow/, results in $OUT/slow-result.tsv")
elif [ "$SLOW" = 0 ]; then NOTES+=("slow bucket: --no-slow was given: the listed tests ran inside the normal layers with no timeout and no separate result"); fi
# every unmerged alpha.17/* and release/* branch must have a line in docs/development/BRANCH-TRACKER.md (owner rule 2026-12-11: no fix or test is lost)
if [ -x dist/release/branch-tracker.sh ]; then
  dist/release/branch-tracker.sh >"$OUT/branch-tracker.txt" 2>&1 \
    || FAILS+=("branch tracker: an unmerged branch has no line in docs/development/BRANCH-TRACKER.md (see $OUT/branch-tracker.txt)")
  # grep -c prints 0 AND exits 1 when nothing matches: `|| echo 0` then gave two lines ("0" and "0 missing" in RESULT.txt of 2026-12-13)
  NOTES+=("branch tracker: $(grep -c '^tracked' "$OUT/branch-tracker.txt" 2>/dev/null || true) unmerged branch(es) tracked, $(grep -c '^MISSING' "$OUT/branch-tracker.txt" 2>/dev/null || true) missing")
fi
VERDICT=PASS; [ "${#FAILS[@]}" -gt 0 ] && VERDICT=FAIL
# FAIL (ENVIRONMENT ...): the gate was stopped by a full disk, or every failure carries an environment tag. The first line still starts with `RESULT: FAIL`.
if [ -n "$ENVSTOP" ]; then VERDICT="FAIL (ENVIRONMENT: the gate was stopped, the machine and not the code: $ENVSTOP)"
elif [ "$VERDICT" = FAIL ]; then
  envn=0; for f in "${FAILS[@]}"; do case "$f" in *"[ENVIRONMENT "*) envn=$((envn + 1)) ;; esac; done
  if [ "$envn" = "${#FAILS[@]}" ]; then VERDICT="FAIL (ENVIRONMENT: all $envn failure(s) are the machine's, not the code's: fix the machine and run again)"
  elif [ "$envn" -gt 0 ]; then NOTES+=("$envn of ${#FAILS[@]} failure(s) carry [ENVIRONMENT ...]: the machine's doing; the others are the code's")
  fi
fi
[ "${#FLAKES[@]}" -gt 0 ] && [ "$VERDICT" = PASS ] && NOTES+=("flakes passed alone and count as green (owner decision 2026-12-13); they are still listed and must be fixed")
if [ "$SMART" = 1 ] && [ "$IMAGE" != 0 ]; then NOTES+=("image: not built: a smart run is not a full green gate")
elif [ "$IMAGE" != 0 ]; then
  # the signed lean-image build and its QEMU boot test (dist/buildroot/nightly-push.sh boots the image itself and refuses to pass without
  # `root boot/root.sfs mounted` and `switching root`). It needs the machine's trees and keys, named by variables (nothing personal in the repository):
  #   IYAKKI_MAIN  the checkout that holds target/buildroot-src, target/buildroot-web and target/buildroot-mac
  #   IYAKKI_SB_KEY / IYAKKI_SB_CERT  (default ~/.config/iyakki/secureboot/iyakki-sb.key and .crt)
  # `--image-dry-run` only prints the commands (and checks that every input exists); it is how the hook is tested.
  VER="${IYAKKI_IMAGE_VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)-green-${COMMIT:0:8}}"
  KEY="${IYAKKI_SB_KEY:-$HOME/.config/iyakki/secureboot/iyakki-sb.key}"; CRT="${IYAKKI_SB_CERT:-$HOME/.config/iyakki/secureboot/iyakki-sb.crt}"
  MAIN="${IYAKKI_MAIN:-}"; PACK="$OUT/pack"
  RELIMG=(env "IYAKKI_SB_KEY=$KEY" "IYAKKI_SB_CERT=$CRT" dist/release/release-image.sh "$OUT/release-image")
  MISSING=()
  [ -n "$MAIN" ] || MISSING+=("IYAKKI_MAIN is not set")
  for f in "$KEY" "$CRT" "$MAIN/target/buildroot-web" "$MAIN/target/buildroot-mac" dist/release/release-image.sh; do [ -e "$f" ] || MISSING+=("missing: $f"); done
  if [ "$VERDICT" != PASS ]; then NOTES+=("image: not built, the tests are not green")
  elif [ "${#MISSING[@]}" -gt 0 ]; then VERDICT=FAIL; FAILS+=("image: inputs missing: ${MISSING[*]}")
  elif [ "$IMAGE" = dry ]; then NOTES+=("image (dry run, nothing executed): ${RELIMG[*]}")
  else
    # the image step runs in this (fresh) worktree: it needs the base trees of the main checkout (2026-12-16: without these links the first gate image stage failed with "has no finished images")
    for n in buildroot-web buildroot-mac buildroot-src; do
      [ -e "target/$n" ] || { mkdir -p target && ln -s "$(readlink -f "$MAIN/target/$n")" "target/$n"; }
    done
    if "${RELIMG[@]}" >"$OUT/release-image.log" 2>&1; then NOTES+=("image: the RELEASE image (no vendor firmware) was built, booted in QEMU and scanned clean: $OUT/release-image")
    else VERDICT=FAIL; FAILS+=("image: release image build, boot test or content scan failed (see $OUT/release-image.log and $OUT/release-image/)"); fi
  fi
fi
[ "$SMART" = 1 ] && [ "$VERDICT" = PASS ] && VERDICT="PASS-SMART (base ${BASE:0:9}${BASE:+, }only the affected crates were tested: not a full green gate)"
{
  echo "RESULT: $VERDICT"
  [ "$SMART" = 1 ] && echo "mode: smart, base ${BASE:-the newest full PASS run}; ${SMARTN}"
  echo "commit: $COMMIT${DIRTY:+  (the tree has uncommitted changes: no stamp can be written)}"
  echo "durations: ${DUR}total $((SECONDS - T0))s"
  echo "failing tests (also failed alone):"; if [ "${#FAILS[@]}" = 0 ]; then echo "  none"; else printf '  %s\n' "${FAILS[@]}"; fi
  echo "slow bucket (separate layer, $SLOWMODE): ${SLOWCOUNTS:-not run}"
  echo "load flakes (failed in parallel, passed alone):"; if [ "${#FLAKES[@]}" = 0 ]; then echo "  none"; else printf '  %s\n' "${FLAKES[@]}"; fi
  [ "${#NOTES[@]}" -gt 0 ] && { echo "notes:"; printf '  %s\n' "${NOTES[@]}"; }
  echo "stamps (./run.sh release-check --status):"; ./run.sh release-check --status 2>&1 | sed 's/^/  /'
} >"$OUT/RESULT.txt"
echo "$OUT" > "$HOME/iyakki-work/green/LAST-RUN"
rm -f "$OUT/RESULT-SO-FAR.txt"
touch "$OUT/DONE"
[ "$MADE" = 1 ] && true
case "$VERDICT" in PASS|PASS-SMART*) true ;; *) false ;; esac
