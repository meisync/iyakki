#!/bin/bash
# GRUB-bearing update pack (lane grubpack, 2026-12-16): the same programs as a GRUB-less pack, but the boot volume tree keeps GRUB.
# Mode `recovery` (default, IYAKKI_KEEP_GRUB=1, loader default): the layout of the machines installed before 2026-12-02: the loader is shim's second
# stage (EFI/BOOT/grubx64.efi, what those machines already boot: the kernel command line has iyakki.bootpart=, which only the loader adds), GRUB
# is EFI/BOOT/grub-recovery.efi with boot/grub/grub.cfg (lean block, previous-version entry). The boot path does not change.
# Mode `grub` (IYAKKI_LOADER_DEFAULT=0): GRUB is the default way in again (a boot path change for a loader-booted machine: not for them).
# For machines whose boot volume still has boot/grub (the update refuses a GRUB-less pack there on purpose: devmode/update.rs `volume_has_grub`).
# Nothing is sent to a device.
#   [GRUBPACK_MODE=recovery|grub] grubpack.sh PROGDIR OUTDIR PACKDIR VERSION      PROGDIR holds usr/bin/iyakki, usr/bin/iyakki-ui (taken from an earlier image: identical programs)
# Secure Boot signing: IYAKKI_SB_KEY / IYAKKI_SB_CERT only through the environment (defaults below are paths, never read here).
set -euo pipefail
PROGS="${1:?PROGDIR}"; OUT="${2:?OUTDIR}"; PACK="${3:?PACKDIR}"; VER="${4:?VERSION}"
REPO="${IYAKKI_ROOT:-$(cd "$(dirname "$0")/../.." && pwd)}"
M="${IYAKKI_MAIN_TARGET:-$HOME/meisyc-wrk/meisync-iyakki/target}"
export WEB_IRIS=1
export IYAKKI_SB_KEY="${IYAKKI_SB_KEY:-$HOME/.config/iyakki/secureboot/iyakki-sb.key}" IYAKKI_SB_CERT="${IYAKKI_SB_CERT:-$HOME/.config/iyakki/secureboot/iyakki-sb.crt}"
export BR_DIR="$M/buildroot-src/buildroot-2026.02.3" IYAKKI_REPACK_CACHE="$M/repack-cache"
export IYAKKI_STORE_SERVER_BIN="$M/x86_64-unknown-linux-musl/device/iyakki-store-server" IYAKKI_AUDIODEC_BIN="$PROGS/usr/bin/iyakki-audiodec"
export IYAKKI_STAGE1="$M/x86_64-unknown-linux-musl/release/iyakki-stage1"
export TMPDIR="${TMPDIR:-$HOME/.cache/iyakki-tmp-gate}" IYAKKI_IMAGE_PROFILE=
case "${GRUBPACK_MODE:-recovery}" in
  recovery) export IYAKKI_LOADER_DEFAULT=1 IYAKKI_KEEP_GRUB=1 ;;
  grub) export IYAKKI_LOADER_DEFAULT=0 ;;
  *) echo "grubpack.sh: GRUBPACK_MODE is recovery or grub" >&2; exit 2 ;;
esac
export PATH="$HOME/.cache/gnuinstall:$PATH"
mkdir -p "$TMPDIR"
cd "$REPO"
exec dist/buildroot/quick-push.sh --lean --lean-level 3 --bin "$PROGS/usr/bin/iyakki" --ui-bin "$PROGS/usr/bin/iyakki-ui" --base "$M/buildroot-web" --kernel-from "$M/buildroot-mac" --out "$OUT" --version "$VER" -o "$PACK"
