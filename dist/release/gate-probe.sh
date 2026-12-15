#!/usr/bin/env bash
# gate-probe.sh NAME CLASS   what one gate host looks like right now, read only. Prints lines the preflight reads:
#   load1 <number>        the 1-minute load average (absent when the host cannot tell: the paired Linux builders run their build in a pod)
#   free_gb <number>      free space of the build disk
#   leftover <text>       an iyakki-jobs-* folder, or a `while :` loop, or a pod of an earlier build still there
#   unreachable <why>     the host did not answer
# It never kills or removes anything.
set -u
NAME="${1:?usage: gate-probe.sh NAME CLASS}"; CLASS="${2:?}"
[ -f "${IYAKKI_BUILDHOSTS_ENV:-$HOME/.config/iyakki/buildhosts.env}" ] && . "${IYAKKI_BUILDHOSTS_ENV:-$HOME/.config/iyakki/buildhosts.env}"
SSH=(ssh -o BatchMode=yes -o ConnectTimeout=6)
# the same remote script for Linux and macOS: load, free space of $HOME's disk (or the build disk), leftovers
remote='
case "$(uname -s)" in
  Darwin) l=$(sysctl -n vm.loadavg | awk "{print \$2}") ;;
  *) l=$(cut -d" " -f1 /proc/loadavg) ;;
esac
echo "load1 $l"
d="${GATE_DISK:-$HOME}"; [ -d "$d" ] || d="$HOME"
echo "free_gb $(df -Pk "$d" | awk "NR==2 {printf \"%d\", \$4/1048576}")"
for f in /tmp/iyakki-jobs-* ${TMPDIR:-/tmp}/iyakki-jobs-* "$d"/target/*/tmp/iyakki-jobs-* "$HOME"/iyakki-work/iyakki-jobs-*; do [ -e "$f" ] && echo "leftover $f"; done
pgrep -fl "while :" 2>/dev/null | grep -v pgrep | sed "s/^/leftover loop: /"
true'
case "$NAME" in
  amd)
    H="${LINUX_BUILD_HOST:?LINUX_BUILD_HOST is not set}"
    "${SSH[@]}" "$H" "GATE_DISK=${LINUX_BUILD_DISK:-} bash -s" <<<"$remote" 2>&1 | sed 's/^$//' || echo "unreachable ssh" ;;
  mac[0-9]*)
    i="${NAME#mac}"; H="$(echo "${MAC_BUILD_HOSTS:-}" | awk -v i="$i" '{print $i}')"
    [ -n "$H" ] || { echo "unreachable no $NAME in MAC_BUILD_HOSTS"; exit 0; }
    "${SSH[@]}" "$H" "bash -s" <<<"$remote" 2>&1 || echo "unreachable ssh" ;;
  *)   # a paired Linux builder (dist/buildhost/devbuild.py): free space from `iyakki dev info`, pods of earlier builds from `dev kube`
    python3 - "$NAME" <<'P' 2>&1 || echo "unreachable devbuild"
import os, sys
sys.path.insert(0, os.path.join(os.environ.get("GATE_REPO", "."), "dist/buildhost"))
import devbuild
h = sys.argv[1]
f = devbuild.free_gb(h)
if f is None:
    print("unreachable dev info gave no free space")
else:
    print(f"free_gb {int(f)}")
    p = devbuild.pods(h)
    if p:
        print("leftover pods: " + str(p).replace("\n", " ")[:120])
P
    ;;
esac
