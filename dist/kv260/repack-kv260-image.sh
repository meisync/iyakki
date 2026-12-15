#!/usr/bin/env bash
# Incremental KV260 card image: takes a finished KV260 build (ARCH=aarch64 dist/buildroot/build.sh kv260: iyakki-kv260.img, rootfs.cpio.gz)
# and swaps in this workspace's aarch64 programs, without a Buildroot or kernel run. Linux build host only. Writes ONLY into OUT_DIR.
#   dist/kv260/repack-kv260-image.sh --base IMAGES_DIR --iyakki BIN --ui BIN --out DIR [--ssh-keys PUBFILE] [--default ENTRY]
#     --base       the images/ folder of a kv260 build (needs iyakki-kv260.img and rootfs.cpio.gz)
#     --iyakki     aarch64 musl build of the core (`-p iyakki-core --no-default-features --features iyakki-core/device`)
#     --ui         aarch64 musl build of the UI program (`-p iyakki-ui-bin --features socket-shell`); the core starts it when it is there
#     --ssh-keys   a PUBLIC key file baked as /etc/iyakki/authorized_keys (a private key is refused; never printed)
#     --default    the extlinux menu entry that starts by itself: iyakki-dtb (default of the base), iyakki-ssh, ... (must exist in the menu)
# The old root's version is recorded as USERLAND_BASE (same rule as dist/rpi/make-pi-image.sh --stamp-release). Boot firmware, U-Boot and
# the QSPI flash are not touched or shipped: the card only carries what the board's own U-Boot reads (extlinux/extlinux.conf, Image, dtb/).
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"
BASE=""; IY=""; UI=""; OUT=""; KEYS=""; DEF=""
while [ $# -gt 0 ]; do
  case "$1" in --base) BASE="$2"; shift 2 ;; --iyakki) IY="$2"; shift 2 ;; --ui) UI="$2"; shift 2 ;; --out) OUT="$2"; shift 2 ;;
    --ssh-keys) KEYS="$2"; shift 2 ;; --default) DEF="$2"; shift 2 ;; *) echo "repack-kv260-image: unknown option $1" >&2; exit 2 ;; esac
done
die() { echo "repack-kv260-image: $*" >&2; exit 1; }
[ -n "$BASE" ] && [ -n "$IY" ] && [ -n "$UI" ] && [ -n "$OUT" ] || { sed -n '2,12p' "$0" >&2; exit 2; }
for f in "$BASE/iyakki-kv260.img" "$BASE/rootfs.cpio.gz" "$IY" "$UI"; do [ -s "$f" ] || die "no $f"; done
if [ -n "$KEYS" ]; then
  [ -s "$KEYS" ] || die "no $KEYS"
  ! grep -q 'PRIVATE KEY' "$KEYS" || die "$KEYS holds a private key: give the PUBLIC key file"
  grep -Eq '^(ssh-|ecdsa-|sk-)' "$KEYS" || die "$KEYS is not an authorized_keys file"
fi
for t in fakeroot cpio gzip mcopy mdir sfdisk; do command -v "$t" >/dev/null 2>&1 || [ -x "/usr/sbin/$t" ] || die "missing $t"; done
WANT="$(sed -n 's/^version *= *"\(.*\)"/\1/p' "$HERE/../../Cargo.toml" | head -n1)"
[ -n "$WANT" ] || die "no workspace version"
mkdir -p "$OUT"; OUT="$(cd "$OUT" && pwd)"
W="$(mktemp -d "${TMPDIR:-/var/tmp}/kv260-repack-XXXXXX")"; trap 'rm -rf "$W"' EXIT
GITD="$(git -C "$HERE" describe --always --dirty 2>/dev/null || echo unknown)"
export W BASE IY UI KEYS WANT GITD OUT
cat > "$W/session.sh" <<'EOS'
set -eu
mkdir "$W/root"; cd "$W/root"
gzip -dc "$BASE/rootfs.cpio.gz" | cpio -idm --quiet --no-absolute-filenames
OLD="$(sed -n 's/^VERSION=//p' etc/iyakki-release | head -n1)"
KREL="$(sed -n 's/^KERNEL=//p' etc/iyakki-release | head -n1)"
cp "$IY" usr/bin/iyakki; chmod 0755 usr/bin/iyakki
cp "$UI" usr/bin/iyakki-ui; chmod 0755 usr/bin/iyakki-ui
printf 'VERSION=%s\nBUILD_DATE=%s\nGIT_DESCRIBE=%s-aarch64-program\nVARIANT=kv260-aarch64\nKERNEL=%s\nIMAGE_PROFILE=dev\nFIRMWARE=none\nUSERLAND_BASE=%s\n' "$WANT" "$(date +%F)" "$GITD" "$KREL" "$OLD" > etc/iyakki-release
[ -z "$KEYS" ] || { mkdir -p etc/iyakki; cp "$KEYS" etc/iyakki/authorized_keys; chmod 0600 etc/iyakki/authorized_keys; }
find . | LC_ALL=C sort | cpio --quiet -o -H newc | gzip -6 -n > "$W/rootfs.cpio.gz"
EOS
fakeroot -- bash "$W/session.sh"
[ -s "$W/rootfs.cpio.gz" ] || die "no root made"
IMG="$OUT/iyakki-kv260.img"; cp --reflink=auto "$BASE/iyakki-kv260.img" "$IMG"
# partition 1 (FAT32 IYAKKI-BOOT) starts at the table's first sector; mtools reads it at that byte offset
START="$(sfdisk -d "$IMG" | sed -n 's/^.*img1 *: start= *\([0-9]*\),.*/\1/p')"
[ -n "$START" ] || die "no partition 1 in the base image"
OFF=$((START * 512))
export MTOOLS_SKIP_CHECK=1
mcopy -o -i "$IMG@@$OFF" "$W/rootfs.cpio.gz" ::/rootfs.cpio.gz
# Entries without an `fdt` line (but "iyakki", which keeps the board's own tree on purpose) get the rev B one: otherwise U-Boot hands over
# its own tree and there is no display (KI-1031). dist/kv260/test-extlinux-fdt.sh checks the rule.
mcopy -o -n -i "$IMG@@$OFF" ::/extlinux/extlinux.conf "$W/extlinux.conf"
"$HERE/ensure-extlinux-fdt.sh" "$W/extlinux.conf"
if [ -n "$DEF" ]; then
  grep -q "^label $DEF\$" "$W/extlinux.conf" || die "the menu has no entry $DEF"
  sed -i "s/^default .*/default $DEF/" "$W/extlinux.conf"
fi
"$HERE/ensure-extlinux-fdt.sh" --check "$W/extlinux.conf" || die "the default entry has no fdt line (no display, KI-1031)"
mcopy -o -i "$IMG@@$OFF" "$W/extlinux.conf" ::/extlinux/extlinux.conf
mdir -/ -b -i "$IMG@@$OFF" | sed 's#^::/##' | LC_ALL=C sort > "$OUT/boot-files.txt"
sha256sum "$IMG" | sed "s#  .*#  iyakki-kv260.img#" > "$OUT/image.sha256"
echo "repack-kv260-image: wrote $IMG (workspace $WANT, base root $(gzip -dc "$BASE/rootfs.cpio.gz" | cpio -i --to-stdout --quiet etc/iyakki-release | sed -n 's/^VERSION=//p'))"
