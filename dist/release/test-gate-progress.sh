#!/usr/bin/env bash
# Self-test of the gate's progress bar through test-with-rerun.sh with a fake cargo (F-REL-gate-progress): the live log gets every line, PROGRESS.txt gets
# the bar with the total taken from the --no-run listing, and the python tests of gate-progress.py pass. Nothing real is built.
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"; root="$(cd "$here/../.." && pwd)"
w="$(mktemp -d)"; trap 'rm -rf "$w"' EXIT
mkdir -p "$w/bin" "$w/out" "$w/prog"
cat >"$w/bin/cargo" <<'F'
#!/usr/bin/env bash
case "$*" in
  *--no-run*) echo '{"reason":"compiler-artifact","executable":"/t/a","profile":{"test":true}}'; echo '{"reason":"compiler-artifact","executable":"/t/b","profile":{"test":true}}' ;;
  *) printf '     Running unittests src/lib.rs (target/debug/deps/a-0123456789abcdef)\nrunning 1 test\ntest one ... ok\ntest result: ok. 1 passed; 0 failed\n     Running tests/b.rs (target/debug/deps/b-0123456789abcdef)\ntest two ... ok\ntest result: ok. 1 passed; 0 failed\n' ;;
esac
F
chmod +x "$w/bin/cargo"
cd "$root"
PATH="$w/bin:$PATH" IYAKKI_TEST_COUNTS="$w/counts.json" IYAKKI_GREEN_HOME="$w/green" IYAKKI_TEST_PACKAGES="-p a -p b" IYAKKI_PROGRESS_DIR="$w/prog" IYAKKI_PROGRESS_LAYER=core dist/release/test-with-rerun.sh "$w/out" >/dev/null 2>&1 || { echo "FAIL: the fake run did not pass"; exit 1; }
grep -q 'test two ... ok' "$w/prog/core.progress.log" || { echo "FAIL: the live log misses a test line"; exit 1; }
grep -q 'test two ... ok' "$w/out/test.log" || { echo "FAIL: test.log misses a test line"; exit 1; }
grep -q '^core \[██████████\] 100%  2/2 test programs' "$w/prog/PROGRESS.txt" || { echo "FAIL: PROGRESS.txt: $(cat "$w/prog/PROGRESS.txt")"; exit 1; }
python3 -m unittest "$here/test_gate_progress.py" -q 2>&1 | tail -1 | grep -q '^OK' || { echo "FAIL: python tests"; exit 1; }
echo "gate progress: ok"
