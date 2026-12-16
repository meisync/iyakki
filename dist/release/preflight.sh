#!/usr/bin/env bash
# preflight.sh [--wt DIR] [--tmp DIR] [--fresh]    Can a release gate start on THIS machine? It only reports; it never removes or stops anything.
# release-green.sh runs it before the first build (docs/development/GATE-STABILITY.md). Run it by hand before you launch a gate.
# It refuses (exit 1, one `REFUSED what: why` line each, with the command that helps) when:
#   space    the volume of the build folder (WT/target), of the temp folder or of HOME holds less than the gate needs. The numbers come from real
#            gates: a gate worktree grows to 90-200 GB and its temp folder to about 45 GB, so the defaults are 150 GB for a build that starts empty
#            (IYAKKI_GATE_MIN_BUILD_GB), 50 GB when WT/target is already built (IYAKKI_GATE_MIN_BUILD_WARM_GB; --fresh takes the first number),
#            60 GB for temp (IYAKKI_GATE_MIN_TMP_GB), 10 GB for the short socket folder (IYAKKI_GATE_MIN_SHORT_GB) and 20 GB for HOME
#            (IYAKKI_GATE_MIN_HOME_GB). Needs that land on ONE volume are added up (2026-12-15: the build and the temp folder shared a disk and filled it).
#   tmpdir   the temp folder's path is longer than 48 characters (IYAKKI_GATE_MAX_TMPDIR_LEN) and IYAKKI_SHORT_TMP names no short folder (at most 20
#            characters): Unix socket paths below it pass the 108-byte limit (SUN_LEN) and about 30 tests fail. A set but too long IYAKKI_SHORT_TMP
#            is refused as well (the tests would fall back to /tmp, which is RAM).
#   stale    finished gate worktrees (GREEN_ROOT/green-wt-* other than WT) and what is left in the temp folder hold more than 5 GB together
#            (IYAKKI_GATE_STALE_MAX_GB). Each is listed with its size and the command that removes it; smaller leftovers are only noted.
#   gate     another gate unit (`systemctl --user`, iyakki-gate*) is active. The unit this script runs in is not counted.
# The temp folder is found the way dist/release/env.sh finds it: --tmp, else IYAKKI_TMPDIR, else WT/target/tmp (a path over 48 characters falls back
# to ~/.cache/iyakki-tmp there). GREEN_ROOT is IYAKKI_GREEN_WT_ROOT, default ~/iyakki-work.
# Exit 0: the gate may start. 1: refused. 2: usage. IYAKKI_PREFLIGHT_SKIP=1 is honoured by release-green.sh (it says so in RESULT.txt), not here.
set -uo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
WT="$(cd "$HERE/../.." && pwd)"; TMP=""; FRESH=0
while [ $# -gt 0 ]; do case "$1" in
  --wt) WT="${2:?--wt DIR}"; shift ;; --tmp) TMP="${2:?--tmp DIR}"; shift ;; --fresh) FRESH=1 ;;
  -h|--help) sed -n 2,20p "$0"; exit 0 ;; *) echo "preflight: unknown option $1" >&2; exit 2 ;; esac; shift; done
[ -d "$WT" ] || { echo "preflight: no folder $WT" >&2; exit 2; }
MIN_BUILD="${IYAKKI_GATE_MIN_BUILD_GB:-150}"; MIN_WARM="${IYAKKI_GATE_MIN_BUILD_WARM_GB:-50}"; MIN_TMP="${IYAKKI_GATE_MIN_TMP_GB:-60}"
MIN_SHORT="${IYAKKI_GATE_MIN_SHORT_GB:-10}"; MIN_HOME="${IYAKKI_GATE_MIN_HOME_GB:-20}"
MAXLEN="${IYAKKI_GATE_MAX_TMPDIR_LEN:-48}"; STALE_MAX="${IYAKKI_GATE_STALE_MAX_GB:-5}"
GREEN_ROOT="${IYAKKI_GREEN_WT_ROOT:-$HOME/iyakki-work}"
refused=0
refuse() { refused=$((refused + 1)); echo "REFUSED $1"; }

# --- the temp folder, as env.sh will set it ---
if [ -z "$TMP" ]; then
  TMP="${IYAKKI_TMPDIR:-$WT/target/tmp}"
  if [ -z "${IYAKKI_TMPDIR:-}" ] && [ "${#TMP}" -gt 48 ]; then TMP="$HOME/.cache/iyakki-tmp"; fi
fi
SHORT="${IYAKKI_SHORT_TMP:-}"
if [ -n "$SHORT" ] && [ "${#SHORT}" -gt 20 ]; then
  refuse "tmpdir: IYAKKI_SHORT_TMP=$SHORT is ${#SHORT} characters, the tests take a short folder only up to 20 and would fall back to /tmp (RAM). Name a shorter folder on a disk."
fi
if [ "${#TMP}" -gt "$MAXLEN" ]; then
  if [ -n "$SHORT" ] && [ "${#SHORT}" -le 20 ]; then
    echo "note tmpdir: $TMP is ${#TMP} characters (over $MAXLEN); IYAKKI_SHORT_TMP=$SHORT is the short override for socket folders"
  else
    refuse "tmpdir: the temp folder $TMP is ${#TMP} characters, over $MAXLEN: Unix socket paths below it pass the 108-byte limit (SUN_LEN) and about 30 tests fail. Set IYAKKI_TMPDIR to a short folder on a disk (for example ~/.cache/iyakki-tmp-gate), or IYAKKI_SHORT_TMP to a folder of at most 20 characters."
  fi
else
  echo "ok tmpdir: $TMP (${#TMP} characters, limit $MAXLEN)"
fi

# --- free space: the needs of every role are added up per volume ---
# existing PATH: the nearest folder that exists (a temp folder may not be made yet)
existing() { local p="$1"; while [ ! -e "$p" ] && [ "$p" != / ] && [ -n "$p" ]; do p="$(dirname "$p")"; done; echo "$p"; }
# vol PATH: "device free_gb" of the volume that holds PATH ("" when df cannot tell)
vol() { df -Pk "$(existing "$1")" 2>/dev/null | awk 'NR==2 {print $1, int($4/1048576)}'; }
BUILD_DIR="$WT/target"; [ -L "$BUILD_DIR" ] && BUILD_DIR="$(readlink -f "$BUILD_DIR")"
[ -n "${CARGO_TARGET_DIR:-}" ] && BUILD_DIR="$CARGO_TARGET_DIR"
NEED_BUILD="$MIN_BUILD"; BUILD_KIND="starts empty"
if [ "$FRESH" = 0 ] && [ -d "$BUILD_DIR/debug/deps" ] && [ -n "$(ls -A "$BUILD_DIR/debug/deps" 2>/dev/null | head -1)" ]; then NEED_BUILD="$MIN_WARM"; BUILD_KIND="already built"; fi
declare -A NEED FREE WHY
add_need() { # role path need_gb
  local v dev free
  v="$(vol "$2")"
  if [ -z "$v" ]; then refuse "space: df gave no answer for $2 ($1): the free space is not known"; return; fi
  dev="${v%% *}"; free="${v##* }"
  NEED[$dev]=$(( ${NEED[$dev]:-0} + $3 )); FREE[$dev]="$free"; WHY[$dev]="${WHY[$dev]:+${WHY[$dev]} + }$1 $3 GB ($2)"
}
add_need "build, $BUILD_KIND" "$BUILD_DIR" "$NEED_BUILD"
add_need "temp" "$TMP" "$MIN_TMP"
add_need "short socket folders" "${SHORT:-/tmp}" "$MIN_SHORT"
add_need "home" "$HOME" "$MIN_HOME"
for dev in "${!NEED[@]}"; do
  if [ "${FREE[$dev]}" -lt "${NEED[$dev]}" ]; then
    refuse "space: $dev has ${FREE[$dev]} GB free, the gate needs ${NEED[$dev]} GB there: ${WHY[$dev]}. Free space first (old target/ folders, finished gate worktrees, the temp folder), or point IYAKKI_TMPDIR at another disk."
  else
    echo "ok space: $dev has ${FREE[$dev]} GB free, needed ${NEED[$dev]} GB: ${WHY[$dev]}"
  fi
done

# --- another gate unit ---
OWN_UNIT="$(sed -n 's|.*/\(iyakki-gate[^/]*\.service\)$|\1|p' /proc/self/cgroup 2>/dev/null | head -1)"
OTHER_GATE=0
if command -v systemctl >/dev/null 2>&1; then
  while read -r unit _; do
    [ -n "$unit" ] || continue
    [ "$unit" = "$OWN_UNIT" ] && continue
    OTHER_GATE=1
    refuse "gate: the unit $unit is active: one gate at a time on this machine (wait for it, or look at it with: systemctl --user status $unit)"
  done < <(systemctl --user list-units --type=service --state=active,activating --no-legend --plain 'iyakki-gate*' 2>/dev/null)
fi
[ "$OTHER_GATE" = 0 ] && echo "ok gate: no other gate unit is active"

# --- stale worktrees and temp (reported, never removed here) ---
# while another gate runs its worktree and its temp are in use, not stale: the gate line above already refused
if [ "$OTHER_GATE" = 0 ]; then
  size_gb() { du -sk "$1" 2>/dev/null | awk '{printf "%.1f", $1/1048576}'; }
  stale_total=0; stale_lines=()
  for d in "$GREEN_ROOT"/green-wt-*; do
    [ -d "$d" ] || continue
    [ "$(readlink -f "$d")" = "$(readlink -f "$WT")" ] && continue
    g="$(size_gb "$d")"; stale_total="$(awk -v a="$stale_total" -v b="${g:-0}" 'BEGIN {print a + b}')"
    stale_lines+=("  ${g:-?} GB  $d   (a finished gate worktree; remove: git worktree remove --force $d)")
  done
  if [ -d "$TMP" ] && [ -n "$(ls -A "$TMP" 2>/dev/null | head -1)" ]; then
    g="$(size_gb "$TMP")"; n="$(find "$TMP" -mindepth 1 -maxdepth 1 2>/dev/null | wc -l)"
    stale_total="$(awk -v a="$stale_total" -v b="${g:-0}" 'BEGIN {print a + b}')"
    stale_lines+=("  ${g:-?} GB  $TMP   ($n entries left by earlier runs in the temp folder; remove: find $TMP -mindepth 1 -maxdepth 1 -exec rm -rf {} +)")
  fi
  if [ "${#stale_lines[@]}" -gt 0 ]; then
    if awk -v t="$stale_total" -v m="$STALE_MAX" 'BEGIN {exit !(t + 0 > m + 0)}'; then
      refuse "stale: $stale_total GB of finished gate worktrees and temp are left (limit $STALE_MAX GB). Nothing was removed; look at each, then remove what is yours:"
    else
      echo "note stale: $stale_total GB left by earlier gates (under the limit of $STALE_MAX GB); nothing was removed:"
    fi
    printf '%s\n' "${stale_lines[@]}"
  else
    echo "ok stale: no finished gate worktree and an empty temp folder"
  fi
fi

if [ "$refused" -gt 0 ]; then echo "preflight: $refused reason(s): the gate does not start (nothing was removed or stopped)"; exit 1; fi
echo "preflight: the gate may start"
