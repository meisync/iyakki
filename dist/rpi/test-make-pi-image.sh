#!/usr/bin/env bash
# KI-1034 and the 2026-11-29 card fixes (D0 device tree, test key, start mode, UI program, release stamp): make-pi-image.sh refuses a userland root whose etc/iyakki-release is not this workspace's version, and passes one that is
# (it then stops at the boot-volume step, because the USB writer here is a stub). Nothing is built: the fixtures are a few text files.
# Run: dist/rpi/test-make-pi-image.sh
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
IMG="$HERE/make-pi-image.sh"
WANT="$(sed -n 's/^version *= *"\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -n1)"
T="$(mktemp -d)"; trap 'rm -rf "${T:?}"' EXIT
fail() { echo "FAIL $*" >&2; exit 1; }

# fixtures: a kernel folder, a stage 1 file, a failing USB writer stub, and a userland root with the given release VERSION
mkdir -p "$T/k/modroot/lib/modules/6.12.0-test/kernel" "$T/out"
echo kernel > "$T/k/kernel8.img"; echo dtb > "$T/k/bcm2712-rpi-5-b.dtb"; echo dtbd0 > "$T/k/bcm2712d0-rpi-5-b.dtb"; echo 6.12.0-test > "$T/k/kernel.release"
echo init > "$T/stage1"; printf '#!/bin/sh\nexit 1\n' > "$T/usb"; chmod 0755 "$T/usb"
root() {  # root VERSION -> $T/u/rootfs.cpio.gz
  rm -rf "$T/r" && mkdir -p "$T/r/etc" "$T/r/bin" "$T/r/usr/bin" "$T/r/lib" "$T/u"; echo bb > "$T/r/bin/busybox"; echo libc > "$T/r/lib/libc.so"
  printf 'VERSION=%s\nVARIANT=rpi5\n' "$1" > "$T/r/etc/iyakki-release"
  (cd "$T/r" && find . | cpio --quiet -o -H newc | gzip -n > "$T/u/rootfs.cpio.gz")
}
run() { "$IMG" --kernel "$T/k" --userland "$T/u" --stage1 "$T/stage1" --usb "$T/usb" --out "$T/out" 2>&1; }

# 1. a stale root (an alpha.1 release file) is refused with the version named
root 0.1.0-alpha.1
if out="$(run)"; then fail "a stale root was accepted"; fi
grep -q "workspace's $WANT" <<<"$out" || fail "the refusal does not name the workspace version: $out"
grep -q "0.1.0-alpha.1" <<<"$out" || fail "the refusal does not name the root's version: $out"

# 2. a root with the workspace version passes the version gate (it fails later, at the stub USB writer, not at the version check)
root "$WANT"
if out="$(run)"; then fail "the USB stub should stop the run"; fi
grep -q "this workspace" <<<"$out" && fail "a current root was refused: $out"

# 3. no arguments: refused with the usage text
if "$IMG" >/dev/null 2>&1; then fail "no arguments was accepted"; fi

echo "ok   make-pi-image refuses a stale root (workspace $WANT) and passes a current one"

# ---- the whole recipe with a USB-tool stand-in that writes what `iyakki-usb rpi files|size|mbr|check` write (the real tool is tested in iyakki-usb) ----
cat > "$T/usb" <<'EOS'
#!/bin/sh
[ "$1" = rpi ] || exit 1
shift; cmd="$1"; shift
case "$cmd" in
  files) out=""; step=c0; mode=normal
    while [ $# -gt 0 ]; do case "$1" in --out) out="$2"; shift 2 ;; --stepping) step="$2"; shift 2 ;; --mode) mode="$2"; shift 2 ;; *) shift ;; esac; done
    mkdir -p "$out"; printf 'kernel=kernel8.img\ninclude config-user.txt\n' > "$out/config.txt"; echo "console=tty1 mode=$mode" > "$out/cmdline.txt"
    [ "$step" != d0 ] || printf 'device_tree=bcm2712d0-rpi-5-b.dtb\n' > "$out/config-user.txt"
    echo rpi5 > "$out/board"; echo 'initramfs initrd-lean followkernel' > "$out/iyakki-boot.txt" ;;
  size) echo 256 ;;
  mbr) out=""; while [ $# -gt 0 ]; do case "$1" in --out) out="$2"; shift 2 ;; *) shift ;; esac; done; dd if=/dev/zero of="$out" bs=512 count=1 2>/dev/null ;;
  check) exit 0 ;;
esac
EOS
chmod 0755 "$T/usb"
echo ui-program > "$T/ui"; echo iyakki-program > "$T/iyakki"
printf 'ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAATESTKEYONLY test@test\n' > "$T/key.pub"
printf -- '-----BEGIN OPENSSH PRIVATE KEY-----\nxx\n' > "$T/key.priv"
full() { rm -rf "$T/out"; "$IMG" --kernel "$T/k" --userland "$T/u" --stage1 "$T/stage1" --usb "$T/usb" --out "$T/out" "$@" 2>&1; }
MT="$(mktemp -d)"; export MTOOLS_SKIP_CHECK=1

# 4. an OLD root is refused unless its program is replaced AND the release is stamped; --stamp-release alone (no program) is refused
root 0.1.0-alpha.10-dev
if out="$(full --stamp-release)"; then fail "--stamp-release without --iyakki was accepted"; fi
grep -q "only goes with --iyakki" <<<"$out" || fail "no reason for the refused stamp: $out"
if out="$(full --iyakki "$T/iyakki")"; then fail "an old root with a new program but no stamp was accepted"; fi

# 5. a private key is refused; the key file is not printed
if out="$(full --iyakki "$T/iyakki" --stamp-release --ssh-keys "$T/key.priv")"; then fail "a private key was accepted"; fi
grep -q "private key" <<<"$out" || fail "no private-key reason: $out"

# 6. the whole card: D0 tree on the volume and named, start mode ssh, key and programs in the root, release stamped with the old base named
out="$(full --iyakki "$T/iyakki" --ui "$T/ui" --stamp-release --ssh-keys "$T/key.pub" --mode ssh)" || fail "the whole card was refused: $out"
grep -q "AAAAC3NzaC1lZDI1NTE5AAAATESTKEYONLY" <<<"$out" && fail "the key was printed"
grep -q "stepping d0, start mode ssh" <<<"$out" || fail "sizes line does not say stepping and mode: $out"
IMGF="$T/out/iyakki-rpi5.img"; [ -s "$IMGF" ] || fail "no card image"
OFF=$(( 8192 * 512 ))
list="$(mdir -/ -b -i "$IMGF@@$OFF" 2>/dev/null)"
grep -q 'bcm2712d0-rpi-5-b.dtb' <<<"$list" || fail "the D0 device tree is not on the volume: $list"
grep -q 'bcm2712-rpi-5-b.dtb' <<<"$list" || fail "the C0 device tree is not on the volume"
mtype -i "$IMGF@@$OFF" ::config-user.txt | grep -q '^device_tree=bcm2712d0-rpi-5-b.dtb' || fail "config-user.txt does not name the D0 tree"
mtype -i "$IMGF@@$OFF" ::cmdline.txt | grep -q 'mode=ssh' || fail "cmdline.txt is not the ssh mode"
unsquashfs -n -d "$MT/root" "$T/out/root.sfs" >/dev/null 2>&1 || fail "root.sfs does not unpack"
grep -q "^VERSION=$WANT$" "$MT/root/etc/iyakki-release" || fail "release not stamped"
grep -q "^USERLAND_BASE=0.1.0-alpha.10-dev$" "$MT/root/etc/iyakki-release" || fail "the old base is not named in the release file"
[ "$(cat "$MT/root/usr/bin/iyakki")" = iyakki-program ] && [ "$(cat "$MT/root/usr/bin/iyakki-ui")" = ui-program ] || fail "programs are not in the root"
[ "$(stat -c %a "$MT/root/etc/iyakki/authorized_keys")" = 600 ] && grep -q TESTKEYONLY "$MT/root/etc/iyakki/authorized_keys" || fail "the key is not in the root with mode 0600"

# 7. a D0 card needs the D0 tree: without it the recipe stops and says why; --stepping c0 makes a card without it
mv "$T/k/bcm2712d0-rpi-5-b.dtb" "$T/k/d0.keep"
if out="$(full --iyakki "$T/iyakki" --stamp-release)"; then fail "a D0 card was made without the D0 tree"; fi
grep -q "bcm2712d0-rpi-5-b.dtb" <<<"$out" || fail "the refusal does not name the D0 tree: $out"
out="$(full --stepping c0 --iyakki "$T/iyakki" --stamp-release)" || fail "a c0 card was refused: $out"
mdir -/ -b -i "$T/out/iyakki-rpi5.img@@$OFF" | grep -q d0 && fail "a c0 card carries the D0 tree"
rm -rf "$MT"
echo "ok   make-pi-image makes the whole card: D0 tree named in config-user.txt, start mode, test key (public only, mode 0600), UI program, stamped release; refuses private keys and a missing D0 tree"
