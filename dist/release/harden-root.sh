#!/bin/sh
# Account hardening of an image's root tree (security review 2026-12-04: S-1, S-2, S-3).
#   dist/release/harden-root.sh apply  ROOT         clear every setuid and setgid bit; lock a root account that has an EMPTY password (shadow field `*`)
#   dist/release/harden-root.sh verify [--release] ROOT   fail when ROOT still holds a setuid or setgid file or an account with an empty password;
#                                                  with --release also when /etc/iyakki/authorized_keys holds a key (a published image must carry no
#                                                  key that lets its builder in over the diagnostics boot entry)
# Why: Buildroot installs busybox as 4755 and gives root an empty password, so `su` (a link to busybox) made ANY local user root without a
# password, which also made the developer shell's approval card for "as root" pointless. IYAKKI's own core drops privileges with setuid()
# itself and never needs a setuid program, so nothing here costs a feature. `ping` for an unprivileged shell user is gone (the core has its own).
# Exit 0 good, 1 a problem (each one named), 2 bad use.
set -u
mode="${1:-}"; rel=0
case "$mode" in apply|verify) shift ;; *) sed -n 2,5p "$0" >&2; exit 2 ;; esac
if [ "$mode" = verify ] && [ "${1:-}" = --release ]; then rel=1; shift; fi
ROOT="${1:-}"
[ -n "$ROOT" ] && [ -d "$ROOT" ] || { echo "harden-root: $ROOT is not a folder" >&2; exit 2; }
SHADOW="$ROOT/etc/shadow"

case "$mode" in
apply)
  # setuid and setgid regular files (not a link: chmod on a link would follow it out of the tree)
  find "$ROOT" -xdev -type f \( -perm -4000 -o -perm -2000 \) | while read -r f; do
    chmod u-s,g-s "$f" && echo "harden-root: cleared setuid/setgid on ${f#"$ROOT"/}"
  done
  if [ -f "$SHADOW" ] && awk -F: '$1=="root" && $2=="" {f=1} END {exit !f}' "$SHADOW"; then
    tmp="$SHADOW.new"
    # written into the same file (cat >), never replaced by a new one: the mode and owner of shadow stay what they were
    awk -F: 'BEGIN{OFS=":"} $1=="root" && $2=="" {$2="*"} {print}' "$SHADOW" > "$tmp" && cat "$tmp" > "$SHADOW"; rm -f "$tmp"
    echo "harden-root: root had an empty password: locked"
  fi
  exit 0 ;;
verify)
  rc=0
  for f in $(find "$ROOT" -xdev -type f \( -perm -4000 -o -perm -2000 \) 2>/dev/null); do
    echo "harden-root: FAIL setuid or setgid file ${f#"$ROOT"/}"; rc=1
  done
  if [ -f "$SHADOW" ]; then
    for u in $(awk -F: '$2=="" {print $1}' "$SHADOW"); do echo "harden-root: FAIL account $u has an empty password"; rc=1; done
  fi
  if [ "$rel" = 1 ] && [ -s "$ROOT/etc/iyakki/authorized_keys" ]; then
    echo "harden-root: FAIL etc/iyakki/authorized_keys holds a key: a release image must not carry one (build without IYAKKI_AUTH_KEYS, or set IYAKKI_RELEASE_ALLOW_SSH_KEYS=1 for a developer image)"; rc=1
  fi
  exit "$rc" ;;
esac
