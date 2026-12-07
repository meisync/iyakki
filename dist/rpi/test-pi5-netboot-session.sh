#!/usr/bin/env bash
# F-SDK-2424: checks of pi5-netboot-session.sh that need no Pi, no root and no network (dry run and refusals only).
#   dist/rpi/test-pi5-netboot-session.sh      exit 0 = ok
set -u
HERE="$(cd "$(dirname "$0")" && pwd)"
S="$HERE/pi5-netboot-session.sh"
T="$(mktemp -d)"; trap 'rm -rf "${T:?}"' EXIT
fail() { echo "FAIL $*" >&2; exit 1; }
bash -n "$S" || fail "syntax"
# no arguments: usage, exit 2
"$S" >/dev/null 2>&1; [ $? = 2 ] || fail "no arguments must exit 2"
# refusals
"$S" --build /x --bind 0.0.0.0 --log-dir "$T/l" >/dev/null 2>&1 && fail "0.0.0.0 accepted"
"$S" --build /x --bind not-an-ip --log-dir "$T/l" >/dev/null 2>&1 && fail "a non-address was accepted"
"$S" --build /x --bind 10.0.0.2 --log-dir "$T/l" --serial xyz >/dev/null 2>&1 && fail "a bad serial was accepted"
"$S" --build /x --bind 10.0.0.2 --log-dir "$T/l" --lease-ip 10.0.0 >/dev/null 2>&1 && fail "a bad lease was accepted"
"$S" --build /x --bind 10.0.0.2 --log-dir "$T/l" --nonsense >/dev/null 2>&1 && fail "an unknown option was accepted"
mkdir -p "$T/used"; : > "$T/used/session.txt"
"$S" --build /x --bind 10.0.0.2 --log-dir "$T/used" --dry-run >/dev/null 2>&1 && fail "an existing session folder was reused"
# the dry run names every step and the stage table, and starts nothing (no log folder appears)
out="$("$S" --build /b --bind 10.0.0.2 --log-dir "$T/new" --lease-ip 10.0.0.9 --serial-dev /dev/ttyUSB0 --ssh --serial 1a2b3c4d --dry-run 2>&1)" || fail "dry run failed: $out"
for want in "--check-only" "dhcp_serve.py --bind 10.0.0.2 --lease-ip 10.0.0.9" "tftp.log" "uart.log" "--ssh" "--serial 1a2b3c4d" "EEPROM starts" "first stage" "running system"; do
  grep -q -- "$want" <<<"$out" || fail "the dry run lacks: $want"
done
[ ! -e "$T/new" ] || fail "a dry run created the log folder"
# without --lease-ip there is no dhcp step
out="$("$S" --build /b --bind 10.0.0.2 --log-dir "$T/new" --dry-run 2>&1)"
grep -q "dhcp_serve" <<<"$out" && fail "a dhcp step without --lease-ip"
echo "ok   pi5-netboot-session: refusals, dry run, no side effects"
