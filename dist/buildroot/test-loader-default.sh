#!/bin/sh
# Test of loader-default.sh on a fake boot volume (no keys, no image build): GRUB removal (owner decision 2026-12-02) and the old layout.
# Run: sh dist/buildroot/test-loader-default.sh      exit 0 = all checks passed
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"
fail() { echo "FAIL: $*" >&2; exit 1; }
mk() { # mk DIR shim|plain
  d="$1"; rm -rf "$d"; mkdir -p "$d/EFI/BOOT" "$d/EFI/iyakki-boot" "$d/boot/grub/fonts"
  echo loader > "$d/EFI/iyakki-boot/loader.efi"
  printf 'entry recovery\n  title Recovery\n  requires /EFI/BOOT/grub-recovery.efi\n' > "$d/EFI/iyakki-boot/boot.cfg"
  echo menu > "$d/boot/grub/grub.cfg"; echo font > "$d/boot/grub/fonts/a.pf2"
  if [ "$2" = shim ]; then echo shim > "$d/EFI/BOOT/BOOTX64.EFI"; echo grub > "$d/EFI/BOOT/grubx64.efi"; else echo grub > "$d/EFI/BOOT/bootx64.efi"; fi
}
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
for kind in shim plain; do
  second=grubx64.efi; [ "$kind" = shim ] || second=BOOTX64.EFI
  # 1. default: GRUB removed
  mk "$T/$kind" "$kind"; sh "$HERE/loader-default.sh" esp "$T/$kind" >/dev/null 2>&1 || fail "$kind: esp failed"
  [ "$(cat "$T/$kind/EFI/BOOT/$second")" = loader ] || fail "$kind: $second is not the loader"
  [ ! -e "$T/$kind/EFI/BOOT/grub-recovery.efi" ] || fail "$kind: grub-recovery.efi is still there"
  [ ! -e "$T/$kind/boot/grub" ] || fail "$kind: boot/grub is still there"
  [ -e "$T/$kind/EFI/iyakki-boot/no-grub" ] || fail "$kind: no marker"
  # 2. a second run (lean-image.sh refreshes the loader) must not move the loader away
  sh "$HERE/loader-default.sh" esp "$T/$kind" >/dev/null 2>&1 || fail "$kind: second run failed"
  [ "$(cat "$T/$kind/EFI/BOOT/$second")" = loader ] || fail "$kind: the second run lost the loader"
  [ ! -e "$T/$kind/EFI/BOOT/grub-recovery.efi" ] || fail "$kind: the second run brought grub-recovery.efi back"
  # 3. IYAKKI_KEEP_GRUB=1: the old layout, GRUB kept as grub-recovery.efi
  mk "$T/k$kind" "$kind"; IYAKKI_KEEP_GRUB=1 sh "$HERE/loader-default.sh" esp "$T/k$kind" >/dev/null 2>&1 || fail "$kind keep: esp failed"
  [ "$(cat "$T/k$kind/EFI/BOOT/grub-recovery.efi")" = grub ] || fail "$kind keep: GRUB not kept as grub-recovery.efi"
  [ -e "$T/k$kind/boot/grub/grub.cfg" ] || fail "$kind keep: boot/grub was removed"
  [ ! -e "$T/k$kind/EFI/iyakki-boot/no-grub" ] || fail "$kind keep: marker written"
done
echo "test-loader-default: ok"
