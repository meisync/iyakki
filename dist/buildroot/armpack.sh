#!/usr/bin/env bash
# lane armpack: one "pack" folder per ARM board (rpi5, kv260) from the aarch64 programs of armpack-build.sh. Nothing is sent to any device.
#   dist/buildroot/armpack.sh PROGS_DIR OUT_ROOT VERSION RPI5_IMAGE_DIR KV260_IMAGE_DIR
# PROGS_DIR: iyakki, iyakki-ui, iyakki-stage1 (aarch64 musl). RPI5_IMAGE_DIR: output of dist/rpi/make-pi-image.sh. KV260_IMAGE_DIR: output of
# dist/kv260/repack-kv260-image.sh. OUT_ROOT/{rpi5,kv260}/pack gets programs/ (the delta route: `iyakki dev push-apps`), image/ (the card route) and SHA256SUMS.
# WHY NOT `iyakki dev update`: update.rs requires boot/bzImage (x86); `dev update-pack` refuses an ARM image ("no boot/bzimage"). The two ARM routes are the
# program push (push-apps, signed dev request) and the card image (iyakki-usb for the Pi 5, kv260-write-sd.sh for the KV260). KI-29700.
set -eu
P="${1:?programs}"; O="${2:?out root}"; V="${3:?version}"; RI="${4:?rpi5 image dir}"; KI="${5:?kv260 image dir}"
mk() { # BOARD IMGDIR IMGFILE
  d="$O/$1/pack"; rm -rf "$d"; mkdir -p "$d/programs" "$d/image"
  for f in iyakki iyakki-ui iyakki-stage1; do cp "$P/$f" "$d/programs/$f"; done
  cp "$2/$3" "$d/image/$3"
  [ "$1" != rpi5 ] || { for f in boot-files.txt partition-table.txt sizes.txt image.sha256; do [ -s "$2/$f" ] && cp "$2/$f" "$d/image/$f"; done; }
  echo "$V" > "$d/VERSION"
  ( cd "$d" && find . -type f ! -name SHA256SUMS | sort | xargs sha256sum > SHA256SUMS )
}
mk rpi5 "$RI" iyakki-rpi5.img
mk kv260 "$KI" iyakki-kv260.img
