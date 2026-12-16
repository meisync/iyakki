#!/usr/bin/env bash
# F-SDK-2421: checks of pi5-netboot-serve.sh --check-only on a dummy build folder (no Pi, no root, no network, nothing served).
#   dist/rpi/test-pi5-netboot-serve.sh      exit 0 = ok
set -u
HERE="$(cd "$(dirname "$0")" && pwd)"
S="$HERE/pi5-netboot-serve.sh"
T="$(mktemp -d)"; trap 'rm -rf "${T:?}"' EXIT
fail() { echo "FAIL $*" >&2; exit 1; }
bash -n "$S" || fail "syntax"
mkbuild() { # $1 = folder
  mkdir -p "$1/boot/overlays"
  for f in kernel8.img initrd bcm2712-rpi-5-b.dtb; do echo x > "$1/boot/$f"; done
  printf 'device_tree=bcm2712-rpi-5-b.dtb\ninclude iyakki-boot.txt\nkernel=kernel8.img\n' > "$1/boot/config.txt"
  echo 'console=tty1 root=/dev/ram0' > "$1/boot/cmdline.txt"
}
# no arguments: usage, exit 2; unknown option: exit 2
"$S" >/dev/null 2>&1; [ $? = 2 ] || fail "no arguments must exit 2"
"$S" --build "$T/b" --bind 10.0.0.2 --nonsense >/dev/null 2>&1; [ $? = 2 ] || fail "unknown option must exit 2"
# refusals
mkbuild "$T/b"
"$S" --build "$T/b" --bind 0.0.0.0 --check-only >/dev/null 2>&1 && fail "0.0.0.0 accepted"
"$S" --build "$T/none" --bind 10.0.0.2 --check-only >/dev/null 2>&1 && fail "a missing build folder was accepted"
"$S" --build "$T/b" --bind 10.0.0.2 --serial xyz --check-only >/dev/null 2>&1 && fail "a bad serial was accepted"
for blob in bootcode.bin start4.elf fixup4.dat pieeprom.bin recovery.bin; do
  echo x > "$T/b/boot/$blob"
  "$S" --build "$T/b" --bind 10.0.0.2 --stage "$T/s" --check-only >/dev/null 2>&1 && fail "$blob was accepted"
  [ ! -e "$T/s/$blob" ] || fail "$blob was staged"
  rm -f "$T/b/boot/$blob"
done
mkbuild "$T/c"; rm "$T/c/boot/initrd"
"$S" --build "$T/c" --bind 10.0.0.2 --check-only >/dev/null 2>&1 && fail "a build without the full initrd was accepted"
# staging: C0 only
out="$("$S" --build "$T/b" --bind 10.0.0.2 --stage "$T/s" --check-only 2>&1)" || fail "check-only failed: $out"
[ -s "$T/s/kernel8.img" ] && [ -s "$T/s/initrd" ] || fail "kernel or initrd not staged"
grep -q '^include iyakki-boot.txt' "$T/s/config.txt" && fail "the card's include was kept"
grep -q '^initramfs initrd followkernel' "$T/s/config.txt" || fail "no initramfs line"
grep -q '^device_tree=bcm2712-rpi-5-b.dtb' "$T/s/config.txt" || fail "C0 dtb line changed without a D0 file"
n="$(grep -c 'iyakki.root=ram' "$T/s/cmdline.txt")"; [ "$n" = 1 ] || fail "iyakki.root=ram not exactly once in a line"
grep -q 'check only, not serving' <<<"$out" || fail "did not stop after the check"
# the build folder is not touched
grep -q '^include iyakki-boot.txt' "$T/b/boot/config.txt" || fail "the build config.txt was changed"
[ ! -e "$T/b/netboot-stage" ] || fail "default stage made although --stage was given"
# D0 dtb: the config line is replaced; the word is not doubled on a second run; --ssh adds the key switch
echo x > "$T/b/boot/bcm2712d0-rpi-5-b.dtb"
"$S" --build "$T/b" --bind 10.0.0.2 --stage "$T/s" --ssh --check-only >/dev/null 2>&1 || fail "D0 ssh run failed"
grep -q '^device_tree=bcm2712d0-rpi-5-b.dtb' "$T/s/config.txt" || fail "D0 dtb line not set"
[ -s "$T/s/bcm2712d0-rpi-5-b.dtb" ] || fail "D0 dtb not staged"
grep -q 'iyakki.ssh=1' "$T/s/cmdline.txt" || fail "--ssh did not add iyakki.ssh=1"
[ "$(grep -o 'iyakki.root=ram' "$T/s/cmdline.txt" | wc -l)" = 1 ] || fail "root=ram doubled"
# a ready cmdline with the word already in it is left alone; default stage lives under the build
echo 'a iyakki.root=ram b' > "$T/b/boot/cmdline.txt"
"$S" --build "$T/b" --bind 10.0.0.2 --check-only >/dev/null 2>&1 || fail "default stage run failed"
[ "$(cat "$T/b/netboot-stage/cmdline.txt")" = 'a iyakki.root=ram b' ] || fail "an existing root=ram line was rewritten"
echo "ok   pi5-netboot-serve: refusals, staging, D0 dtb, cmdline, build untouched"
