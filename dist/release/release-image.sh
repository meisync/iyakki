#!/usr/bin/env bash
# The RELEASE image for the gate and the release (owner 2026-12-13: proprietary software comes only through Quick install; the image we
# boot-test is the image we release, with no vendor firmware in it):
#   1. IYAKKI_IMAGE_PROFILE=release repack of the web base + mac kernel (target/buildroot-pc-release), signed when IYAKKI_SB_KEY/CERT are set
#   2. lean-image.sh from that build (squashfs root, first stage) into OUT/lean
#   3. the lean image is booted in QEMU: the serial console must show `root boot/root.sfs mounted` and `switching root`
#   4. the image content scan of the release build: licence-check --image target/buildroot-pc-release/images (no REVIEW rows turned into FAIL)
# usage: release-image.sh OUT   (run in the checkout that holds target/buildroot-web and target/buildroot-mac; IYAKKI_SB_KEY / IYAKKI_SB_CERT set)
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"; ROOT="$(cd "$HERE/../.." && pwd)"; cd "$ROOT"
OUT="${1:?usage: release-image.sh OUT}"; mkdir -p "$OUT"
: "${IYAKKI_SB_KEY:?IYAKKI_SB_KEY must be set (an unsigned image would be refused by the devices)}"; : "${IYAKKI_SB_CERT:?IYAKKI_SB_CERT must be set}"
step() { echo "release-image: [$SECONDS s] $*"; }
export PATH="$( [ -x /usr/bin/gnuinstall ] && { d="$(mktemp -d)"; ln -s /usr/bin/gnuinstall "$d/install"; echo "$d:"; } )$PATH"
step "stage 1 program"; cargo build --release --target x86_64-unknown-linux-musl -p iyakki-stage1 >"$OUT/stage1.log" 2>&1
step "release repack"
IYAKKI_IMAGE_PROFILE=release WEB_IRIS=1 "$HERE/../buildroot/repack.sh" pc --base target/buildroot-web --kernel-from target/buildroot-mac --graft git --cargo >"$OUT/repack.log" 2>&1
IMGS="target/buildroot-pc-release/images"; [ -s "$IMGS/rootfs.cpio.zst" ] || { echo "release-image: no release rootfs in $IMGS" >&2; exit 1; }
step "lean image"
"$HERE/../buildroot/lean-image.sh" "$IMGS" "$OUT/lean" --root sfs --level "${IYAKKI_LEAN_LEVEL:-19}" --stage1 "$ROOT/target/x86_64-unknown-linux-musl/release/iyakki-stage1" >"$OUT/lean.log" 2>&1
IMG="$OUT/lean/iyakki-lean-x86_64.img"; [ -s "$IMG" ] || { echo "release-image: $IMG was not produced" >&2; exit 1; }
step "boot test in QEMU"
python3 "$HERE/../buildroot/qemu-lean-test.py" "$IMG" --entry 1 --serial-only --wait 60 >"$OUT/boot.log" 2>&1 || true
grep -q 'root boot/root.sfs mounted' "$OUT/boot.log" && grep -q 'switching root' "$OUT/boot.log" || { echo "release-image: the boot test did not show 'root boot/root.sfs mounted' and 'switching root' (see $OUT/boot.log)" >&2; exit 1; }
step "image content scan"
"$ROOT/run.sh" licence-check --image "$IMGS" >"$OUT/scan.log" 2>&1 || { echo "release-image: the image content scan failed (see $OUT/scan.log)" >&2; exit 1; }
step "ok: release image booted and scanned clean: $IMG"
