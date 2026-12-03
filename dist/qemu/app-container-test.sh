#!/bin/sh
# An app's container on a real kernel (F-SDK-9902, F-SDK-9403).
#   dist/qemu/app-container-test.sh [build-output-dir]
# Needs: the built image (images/bzImage, rootfs.cpio.zst), qemu-system-x86_64 (KVM recommended). One guest boot with `iyakki.selftest=appcontainer`:
# the core opens the container of an ENCRYPTED folder (real losetup, dm-crypt through the in-house device-mapper path, mkfs.ext4, mount), writes a
# file in it, closes it (the file must be gone from the folder, the container is unmounted and detached), opens it again and reads the file back.
# The COMPRESSED folder (btrfs with zstd) is tried the same way; it is reported, not required: the image has no `mkfs.btrfs` (no btrfs-progs), so
# on today's image it is expected to say "mkfs.btrfs could not be started" (the build volume's template route, F-SDK-7413, is the answer to that).
# PASS = the encrypted folder opened, closed, and read back. Not covered: a key from the vault (the stage hands in a fixed test key), a sign-out.
# Written 2026-12-02 (lane R6). NOT RUN by its author: the lead runs it; labels were taken from the source and may need one correction.
set -eu
. "$(dirname "$0")/lib.sh"
check_images
echo "=== one boot: open, write, close, open again"
boot "$WORK/ac.log" "iyakki.selftest=appcontainer"
tr -d '\r' < "$WORK/ac.log" | grep -a "IYAKKI-SELFTEST appcontainer" | sed 's/^/  /' || true
want "$WORK/ac.log" "appcontainer selftestenc opened" "the encrypted folder opened (loop device, dm-crypt, mkfs, mount)"
want "$WORK/ac.log" "appcontainer selftestenc closed, folder shows note: false" "closing it unmounted the container (the note is not in the bare folder)"
want "$WORK/ac.log" "appcontainer selftestenc note kept-in-the-container" "opened again, the note is read back"
unwanted "$WORK/ac.log" "appcontainer selftestenc .*failed" "no step of the encrypted folder failed"
want "$WORK/ac.log" "appcontainer end" "the stage ran to its end"
echo "PASS (app-container)"
