#!/usr/bin/env bash
# The tile walk on one image, both ways, then the comparison (F-SDK-724).
#
#   dist/qemu/tilewalk-run.sh IMAGE_DIR [OUT_DIR]
#
# IMAGE_DIR holds images/bzImage and images/rootfs.cpio.zst. Needs what session-checks.py needs ($IYAKKI_CLIENT, qemu, python3 with Pillow, tesseract). Two guests, one after the other:
#   1. as it boots (the UI program): `live_tile_walk_record` writes OUT_DIR/program/tilewalk-program.json
#   2. with `iyakki.ui=thread` on the command line (the old way, through $IYAKKI_QEMU_APPEND): writes OUT_DIR/thread/tilewalk-thread.json
# then `tilewalk.py compare` fails on a tile that opens, draws, leaves or names its app differently. Set IYAKKI_QEMU_CAMERA=1 for the CAMERA tile (see virtualcam.py).
# Exit 0 only when both walks passed and the comparison has no failing difference; the exit status of the first step that failed otherwise.
# Written 2026-12-02 (lane R6), NOT RUN by its author (the lead runs it). A known limit: since F-SDK-721 the image's core is built WITHOUT the shell thread, so the old way may have no
# screen on a lean image: then step 2 fails with its reason in OUT_DIR/thread, and the comparison is not made (it is never skipped silently: the script says so and exits 3).
set -u
here=$(cd "$(dirname "$0")" && pwd)
[ $# -ge 1 ] || { sed -n '2,9p' "$0" >&2; exit 2; }
image=$1; out=${2:-$HOME/iyakki-work/tilewalk/$(date +%Y%m%d-%H%M)}
mkdir -p "$out/program" "$out/thread" || exit 2
if pgrep -x qemu-system-x86_64 >/dev/null 2>&1; then echo "tilewalk-run: another qemu-system-x86_64 is running: one QEMU at a time" >&2; exit 2; fi
echo "=== 1. the program way"
python3 "$here/session-checks.py" "$image" --only live_tile_walk_record --out "$out/program"; rc1=$?
[ $rc1 -eq 0 ] || echo "tilewalk-run: the program way did not pass (exit $rc1)" >&2
echo "=== 2. the old way (iyakki.ui=thread)"
IYAKKI_QEMU_APPEND="iyakki.ui=thread" python3 "$here/session-checks.py" "$image" --only live_tile_walk_record --out "$out/thread"; rc2=$?
[ $rc2 -eq 0 ] || echo "tilewalk-run: the old way did not pass (exit $rc2)" >&2
a="$out/program/tilewalk-program.json"; b="$out/thread/tilewalk-thread.json"
if [ ! -f "$a" ] || [ ! -f "$b" ]; then
  echo "tilewalk-run: a record is missing (program: $([ -f "$a" ] && echo yes || echo no), thread: $([ -f "$b" ] && echo yes || echo no)); the comparison was NOT made" >&2
  exit 3
fi
echo "=== 3. the comparison"
python3 "$here/tilewalk.py" compare "$a" "$b"; rc3=$?
[ $rc1 -ne 0 ] && exit $rc1
[ $rc2 -ne 0 ] && exit $rc2
exit $rc3
