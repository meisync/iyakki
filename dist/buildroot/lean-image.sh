#!/usr/bin/env bash
# Lean boot layout (docs/BOOT-SPEED.md): split a finished image's initial RAM disk into a tiny first stage and the real root.
#
#   lean-image.sh IMAGES_DIR OUT_DIR [--root sfs|seed|tree|both|export] [--no-full-initrd] [--level N] [--fat-mb N] [--stage1 BIN] [--busybox-from DIR] [--layers] [--layer-rules FILE]
#
#   IMAGES_DIR  a finished build's images/ (needs rootfs.cpio.zst, bzImage, install-root/ and iyakki-install-x86_64.img)
#   OUT_DIR     everything is written here and nowhere else (the IMAGES_DIR is only read; no drive is ever written)
#
# Makes:
#   initrd-lean          the first-stage RAM disk: iyakki-stage1 as /init + BusyBox (emergency shell) + empty folders (about 1.5 MB)
#   root.sfs             the whole system as a zstd squashfs (--root sfs|both). NEEDS a kernel with CONFIG_SQUASHFS + CONFIG_SQUASHFS_ZSTD
#   layers/              with --layers (needs --root sfs): the same root split into base/core/ui squashfs layers by dist/buildroot/layers.txt
#                        (layers.py), plus layers/layers.json, the layer manifest. root.sfs is STILL made (the single-root path is unchanged); the
#                        image then carries the layers (boot/layers/, boot/layers.json) instead of boot/root.sfs (both would not fit the boot volume).
#                        docs/development/LAYERED-ROOT-DESIGN.md. IYAKKI_ROOT_EXTRA_DIR=DIR copies DIR over the root first (tests: change one file).
#   data-tree.ext4       an ext4 volume labelled IYAKKI-DATA holding the extracted tree (iyakki/root/<id>/tree, pointer `current`)
#                        (--root tree|both). Works with the kernels built so far (ext4 is built in); the test route of this script
#   iyakki-lean-x86_64.img   the install template with the lean layout: a bigger FAT boot volume holding the lean initrd and (for
#                        sfs) boot/root.sfs; the data partition is the marker (sfs) or data-tree.ext4 (tree)
#   (every tree mode also writes tree/ (the extracted root), tree.manifest (owners, modes, checksums: files in tree/ belong to the builder, the
#   manifest has the real ones), root-id and grub-lean-block.cfg: the input of lean-install.sh, which puts the experiment on an installed stick;
#   `--root export` writes only these and initrd-lean, no image)
# Not touched: the Buildroot build, the ISO (the live ISO keeps the full initrd: it has no data disk, docs/BOOT-SPEED.md),
# repack.sh/post-image.sh (integration into the normal build is a later step).
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"; ROOT="$(cd "$HERE/../.." && pwd)"
IMG="${1:-}"; OUT="${2:-}"; shift 2 2>/dev/null || true
[ -d "$IMG" ] && [ -n "$OUT" ] || { sed -n '2,10p' "$0" >&2; exit 2; }
MODE=sfs; LAYERS=0; LRULES=""; NOFULL=0; LEVEL=3; FATMB=0; S1="$ROOT/target/x86_64-unknown-linux-musl/release/iyakki-stage1"
while [ $# -gt 0 ]; do
  case "$1" in --root) MODE="$2"; shift 2 ;; --level) LEVEL="$2"; shift 2 ;; --fat-mb) FATMB="$2"; shift 2 ;; --stage1) S1="$2"; shift 2 ;; --no-full-initrd) NOFULL=1; shift ;; --layers) LAYERS=1; shift ;; --layer-rules) LRULES="$2"; shift 2 ;;
    *) echo "lean-image: unknown option $1" >&2; exit 2 ;; esac
done
die() { echo "lean-image: $*" >&2; exit 1; }
# Secure Boot ON locks the kernel down and refuses unsigned modules (KI-3944: the alpha.14 draft image had 371 unsigned ones, the path scrub had dropped the
# signatures and nothing signed again). A release image without the key would be unsigned for good: refuse. Other images may be unsigned (developer machines).
if [ "${IYAKKI_IMAGE_PROFILE:-}" = release ] && { [ -z "${IYAKKI_SB_KEY:-}" ] || [ -z "${IYAKKI_SB_CERT:-}" ]; }; then
  die "a release image needs the Secure Boot key: set IYAKKI_SB_KEY and IYAKKI_SB_CERT (every kernel module would stay unsigned and Secure Boot refuses the touchpad, Wi-Fi, sound and camera drivers)"
fi
for t in fakeroot cpio zstd python3; do command -v "$t" >/dev/null || die "missing $t"; done
[ "$LAYERS" = 0 ] || [ "$MODE" = sfs ] || die "--layers needs --root sfs"
[ "$LAYERS" = 0 ] || command -v mksquashfs >/dev/null || die "missing mksquashfs"
case "$MODE" in sfs|seed|tree|both|export|stick) ;; *) die "--root must be sfs, seed, tree, both, export or stick" ;; esac
MCOPY="$(command -v mcopy || ls "$ROOT"/target/buildroot-*/host/bin/mcopy 2>/dev/null | head -n1 || true)"; [ "$MODE" = export ] || [ -n "$MCOPY" ] || die "no mcopy (mtools)"
MMD="$(dirname "${MCOPY:-/nonexistent/x}")/mmd"; [ -x "$MMD" ] || MMD="$(command -v mmd || true)"
MDIR="$(dirname "${MCOPY:-/nonexistent/x}")/mdir"; [ -x "$MDIR" ] || MDIR="$(command -v mdir || true)"
# mtools programs used to take GRUB out of the template volume (owner decision 2026-12-02: the loader is the only boot path)
MDEL="$(dirname "${MCOPY:-/nonexistent/x}")/mdel"; [ -x "$MDEL" ] || MDEL="$(command -v mdel || true)"
MDELTREE="$(dirname "${MCOPY:-/nonexistent/x}")/mdeltree"; [ -x "$MDELTREE" ] || MDELTREE="$(command -v mdeltree || true)"
if [ "$MODE" != export ]; then for t in mkfs.vfat sfdisk; do command -v "$t" >/dev/null || die "missing $t"; done; fi
case "$MODE" in sfs|seed|both) command -v mksquashfs >/dev/null || die "missing mksquashfs" ;; esac
case "$MODE" in tree|both|stick) command -v mke2fs >/dev/null || [ -x /usr/sbin/mke2fs ] || die "missing mke2fs" ;; esac
MKE2FS="$(command -v mke2fs || echo /usr/sbin/mke2fs)"
[ -x "$S1" ] || die "no $S1: cargo build --release --target x86_64-unknown-linux-musl -p iyakki-stage1"
# the first stage must be built from THIS source (KI-7652: the image of 2026-12-08 packed a program older than 2026-12-04 that did not read
# iyakki.bootpart=, and nothing noticed). IYAKKI_STAGE1_ANY=1 packs it anyway (a test that brings its own program) and says so.
if [ "${IYAKKI_STAGE1_ANY:-0}" = 1 ]; then echo "lean-image: IYAKKI_STAGE1_ANY=1: the first stage $S1 is packed without the source check" >&2
else sh "$HERE/stage1-fresh.sh" "$S1" || die "the first stage $S1 is not built from this source (see above); nothing was made"; fi
for f in rootfs.cpio.zst bzImage iyakki-install-x86_64.img; do [ -s "$IMG/$f" ] || die "no $IMG/$f"; done
# The kernel that goes on the boot volume: the one the build signed for Secure Boot (install-root/boot/bzImage) when there is one, else the plain one.
# images/bzImage is the unsigned kernel; copying it made lean images that only start with Secure Boot off (found 2026-11-05 in a QEMU Secure Boot run).
KERNEL="$IMG/bzImage"; [ ! -s "$IMG/install-root/boot/bzImage" ] || KERNEL="$IMG/install-root/boot/bzImage"
[ -d "$IMG/install-root/EFI" ] || die "no $IMG/install-root"
IMG="$(cd "$IMG" && pwd)"; mkdir -p "$OUT"; OUT="$(cd "$OUT" && pwd)"; W="$(mktemp -d "${TMPDIR:-/tmp}/lean-XXXXXX")"; trap 'rm -rf "$W"' EXIT
ID="${IYAKKI_ROOT_ID:-$(date -u +%Y%m%d%H%M%S)}"
export W IMG OUT MODE LEVEL S1 ID MKE2FS HERE LAYERS LRULES

cat > "$W/session.sh" <<'EOS'
set -eu
mkdir "$W/root"; cd "$W/root"
zstd -dc "$IMG/rootfs.cpio.zst" | cpio -idm --quiet --no-absolute-filenames
# the kernel copy inside the old initrd (12.7 MB) is useless in the root: GRUB loads the kernel from the boot volume
rm -f boot/bzImage
# a newer iyakki program (test builds): IYAKKI_BIN=/path/to/iyakki replaces /usr/bin/iyakki
[ -z "${IYAKKI_BIN:-}" ] || { cp "$IYAKKI_BIN" usr/bin/iyakki; chmod 0755 usr/bin/iyakki; }
# the UI as its own program (F-SPLIT-03, docs/development/UI-BOUNDARY.md): IYAKKI_UI_BIN=/path/to/iyakki-ui (built by dist/buildroot/ui-program.sh) is placed at
# /usr/bin/iyakki-ui, which the layer rules give to the ui layer. The core runs it whenever it is there (default since alpha.11, D-SPLIT-10-DEFAULT); a base
# root that already holds it keeps it. IYAKKI_UI_PROCESS=0 writes /etc/iyakki/ui-thread.enabled and leaves the program out: that image runs the shell as a
# thread of the core (debugging); the kernel parameter `iyakki.ui=thread` does the same for one boot. The image refuses to come out without the program
# unless IYAKKI_UI_PROCESS=0 says so.
[ -z "${IYAKKI_UI_BIN:-}" ] || { mkdir -p usr/bin; cp "$IYAKKI_UI_BIN" usr/bin/iyakki-ui; chmod 0755 usr/bin/iyakki-ui; }
if [ "${IYAKKI_UI_PROCESS:-1}" = 0 ]; then
  mkdir -p etc/iyakki; : > etc/iyakki/ui-thread.enabled; chmod 0644 etc/iyakki/ui-thread.enabled; rm -f usr/bin/iyakki-ui
else
  [ -x usr/bin/iyakki-ui ] || { echo "lean-image: the image runs the UI as its own program: give IYAKKI_UI_BIN (dist/buildroot/ui-program.sh), use a base root that holds usr/bin/iyakki-ui, or IYAKKI_UI_PROCESS=0 for the old way" >&2; exit 1; }
  rm -f etc/iyakki/ui-thread.enabled
fi
# the keys that may sign in over SSH on the diagnostics entries are baked into the image at /etc/iyakki/authorized_keys; IYAKKI_AUTH_KEYS=FILE
# replaces that file in the lean tree (public keys only), so the machine that will connect to the stick can be named at build time
[ -z "${IYAKKI_AUTH_KEYS:-}" ] || { cp "$IYAKKI_AUTH_KEYS" etc/iyakki/authorized_keys; chmod 0644 etc/iyakki/authorized_keys; }
# a release root never keeps a key that an older base build baked in (RC4 2026-12-04: target/buildroot-web carried one from an IYAKKI_AUTH_KEYS build)
if [ "${IYAKKI_IMAGE_PROFILE:-}" = release ] && [ -z "${IYAKKI_AUTH_KEYS:-}" ] && [ "${IYAKKI_RELEASE_ALLOW_SSH_KEYS:-0}" != 1 ]; then rm -f etc/iyakki/authorized_keys; fi
# a folder of files copied over the root (tests: change one file of one layer; the owner stays root)
[ -z "${IYAKKI_ROOT_EXTRA_DIR:-}" ] || { cp -R --no-preserve=all "$IYAKKI_ROOT_EXTRA_DIR"/. "$W/root"/; }
# accounts (security review 2026-12-04, S-1 to S-3): no setuid program (the base root's busybox is 4755, so `su` made any local user root), no empty root
# password, and a RELEASE image carries no SSH key (IYAKKI_AUTH_KEYS is for the builder's own test images; IYAKKI_RELEASE_ALLOW_SSH_KEYS=1 overrides on purpose)
sh "$HERE/../release/harden-root.sh" apply "$W/root" || { echo "lean-image: the account hardening failed" >&2; exit 1; }
if [ "${IYAKKI_IMAGE_PROFILE:-}" = release ] && [ "${IYAKKI_RELEASE_ALLOW_SSH_KEYS:-0}" != 1 ]; then
  sh "$HERE/../release/harden-root.sh" verify --release "$W/root" || { echo "lean-image: the release root fails the account checks (harden-root)" >&2; exit 1; }
else
  sh "$HERE/../release/harden-root.sh" verify "$W/root" || { echo "lean-image: the root fails the account checks (harden-root)" >&2; exit 1; }
fi
# kernel modules: sign last (after the path scrub and every file copied in above), then check that none is left unsigned (KI-3944). With the key every
# module without a signature is signed here; a release image must pass the check; without a key a developer image may stay unsigned.
if [ -n "${IYAKKI_SB_KEY:-}" ] && [ -n "${IYAKKI_SB_CERT:-}" ]; then
  sh "$HERE/sign-modules-dir.sh" "$W/root" || { echo "lean-image: signing the kernel modules failed" >&2; exit 1; }
fi
if [ -n "${IYAKKI_SB_KEY:-}" ] || [ "${IYAKKI_IMAGE_PROFILE:-}" = release ]; then
  bash "$HERE/../release/modsig-check.sh" "$W/root" || { echo "lean-image: the root holds unsigned kernel modules (modsig-check)" >&2; exit 1; }
fi
BUSY="bin/busybox"; MUSL="lib/libc.so"
# first stage
mkdir "$W/s1"; cd "$W/s1"
mkdir -p bin lib dev proc sys s newroot lower upper
cp "$S1" init; chmod 0755 init
cp "$W/root/$BUSY" bin/busybox; chmod 0755 bin/busybox
cp "$W/root/$MUSL" lib/libc.so; ln -s libc.so lib/ld-musl-x86_64.so.1; ln -s lib lib64
# Intel GPU firmware the built-in i915 asks for BEFORE the root is mounted, so it must be in the RAM disk (not shipped when the image
# has none, i.e. a release image):
#  * the display firmware (DMC, 20 to 60 KB each; `mtl_dmc.bin` has no second underscore): without it the driver runs, only the
#    deepest display power states are off;
#  * the GuC, HuC and GSC of the platforms where GuC submission is REQUIRED (Meteor Lake `mtl_*`, Arc/DG2 `dg2_*`, about 2 MB per
#    platform): without them i915 declares the card wedged at boot (HP Pavilion 16-af0, 2026-11-07: "GuC firmware i915/mtl_guc_70.bin:
#    fetch failed -ENOENT ... Failed to initialize GPU, declaring it wedged!"), the browser's engine then has no usable card.
for pat in '*_dmc*.bin' 'mtl_guc_*.bin' 'mtl_huc_*.bin' 'mtl_gsc_*.bin' 'dg2_guc_*.bin' 'dg2_huc_*.bin'; do
  if ls "$W/root/lib/firmware/i915/"$pat >/dev/null 2>&1; then
    mkdir -p lib/firmware/i915; cp "$W/root/lib/firmware/i915/"$pat lib/firmware/i915/
  fi
done
[ -d lib/firmware/i915 ] && echo "lean-image: early Intel GPU firmware in the RAM disk: $(ls lib/firmware/i915 | wc -l) files, $(du -sk lib/firmware/i915 | cut -f1) KB"
find . | LC_ALL=C sort | cpio --quiet -o -H newc | zstd -19 -T0 -q -f -o "$OUT/initrd-lean"
cd "$W/root"
# the layer records (F-UPD-32): etc/iyakki/layers.json in the root, and a copy beside the image for `iyakki store component publish --layers`
IYAKKI_VERSION="${IYAKKI_VERSION:-$(sed -n 's/^version *= *"\(.*\)"/\1/p' "$HERE/../../Cargo.toml" | head -n1)}"
export IYAKKI_VERSION
sh "$HERE/layer-record-wire.sh" "$W/root" "$OUT/layer-records.json" ${LRULES:+--rules "$LRULES"}
if [ "$LAYERS" = 1 ]; then
  rm -rf "$OUT/layers"
  python3 -I "$HERE/layers.py" split "$W/root" "$OUT/layers" --level "$LEVEL" --release "$ID" --volume boot ${LRULES:+--rules "$LRULES"}
fi
if [ "$MODE" = sfs ] || [ "$MODE" = seed ] || [ "$MODE" = both ]; then
  mksquashfs "$W/root" "$OUT/root.sfs" -comp zstd -Xcompression-level "$LEVEL" -b 256K -noappend -quiet -no-progress -all-time 0 >/dev/null
fi
if [ "$MODE" != sfs ] && [ "$MODE" != seed ]; then
  # the input of lean-install.sh: the tree, its manifest (real owners and modes, made inside fakeroot), the id
  chmod -R u+w "$OUT/tree" 2>/dev/null || true; rm -rf "$OUT/tree"
  cp -a "$W/root" "$OUT/tree"
  python3 -I "$HERE/lean-sync.py" manifest "$W/root" > "$OUT/tree.manifest"
  printf '%s\n' "$ID" > "$OUT/root-id"
fi
if [ "$MODE" = tree ] || [ "$MODE" = both ] || [ "$MODE" = stick ]; then
  mkdir -p "$W/data/iyakki/root/$ID"
  mv "$W/root" "$W/data/iyakki/root/$ID/tree"
  printf '%s\n' "$ID" > "$W/data/iyakki/root/current"
  KB=$(du -sk "$W/data" | cut -f1); MB=$(( KB / 1024 * 12 / 10 + 64 ))
  rm -f "$OUT/data-tree.ext4"
  "$MKE2FS" -q -t ext4 -L IYAKKI-DATA -m 0 -d "$W/data" "$OUT/data-tree.ext4" "${MB}M"
fi
EOS
echo "lean-image: unpacking $IMG/rootfs.cpio.zst (fakeroot)"
fakeroot -- bash "$W/session.sh"
[ -s "$OUT/initrd-lean" ] || die "no lean initrd was made"
SZ() { echo "$(( $(stat -c %s "$1") / 1048576 )) MB"; }
echo "lean-image: initrd-lean $(SZ "$OUT/initrd-lean") (was $(SZ "$IMG/rootfs.cpio.zst"))"
[ "$LAYERS" = 0 ] || [ -s "$OUT/layers/layers.json" ] || die "no layers were made"
[ ! -f "$OUT/root.sfs" ] || echo "lean-image: root.sfs $(SZ "$OUT/root.sfs") (zstd -$LEVEL)"
[ ! -f "$OUT/data-tree.ext4" ] || echo "lean-image: data-tree.ext4 $(SZ "$OUT/data-tree.ext4")"

# the GRUB block lean-install.sh inserts into the stick's grub.cfg: the markers' range of the board's menu, with the usual paths filled in
sed -n '/^# BEGIN lean-boot/,/^# END lean-boot/p' "$HERE/board/iyakki/grub.cfg" | sed -e 's%__KERNEL_PATH__%/boot/bzImage%' -e 's%__INITRD_PATH__%/boot/initrd%' > "$OUT/grub-lean-block.cfg"
[ -s "$OUT/grub-lean-block.cfg" ] || die "no lean block in board/iyakki/grub.cfg"
[ "$MODE" != export ] || { echo "lean-image: exported tree, manifest, grub block and initrd-lean to $OUT"; exit 0; }

# ---- the install template: bigger FAT volume with the lean files ----
ROOTBYTES=$( [ -f "$OUT/root.sfs" ] && stat -c %s "$OUT/root.sfs" || echo 0 )
[ "$LAYERS" = 0 ] || ROOTBYTES=$(du -cb "$OUT"/layers/*.sfs | tail -n1 | cut -f1)
BOOTFILES=$(( $(stat -c %s "$OUT/initrd-lean") + $(stat -c %s "$KERNEL") + ROOTBYTES ))
[ "$MODE" != seed ] || [ "$NOFULL" = 1 ] || BOOTFILES=$(( BOOTFILES + $(stat -c %s "$IMG/rootfs.cpio.zst") ))   # the full initrd stays as the fallback
SLACK=96; [ "$NOFULL" = 1 ] && SLACK=48
[ "$FATMB" -gt 0 ] || FATMB=$(( BOOTFILES / 1048576 + SLACK ))
[ "$FATMB" -ge 64 ] || FATMB=64
# default cluster size: GRUB (and the firmware) take a FAT32 volume with fewer than 65525 clusters for FAT16, so bigger clusters need a bigger volume
FAT="$W/boot.vfat"; rm -f "$FAT"
[ "$MODE" = stick ] || mkfs.vfat -F 32 -n IYAKKI-BOOT -C "$FAT" $(( FATMB * 1024 )) >/dev/null
export MTOOLS_SKIP_CHECK=1
if [ "$MODE" = stick ]; then
  # a stick as the normal install makes it (full initrd as boot/initrd, normal menu), plus what lean-install.sh adds: boot/initrd-lean and the lean entries
  cp "$IMG/iyakki-boot.vfat" "$FAT"
  "$MCOPY" -i "$FAT" "$OUT/initrd-lean" ::boot/initrd-lean
  # GRUB removed from the template (owner decision 2026-12-02): there is no menu file to merge the lean block into; the loader's own menu has the lean rows
  if "$MDIR" -i "$FAT" ::boot/grub/grub.cfg >/dev/null 2>&1; then
    "$MCOPY" -i "$FAT" ::boot/grub/grub.cfg "$W/grub.cfg"
    python3 -I "$HERE/lean-sync.py" grubmerge "$W/grub.cfg" "$OUT/grub-lean-block.cfg"
    "$MCOPY" -o -i "$FAT" "$W/grub.cfg" ::boot/grub/grub.cfg
  else
    echo "lean-image: the template has no boot/grub (GRUB removed): the loader's menu is the only menu" >&2
  fi
elif [ "$MODE" = seed ]; then
  # the normal install template (full initrd, normal menu, which already holds the lean block) plus the fast start: boot/initrd-lean and the
  # seed boot/root.sfs. The lean entries are first and the default; the full boot stays below as the fallback.
  "$MMD" -i "$FAT" ::boot ::EFI >/dev/null
  "$MCOPY" -i "$FAT" -s "$IMG/install-root/EFI" ::/ >/dev/null
  # (a template made after the GRUB removal has no boot/grub; owner decision 2026-12-02)
  if [ -d "$IMG/install-root/boot/grub" ]; then "$MCOPY" -i "$FAT" -s "$IMG/install-root/boot/grub" ::boot/ >/dev/null; fi
  "$MCOPY" -i "$FAT" "$KERNEL" ::boot/bzImage
  [ "$NOFULL" = 1 ] || "$MCOPY" -i "$FAT" "$IMG/rootfs.cpio.zst" ::boot/initrd
  "$MCOPY" -i "$FAT" "$OUT/initrd-lean" ::boot/initrd-lean
  "$MCOPY" -i "$FAT" "$OUT/root.sfs" ::boot/root.sfs
else
"$MMD" -i "$FAT" ::boot ::EFI >/dev/null
"$MCOPY" -i "$FAT" -s "$IMG/install-root/EFI" ::/ >/dev/null
# (a template made after the GRUB removal has no boot/grub; owner decision 2026-12-02)
if [ -d "$IMG/install-root/boot/grub" ]; then "$MCOPY" -i "$FAT" -s "$IMG/install-root/boot/grub" ::boot/ >/dev/null; fi
"$MCOPY" -i "$FAT" "$KERNEL" ::boot/bzImage
"$MCOPY" -i "$FAT" "$OUT/initrd-lean" ::boot/initrd
if [ "$LAYERS" = 1 ]; then
  # the layered seed: boot/layers/NAME-HASH.sfs and boot/layers.json (the first stage prefers it to boot/root.sfs; no single root.sfs here, the volume is too small for both)
  "$MMD" -i "$FAT" ::boot/layers >/dev/null
  for f in "$OUT"/layers/*.sfs; do "$MCOPY" -i "$FAT" "$f" "::boot/layers/$(basename "$f")"; done
  "$MCOPY" -i "$FAT" "$OUT/layers/layers.json" ::boot/layers.json
elif [ -f "$OUT/root.sfs" ]; then "$MCOPY" -i "$FAT" "$OUT/root.sfs" ::boot/root.sfs
fi
fi
# F-BOOT-50: the system's own name and version on the boot volume, so the first stage can list "IYAKKI <version>" for every boot volume it finds
# without opening the root image (the update code writes the same file on an update)
if [ -f "$W/root/etc/iyakki-release" ]; then
  "$MCOPY" -o -i "$FAT" "$W/root/etc/iyakki-release" ::boot/iyakki-release
fi
# IYAKKI_STICK_PACKAGES="FILE ...": the person's own add-on packages (for example the FFmpeg libraries of the browser's audio and video add-on, which the project
# never ships) go to iyakki-packages/ on the boot volume. The installer clones the whole boot volume, so every disk installed from this stick has them,
# and the add-on installer looks there (/.stage1/boot/iyakki-packages, read-only), also when the machine runs from the stick itself. Nothing is added by default.
if [ -n "${IYAKKI_STICK_PACKAGES:-}" ]; then
  "$MMD" -i "$FAT" ::iyakki-packages >/dev/null 2>&1 || true
  for f in $IYAKKI_STICK_PACKAGES; do
    [ -f "$f" ] || die "IYAKKI_STICK_PACKAGES: $f is not a file"
    "$MCOPY" -o -i "$FAT" "$f" ::iyakki-packages/ || die "could not copy $f to the boot volume (is it full?)"
    echo "lean-image: package $(basename "$f") -> iyakki-packages/"
  done
fi
# the extra boot loader (iyakki-boot, boot-loader-stage.sh): its entries read the lean RAM disk like GRUB's plain entry does; nothing is added
# when the loader program has not been built. The RAM disk's name on the volume differs by mode: seed and stick keep boot/initrd-lean (GRUB
# picks it over the full boot/initrd), sfs writes the lean one AS boot/initrd (the only RAM disk). The loader has no such "if the file exists"
# rule, so it must be told the real name: a loader-default sfs image told /boot/initrd-lean fails with "initrd cannot be read" (2026-11-07).
case "$MODE" in seed|stick) LD_INITRD=/boot/initrd-lean ;; *) LD_INITRD=/boot/initrd ;; esac
LD="$W/loader"; mkdir -p "$LD"
sh "$HERE/boot-loader-stage.sh" "$LD" "$LD_INITRD" || true
if [ -f "$LD/EFI/iyakki-boot/loader.efi" ]; then
  # every RAM disk the loader's menu names must be on the volume, except one a `requires` line guards (the "Full start" row names
  # /boot/initrd and the loader hides it when that file is missing)
  guarded="$(grep -E '^\s*requires ' "$LD/EFI/iyakki-boot/boot.cfg" | awk '{print $2}' | sort -u)"
  for p in $(grep -E '^\s*initrd ' "$LD/EFI/iyakki-boot/boot.cfg" | awk '{print $2}' | sort -u); do
    echo "$guarded" | grep -qxF "$p" && continue
    # the previous-version rows name the copy an update puts on the boot volume (EFI/iyakki-boot/prev/); a marker file guards them
    case "$p" in /EFI/iyakki-boot/prev/*) continue ;; esac
    "$MDIR" -i "$FAT" "::$p" >/dev/null 2>&1 || die "the loader's menu names $p but the boot volume has no such file (mode $MODE)"
  done
  "$MMD" -i "$FAT" ::EFI/iyakki-boot >/dev/null 2>&1 || true
  if [ "${IYAKKI_LOADER_DEFAULT:-1}" = 1 ]; then
    # loader-default (loader-default.sh, docs/BOOT-LOADER.md): the loader as shim's second stage / BOOTX64.EFI, GRUB as grub-recovery.efi, the
    # test entry out of grub.cfg. Done on a copy of the template's EFI/BOOT (the template may already be loader-default: the script is idempotent).
    mkdir -p "$LD/EFI"; cp -a "$IMG/install-root/EFI/BOOT" "$LD/EFI/BOOT"
    [ ! -d "$IMG/install-root/EFI/IYAKKI" ] || cp -a "$IMG/install-root/EFI/IYAKKI" "$LD/EFI/IYAKKI"
    if sh "$HERE/loader-default.sh" esp "$LD"; then
      for f in "$LD"/EFI/BOOT/*; do "$MCOPY" -o -i "$FAT" "$f" "::EFI/BOOT/$(basename "$f")"; done
      if [ -f "$LD/EFI/iyakki-boot/no-grub" ]; then
        # GRUB removed (owner decision 2026-12-02): the template's FAT may still hold GRUB's files from an older template; take them out so the
        # stick has one boot path. `|| true`: they are simply not there on a template made after the removal.
        "$MDELTREE" -i "$FAT" ::boot/grub ::boot/GRUB >/dev/null 2>&1 || true
        "$MDEL" -i "$FAT" ::EFI/BOOT/grub-recovery.efi >/dev/null 2>&1 || true
      elif "$MDIR" -i "$FAT" ::boot/grub/grub.cfg >/dev/null 2>&1; then
        "$MCOPY" -i "$FAT" ::boot/grub/grub.cfg "$W/grub-ld.cfg"
        sh "$HERE/loader-default.sh" grubcfg "$W/grub-ld.cfg"
        "$MCOPY" -o -i "$FAT" "$W/grub-ld.cfg" ::boot/grub/grub.cfg
      fi
    else
      echo "lean-image: IYAKKI_LOADER_DEFAULT=1 but the loader could not be made the default: GRUB stays the default" >&2
    fi
  fi
  "$MCOPY" -o -i "$FAT" "$LD"/EFI/iyakki-boot/* ::EFI/iyakki-boot/
fi
# disk: boot sector + GRUB core (first MiB) from the full template, then our partition table (FAT at 1 MiB, data after it)
DISK="$OUT/iyakki-lean-x86_64.img"; rm -f "$DISK"
DATA="$W/data-marker.img"; if [ -f "$OUT/data-tree.ext4" ] && [ "$MODE" != sfs ] && [ "$MODE" != seed ]; then DATA="$OUT/data-tree.ext4"; else dd if="$IMG/data-marker.img" of="$DATA" bs=1M 2>/dev/null || { printf 'IYAKKI-FORMAT-ME-v1\0'; head -c $(( 1048576 - 20 )) /dev/zero; } > "$DATA"; fi   # never a blank partition (KI-3940): without the marker the first start would not make the data volume
FATB=$(stat -c %s "$FAT"); DATAB=$(stat -c %s "$DATA")
TOTAL=$(( 1048576 + FATB + DATAB + 1048576 ))
dd if="$IMG/iyakki-install-x86_64.img" of="$DISK" bs=1M count=1 2>/dev/null
truncate -s "$TOTAL" "$DISK"
dd if="$FAT" of="$DISK" bs=1M seek=1 conv=notrunc 2>/dev/null
dd if="$DATA" of="$DISK" bs=1M seek=$(( 1 + FATB / 1048576 )) conv=notrunc 2>/dev/null
sfdisk -q "$DISK" >/dev/null <<EOF
label: dos
label-id: 0x41465300
unit: sectors
start=2048, size=$(( FATB / 512 )), type=ef, bootable
start=$(( 2048 + FATB / 512 )), size=$(( DATAB / 512 )), type=83
EOF
echo "lean-image: $DISK $(SZ "$DISK") (boot volume $FATMB MB)"
