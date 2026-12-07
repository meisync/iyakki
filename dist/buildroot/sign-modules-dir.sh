#!/bin/sh
# Sign every kernel module under DIR/lib/modules that carries no signature yet (KI-3944), with the kernel's scripts/sign-file (sha256):
#   IYAKKI_SB_KEY=KEY IYAKKI_SB_CERT=CERT [IYAKKI_SIGN_FILE=PATH] sign-modules-dir.sh DIR
# A module that is signed already is left as it is. Run it LAST, after anything that rewrites module files (the path scrub drops a signature when it
# changes a module). The key is only read by sign-file; nothing here prints it. Without the key and certificate it refuses (exit 1).
set -eu
D="${1:-}"; [ -d "$D/lib/modules" ] || { echo "sign-modules-dir: $D has no lib/modules" >&2; exit 2; }
[ -n "${IYAKKI_SB_KEY:-}" ] && [ -n "${IYAKKI_SB_CERT:-}" ] && [ -r "$IYAKKI_SB_KEY" ] && [ -r "$IYAKKI_SB_CERT" ] || { echo "sign-modules-dir: IYAKKI_SB_KEY and IYAKKI_SB_CERT must name readable files" >&2; exit 1; }
HERE="$(cd "$(dirname "$0")" && pwd)"; ROOT="$(cd "$HERE/../.." && pwd)"
SF="${IYAKKI_SIGN_FILE:-}"
if [ -z "$SF" ]; then
  for c in "$ROOT"/target/buildroot-*/build/linux-[0-9]*/scripts/sign-file "$(dirname "$(git -C "$ROOT" rev-parse --git-common-dir 2>/dev/null || echo /x/y)")"/target/buildroot-*/build/linux-[0-9]*/scripts/sign-file; do
    [ -x "$c" ] && { SF="$c"; break; }
  done
fi
[ -n "$SF" ] && [ -x "$SF" ] || { echo "sign-modules-dir: no scripts/sign-file (set IYAKKI_SIGN_FILE)" >&2; exit 1; }
n=0; already=0
find "$D/lib/modules" -name '*.ko' | LC_ALL=C sort > "${TMPDIR:-/tmp}/sign-modules.$$"
trap 'rm -f "${TMPDIR:-/tmp}/sign-modules.$$"' EXIT
while IFS= read -r ko; do
  if tail -c 28 "$ko" | grep -q '~Module signature appended~'; then already=$((already + 1)); continue; fi
  chmod u+w "$ko"
  # keep the file's time: the packed root stays reproducible (the same input signed twice gives the same bytes)
  # (sign-file writes a new file and renames it: the folder's time moves too)
  ref="${TMPDIR:-/tmp}/sign-modules.ref.$$"; dref="${TMPDIR:-/tmp}/sign-modules.dref.$$"; touch -r "$ko" "$ref"; touch -r "$(dirname "$ko")" "$dref"
  "$SF" sha256 "$IYAKKI_SB_KEY" "$IYAKKI_SB_CERT" "$ko" || { rm -f "$ref" "$dref"; echo "sign-modules-dir: could not sign $ko" >&2; exit 1; }
  touch -r "$ref" "$ko"; touch -r "$dref" "$(dirname "$ko")"; rm -f "$ref" "$dref"
  n=$((n + 1))
done < "${TMPDIR:-/tmp}/sign-modules.$$"
echo "sign-modules-dir: $n kernel module(s) signed, $already already signed"
