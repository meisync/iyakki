#!/usr/bin/env bash
# ./run.sh measure-runtime IMAGE_DIR ROOT_KEY [--client BIN] [--out FILE] [--ram MIB] [--window S] [--strict]  (F-PERF-02, docs/development/PERFORMANCE.md)
#
# Boots IMAGE_DIR (images/bzImage + images/rootfs.cpio.zst, with the public half of ROOT_KEY as /etc/iyakki/authorized_keys) in QEMU once, measures idle CPU of
# process 1 (per thread) and of the UI program, idle disk writes, idle RAM, boot to the sign-in picture, the open time of five apps and the UI's longest event
# while the pointer moves over three open apps (dist/qemu/measure-runtime.py), writes the numbers as JSON and judges them against dist/release/runtime-budgets.json
# (dist/release/check-runtime-budgets.py). Builds nothing, touches no real machine, one QEMU at a time.
# Exit: 0 nothing over budget (unmeasured ones are listed; with --strict they fail), 1 something over (or unmeasured with --strict), 2 could not run.
set -u
here=$(cd "$(dirname "$0")" && pwd)
die() { echo "measure-runtime: $*" >&2; exit 2; }
[ $# -ge 2 ] || { sed -n '2,8p' "$0" >&2; exit 2; }
IMAGE=$1; KEY=$2; shift 2
CLIENT=${IYAKKI_CLIENT:-}; OUT=${MEASURE_RUNTIME_OUT:-$HOME/iyakki-work/measure-runtime/$(date +%Y%m%d-%H%M%S).json}; EXTRA=(); STRICT=()
while [ $# -gt 0 ]; do
  case "$1" in
    --client) CLIENT=${2:?}; shift 2;;
    --out) OUT=${2:?}; shift 2;;
    --ram|--window) EXTRA+=("$1" "${2:?}"); shift 2;;
    --strict) STRICT=(--strict); shift;;
    *) die "unknown argument $1";;
  esac
done
[ -f "$IMAGE/images/bzImage" ] && [ -f "$IMAGE/images/rootfs.cpio.zst" ] || die "no images/bzImage and images/rootfs.cpio.zst in $IMAGE"
[ -r "$KEY" ] || die "the root key $KEY is not readable"
[ -n "$CLIENT" ] && [ -x "$CLIENT" ] || die "no built client (set --client or IYAKKI_CLIENT)"
for t in qemu-system-x86_64 python3 tesseract ssh; do command -v "$t" >/dev/null 2>&1 || die "needs $t"; done
if pgrep -x qemu-system-x86_64 >/dev/null 2>&1; then die "another qemu-system-x86_64 is running: one QEMU at a time"; fi
case "${TMPDIR:-/tmp}" in /tmp|/tmp/*) die "set TMPDIR to a folder on a disk with space (not /tmp)";; esac
mkdir -p "$(dirname "$OUT")" || die "cannot make the folder of $OUT"
IYAKKI_CLIENT=$CLIENT IYAKKI_QEMU_ROOT_KEY=$KEY python3 "$here/../qemu/measure-runtime.py" "$IMAGE" --out "$OUT" "${EXTRA[@]}" >"$OUT.log" 2>&1
rc=$?
[ $rc -eq 0 ] && [ -s "$OUT" ] || { tail -20 "$OUT.log" >&2; die "the measurement did not finish (exit $rc); log: $OUT.log"; }
echo "results: $OUT"
python3 "$here/check-runtime-budgets.py" --results "$OUT" "${STRICT[@]}"
