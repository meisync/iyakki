#!/bin/sh
# Assembles the SEPARATE GitHub release asset folder of the static OpenVPN (owner decision 2026-12-05, docs/development/OPENVPN-STATIC-TEST-BUILD.md):
# the binary is NOT in IYAKKI's image and NOT in install.sh; the person's click in the command-line tools list fetches it from the release
# `tools-openvpn-VERSION` of the project repository. This script builds NOTHING, uploads NOTHING and talks to no GitHub: it checks the finished
# build output, collects the source archives (a missing one is fetched only from its vendor's own site into --sources, never committed), writes
# NOTICE.txt (the GPL source offer), SOURCES.txt, SHA256SUMS signed with the downloads-manifest key, and the release notes.
#
#   sh dist/release/openvpn-asset.sh --build DIR --out DIR [--sources DIR]
#
#   --build    the build output folder (default ~/iyakki-work/openvpn-static): `openvpn` (the stripped static binary), build.sh, SOURCES.txt,
#              COPYING.openvpn, COPYRIGHT.GPL, LICENSE.openssl.txt, COPYING.libcap-ng.LGPL-2.1, openvpn-VERSION.tar.gz.asc
#   --sources  where the three source archives are (default: --build); a missing one is downloaded there from the vendor and checked
#   --out      a folder that does not hold the result yet; the result is OUT/tools-openvpn-VERSION/
# Environment: IYAKKI_RELEASE_KEY = path of the signing key file (default ~/.config/iyakki/signing/dlmanifest.key; mode 600; never printed);
# IYAKKI_RELEASE_PUBKEY = the published public key file (default legal/downloads-manifest.pub; `none` signs with another key on purpose);
# OVPN_SHA256, SSL_SHA256, CAP_SHA256 override the pinned archive hashes (the tests use them).
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"
. "$HERE/release-lib.sh"
die() { echo "openvpn-asset: $*" >&2; exit 1; }
OVER=2.6.23; SSLV=3.5.10; CAPV=0.8.5
OVPN_SHA256="${OVPN_SHA256:-4041c709162bec1325abf5aa8cf27a255cc477c634b15ee310411c701fc40a96}"
SSL_SHA256="${SSL_SHA256:-809c73022dfbda5dc7c6c6908cb838d59cbbace61c02f4e6b5cbf0b3c456ca03}"
CAP_SHA256="${CAP_SHA256:-3ba5294d1cbdfa98afaacfbc00b6af9ed2b83e8a21817185dfd844cc8c7ac6ff}"
OVPN_URL="https://swupdate.openvpn.net/community/releases/openvpn-$OVER.tar.gz"
SSL_URL="https://github.com/openssl/openssl/releases/download/openssl-$SSLV/openssl-$SSLV.tar.gz"
CAP_URL="https://people.redhat.com/sgrubb/libcap-ng/libcap-ng-$CAPV.tar.gz"
TAG="tools-openvpn-$OVER"; BIN="openvpn-$OVER-x86_64-linux-musl"
BUILD="${HOME:-/nonexistent}/iyakki-work/openvpn-static"; SRC=""; OUT=""
while [ $# -gt 0 ]; do
  case "$1" in
    --build) BUILD="${2:?--build needs a folder}"; shift 2 ;;
    --sources) SRC="${2:?--sources needs a folder}"; shift 2 ;;
    --out) OUT="${2:?--out needs a folder}"; shift 2 ;;
    *) die "unknown argument $1" ;;
  esac
done
[ -n "$OUT" ] || die "--out is required"
[ -n "$SRC" ] || SRC="$BUILD"
need_tools || exit 1
# 1. the key (before any file is written)
KEYF="${IYAKKI_RELEASE_KEY:-${HOME:-/nonexistent}/.config/iyakki/signing/dlmanifest.key}"
check_key_file "$KEYF" || die "the signing key is not usable (see above)"
PUBREF="${IYAKKI_RELEASE_PUBKEY:-$HERE/../../legal/downloads-manifest.pub}"
PUBHEX="$(public_of_key "$KEYF")"
if [ "$PUBREF" != none ] && [ -f "$PUBREF" ]; then
  want="$(grep -v '^[[:space:]]*#' "$PUBREF" | tr -d ' \t\r\n' | head -c 64)"
  [ -n "$PUBHEX" ] && [ "$want" = "$PUBHEX" ] || die "the public half of this signing key is not the published key in $PUBREF: sign with the downloads-manifest key (~/.config/iyakki/signing/dlmanifest.key)"
fi
# 2. the build output
for f in openvpn build.sh SOURCES.txt COPYING.openvpn COPYRIGHT.GPL LICENSE.openssl.txt COPYING.libcap-ng.LGPL-2.1 "openvpn-$OVER.tar.gz.asc"; do
  [ -s "$BUILD/$f" ] || die "the build folder lacks $f ($BUILD)"
done
[ -x "$BUILD/openvpn" ] || die "$BUILD/openvpn is not executable"
D="$OUT/$TAG"
[ ! -e "$D" ] || die "$D exists already: give an empty --out"
# 3. the source archives: present and matching the pinned hash, or fetched from the vendor into --sources
get_src() { # name url sha
  f="$SRC/$1"
  if [ ! -s "$f" ]; then
    mkdir -p "$SRC"
    echo "fetching $1 from $2 (vendor site, into $SRC only)"
    curl -fsSL --proto '=https' --tlsv1.2 -o "$f.part" "$2" || { rm -f "$f.part"; die "could not fetch $1 from $2"; }
    mv "$f.part" "$f"
  fi
  have="$(sha256sum "$f" | cut -d' ' -f1)"
  [ "$have" = "$3" ] || die "$1 has SHA-256 $have, the pinned value is $3: refusing it"
}
get_src "openvpn-$OVER.tar.gz" "$OVPN_URL" "$OVPN_SHA256"
get_src "openssl-$SSLV.tar.gz" "$SSL_URL" "$SSL_SHA256"
get_src "libcap-ng-$CAPV.tar.gz" "$CAP_URL" "$CAP_SHA256"
# 4. assemble
mkdir -p "$D"
cp "$BUILD/openvpn" "$D/$BIN"; chmod 755 "$D/$BIN"
for f in openvpn-$OVER.tar.gz openssl-$SSLV.tar.gz libcap-ng-$CAPV.tar.gz; do cp "$SRC/$f" "$D/$f"; done
cp "$BUILD/openvpn-$OVER.tar.gz.asc" "$D/"
[ ! -s "$SRC/openssl-$SSLV.tar.gz.asc" ] || cp "$SRC/openssl-$SSLV.tar.gz.asc" "$D/"
for f in build.sh COPYING.openvpn COPYRIGHT.GPL LICENSE.openssl.txt COPYING.libcap-ng.LGPL-2.1; do cp "$BUILD/$f" "$D/$f"; done
chmod 644 "$D"/*; chmod 755 "$D/$BIN"
BSUM="$(sha256sum "$D/$BIN" | cut -d' ' -f1)"
SIZE="$(wc -c < "$D/$BIN" | tr -d ' ')"
URL="https://github.com/meisync/iyakki/releases/download/$TAG/$BIN"
# SOURCES.txt: the build folder's own text, then the pinned hashes this script checked
{
  cat "$BUILD/SOURCES.txt"
  printf '\nPinned and checked when this release folder was assembled (the archives sit beside this file):\n'
  printf '  openvpn-%s.tar.gz   SHA-256 %s   from %s\n' "$OVER" "$OVPN_SHA256" "$OVPN_URL"
  printf '  openssl-%s.tar.gz   SHA-256 %s   from %s\n' "$SSLV" "$SSL_SHA256" "$SSL_URL"
  printf '  libcap-ng-%s.tar.gz SHA-256 %s   from %s\n' "$CAPV" "$CAP_SHA256" "$CAP_URL"
  printf 'Upstream signature of the OpenVPN archive: openvpn-%s.tar.gz.asc (signing subkey 33DA8C9EAE0EAE8C73172C10822F6DF096D04874).\n' "$OVER"
  printf 'OpenSSL publishes a signature and a hash for its archive; libcap-ng publishes none, so the hash above was recorded at first download.\n'
  printf 'Binary %s: %s bytes, SHA-256 %s\n' "$BIN" "$SIZE" "$BSUM"
} > "$D/SOURCES.txt"
cat > "$D/NOTICE.txt" <<NOTE
OpenVPN $OVER for IYAKKI (separate download)

What this is
  A static x86_64 build of OpenVPN $OVER (musl libc), made by the IYAKKI project for IYAKKI's musl-based images. The OpenVPN project
  publishes no such build. File: $BIN, $SIZE bytes.
  SHA-256 of the program: $BSUM

Not part of IYAKKI
  This program is not part of IYAKKI's image, not part of the IYAKKI installer (install.sh) and not part of any IYAKKI release image.
  It is a separate release of the project repository (tag $TAG). IYAKKI downloads it only when the person clicks Install on the
  OpenVPN entry of the command-line tools list (after reading the licence text), and keeps it only if its SHA-256 is the one above.

Licence
  OpenVPN is free software under the GNU General Public License version 2 (GPL-2.0-only) with the additional permission to link with
  OpenSSL (COPYING.openvpn, COPYRIGHT.GPL). It is linked statically with OpenSSL $SSLV (Apache License 2.0, LICENSE.openssl.txt) and
  libcap-ng $CAPV (GNU Lesser General Public License 2.1, COPYING.libcap-ng.LGPL-2.1).

Source code (GPL offer)
  The complete corresponding source is in this same release, unmodified: openvpn-$OVER.tar.gz (with its upstream signature
  openvpn-$OVER.tar.gz.asc), openssl-$SSLV.tar.gz and libcap-ng-$CAPV.tar.gz, together with the exact build recipe build.sh and the
  record SOURCES.txt (addresses, hashes). With them the program can be rebuilt and, for the LGPL library, relinked. This offer is valid for at
  least three years from the date of this release, and for as long as the release stays available.

Checking the download
  sha256sum -c SHA256SUMS lists every file; SHA256SUMS.sig is an ed25519 signature of SHA256SUMS made with the IYAKKI downloads-manifest key
  (128 hex characters; the public key is legal/downloads-manifest.pub in the IYAKKI source).
  Address used by IYAKKI: $URL
NOTE
# 5. sums, signature, notes
( cd "$D" && LC_ALL=C ls -1 | LC_ALL=C grep -v -e '^SHA256SUMS' -e '^RELEASE-NOTES.md$' | while read -r f; do sha256sum "$f"; done > SHA256SUMS )
sign_file "$KEYF" "$D/SHA256SUMS" "$D/SHA256SUMS.sig" || die "signing failed"
verify_sig "$PUBHEX" "$D/SHA256SUMS" "$D/SHA256SUMS.sig" || die "the new signature does not verify"
cat > "$D/RELEASE-NOTES.md" <<NOTES
Title: OpenVPN $OVER for IYAKKI (separate download)
Tag: $TAG

A static OpenVPN $OVER for IYAKKI's x86_64 images (musl), built by the IYAKKI project from the unmodified vendor sources. It is NOT part of
any IYAKKI image or installer. IYAKKI fetches \`$BIN\` only when the person clicks Install on the OpenVPN entry of the command-line tools
list, and keeps it only if its SHA-256 is:

    $BSUM

Licence: GPL-2.0-only with the OpenSSL linking exception (OpenVPN), Apache-2.0 (OpenSSL $SSLV), LGPL-2.1 (libcap-ng $CAPV). The complete
source is in this release: \`openvpn-$OVER.tar.gz\` (+ \`.asc\`), \`openssl-$SSLV.tar.gz\`, \`libcap-ng-$CAPV.tar.gz\`, the build recipe \`build.sh\` and
\`SOURCES.txt\`; the offer is valid for at least three years. See \`NOTICE.txt\`.

Files are listed in \`SHA256SUMS\`, signed in \`SHA256SUMS.sig\` (ed25519, the IYAKKI downloads-manifest key).
NOTES
echo "assembled $D"
echo "  binary $BIN  SHA-256 $BSUM  ($SIZE bytes)"
echo "  signed SHA256SUMS; public key (compare with legal/downloads-manifest.pub): $PUBHEX"
