#!/usr/bin/env bash
# The split proof: one run of the QEMU session checks that prove the UI split on the DEFAULT image (docs/development/QEMU-TESTS.md, "The split proof").
#
#   dist/qemu/run-split-proof.sh IMAGE_DIR ROOT_KEY [--client BIN] [--live-builds DIR] [--out DIR]
#
#   IMAGE_DIR   folder holding images/bzImage and images/rootfs.cpio.zst of the default image (this script builds nothing)
#   ROOT_KEY    the private key whose public half is the image's /etc/iyakki/authorized_keys (the checks' root door: $IYAKKI_QEMU_ROOT_KEY)
#   --client    a built `iyakki` (default $IYAKKI_CLIENT, else target/debug/iyakki)
#   --live-builds  the folder of $IYAKKI_LIVE_BUILDS for the hot-push checks; without it that group is recorded as SKIPPED with the reason (never left out silently)
#   --out       default ~/iyakki-work/split-proof/<YYYY-MM-DD> (-HHMM added when the folder exists)
#
# One QEMU at a time: the groups run one after the other, each boots one guest and deletes it, and the script refuses to start while another qemu-system runs.
# Writes OUT/results.json and OUT/summary.md (one page) and one folder per group (results.json, NAME.txt, serial.log). Exit 0 only when every check passed or
# SKIPped with its reason; 1 on any FAIL, any check a group did not report, or a guest that could not be booted; 2 when it could not start.
set -u
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
die() { echo "run-split-proof: $*" >&2; exit 2; }

[ $# -ge 2 ] || { sed -n '2,15p' "$0" >&2; exit 2; }
IMAGE=$1; KEY=$2; shift 2
CLIENT=${IYAKKI_CLIENT:-$root/target/debug/iyakki}; LIVE=${IYAKKI_LIVE_BUILDS:-}; OUT=""
while [ $# -gt 0 ]; do
  case "$1" in
    --client) CLIENT=${2:?}; shift 2;;
    --live-builds) LIVE=${2:?}; shift 2;;
    --out) OUT=${2:?}; shift 2;;
    *) die "unknown argument $1";;
  esac
done
[ -f "$IMAGE/images/bzImage" ] && [ -f "$IMAGE/images/rootfs.cpio.zst" ] || die "no images/bzImage and images/rootfs.cpio.zst in $IMAGE"
[ -r "$KEY" ] || die "the root key $KEY is not readable"
[ -x "$CLIENT" ] || die "no built client at $CLIENT (set --client or IYAKKI_CLIENT)"
for t in qemu-system-x86_64 python3 tesseract ssh; do command -v "$t" >/dev/null 2>&1 || die "needs $t"; done
python3 -c 'import PIL' 2>/dev/null || die "needs python3 with Pillow"
# one QEMU at a time, and never on a full disk or in /tmp (tmpfs, wiped on reboot)
if pgrep -x qemu-system-x86_64 >/dev/null 2>&1; then die "another qemu-system-x86_64 is running: one QEMU at a time"; fi
case "${TMPDIR:-/tmp}" in /tmp|/tmp/*) die "set TMPDIR to a folder on a disk with space (not /tmp)";; esac
[ -w "${TMPDIR}" ] || die "TMPDIR=$TMPDIR is not writable"
avail=$(df -Pk "$TMPDIR" | awk 'NR==2{print int($4/1048576)}')
[ "${avail:-0}" -ge 12 ] || die "less than 12 GB free under $TMPDIR (${avail:-0} GB): free space first"

[ -n "$OUT" ] || { OUT=$HOME/iyakki-work/split-proof/$(date +%Y-%m-%d); [ -e "$OUT" ] && OUT=$OUT-$(date +%H%M); }
mkdir -p "$OUT" || die "cannot make $OUT"
export IYAKKI_QEMU_BUILD=$IMAGE IYAKKI_CLIENT=$CLIENT IYAKKI_QEMU_ROOT_KEY=$KEY
[ -n "$LIVE" ] && export IYAKKI_LIVE_BUILDS=$LIVE

names_of() { python3 "$here/session-checks.py" --list | awk -v p="$1" '$2==p {print $1}' | paste -sd, -; }
# the groups in order: the default image's own checks, the Developer mode page, the split checks (S1 facets, S10 ports, boot, UI socket, web engine, future modes),
# the remote client (web port on), the hot push, and the web engine pages of the Browser tile
GROUPS_LIST="ui_default ui_devpage ui_split ui_web ui_live"
manifest=$OUT/groups.json
{
  echo "{\"date\": \"$(date '+%Y-%m-%d %H:%M:%S')\", \"image\": \"$IMAGE\", \"client\": \"$CLIENT\", \"groups\": ["
  sep=""
  for g in $GROUPS_LIST ram_engine; do
    if [ "$g" = ram_engine ]; then names=browser_engine_pages; else names=$(names_of "$g"); fi
    [ -n "$names" ] || die "the check list has no checks for the group $g"
    skip=""
    if [ "$g" = ui_live ] && [ -z "$LIVE" ]; then skip=", \"skipped\": \"no --live-builds folder given (IYAKKI_LIVE_BUILDS): the hot-push checks need the stock and changed core and UI programs\""; fi
    printf '%s{"name": "%s", "checks": [%s]%s}' "$sep" "$g" "$(echo "$names" | sed 's/[^,]*/"&"/g')" "$skip"
    sep=$',\n'
  done
  echo; echo "]}"
} > "$manifest.tmp" && mv "$manifest.tmp" "$manifest" || die "could not write the manifest"

start=$(date +%s)
rc_all=0
for g in $GROUPS_LIST ram_engine; do
  names=$(python3 - "$manifest" "$g" <<'PY'
import json, sys
m = json.load(open(sys.argv[1]))
g = [x for x in m["groups"] if x["name"] == sys.argv[2]][0]
print("skip" if g.get("skipped") else ",".join(g["checks"]))
PY
  )
  if [ "$names" = skip ]; then echo "== group $g: SKIPPED (see the manifest)"; continue; fi
  echo "== group $g: $(date +%H:%M:%S): $names"
  python3 "$here/session-checks.py" "$IMAGE" --only "$names" --out "$OUT/$g" 2>&1 | tee "$OUT/$g.log"
  code=${PIPESTATUS[0]}
  [ "$code" -eq 0 ] || { echo "== group $g: exit $code"; rc_all=1; }
  python3 - "$manifest" "$g" "$code" <<'PY'
import json, sys
p, g, c = sys.argv[1], sys.argv[2], int(sys.argv[3])
m = json.load(open(p))
for x in m["groups"]:
    if x["name"] == g:
        x["exit"] = c
json.dump(m, open(p, "w"), indent=1)
PY
  pgrep -x qemu-system-x86_64 >/dev/null 2>&1 && { echo "run-split-proof: a qemu-system is still running after group $g; stopping here" >&2; rc_all=1; break; }
done
echo "== all groups done in $(( ($(date +%s) - start) / 60 )) minutes"
python3 "$here/split_proof_summary.py" "$OUT"
sum_rc=$?
[ $sum_rc -eq 0 ] && [ $rc_all -eq 0 ] && echo "split proof: nothing failed ($OUT/summary.md)" && exit 0
[ $sum_rc -ne 0 ] || echo "run-split-proof: a group's runner exited non-zero (see the logs in $OUT)" >&2
exit 1
