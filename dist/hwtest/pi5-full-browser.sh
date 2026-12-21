#!/bin/sh
# The full browser on a Raspberry Pi 5 (F-BROW-108, F-BROW-111): what a paired computer can read after the engine was installed from
# the Store. READ-ONLY: it sends no key, no click and no text, installs nothing and changes nothing; the install itself is the
# person's click on the Pi (Store, Setup, Full web engine) or the assistant's `browser_package_install` with the card approved.
#
#   sh dist/hwtest/pi5-full-browser.sh --device NAME [--iyakki PATH] [--out DIR] [--touch]
#
# NAME is the paired device's name (`iyakki dev devices`). It prints one line per check, PASS, FAIL or NEEDS-HUMAN, keeps what the
# device answered under DIR (default: a new folder under ${TMPDIR:-/tmp}, never the repository), and ends with status 0 when no
# check failed, 1 when one did, 2 for usage or an unreachable device. A PASS here says the engine is installed and linked and the
# log names its graphics path; that a page looks right, video plays, sound is heard and a finger scrolls is for a person
# (the NEEDS-HUMAN lines say exactly what to look at). `dev shell` asks for approval on the Pi's screen once.
set -u
DEVICE=""; IYAKKI=iyakki; OUT=""; TOUCH=0
while [ $# -gt 0 ]; do
  case "$1" in
    --device) DEVICE=${2:-}; shift 2;;
    --iyakki) IYAKKI=${2:-}; shift 2;;
    --out) OUT=${2:-}; shift 2;;
    --touch) TOUCH=1; shift;;
    *) echo "unknown option $1" >&2; exit 2;;
  esac
done
[ -n "$DEVICE" ] || { echo "usage: pi5-full-browser.sh --device NAME [--iyakki PATH] [--out DIR] [--touch]" >&2; exit 2; }
[ -n "$OUT" ] || OUT=$(mktemp -d "${TMPDIR:-/tmp}/pi5-full-browser.XXXXXX") || exit 2
mkdir -p "$OUT" || exit 2
bad=0
say() { printf '%-11s %s\n' "$1" "$2"; [ "$1" != FAIL ] || bad=1; }
dev() { "$IYAKKI" dev --device "$DEVICE" "$@"; }

# 1. the device answers, and it is a Raspberry Pi 5 on aarch64
if ! dev info > "$OUT/info.txt" 2>&1; then echo "the device $DEVICE does not answer (see $OUT/info.txt)" >&2; exit 2; fi
if grep -qi 'raspberry pi 5\|rpi5' "$OUT/info.txt" && grep -qi 'aarch64' "$OUT/info.txt"; then say PASS "a Raspberry Pi 5, aarch64"; else say FAIL "not a Raspberry Pi 5 on aarch64 (see $OUT/info.txt)"; fi
dev state > "$OUT/state.txt" 2>&1 || say FAIL "dev state did not answer"

# 2. the engine's files, read in ONE shell command (one approval): the helper and the library are links into the data volume,
#    the record of the links exists, the web process is there. The shell is the restricted one (user nobody): it cannot open anything under
#    /var/lib/iyakki (the links' targets, KI-16423), so every fact is read from the LINKS (readlink, test -L, the record under /run) and never
#    from what they point at; what the engine's files say (machine type, graphics marker) is read from what runs (`dev ps`) and from the log.
Q='h=/usr/libexec/iyakki/webview-helper; echo "helper: $(readlink $h)"; echo "version: $(readlink $h | sed -n "s|.*/browser-engine/\([^/]*\)/tree/.*|\1|p")"; for f in /usr/lib/libWPEWebKit-*.so*; do [ -L "$f" ] && { echo "library: $f"; break; }; done; echo "record: $(wc -l < /run/iyakki/browser-engine.links 2>/dev/null)"; w=/usr/libexec/wpe-webkit-2.0/WPEWebProcess; [ -L "$w" ] && echo "webprocess: $w"; echo "vartmp: $(ls -ld /var/tmp 2>/dev/null | cut -c1-10)"'
if dev shell --system --reason "read-only check of the browser engine" -- sh -c "$Q" > "$OUT/files.txt" 2>&1; then
  get() { sed -n "s/^$1: //p" "$OUT/files.txt" | head -1; }
  case "$(get helper)" in */addons/browser-engine/*) say PASS "the helper is linked from the engine component ($(get version))";; "") say FAIL "no helper at /usr/libexec/iyakki/webview-helper: the engine is not installed or not linked in this start";; *) say PASS "the helper is the image's own (an image with the engine inside)";; esac
  [ -n "$(get library)" ] && say PASS "the engine library is there: $(get library)" || say FAIL "no /usr/lib/libWPEWebKit-*"
  [ -n "$(get webprocess)" ] && say PASS "the web process is at its built place" || say FAIL "no /usr/libexec/wpe-webkit-2.0/WPEWebProcess"
  n=$(get record); [ "${n:-0}" -gt 0 ] 2>/dev/null && say PASS "the record names $n links" || say NEEDS-HUMAN "no record of links (an image with the engine inside has none)"
  if dev ps > "$OUT/ps.txt" 2>&1 && grep -q 'webview-helper' "$OUT/ps.txt"; then say PASS "the helper runs on this aarch64 machine ($(grep -c WPEWebProcess "$OUT/ps.txt") web processes)"; else say NEEDS-HUMAN "no helper process now: open the Browser on a page the engine draws, run again (the machine type is then proved by the running program)"; fi
  case "$(get vartmp)" in d*) say PASS "/var/tmp is there for video buffers";; *) say FAIL "no /var/tmp (plain videos cannot buffer)";; esac
else
  say FAIL "dev shell was refused or failed (approve it on the Pi's screen; see $OUT/files.txt)"
fi

# 3. the log of this start: the links were made at start, and (after a tab used the engine) the graphics line
if dev logs --system > "$OUT/logs.txt" 2>&1; then
  grep -i 'browser engine' "$OUT/logs.txt" | tail -2 > "$OUT/engine-lines.txt"
  if grep -q 'files linked into the system' "$OUT/engine-lines.txt"; then say PASS "at this start: $(tail -1 "$OUT/engine-lines.txt" | cut -c1-120)"
  elif [ -s "$OUT/engine-lines.txt" ]; then say FAIL "at this start: $(tail -1 "$OUT/engine-lines.txt" | cut -c1-160)"
  else say NEEDS-HUMAN "no 'browser engine' line in the log of this start (installed after the start? restart and run again)"; fi
  g=$(grep 'graphics mode:' "$OUT/logs.txt" | tail -1 | cut -c1-160); [ -n "$g" ] || g=$(grep 'graphics:' "$OUT/logs.txt" | tail -1 | cut -c1-160)
  [ -n "$g" ] && say PASS "$g" || say NEEDS-HUMAN "no 'graphics mode:' line yet: open the Browser, load a large site with F, run again"
else
  say FAIL "dev logs --system did not answer"
fi

# 4. what only a person can say
dev screenshot -o "$OUT/screen.png" > /dev/null 2>&1 && say NEEDS-HUMAN "look at $OUT/screen.png: is the page drawn right?" || say NEEDS-HUMAN "no screenshot; look at the Pi's screen"
say NEEDS-HUMAN "a video plays and its sound comes from the HDMI screen (F-BROW-109)"
say NEEDS-HUMAN "sign in to a site, restart, the sign-in is still there"
if [ "$TOUCH" = 1 ]; then
  if grep -qi 'no touch device' "$OUT/info.txt"; then say FAIL "the Pi reports no touch device: F-BROW-111 cannot be run"
  else say NEEDS-HUMAN "a touch device is listed: tap a link and scroll a page with a finger in the Browser (F-BROW-111)"; fi
fi
echo "kept: $OUT"
exit "$bad"
