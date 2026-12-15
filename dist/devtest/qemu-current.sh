#!/usr/bin/env bash
# A QEMU-bootable image folder whose core program is THIS checkout's HEAD, the cheapest way (device UI tests in QEMU).
#
#   dist/devtest/qemu-current.sh [OUT_DIR]        prints the image folder on its last line
#
# What it does (nothing is rebuilt that did not change):
#   1. disk guard: stops when the build disk or the folder disk is over 85 percent.
#   2. builds the core program (iyakki-core, device profile, musl) in the shared target ~/iyakki-work/fast-target, one build at a time
#      (flock ~/iyakki-work/.cargo.lock, memory caps). The remap flags use the MAIN checkout's path so cargo's cache of the main checkout is reused
#      (only the workspace crates whose files are newer are rebuilt; the external crates are not).
#   3. makes OUT_DIR/images: bzImage and iyakki-install-x86_64.img linked from an existing full build (BASE_IMAGES), rootfs.cpio.zst = that build's
#      RAM disk plus a second zstd cpio holding usr/bin/iyakki and usr/bin/iyakki-ui (the same overlay dist/qemu/dev-pair-test.py makes at boot, here made once).
#      OUT_DIR/iyakki is the program (it is also the host client: one static program), OUT_DIR/COMMIT records the commit.
# Needs no signing key and uses none. The folder is under ~/iyakki-work (never /tmp, never inside the repository).
# Environment: BASE_IMAGES (default: the main checkout's target/buildroot-pc-push/images), OUT_ROOT (default ~/iyakki-work), SKIP_BUILD=1 (use the
# program already in the shared target).
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"; ROOT="$(cd "$HERE/../.." && pwd)"
die() { echo "qemu-current: $*" >&2; exit 1; }
WORK="${OUT_ROOT:-$HOME/iyakki-work}"
TARGET_DIR="$WORK/fast-target"
for d in "$TARGET_DIR" "$WORK"; do
  [ -d "$d" ] || die "no $d"
  pct="$(df --output=pcent "$d" | tail -n1 | tr -dc 0-9)"
  [ "$pct" -le 85 ] || die "disk of $d is $pct percent full (limit 85): stopping"
done
COMMON="$(git -C "$ROOT" rev-parse --git-common-dir)"; MAIN="$(cd "$ROOT" && cd "$COMMON/.." && pwd)"
BASE="${BASE_IMAGES:-$MAIN/target/buildroot-pc-push/images}"
for f in bzImage rootfs.cpio.zst iyakki-install-x86_64.img; do [ -s "$BASE/$f" ] || die "no $BASE/$f (set BASE_IMAGES)"; done
for t in zstd cpio; do command -v "$t" >/dev/null || die "missing $t"; done
SHA="$(git -C "$ROOT" rev-parse --short=9 HEAD)"
if [ -n "$(git -C "$ROOT" status --porcelain --untracked-files=no -- crates Cargo.toml Cargo.lock)" ]; then SHA="$SHA-dirty"; fi
BIN="$TARGET_DIR/x86_64-unknown-linux-musl/device/iyakki"
T0=$(date +%s)
if [ "${SKIP_BUILD:-0}" != 1 ]; then
  cd "$ROOT"
  # shellcheck disable=SC1091
  . dist/buildroot/linker.sh
  ( ROOT="$MAIN"; iyakki_export_rustflags x86_64-unknown-linux-musl; export CARGO_TARGET_DIR="$TARGET_DIR"
    flock "$WORK/.cargo.lock" systemd-run --user --scope -q -p MemoryMax=9G -p MemorySwapMax=6G \
      cargo build --profile device --target x86_64-unknown-linux-musl -p iyakki-core --no-default-features --features iyakki-core/device --bin iyakki ) || die "cargo build failed"
  # the UI program too (it is its own program since D-SPLIT-10-DEFAULT: a change in iyakki-ui-rpc or the apps is in THIS file, not in the core); one build after the other
  ( ROOT="$MAIN"; iyakki_export_rustflags x86_64-unknown-linux-musl; export CARGO_TARGET_DIR="$TARGET_DIR"
    flock "$WORK/.cargo.lock" systemd-run --user --scope -q -p MemoryMax=9G -p MemorySwapMax=6G \
      cargo build --profile device --target x86_64-unknown-linux-musl -p iyakki-ui-bin --features socket-shell --locked ) || die "cargo build of iyakki-ui failed"
fi
[ -x "$BIN" ] || die "no program at $BIN"
UIBIN="$TARGET_DIR/x86_64-unknown-linux-musl/device/iyakki-ui"
[ -x "$UIBIN" ] || die "no UI program at $UIBIN"
T1=$(date +%s)
OUT="${1:-$WORK/qemu-current-$SHA}"
mkdir -p "$OUT/images"
ln -sfn "$BASE/bzImage" "$OUT/images/bzImage"
ln -sfn "$BASE/iyakki-install-x86_64.img" "$OUT/images/iyakki-install-x86_64.img"
cp -f "$BIN" "$OUT/iyakki"
OV="$(mktemp -d "$WORK/qc-ov-XXXXXX")"; trap 'rm -rf "$OV"' EXIT
mkdir -p "$OV/usr/bin"; cp "$BIN" "$OV/usr/bin/iyakki"; chmod 0755 "$OV/usr/bin/iyakki"
cp "$UIBIN" "$OV/usr/bin/iyakki-ui"; chmod 0755 "$OV/usr/bin/iyakki-ui"
( cd "$OV" && find usr | cpio -o -H newc --quiet 2>/dev/null | zstd -q -19 ) > "$OV/overlay.zst"
cat "$BASE/rootfs.cpio.zst" "$OV/overlay.zst" > "$OUT/images/rootfs.cpio.zst.new"
mv -f "$OUT/images/rootfs.cpio.zst.new" "$OUT/images/rootfs.cpio.zst"
{ echo "commit $(git -C "$ROOT" rev-parse HEAD) ($SHA)"; echo "base $BASE (resolved: $(readlink -f "$BASE/rootfs.cpio.zst"))"; echo "built $(date -u +%FT%TZ) build $((T1-T0)) s"; } > "$OUT/COMMIT"
T2=$(date +%s)
echo "qemu-current: build $((T1-T0)) s, image folder $((T2-T1)) s" >&2
echo "$OUT"
