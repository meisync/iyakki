#!/usr/bin/env bash
# dist/release/gpu-firmware-check.sh   The guard of the NVIDIA GSP firmware path (KI-45501, found on a real laptop 2026-12-19: the card
# could not start because the kernel was not told where the firmware was, and nothing said so).
#
# The firmware (nvidia/<driver version>/gsp_*.bin) is NVIDIA's: it is never in the repository or in an image. It comes out of NVIDIA's
# package at the person's click on "NVIDIA GPU driver (CUDA)", is kept in the stage on the data volume, and the kernel's firmware search
# path must name that stage after Install, after Repair and after every start. This script fails a build whose code no longer does that:
#   1. the kernel of the PC image keeps the firmware loader (its search path file is what the steps write to);
#   2. no gsp_*.bin is in the repository and the image's firmware list does not name the driver's own firmware;
#   3. the named tests pass, and every one of them really ran (a renamed or deleted test fails the guard, it does not pass silently).
# Called by dist/release/compat-check.sh (part of ./run.sh alpha-check). Exit 0 when all pass.
set -uo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/env.sh"
cd "$ROOT"
fail=0
say_fail() { echo "gpu-firmware-check: FAIL $*"; fail=1; }

grep -qx 'CONFIG_FW_LOADER=y' dist/buildroot/board/iyakki/linux.fragment || say_fail "dist/buildroot/board/iyakki/linux.fragment no longer has CONFIG_FW_LOADER=y (the firmware search path file would be gone)"

found="$(find crates dist legal docs -name 'gsp_*.bin' -not -path '*/target/*' -not -path '*/output/*' -not -path '*/dl/*' 2>/dev/null | head -n 5)"
[ -z "$found" ] || say_fail "vendor GPU firmware is in the repository (it is downloaded at the person's click, never shipped): $found"
if grep -v '^[[:space:]]*#' dist/buildroot/board/iyakki/pc-firmware.keep | grep -q 'gsp_'; then say_fail "dist/buildroot/board/iyakki/pc-firmware.keep names NVIDIA's own driver firmware (gsp_*.bin): it must not be in an image"; fi

TESTS=(
  gpu_steps::tests::the_install_places_the_gsp_firmware_of_the_driver_version_and_tells_the_kernel_where_it_is
  gpu_steps::tests::after_a_restart_the_kernel_is_pointed_at_the_staged_firmware_although_the_install_never_finished
  gpu_steps::tests::repair_points_the_kernel_at_the_staged_firmware_and_starts_the_plugin_pod_again
  gpu_steps::tests::repair_says_plainly_that_the_gpu_firmware_is_missing_and_where_to_install_it
  gpu_steps::tests::the_install_downloads_the_package_again_when_the_stage_lost_its_firmware
  gpu_nvidia::tests::a_package_without_gsp_firmware_is_refused_by_the_stage
  gpu_nvidia::tests::no_vendor_gpu_firmware_is_in_the_repository_and_the_image_list_does_not_name_it
)
# every named test must exist in the source (so that a filter that matches nothing cannot pass)
for t in "${TESTS[@]}"; do
  f="crates/iyakki-agent/src/${t%%::*}_tests.rs"
  grep -q "^fn ${t##*::}()" "$f" || say_fail "the guard test ${t} is gone from $f"
done
if [ "${1:-}" != "--no-tests" ] && [ "$fail" = 0 ]; then
  out="$(cargo test -q -p iyakki-agent --lib -- "${TESTS[@]}" 2>&1)"; rc=$?
  ran="$(printf '%s\n' "$out" | sed -n 's/^test result: ok\. \([0-9]*\) passed.*/\1/p' | head -n1)"
  if [ "$rc" != 0 ] || [ "${ran:-0}" -lt "${#TESTS[@]}" ]; then
    say_fail "the firmware path tests did not all pass (${ran:-0} of ${#TESTS[@]} passed, cargo exit $rc)"
    printf '%s\n' "$out" | tail -n 30
  fi
fi
if [ "$fail" != 0 ]; then
  echo "gpu-firmware-check: FAILED. The NVIDIA install must stage nvidia/<driver version>/gsp_*.bin from the vendor package and point the kernel's firmware search path at the stage (Install, Repair, every start); see crates/iyakki-agent/src/gpu_steps.rs and docs/GPU-K3S.md."
  exit 1
fi
echo "gpu-firmware-check: all pass"
