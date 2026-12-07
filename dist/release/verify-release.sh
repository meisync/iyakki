#!/bin/sh
# Verifies a folder of DOWNLOADED release assets. Downloads nothing, changes nothing.
#   sh verify-release.sh --pubkey FILE FOLDER     sums and signature (the normal check)
#   sh verify-release.sh --sums-only FOLDER       sums only, and says plainly that the signature was NOT checked
# FOLDER holds SHA256SUMS, SHA256SUMS.sig and the assets (the parts of a split file included). FILE holds the owner's 64-hex public
# key (lines starting with # are ignored). Where the public key is published is an open question of the release (see
# docs/development/RELEASE-ALPHA-14-RUNBOOK.md); until it is decided, get it from the person who gave you the release.
# Checks: every file in SHA256SUMS exists and matches (a missing part fails); the signature of SHA256SUMS; and, for a file that
# was split, the sum of its joined parts against SHA256SUMS-joined (read from the parts, nothing is written).
set -u
HERE="$(cd "$(dirname "$0")" && pwd)"
. "$HERE/release-lib.sh"
PUBF=""; SUMSONLY=0; DIR=""
while [ $# -gt 0 ]; do
  case "$1" in --pubkey) PUBF="${2:-}"; shift 2 ;; --sums-only) SUMSONLY=1; shift ;; -*) echo "verify-release: unknown option $1" >&2; exit 2 ;; *) DIR="$1"; shift ;; esac
done
die() { echo "verify-release: $*" >&2; exit 1; }
[ -n "$DIR" ] && [ -d "$DIR" ] || { sed -n '2,10p' "$0" >&2; exit 2; }
need_tools || exit 1
[ -s "$DIR/SHA256SUMS" ] || die "no SHA256SUMS in $DIR"
if [ "$SUMSONLY" = 1 ]; then
  echo "WARNING: the signature is NOT checked (--sums-only): the sums only prove the files match SHA256SUMS, not who wrote it."
else
  [ -n "$PUBF" ] && [ -s "$PUBF" ] || die "give --pubkey FILE (the owner's public key), or --sums-only to skip the signature on purpose"
  [ -s "$DIR/SHA256SUMS.sig" ] || die "no SHA256SUMS.sig in $DIR: an unsigned release is refused"
  verify_sig "$(first_hex "$PUBF")" "$DIR/SHA256SUMS" "$DIR/SHA256SUMS.sig" || die "the signature of SHA256SUMS does NOT match the public key: do not use these files"
  echo "signature ok (SHA256SUMS)"
fi
( cd "$DIR" && sha256sum -c SHA256SUMS ) || die "a file is missing or does not match SHA256SUMS: do not use these files"
if [ -s "$DIR/SHA256SUMS-joined" ]; then
  while read -r want name; do
    [ -n "$name" ] || continue
    ls "$DIR/$name".part-* >/dev/null 2>&1 || die "no parts for $name"
    got="$(cat "$DIR/$name".part-* | sha256sum | cut -d' ' -f1)"
    [ "$got" = "$want" ] || die "the joined parts of $name do not match SHA256SUMS-joined"
    echo "joined $name: ok"
  done < "$DIR/SHA256SUMS-joined"
fi
echo "verified: $DIR"
