#!/usr/bin/env bash
# F-SDK-2424: the first network boot of a Raspberry Pi 5 as ONE session: check and stage the files, answer DHCP (optional), serve TFTP, keep the debug
# UART log and the server logs in one folder, and print the stage table to compare the log against. LAB NETWORK ONLY (plan: Security).
# NOT RUN AGAINST A PI: the run waits for the board (docs/development/BOARD-RUNS-WHEN-CONNECTED.md, run N2). `--dry-run` only prints what would run.
#   dist/rpi/pi5-netboot-session.sh --build DIR --bind PC_IPV4 --log-dir DIR [--lease-ip IPV4] [--serial-dev /dev/ttyUSB0] [--ssh] [--serial HEX8] [--dry-run]
#     --build       the OUT dir of make-pi-image.sh (a FULL initrd is needed: a network boot has no card)
#     --bind        the PC's address on the Pi's network (never 0.0.0.0)
#     --log-dir     where session.txt, tftp.log, dhcp.log and uart.log go (created; an existing session folder is refused, nothing is overwritten)
#     --lease-ip    answer DHCP ourselves (dist/rpi/dhcp_serve.py: one lease, next-server = --bind) for a direct cable; omit it when a router gives the lease
#     --serial-dev  the serial adapter on the Pi's debug header (115200 8N1, 3.3 V); omit it and capture the UART with your own program into uart.log
#     --ssh         the cmdline with iyakki.ssh=1 (the TEST key baked into the root; test machines only)
#     --serial      serve only the Pi with this 8-hex-digit serial (from the first session's log); the first session serves any Pi
#     --dry-run     stage nothing, start nothing, print the plan
# Writes only into --log-dir and the stage folder of pi5-netboot-serve.sh. Starts the servers with sudo (UDP 67 and 69 need root); stops them on exit.
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"
BUILD=""; BIND=""; LOGD=""; LEASE=""; SDEV=""; SSH=""; SERIAL=""; DRY=0
while [ $# -gt 0 ]; do
  case "$1" in --build) BUILD="$2"; shift 2 ;; --bind) BIND="$2"; shift 2 ;; --log-dir) LOGD="$2"; shift 2 ;; --lease-ip) LEASE="$2"; shift 2 ;;
    --serial-dev) SDEV="$2"; shift 2 ;; --ssh) SSH="--ssh"; shift ;; --serial) SERIAL="$2"; shift 2 ;; --dry-run) DRY=1; shift ;;
    *) echo "pi5-netboot-session: unknown option $1" >&2; exit 2 ;; esac
done
die() { echo "pi5-netboot-session: $*" >&2; exit 1; }
[ -n "$BUILD" ] && [ -n "$BIND" ] && [ -n "$LOGD" ] || { sed -n '2,14p' "$0" >&2; exit 2; }
case "$BIND" in 0.0.0.0|"") die "--bind must be one interface address" ;; esac
printf '%s' "$BIND" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+$' || die "--bind must be an IPv4 address"
[ -z "$LEASE" ] || printf '%s' "$LEASE" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+$' || die "--lease-ip must be an IPv4 address"
[ -z "$SERIAL" ] || printf '%s' "$SERIAL" | grep -Eq '^[0-9a-fA-F]{8}$' || die "--serial must be 8 hex digits"
[ -z "$SDEV" ] || [ "$DRY" = 1 ] || [ -c "$SDEV" ] || die "$SDEV is not a character device (the serial adapter)"
[ ! -e "$LOGD/session.txt" ] || die "$LOGD already holds a session: choose a new folder (nothing is overwritten)"
command -v python3 >/dev/null 2>&1 || die "python3 is missing"

SERVE=("$HERE/pi5-netboot-serve.sh" --build "$BUILD" --bind "$BIND")
[ -z "$SSH" ] || SERVE+=("$SSH")
[ -z "$SERIAL" ] || SERVE+=(--serial "$SERIAL")
DHCP=()
[ -z "$LEASE" ] || DHCP=(sudo python3 "$HERE/dhcp_serve.py" --bind "$BIND" --lease-ip "$LEASE")

STAGES='stage | what the UART / server log must show | if not
EEPROM starts | the bootloader banner, the first boot mode of BOOT_ORDER | nothing on the UART: pins, adapter level, BOOT_UART
link and DHCP | NETWORK mode, DHCP progress; dhcp.log: DISCOVER -> OFFER, REQUEST -> ACK | no OFFER: no responder (use --lease-ip or the router)
TFTP start | tftp.log: RRQ lines with file names | no RRQ: TFTP_IP wrong or UDP 69 blocked
config.txt | RRQ config.txt, then kernel8.img, the dtb, initrd, cmdline.txt | a missing-file line names exactly what the stage lacks
large files | RRQ initrd ... bytes sent | repeated RRQs: lost UDP; raise TFTP_FILE_TIMEOUT
kernel | Booting Linux on ttyAMA10 | SError in bcm2712_pull_config_set: the C0 dtb was used
first stage | root taken from the full RAM disk (iyakki.root=ram) | "cannot find the root volume": F-SDK-2426 open on the board
running system | login prompt, then SSH at the Pi address (with --ssh) | read the address from the UART or the router lease list'

if [ "$DRY" = 1 ]; then
  echo "pi5-netboot-session (dry run): nothing is staged or started"
  echo "  1. check and stage : ${SERVE[*]} --check-only"
  [ ${#DHCP[@]} -eq 0 ] || echo "  2. dhcp            : ${DHCP[*]}  > $LOGD/dhcp.log"
  echo "  3. serve (tftp)    : ${SERVE[*]}  > $LOGD/tftp.log"
  [ -z "$SDEV" ] || echo "  4. uart            : stty -F $SDEV 115200 raw -echo; cat $SDEV > $LOGD/uart.log"
  echo "$STAGES"
  exit 0
fi

mkdir -p "$LOGD"
"${SERVE[@]}" --check-only || die "the stage check failed; nothing was started"
PIDS=()
cleanup() { for p in "${PIDS[@]:-}"; do [ -z "$p" ] || sudo kill "$p" 2>/dev/null || true; done; echo "pi5-netboot-session: stopped; logs are in $LOGD"; }
trap cleanup EXIT INT TERM
{ date -u +%FT%TZ; echo "build: $BUILD"; echo "bind: $BIND"; echo "lease: ${LEASE:-from the router}"; echo "$STAGES"; } > "$LOGD/session.txt"
if [ ${#DHCP[@]} -gt 0 ]; then "${DHCP[@]}" > "$LOGD/dhcp.log" 2>&1 & PIDS+=($!); fi
if [ -n "$SDEV" ]; then stty -F "$SDEV" 115200 raw -echo; cat "$SDEV" > "$LOGD/uart.log" & PIDS+=($!); fi
echo "pi5-netboot-session: serving; power-cycle the Pi now. Compare $LOGD/uart.log and tftp.log with the table in $LOGD/session.txt. Ctrl-C stops."
"${SERVE[@]}" 2>&1 | tee "$LOGD/tftp.log"
