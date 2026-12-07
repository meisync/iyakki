#!/usr/bin/env bash
# Release gate: every kernel module of a root file system must carry a signature (KI-3944). Secure Boot locks the kernel down and refuses unsigned
# modules, so an image whose modules are unsigned has no touchpad, Wi-Fi, sound or camera on a Secure Boot machine.
#   dist/release/modsig-check.sh [--cert CERT] PATH...     PATH: a folder (a root tree), rootfs .cpio.zst / .cpio, or a .sfs / .squashfs root
# Prints the signer (issuer and serial) of the signatures; --cert CERT (PEM or DER, the enrolled PUBLIC certificate) also fails when a module is
# signed by another certificate. Exit 0 all good, 1 unsigned or foreign signer, 2 bad use or nothing to check.
set -u
HERE="$(cd "$(dirname "$0")" && pwd)"
CERT=()
if [ "${1:-}" = --cert ]; then [ $# -ge 3 ] || { sed -n 2,6p "$0" >&2; exit 2; }; CERT=(--cert "$2"); shift 2; fi
[ $# -gt 0 ] || { sed -n 2,6p "$0" >&2; exit 2; }
TMP="$(mktemp -d "${TMPDIR:-/tmp}/modsig-XXXXXX")"; trap 'rm -rf "$TMP"' EXIT
rc=0; N=0
for p in "$@"; do
  N=$((N+1)); d="$TMP/$N"; mkdir -p "$d"
  if [ -d "$p" ]; then d="$p"
  elif [ -f "$p" ]; then
    case "$p" in
      *.cpio.zst) ( cd "$d" && zstd -dc -- "$p" | cpio -idm --quiet --no-absolute-filenames 'lib/modules' 'lib/modules/*' 2>/dev/null ) ;;
      *.cpio) ( cd "$d" && cpio -idm --quiet --no-absolute-filenames 'lib/modules' 'lib/modules/*' < "$p" 2>/dev/null ) ;;
      *.sfs|*.squashfs) unsquashfs -f -d "$d/root" "$p" lib/modules >/dev/null 2>&1 && d="$d/root" || { echo "modsig-check: FAIL cannot unpack $p"; rc=2; continue; } ;;
      *) echo "modsig-check: FAIL $p: not a folder, .cpio(.zst) or .sfs"; rc=2; continue ;;
    esac
  else echo "modsig-check: FAIL $p is not a file or folder"; rc=2; continue; fi
  echo "== $p"
  python3 -I "$HERE/modsig-check.py" ${CERT[@]+"${CERT[@]}"} "$d"; r=$?
  [ "$r" -le "$rc" ] || rc="$r"
done
exit "$rc"
