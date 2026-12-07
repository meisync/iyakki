#!/usr/bin/env bash
# Assembles the Raspberry Pi 5 SD-card image from pieces that already exist (incremental: no Buildroot run): the kernel pieces of build-pi-kernel.sh,
# the userland of a finished aarch64 build (its rootfs.cpio.gz), the aarch64 first stage, and the boot-volume texts that `iyakki-usb rpi files` writes.
# Linux build host only. Writes ONLY into OUT_DIR; never touches a drive.
#   dist/rpi/make-pi-image.sh --kernel DIR --userland IMAGES_DIR --stage1 BIN --usb BIN --out DIR [--iyakki BIN] [--ui BIN] [--stamp-release]
#                             [--stepping c0|d0] [--mode NAME] [--ssh-keys FILE] [--level N] [--no-full-initrd]
#     --kernel     OUT_DIR of build-pi-kernel.sh (kernel8.img, the dtb, overlays/, modroot/)
#     --userland   a finished aarch64 build's images/ (needs rootfs.cpio.gz)
#     --stage1     the aarch64 musl build of iyakki-stage1
#     --usb        a host build of iyakki-usb (writes config.txt, cmdline*.txt, iyakki-boot.txt, board, the card's table and checks the volume)
#     --iyakki     replace /usr/bin/iyakki in the root with this (aarch64 musl) build
#     --ui         put this (aarch64 musl) build of the UI program at /usr/bin/iyakki-ui (the core starts and supervises it whenever it is there)
#     --stamp-release  the userland is an OLDER root whose program (--iyakki, needed) was replaced by this workspace's build: rewrite etc/iyakki-release to this
#                  workspace's version and record the old root's version as USERLAND_BASE, so the KI-1034 check below still passes and the About page tells the truth
#     --stepping   the SoC stepping of the board: d0 (default; every Pi 5 sold since 2024, Rev 1.1: the C0 tree panics it, KI-1030) puts the D0 device tree on the card and
#                  names it in config-user.txt; c0 is the tree config.txt names. d0 needs bcm2712d0-rpi-5-b.dtb in --kernel
#     --board-cfg  (F-BOOTARM-06) a build of iyakki-boot's `board-cfg`: its `rpi5 baseline` files are compared byte for byte with what --usb wrote (a difference stops the build:
#                  the two generators must agree) and then written over them, so the boot volume carries the board table's texts. Without it --usb's texts are used.
#     --mode       the start mode cmdline.txt carries (normal, hwcheck, safegraphics, selftest, ssh, web, seed; default normal); ssh = root SSH with the key below
#     --ssh-keys   a PUBLIC key file baked as /etc/iyakki/authorized_keys (a private key is refused; the file is never printed)
# Makes in OUT_DIR: iyakki-rpi5.img (the card image: the install template the writer stretches to the card), boot/ (the boot volume's files),
# initrd-lean, initrd, root.sfs, image.sha256, sizes.txt, boot-files.txt.
# Nothing from Raspberry Pi's firmware set is in the image: a Pi 5 needs none (its EEPROM has the VideoCore firmware); `iyakki-usb rpi check` fails the build if
# bootcode.bin, start*.elf, fixup*.dat or an EEPROM image would be on the volume.
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"
K=""; U=""; S1=""; USB=""; OUT=""; IYAKKI=""; UI=""; STAMP=0; STEP=d0; MODE=normal; KEYS=""; LEVEL=3; NOFULL=0; BC=""
while [ $# -gt 0 ]; do
  case "$1" in --kernel) K="$2"; shift 2 ;; --userland) U="$2"; shift 2 ;; --stage1) S1="$2"; shift 2 ;; --usb) USB="$2"; shift 2 ;; --out) OUT="$2"; shift 2 ;;
    --iyakki) IYAKKI="$2"; shift 2 ;; --ui) UI="$2"; shift 2 ;; --stamp-release) STAMP=1; shift ;; --stepping) STEP="$2"; shift 2 ;; --mode) MODE="$2"; shift 2 ;;
    --ssh-keys) KEYS="$2"; shift 2 ;; --level) LEVEL="$2"; shift 2 ;; --no-full-initrd) NOFULL=1; shift ;; --board-cfg) BC="$2"; shift 2 ;;
    *) echo "make-pi-image: unknown option $1" >&2; exit 2 ;; esac
done
die() { echo "make-pi-image: $*" >&2; exit 1; }
[ -n "$K" ] && [ -n "$U" ] && [ -n "$S1" ] && [ -n "$USB" ] && [ -n "$OUT" ] || { sed -n '2,26p' "$0" >&2; exit 2; }
case "$STEP" in c0|d0) ;; *) die "--stepping must be c0 or d0, not $STEP" ;; esac
case "$MODE" in normal|hwcheck|safegraphics|selftest|ssh|web|seed) ;; *) die "--mode must be one of normal, hwcheck, safegraphics, selftest, ssh, web, seed, not $MODE" ;; esac
[ "$STAMP" = 0 ] || [ -n "$IYAKKI" ] || die "--stamp-release only goes with --iyakki (an old root is stamped as current ONLY because its program is this workspace's build)"
if [ -n "$KEYS" ]; then
  [ -s "$KEYS" ] || die "no $KEYS"
  ! grep -q 'PRIVATE KEY' "$KEYS" || die "$KEYS holds a private key: give the PUBLIC key file (an authorized_keys line), never the private one"
  grep -Eq '^(ssh-|ecdsa-|sk-)' "$KEYS" || die "$KEYS is not an authorized_keys file (no line starting ssh-, ecdsa- or sk-)"
fi
[ -z "$UI" ] || [ -s "$UI" ] || die "no $UI"
for t in fakeroot cpio zstd mksquashfs mkfs.vfat mcopy mmd mdir mke2fs xz depmod; do command -v "$t" >/dev/null 2>&1 || [ -x "/usr/sbin/$t" ] || die "missing $t"; done
for f in "$K/kernel8.img" "$K/bcm2712-rpi-5-b.dtb" "$K/kernel.release" "$U/rootfs.cpio.gz" "$S1" "$USB"; do [ -s "$f" ] || die "no $f"; done
[ "$STEP" = c0 ] || [ -s "$K/bcm2712d0-rpi-5-b.dtb" ] || die "no $K/bcm2712d0-rpi-5-b.dtb: build-pi-kernel.sh makes it (a Rev 1.1 board needs it, KI-1030); --stepping c0 makes a card for the older boards without it"
[ -d "$K/modroot/lib/modules" ] || die "no $K/modroot/lib/modules"
REL="$(cat "$K/kernel.release")"
# KI-1034: the root must be a build of THIS workspace version (the build writes it to etc/iyakki-release from Cargo.toml); an old root is refused
WANT="$(sed -n 's/^version *= *"\(.*\)"/\1/p' "$HERE/../../Cargo.toml" | head -n1)"
[ -n "$WANT" ] || die "no workspace version in $HERE/../../Cargo.toml"
mkdir -p "$OUT"; OUT="$(cd "$OUT" && pwd)"; K="$(cd "$K" && pwd)"; U="$(cd "$U" && pwd)"
W="$(mktemp -d "${TMPDIR:-/var/tmp}/pi-image-XXXXXX")"; trap 'rm -rf "$W"' EXIT
GITD="$(git -C "$HERE" describe --always --dirty 2>/dev/null || echo unknown)"
export W K U S1 OUT LEVEL NOFULL IYAKKI UI STAMP KEYS REL WANT GITD

cat > "$W/session.sh" <<'EOS'
set -eu
mkdir "$W/root"; cd "$W/root"
gzip -dc "$U/rootfs.cpio.gz" | cpio -idm --quiet --no-absolute-filenames
# the old build's kernel modules and kernel copy are for another kernel: the root carries this kernel's modules only
rm -rf lib/modules boot/Image boot/bzImage
# KI-1034: refuse a root that is not this workspace's build (an old userland was put on the card on 2026-11-24)
GOT="$(sed -n 's/^VERSION=//p' etc/iyakki-release 2>/dev/null | head -n1)"
if [ "$STAMP" = 1 ]; then
  # the base root is older, its program is this workspace's: say both, truthfully
  printf 'VERSION=%s\nBUILD_DATE=%s\nGIT_DESCRIBE=%s-aarch64-program\nVARIANT=rpi5-aarch64\nKERNEL=%s\nIMAGE_PROFILE=dev\nFIRMWARE=none\nUSERLAND_BASE=%s\n' "$WANT" "$(date +%F)" "$GITD" "$REL" "$GOT" > etc/iyakki-release
  GOT="$WANT"
fi
[ "$GOT" = "$WANT" ] || { echo "make-pi-image: the root in $U is $GOT, not this workspace's $WANT: build the aarch64 userland again (it must carry etc/iyakki-release VERSION=$WANT)" >&2; exit 1; }
# F-SDK-2463: a userland built as the rpi5web variant (dist/buildroot/build.sh rpi5web) carries the full web engine's helper; say so, and
# write a marker next to the image so the Pi checklists know which kind of root was made (no helper: the built-in reader only)
if [ -x usr/libexec/iyakki/webview-helper ]; then echo "make-pi-image: the userland has the full web engine (usr/libexec/iyakki/webview-helper)"; echo yes > "$OUT/web-engine.txt"; else echo no > "$OUT/web-engine.txt"; fi
mkdir -p lib/modules; cp -a "$K/modroot/lib/modules/$REL" "lib/modules/$REL"
# KI-1039: the card's BusyBox modprobe cannot read xz-compressed modules, so they are decompressed here (xz -d removes each .ko.xz) and depmod
# names the .ko files in modules.dep; the copy is the root's own, the kernel build's modroot is not touched
find "lib/modules/$REL" -name '*.ko.xz' -exec xz -d {} +
depmod -b "$W/root" "$REL"
[ -z "$IYAKKI" ] || { cp "$IYAKKI" usr/bin/iyakki; chmod 0755 usr/bin/iyakki; }
[ -z "$UI" ] || { cp "$UI" usr/bin/iyakki-ui; chmod 0755 usr/bin/iyakki-ui; }
# root SSH for a test card: the person's PUBLIC key as the authorized keys of the root (the start mode `ssh` turns the server on)
[ -z "$KEYS" ] || { mkdir -p etc/iyakki; cp "$KEYS" etc/iyakki/authorized_keys; chmod 0600 etc/iyakki/authorized_keys; }
# the first stage: stage 1 as /init, BusyBox for the emergency shell, the musl loader
mkdir "$W/s1"; cd "$W/s1"
mkdir -p bin lib dev proc sys s newroot lower upper
cp "$S1" init; chmod 0755 init
cp "$W/root/bin/busybox" bin/busybox; chmod 0755 bin/busybox
cp "$W/root/lib/libc.so" lib/libc.so; ln -s libc.so lib/ld-musl-aarch64.so.1; ln -s lib lib64
find . | LC_ALL=C sort | cpio --quiet -o -H newc | zstd -19 -T0 -q -f -o "$OUT/initrd-lean"
cd "$W/root"
mksquashfs "$W/root" "$OUT/root.sfs" -comp zstd -Xcompression-level "$LEVEL" -b 256K -noappend -quiet -no-progress -all-time 0 >/dev/null
# the full RAM disk (the fallback after a failed fast start): the whole root as a cpio
if [ "$NOFULL" = 0 ]; then find . | LC_ALL=C sort | cpio --quiet -o -H newc | zstd -9 -T0 -q -f -o "$OUT/initrd"; fi
mkdir -p "$OUT/boot-extra"; cp etc/iyakki-release "$OUT/boot-extra/iyakki-release" 2>/dev/null || true
EOS
echo "make-pi-image: unpacking the userland and putting this kernel's modules in (fakeroot)"
fakeroot -- bash "$W/session.sh"
[ -s "$OUT/initrd-lean" ] && [ -s "$OUT/root.sfs" ] || die "the RAM disk or the root was not made"

# ---- the boot volume's files ----
B="$OUT/boot"; rm -rf "$B"; mkdir -p "$B/boot" "$B/overlays"
"$USB" rpi files --board pi5 --out "$B" --stepping "$STEP" --mode "$MODE" >/dev/null
if [ -n "$BC" ]; then
  # F-BOOTARM-06: the board table's generator is the source of the baseline texts; --usb's copy must be identical for the files both write
  [ -x "$BC" ] || die "--board-cfg $BC is not an executable program"
  BCT="$W/board-cfg-out"; rm -rf "$BCT"; mkdir -p "$BCT"
  "$BC" rpi5 baseline "$BCT" || die "board-cfg rpi5 baseline failed"
  for f in $(cd "$BCT" && find . -type f | sort); do
    # the start-mode files (cmdline-*.txt, cmdline.txt) are the one place --mode changes the text: compare only the files that do not depend on it
    case "$f" in ./cmdline.txt) continue ;; esac
    if [ -f "$B/$f" ]; then cmp -s "$B/$f" "$BCT/$f" || die "board-cfg and iyakki-usb disagree about $f: fix the generator that is wrong (the equality tests of F-BOOTARM-02 should have caught it)"; fi
    mkdir -p "$B/$(dirname "$f")"; cp "$BCT/$f" "$B/$f"
  done
  echo "make-pi-image: boot texts checked against and taken from board-cfg"
fi
cp "$K/kernel8.img" "$K/bcm2712-rpi-5-b.dtb" "$B/"
# the D0 tree (config-user.txt names it): a Rev 1.1 board panics with the C0 one
if [ "$STEP" = d0 ]; then cp "$K/bcm2712d0-rpi-5-b.dtb" "$B/"; grep -q '^device_tree=bcm2712d0-rpi-5-b.dtb' "$B/config-user.txt" || die "the boot files carry no config-user.txt naming the D0 device tree (is $USB an old build?)"; fi
[ ! -f "$K/overlays/vc4-kms-v3d-pi5.dtbo" ] || cp "$K/overlays/vc4-kms-v3d-pi5.dtbo" "$B/overlays/"
cp "$OUT/initrd-lean" "$B/initrd-lean"; cp "$OUT/root.sfs" "$B/boot/root.sfs"
[ ! -f "$OUT/initrd" ] || cp "$OUT/initrd" "$B/initrd"
[ ! -f "$OUT/boot-extra/iyakki-release" ] || cp "$OUT/boot-extra/iyakki-release" "$B/iyakki-release"
rmdir "$B/overlays" 2>/dev/null || true
PAYLOAD=$(find "$B" -type f -printf '%s\n' | paste -sd+ | bc)
FATMB="$("$USB" rpi size --payload-bytes "$PAYLOAD")"
echo "make-pi-image: boot volume payload $((PAYLOAD / 1048576)) MB, FAT32 volume $FATMB MB"

# ---- the FAT32 boot volume ----
FAT="$W/boot.vfat"; rm -f "$FAT"
mkfs.vfat -F 32 -n IYAKKI-BOOT -C "$FAT" $(( FATMB * 1024 )) >/dev/null
export MTOOLS_SKIP_CHECK=1
mcopy -s -i "$FAT" "$B"/* ::/ >/dev/null
( cd "$B" && find . -type f | sed 's#^\./##' | LC_ALL=C sort ) > "$OUT/boot-files.txt"
mdir -/ -b -i "$FAT" 2>/dev/null | sed 's#^::/##' | grep -v '/$' > "$W/on-volume.txt" || true
"$USB" rpi check --board pi5 --list "$OUT/boot-files.txt" >/dev/null || die "the boot volume check failed (see above)"

# ---- the card image: table, boot volume, marked data partition ----
"$USB" rpi mbr --boot-mib "$FATMB" --out "$W/mbr.bin" >/dev/null
IMG="$OUT/iyakki-rpi5.img"; rm -f "$IMG"
MARK="$W/marker.img"; dd if=/dev/zero of="$MARK" bs=1M count=1 2>/dev/null; printf 'IYAKKI-FORMAT-ME-v1\0' | dd of="$MARK" conv=notrunc 2>/dev/null
dd if="$W/mbr.bin" of="$IMG" bs=512 count=1 conv=notrunc 2>/dev/null
dd if="$FAT" of="$IMG" bs=512 seek=8192 conv=notrunc 2>/dev/null
dd if="$MARK" of="$IMG" bs=512 seek=$(( 8192 + FATMB * 2048 )) conv=notrunc 2>/dev/null
truncate -s $(( (8192 + FATMB * 2048 + 2048) * 512 )) "$IMG"
( cd "$OUT" && sha256sum iyakki-rpi5.img > image.sha256 )
{
  echo "image $(stat -c %s "$IMG") bytes ($(( $(stat -c %s "$IMG") / 1048576 )) MB)"
  for f in initrd-lean initrd root.sfs; do [ ! -f "$OUT/$f" ] || echo "$f $(stat -c %s "$OUT/$f") bytes"; done
  echo "kernel8.img $(stat -c %s "$K/kernel8.img") bytes, kernel $REL, stepping $STEP, start mode $MODE"
  echo "boot volume $FATMB MB FAT32 IYAKKI-BOOT, data marker partition 1 MB (the writer stretches it to the card)"
} | tee "$OUT/sizes.txt"
sfdisk -d "$IMG" 2>/dev/null | sed 's#^/[^ ]*iyakki-rpi5.img#iyakki-rpi5.img#' | tee "$OUT/partition-table.txt"
echo "make-pi-image: $IMG"
