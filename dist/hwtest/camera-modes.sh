#!/usr/bin/env bash
# dist/hwtest/camera-modes.sh [--device NAME] [--measure] [--seconds N] [--size WxH]
# What every video node of a paired IYAKKI computer offers (sizes, formats, frame rates), the stereo pairs it found, and with --measure the
# rate that really arrives in each mode (F-CAM-23, F-CAM-24). It runs `iyakki camera-modes` on the board through the developer client
# (`iyakki dev shell`, one command, one approval on the board); the command asks the core's own camera provider, the one the camera facet
# and the chat tools use, so nothing here opens a device itself. Pictures are counted and thrown away.
#
# Run it with the camera plugged in and NOTHING else using it (close the CAMERA app: a camera that is busy is reported as in use).
# Read the output like this: `mode ... fps 60/30` is what the camera says it can do; `asked X, camera granted Y` is VIDIOC_S_PARM
# (Y lower than X means the camera or the USB link would not do X); `measured Z a second` is what arrived. Z well under Y on a big
# MJPEG size is the USB bus or the board's CPU, and is the finding to write down.
# Exit: 0 printed a report, 2 bad option, 3 the client or the command failed.
set -uo pipefail
CLIENT="${IYAKKI_CLIENT:-iyakki}"
DEV=(); ARGS=()
while [ $# -gt 0 ]; do
  case "$1" in
    --device) [ $# -ge 2 ] || { echo "camera-modes: --device needs a name" >&2; exit 2; }; DEV=(--device "$2"); shift 2 ;;
    --measure) ARGS+=("--measure"); shift ;;
    --seconds) [ $# -ge 2 ] || { echo "camera-modes: --seconds needs a number" >&2; exit 2; }; ARGS+=("--seconds" "$2"); shift 2 ;;
    --size) [ $# -ge 2 ] || { echo "camera-modes: --size needs WxH" >&2; exit 2; }; ARGS+=("--size" "$2"); shift 2 ;;
    -h|--help) sed -n '2,16p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "camera-modes: unknown option $1 (try --help)" >&2; exit 2 ;;
  esac
done
command -v "$CLIENT" >/dev/null 2>&1 || { echo "camera-modes: the client '$CLIENT' was not found (set IYAKKI_CLIENT)" >&2; exit 3; }
# look first: the paired computer and what hardware it is (read only)
"$CLIENT" dev "${DEV[@]}" info || { echo "camera-modes: 'dev info' failed: is the computer paired and developer mode on?" >&2; exit 3; }
echo "--- iyakki camera-modes ${ARGS[*]:-}"
"$CLIENT" dev "${DEV[@]}" shell "iyakki camera-modes ${ARGS[*]:-}"
rc=$?
[ $rc -eq 0 ] || { echo "camera-modes: the command on the board failed (exit $rc)" >&2; exit 3; }
