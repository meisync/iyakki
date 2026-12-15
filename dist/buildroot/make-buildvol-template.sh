#!/bin/sh
# make-buildvol-template.sh OUT: an EMPTY BTRFS file system image, the template of the compressed build volume (F-SDK-7413). Run on the build
# computer at image-build time (dist/buildroot/board/iyakki/post-build.sh): the BTRFS tools stay here, only this small image goes into the image
# (the squashfs compresses its empty space to nothing). The core copies it, gives the copy the size the person asked for and grows the file system
# with the kernel's own resize call. A build computer without `mkfs.btrfs` makes no template: the image then says so in words when asked for a volume.
set -eu
OUT="${1:?usage: make-buildvol-template.sh OUT}"
command -v mkfs.btrfs >/dev/null 2>&1 || { echo "make-buildvol-template: mkfs.btrfs is not installed on this computer (package btrfs-progs): no template" >&2; exit 1; }
mkdir -p "$(dirname "$OUT")"
rm -f "$OUT"
truncate -s 160M "$OUT"
mkfs.btrfs -q -f -L iyakki-build -m single -d single --nodiscard "$OUT"
chmod 0644 "$OUT"
echo "make-buildvol-template: $OUT ($(du -k "$OUT" | cut -f1) KiB on disk)"
