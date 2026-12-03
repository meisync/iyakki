#!/usr/bin/env bash
# DRAFT (not run against a Pi): stage the files of a make-pi-image.sh build for a Raspberry Pi 5 network boot and serve them
# read-only over TFTP (dist/rpi/tftp_serve.py, python3 standard library). LAB NETWORK ONLY: TFTP has no authentication and no
# encryption; the files served hold no secret (the image carries the TEST ssh key only when --ssh is given).
#   dist/rpi/pi5-netboot-serve.sh --build DIR --bind IPV4 [--stage DIR] [--serial HEX8] [--client IPV4] [--ssh] [--check-only]
#     --build   the OUT dir of make-pi-image.sh (needs boot/ with config.txt, kernel8.img, the dtb, cmdline.txt, and the FULL `initrd`:
#               a network boot has no card, so the root must be inside the RAM disk; initrd-lean + boot/root.sfs would need the card)
#     --bind    the address of the PC's interface on the Pi's network (never 0.0.0.0)
#     --stage   where the served copy is made (default BUILD/netboot-stage); the served folder is a COPY, the build is not touched
#     --serial  only this Pi (8 hex digits, as the serial console of the bootloader prints it) is served
#     --client  only this client address is answered
#     --ssh     use the cmdline with iyakki.ssh=1 (the test key baked into the root; test machines only)
#     --check-only  stage and check, do not serve
# Binding UDP 69 needs root: the script runs the server with sudo when it is not root (sudo asks; nothing else is run as root).
# Writes ONLY into --stage. Touches no card, no serial port, no Pi.
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"
BUILD=""; BIND=""; STAGE=""; SERIAL=""; CLIENT=""; SSH=0; CHECK=0
while [ $# -gt 0 ]; do
  case "$1" in --build) BUILD="$2"; shift 2 ;; --bind) BIND="$2"; shift 2 ;; --stage) STAGE="$2"; shift 2 ;; --serial) SERIAL="$2"; shift 2 ;;
    --client) CLIENT="$2"; shift 2 ;; --ssh) SSH=1; shift ;; --check-only) CHECK=1; shift ;;
    *) echo "pi5-netboot-serve: unknown option $1" >&2; exit 2 ;; esac
done
die() { echo "pi5-netboot-serve: $*" >&2; exit 1; }
[ -n "$BUILD" ] && [ -n "$BIND" ] || { sed -n '2,15p' "$0" >&2; exit 2; }
case "$BIND" in 0.0.0.0|"") die "--bind must be one interface address" ;; esac
command -v python3 >/dev/null 2>&1 || die "python3 is missing"
B="$BUILD/boot"; [ -d "$B" ] || die "no $B (the OUT dir of make-pi-image.sh)"
for f in config.txt kernel8.img cmdline.txt initrd; do [ -s "$B/$f" ] || die "no $B/$f (the full initrd is made unless make-pi-image.sh got --no-full-initrd)"; done
[ -s "$B/bcm2712d0-rpi-5-b.dtb" ] || [ -s "$B/bcm2712-rpi-5-b.dtb" ] || die "no Pi 5 dtb in $B"
# no Raspberry Pi firmware blob and no EEPROM image may be served (the same rule as `iyakki-usb rpi check`)
for f in bootcode.bin start4.elf fixup4.dat pieeprom.bin recovery.bin; do [ ! -e "$B/$f" ] || die "$B/$f must not be served"; done
[ -z "$SERIAL" ] || printf '%s' "$SERIAL" | grep -Eq '^[0-9a-fA-F]{8}$' || die "--serial must be 8 hex digits"
STAGE="${STAGE:-$BUILD/netboot-stage}"
rm -rf "$STAGE"; mkdir -p "$STAGE"; STAGE="$(cd "$STAGE" && pwd)"
cp --reflink=auto "$B/kernel8.img" "$B/initrd" "$STAGE/"
for d in bcm2712-rpi-5-b.dtb bcm2712d0-rpi-5-b.dtb config-user.txt; do [ ! -f "$B/$d" ] || cp "$B/$d" "$STAGE/"; done
[ ! -d "$B/overlays" ] || cp -r "$B/overlays" "$STAGE/overlays"
# config.txt: the card's file with the include of iyakki-boot.txt (the card's RAM-disk switch) replaced by the full initrd
sed -e '/^include iyakki-boot.txt/d' "$B/config.txt" > "$STAGE/config.txt"
printf '# network boot: the whole root is in this RAM disk\ninitramfs initrd followkernel\n' >> "$STAGE/config.txt"
# D0 stepping: the C0 file name in config.txt is replaced when the D0 dtb exists (2026-11-24: the C0 dtb panicked a D0 board)
if [ -s "$STAGE/bcm2712d0-rpi-5-b.dtb" ]; then sed -i 's/^device_tree=.*/device_tree=bcm2712d0-rpi-5-b.dtb/' "$STAGE/config.txt"; fi
if [ "$SSH" = 1 ]; then cp "$B/cmdline-ssh.txt" "$STAGE/cmdline.txt" 2>/dev/null || sed 's/$/ iyakki.ssh=1/' "$B/cmdline.txt" > "$STAGE/cmdline.txt"
else cp "$B/cmdline.txt" "$STAGE/cmdline.txt"; fi
# a card-less start: the first stage takes the root from the RAM disk when the command line says iyakki.root=ram (F-SDK-2426: the decision is
# unit-tested in iyakki-stage1; it is UNPROVEN on a Pi, see PI5-NETWORK-BOOT-PLAN.md step N0). The word is added once, to the one line.
grep -q 'iyakki\.root=ram' "$STAGE/cmdline.txt" || sed -i '1s/[[:space:]]*$/ iyakki.root=ram/' "$STAGE/cmdline.txt"
echo "pi5-netboot-serve: staged in $STAGE:"; ( cd "$STAGE" && find . -type f -printf '  %p %s\n' | LC_ALL=C sort )
grep -E '^(kernel|device_tree|initramfs|dtoverlay)' "$STAGE/config.txt" | sed 's/^/  config.txt: /'
sed 's/^/  cmdline.txt: /' "$STAGE/cmdline.txt"
[ "$CHECK" = 0 ] || { echo "pi5-netboot-serve: check only, not serving"; exit 0; }
ARGS=(--root "$STAGE" --bind "$BIND")
[ -z "$SERIAL" ] || ARGS+=(--allow-serial "$SERIAL")
[ -n "$SERIAL" ] || ARGS+=(--strip-serial)
[ -z "$CLIENT" ] || ARGS+=(--allow-client "$CLIENT")
echo "pi5-netboot-serve: serving on $BIND:69 (Ctrl-C stops). Each request is logged by file name."
if [ "$(id -u)" = 0 ]; then exec python3 -I "$HERE/tftp_serve.py" "${ARGS[@]}"; else exec sudo python3 -I "$HERE/tftp_serve.py" "${ARGS[@]}"; fi
