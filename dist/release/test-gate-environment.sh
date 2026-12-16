#!/usr/bin/env bash
# Self-test of the gate's environment handling (docs/development/GATE-STABILITY.md), with a fake cargo and a fake run.sh; nothing real is built.
#   1. test-with-rerun.sh: a full disk stops the run at once (exit 28, ENVIRONMENT.txt, the fake cargo's process group is ended) and the failed names are in
#      <layer>.failed-so-far.txt before the end; a test that also fails alone gets its class (SUN_LEN is the machine, an assert is the code; exit stays 1);
#      a test that fails only in parallel with a timeout is a load flake of kind TIMEOUT (exit stays 3).
#   2. release-green.sh (a copy in a throwaway repository): a preflight refusal gives RESULT: REFUSED and exit 4 before any layer; a layer stopped by a
#      full disk gives RESULT: FAIL (ENVIRONMENT ...) and the next layer is not run; a real failure carries its class; RESULT still starts with `RESULT: FAIL`.
set -uo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"; root="$(cd "$here/../.." && pwd)"
w="$(mktemp -d)"; trap 'rm -rf "$w"' EXIT
fails=0
bad() { fails=$((fails + 1)); echo "FAIL $*"; }
ok() { echo "ok   $*"; }
mkdir -p "$w/bin"
# the fake cargo: FAKE_MODE says what the first run and the run of the failed tests alone print
cat >"$w/bin/cargo" <<'F'
#!/usr/bin/env bash
case "$*" in *--no-run*) echo '{"reason":"compiler-artifact","executable":"/t/a","profile":{"test":true}}'; exit 0 ;; esac
alone=0; case "$*" in *--exact*) alone=1 ;; esac
run='     Running unittests src/lib.rs (target/debug/deps/a-0123456789abcdef)'
case "$FAKE_MODE:$alone" in
  full:0) printf '%s\ntest store::writes ... FAILED\nNo space left on device (os error 28)\n' "$run"; echo $$ > "$FAKE_PIDFILE"; sleep 600; exit 0 ;;
  classes:0|classes:1)
    printf '%s\ntest sock::opens ... FAILED\ntest math::adds ... FAILED\n\nfailures:\n\n---- sock::opens stdout ----\nthread panicked: path must be shorter than SUN_LEN\n\n---- math::adds stdout ----\nassertion `left == right` failed\n\nfailures:\n    sock::opens\n    math::adds\n\ntest result: FAILED. 0 passed; 2 failed\n' "$run"; exit 101 ;;
  load:0) printf '%s\ntest wait::page ... FAILED\n\nfailures:\n\n---- wait::page stdout ----\nthe page did not answer: timed out after 30s\n\nfailures:\n    wait::page\n\ntest result: FAILED. 0 passed; 1 failed\n' "$run"; exit 101 ;;
  load:1) printf '%s\ntest wait::page ... ok\ntest result: ok. 1 passed; 0 failed\n' "$run"; exit 0 ;;
esac
F
chmod +x "$w/bin/cargo"
# rerun MODE: test-with-rerun.sh over the fake cargo; the exit code is in $rc, the output in $w/MODE.txt, the files in $w/MODE-out and $w/MODE-prog
rerun() {
  mkdir -p "$w/$1-out" "$w/$1-prog"
  ( cd "$root" && env PATH="$w/bin:$PATH" FAKE_MODE="$1" FAKE_PIDFILE="$w/$1.pid" IYAKKI_TEST_PACKAGES="-p a" IYAKKI_PROGRESS_DIR="$w/$1-prog" IYAKKI_PROGRESS_LAYER=core \
      IYAKKI_TEST_COUNTS="$w/$1-counts.json" IYAKKI_GREEN_HOME="$w/green" IYAKKI_PROGRESS_EVERY=0.2 "${@:2}" timeout 120 dist/release/test-with-rerun.sh "$w/$1-out" ) >"$w/$1.txt" 2>&1
  rc=$?
}

# 1a. a full disk (a floor no disk can meet stands in for it): stopped in seconds, not after the fake cargo's ten minutes
t0=$SECONDS; rerun full IYAKKI_GATE_FLOOR_GB=99999999
[ "$rc" = 28 ] && ok "a full disk ends the run with exit 28" || bad "a full disk: exit $rc, wanted 28: $(cat "$w/full.txt")"
[ $((SECONDS - t0)) -lt 60 ] && ok "the stop took $((SECONDS - t0)) s (the fake test run would have taken 600)" || bad "the stop took $((SECONDS - t0)) s"
grep -q '^ENVIRONMENT: ENOSPC' "$w/full-prog/ENVIRONMENT.txt" 2>/dev/null && ok "ENVIRONMENT.txt names ENOSPC" || bad "no ENVIRONMENT.txt with ENOSPC"
grep -q 'store::writes' "$w/full-prog/core.failed-so-far.txt" 2>/dev/null && ok "the failed test was named before the end" || bad "core.failed-so-far.txt misses the name"
grep -q 'ENVIRONMENT failure, the run was stopped (the machine, not the code)' "$w/full.txt" && ok "the output says environment in plain words" || bad "no environment line: $(cat "$w/full.txt")"
grep -q 'STOPPED: ENVIRONMENT' "$w/full-prog/PROGRESS.txt" && ok "the progress line says STOPPED: ENVIRONMENT" || bad "PROGRESS.txt: $(cat "$w/full-prog/PROGRESS.txt" 2>/dev/null)"
if command -v setsid >/dev/null 2>&1; then
  p="$(cat "$w/full.pid" 2>/dev/null)"; n=0; while [ -n "$p" ] && kill -0 "$p" 2>/dev/null && [ "$n" -lt 50 ]; do n=$((n + 1)); sleep 0.1; done
  if [ -n "$p" ] && ! kill -0 "$p" 2>/dev/null; then ok "the test run's process group was ended"; else bad "the fake test run ($p) is still alive"; [ -n "$p" ] && kill "$p" 2>/dev/null; fi
fi
# 1b. the stop can be turned off: then the words alone change nothing (the fake cargo is ended by the timeout of this test, 3 s)
mkdir -p "$w/off-out" "$w/off-prog"
( cd "$root" && PATH="$w/bin:$PATH" FAKE_MODE=full FAKE_PIDFILE="$w/off.pid" IYAKKI_TEST_PACKAGES="-p a" IYAKKI_PROGRESS_DIR="$w/off-prog" IYAKKI_PROGRESS_LAYER=core IYAKKI_TEST_COUNTS="$w/off-counts.json" \
    IYAKKI_GREEN_HOME="$w/green" IYAKKI_PROGRESS_EVERY=0.2 IYAKKI_GATE_FLOOR_GB=99999999 IYAKKI_STOP_ON_ENOSPC=0 timeout 3 dist/release/test-with-rerun.sh "$w/off-out" ) >"$w/off.txt" 2>&1
[ ! -e "$w/off-prog/ENVIRONMENT.txt" ] && ok "IYAKKI_STOP_ON_ENOSPC=0 stops nothing" || bad "the stop ran although it was turned off"
p="$(cat "$w/off.pid" 2>/dev/null)"; [ -n "$p" ] && kill "$p" 2>/dev/null

# 1c. also failed alone: the class of each
rerun classes
[ "$rc" = 1 ] && ok "a test that also failed alone still fails the layer (exit 1)" || bad "classes: exit $rc, wanted 1: $(cat "$w/classes.txt")"
grep -qxP 'sock::opens\tENVIRONMENT SUN_LEN' "$w/classes-out/test-failed-classes.tsv" && grep -qxP 'math::adds\tCODE' "$w/classes-out/test-failed-classes.tsv" \
  && ok "SUN_LEN is the machine, an assert is the code" || bad "test-failed-classes.tsv: $(cat "$w/classes-out/test-failed-classes.tsv" 2>/dev/null)"
awk '/^test-with-rerun: REAL failure/ {f=1; next} f && /^  / {sub(/^  /, ""); print; next} {f=0}' "$w/classes.txt" | tr '\n' ' ' | grep -qx 'math::adds sock::opens ' \
  && ok "the list release-green.sh reads holds the two names and nothing else" || bad "the REAL failure list changed: $(cat "$w/classes.txt")"

# 1d. failed in parallel only, with a timeout: a load flake
rerun load
[ "$rc" = 3 ] && ok "failed in parallel, passed alone: exit 3 as before" || bad "load: exit $rc, wanted 3: $(cat "$w/load.txt")"
grep -qxP 'wait::page\tENVIRONMENT TIMEOUT' "$w/load-out/test-flaky-classes.tsv" && ok "its kind is TIMEOUT (load)" || bad "test-flaky-classes.tsv: $(cat "$w/load-out/test-flaky-classes.tsv" 2>/dev/null)"

# 2. release-green.sh in a throwaway repository with a fake run.sh
r="$w/repo"; mkdir -p "$r/dist/release" "$w/home/iyakki-work/green"
cp "$here/release-green.sh" "$here/preflight.sh" "$r/dist/release/"
cat >"$r/run.sh" <<'F'
#!/usr/bin/env bash
case "$1:$FAKE_GATE" in
  release-check:*) echo "no stamps (fake)"; exit 1 ;;
  test-core:full) echo "ENVIRONMENT: ENOSPC: /build has 0.4 GB free (under 2 GB)" > "$IYAKKI_PROGRESS_DIR/ENVIRONMENT.txt"; echo "test-with-rerun: ENVIRONMENT failure, the run was stopped"; exit 28 ;;
  test-core:classes)
    mkdir -p target/alpha-check/layer-core; printf 'sock::opens\tENVIRONMENT SUN_LEN\nmath::adds\tCODE\n' > target/alpha-check/layer-core/test-failed-classes.tsv
    printf 'test-with-rerun: REAL failure (also failed alone):\n  math::adds\n  sock::opens\ntest-with-rerun: class of each (CODE, or ENVIRONMENT kind: the machine):\n  sock::opens\tENVIRONMENT SUN_LEN\n'; exit 1 ;;
  test-core:envonly)
    mkdir -p target/alpha-check/layer-core; printf 'sock::opens\tENVIRONMENT SUN_LEN\n' > target/alpha-check/layer-core/test-failed-classes.tsv
    printf 'test-with-rerun: REAL failure (also failed alone):\n  sock::opens\n'; exit 1 ;;
  test-apps:*) echo ran > "$FAKE_APPS_RAN"; echo "test-with-rerun: all passed in the first run"; exit 0 ;;
esac
F
chmod +x "$r/run.sh"
( cd "$r" && git init -q . && git add -A && git -c user.name=test -c user.email=test@example.invalid commit -q -m fake ) || bad "the throwaway repository could not be made"
# green NAME [ENV=VALUE ...]: one gate run; exit code in $rc, RESULT.txt in $w/NAME-gate/RESULT.txt
green() {
  local name="$1"; shift
  rm -f "$w/apps-ran"
  ( cd "$r" && env HOME="$w/home" IYAKKI_GREEN_LOCK="$w/lock" FAKE_APPS_RAN="$w/apps-ran" "$@" dist/release/release-green.sh --no-slow --out "$w/$name-gate" ) >"$w/$name-gate.txt" 2>&1
  rc=$?; res="$w/$name-gate/RESULT.txt"
}
green refused FAKE_GATE=full IYAKKI_GATE_MIN_HOME_GB=99999999
[ "$rc" = 4 ] && ok "a preflight refusal ends the gate with exit 4" || bad "refused: exit $rc, wanted 4: $(cat "$w/refused-gate.txt")"
head -1 "$res" 2>/dev/null | grep -q '^RESULT: REFUSED (ENVIRONMENT' && grep -q 'REFUSED space: .* the gate needs' "$res" && ok "RESULT.txt says REFUSED and why" || bad "RESULT.txt: $(cat "$res" 2>/dev/null)"
[ ! -e "$w/apps-ran" ] && [ -e "$w/refused-gate/DONE" ] && ok "no layer ran and DONE is written" || bad "a layer ran after the refusal, or DONE is missing"
green full FAKE_GATE=full IYAKKI_PREFLIGHT_SKIP=1
[ "$rc" != 0 ] && head -1 "$res" | grep -q '^RESULT: FAIL (ENVIRONMENT: the gate was stopped, the machine and not the code: ENOSPC: /build has 0.4 GB free' && ok "a full disk gives RESULT: FAIL (ENVIRONMENT ...)" || bad "full: exit $rc, RESULT.txt: $(cat "$res" 2>/dev/null)"
[ ! -e "$w/apps-ran" ] && grep -q 'apps: not run, the gate was stopped' "$res" && ok "the apps layer was not run after the stop" || bad "the apps layer ran after the stop"
grep -q 'preflight: SKIPPED' "$res" && ok "a skipped preflight is named in the result" || bad "the skipped preflight is not named"
green classes FAKE_GATE=classes IYAKKI_PREFLIGHT_SKIP=1
head -1 "$res" | grep -qx 'RESULT: FAIL' && grep -qF '  core: sock::opens [ENVIRONMENT SUN_LEN: the machine, not the code]' "$res" && grep -qxF '  core: math::adds' "$res" \
  && ok "a mixed result is a plain FAIL and each failure carries its class" || bad "classes: RESULT.txt: $(cat "$res" 2>/dev/null)"
[ -e "$w/apps-ran" ] && ok "after a failure that is not a full disk the next layer still runs" || bad "the apps layer did not run"
green envonly FAKE_GATE=envonly IYAKKI_PREFLIGHT_SKIP=1
head -1 "$res" | grep -q '^RESULT: FAIL (ENVIRONMENT: all 1 failure(s) are the machine' && ok "when every failure is the machine's the verdict says so" || bad "envonly: RESULT.txt: $(cat "$res" 2>/dev/null)"
[ ! -e "$w/envonly-gate/RESULT-SO-FAR.txt" ] && ok "RESULT-SO-FAR.txt is gone when RESULT.txt is written" || bad "RESULT-SO-FAR.txt was left"
[ "$fails" = 0 ] || { echo "gate environment self-test: $fails FAILED"; exit 1; }
echo "gate environment self-test: ok"
