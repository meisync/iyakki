#!/usr/bin/env bash
# dist/scripts/check-wasm-guests.sh   Build EVERY WASM tile guest for wasm32-unknown-unknown and run its sandbox test (tests/wasm32_guest.rs), so a
# host-only line in the SDK's dependency chain (libc errno names, std::os::unix ...) cannot break the tiles silently again (F-SDK-2200, KI-2060).
# The list of crates is dist/scripts/wasm-guests.txt. The sandbox tests skip with a note when the wasm32 target is missing; this script does NOT:
# a skipped test is a failure here (exit 2), so a skip can never pass as green.
#   usage: dist/scripts/check-wasm-guests.sh [runner ...]      e.g.   dist/scripts/check-wasm-guests.sh rcargo "$PWD"
# With no runner it runs plain `cargo` in this folder. The runner is called as: RUNNER test --no-fail-fast -p <crate> ... --test wasm32_guest
set -uo pipefail
cd "$(dirname "$0")/../.."
if [ "$#" -gt 0 ]; then RUN=("$@"); else RUN=(cargo); fi
if [ "${RUN[0]}" = cargo ]; then
  sysroot=$(rustc --print sysroot 2>/dev/null)
  if [ ! -d "$sysroot/lib/rustlib/wasm32-unknown-unknown/lib" ]; then
    echo "check-wasm-guests: the wasm32-unknown-unknown target is not installed (rustup target add wasm32-unknown-unknown)"; exit 2
  fi
fi
crates=$(grep -v '^[[:space:]]*#' dist/scripts/wasm-guests.txt | grep -v '^[[:space:]]*$')
[ -n "$crates" ] || { echo "check-wasm-guests: the list is empty"; exit 2; }
args=()
for c in $crates; do
  if [ ! -f "crates/$c/src/guest.rs" ] || [ ! -f "crates/$c/tests/wasm32_guest.rs" ]; then
    echo "check-wasm-guests: $c has no src/guest.rs or tests/wasm32_guest.rs"; exit 2
  fi
  args+=(-p "$c")
done
out=$(mktemp "${TMPDIR:-/tmp}/wasm-guests.XXXXXX"); trap 'rm -f "$out"' EXIT
"${RUN[@]}" test --no-fail-fast "${args[@]}" --test wasm32_guest > "$out" 2>&1
rc=$?
grep -E '^(error|warning: unused)|test result|FAILED|panicked|skipped' "$out"
if grep -q 'skipped: the wasm32' "$out"; then echo "check-wasm-guests: a test skipped (no wasm32 target where it ran): not green"; exit 2; fi
n=$(grep -c 'test result: ok' "$out")
want=$(echo "$crates" | wc -l)
if [ "$rc" -ne 0 ] || [ "$n" -ne "$want" ]; then echo "check-wasm-guests: FAILED (exit $rc, $n of $want crates passed)"; exit 1; fi
echo "check-wasm-guests: all $want WASM guests build for wasm32 and pass their sandbox test"
