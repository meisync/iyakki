#!/usr/bin/env bash
# gate-preflight.sh [--hosts FILE] [--probe CMD] [--only a,b]   Is every build host quiet enough for the distributed gate? It only reports; it never kills or removes.
# Refuses (exit 1) when a host has a 1-minute load above GATE_MAX_LOAD (default 4), leftover test processes (an iyakki-jobs-* folder, an old `while :` loop, a pod
# of an earlier build), less than GATE_MIN_FREE_GB (default 30) free, or does not answer. A host that cannot tell its load (a paired builder) says so and is not refused for it.
# The probe is `dist/release/gate-probe.sh NAME CLASS`, or --probe CMD (run as CMD NAME CLASS): it prints `load1 N`, `free_gb N`, `leftover X`, `unreachable X`.
# Exit 0: all hosts are quiet; 1: at least one host is refused (the reasons are printed, one line each, and the gate must not start); 2: usage.
set -uo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
HOSTS="$HERE/gate-hosts.txt"; PROBE="$HERE/gate-probe.sh"; ONLY=""
while [ $# -gt 0 ]; do case "$1" in --hosts) HOSTS="$2"; shift ;; --probe) PROBE="$2"; shift ;; --only) ONLY="$2"; shift ;; *) echo "unknown option $1" >&2; exit 2 ;; esac; shift; done
MAXLOAD="${GATE_MAX_LOAD:-4}"; MINFREE="${GATE_MIN_FREE_GB:-30}"
[ -f "${IYAKKI_BUILDHOSTS_ENV:-$HOME/.config/iyakki/buildhosts.env}" ] && . "${IYAKKI_BUILDHOSTS_ENV:-$HOME/.config/iyakki/buildhosts.env}"
export GATE_REPO="$(cd "$HERE/../.." && pwd)"
# the host names: the lines of the hosts file, a name ending in * once per word of MAC_BUILD_HOSTS
names=()
while read -r name class _; do
  case "$name" in ""|\#*) continue ;; esac
  if [ "${name: -1}" = "*" ]; then n=0; for _h in ${MAC_BUILD_HOSTS:-}; do n=$((n+1)); names+=("${name%\*}$n:$class"); done
  else names+=("$name:$class"); fi
done < "$HOSTS"
refused=0; checked=0
for nc in "${names[@]}"; do
  name="${nc%%:*}"; class="${nc##*:}"
  [ -n "$ONLY" ] && ! grep -qx "$name" <<<"${ONLY//,/$'\n'}" && continue
  checked=$((checked+1))
  out="$($PROBE "$name" "$class" 2>&1)"; why=()
  load="$(sed -n 's/^load1 //p' <<<"$out" | head -1)"; free="$(sed -n 's/^free_gb //p' <<<"$out" | head -1)"
  grep -q '^unreachable' <<<"$out" && why+=("does not answer ($(sed -n 's/^unreachable //p' <<<"$out" | head -1))")
  [ -n "$load" ] && awk -v l="$load" -v m="$MAXLOAD" 'BEGIN {exit !(l+0 > m+0)}' && why+=("1-minute load $load is above $MAXLOAD")
  [ -n "$free" ] && [ "$free" -lt "$MINFREE" ] 2>/dev/null && why+=("only $free GB free (need $MINFREE)")
  if [ -z "$free" ] && ! grep -q '^unreachable' <<<"$out"; then why+=("the probe did not report free space"); fi
  nleft="$(sed -n 's/^leftover //p' <<<"$out" | grep -c .)"
  [ "$nleft" -gt 0 ] && why+=("$nleft leftover test process(es) or folder(s), for example: $(sed -n 's/^leftover //p' <<<"$out" | head -2 | cut -c1-110 | paste -sd'|' -)")
  if [ "${#why[@]}" -gt 0 ]; then refused=$((refused+1)); for w in "${why[@]}"; do echo "REFUSED $name: $w"; done
  else echo "ok $name (load ${load:-unknown}, ${free:-?} GB free)"; fi
done
[ "$checked" -gt 0 ] || { echo "gate-preflight: no host to check" >&2; exit 2; }
if [ "$refused" -gt 0 ]; then echo "gate-preflight: $refused host(s) refused: the distributed gate does not start (nothing was killed or removed; look at the host, then try again)"; exit 1; fi
echo "gate-preflight: all $checked hosts are quiet"
