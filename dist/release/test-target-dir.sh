#!/usr/bin/env bash
# Tests of iyakki_target_dir (dist/release/env.sh): the gate (alpha-check.sh) looks for the binaries it built (iyakki-relcheck, iyakki-desktop,
# iyakki-usb) in the cargo target directory, so a shared CARGO_TARGET_DIR works (KI-42303). No cargo, no network.
# Run: bash dist/release/test-target-dir.sh
. "$(dirname "$0")/release-test-lib.sh"
export IYAKKI_TMP_SET=1
td() { ( unset CARGO_TARGET_DIR; [ -z "${1:-}" ] || export CARGO_TARGET_DIR="$1"; . "$HERE/env.sh"; iyakki_target_dir ); }
ROOTDIR="$(cd "$HERE/../.." && pwd)"
check "no CARGO_TARGET_DIR: the checkout's target folder" test "$(td)" = "$ROOTDIR/target"
check "an absolute CARGO_TARGET_DIR is used as it is" test "$(td /mnt/shared/target-main)" = "/mnt/shared/target-main"
check "a relative CARGO_TARGET_DIR is taken from the checkout" test "$(td out/t)" = "$ROOTDIR/out/t"
check "alpha-check.sh no longer hard-codes the checkout's target/debug" sh -c "! grep -q '\$ROOT/target/debug' '$HERE/alpha-check.sh'"
check "alpha-check.sh asks iyakki_target_dir" sh -c "grep -q 'iyakki_target_dir' '$HERE/alpha-check.sh'"
done_tests
