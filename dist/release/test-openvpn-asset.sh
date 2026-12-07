#!/bin/sh
# Tests of openvpn-asset.sh with fakes only: a made-up build folder (a fake "openvpn", tiny fake tarballs), the RFC 8032 test key, no network.
# Run: sh dist/release/test-openvpn-asset.sh
. "$(dirname "$0")/release-test-lib.sh"
ASSET="$HERE/openvpn-asset.sh"
mkkey; mkpub
B="$TMP/build"; S="$TMP/src"; mkdir -p "$B" "$S"
printf '#!/bin/sh\necho fake openvpn\n' > "$B/openvpn"; chmod 755 "$B/openvpn"
for f in COPYING.openvpn COPYRIGHT.GPL LICENSE.openssl.txt COPYING.libcap-ng.LGPL-2.1 SOURCES.txt build.sh openvpn-2.6.23.tar.gz.asc; do printf 'text of %s\n' "$f" > "$B/$f"; done
printf 'fake openvpn source\n' > "$S/openvpn-2.6.23.tar.gz"; printf 'fake openssl source\n' > "$S/openssl-3.5.10.tar.gz"; printf 'fake libcap-ng source\n' > "$S/libcap-ng-0.8.5.tar.gz"
# the pins in the script are the vendors' real hashes; the fixture files are other bytes, so the test names its own pins
export OVPN_SHA256="$(sha256sum "$S/openvpn-2.6.23.tar.gz" | cut -d' ' -f1)" SSL_SHA256="$(sha256sum "$S/openssl-3.5.10.tar.gz" | cut -d' ' -f1)" CAP_SHA256="$(sha256sum "$S/libcap-ng-0.8.5.tar.gz" | cut -d' ' -f1)"
export IYAKKI_RELEASE_KEY="$KEY"
# no network in the tests: a download attempt would run this fake curl, which fails and logs
mkdir -p "$TMP/bin"; printf '#!/bin/sh\necho "$*" >> "%s/curl.log"\nexit 7\n' "$TMP" > "$TMP/bin/curl"; chmod 755 "$TMP/bin/curl"; PATH="$TMP/bin:$PATH"
run() { sh "$ASSET" --build "$B" --sources "$S" --out "$TMP/out" "$@" > "$TMP/last.txt" 2>&1; }
D="$TMP/out/tools-openvpn-2.6.23"

check "builds the folder" run
check "the binary has the release name" test -x "$D/openvpn-2.6.23-x86_64-linux-musl"
check "the binary is the build output byte for byte" cmp "$B/openvpn" "$D/openvpn-2.6.23-x86_64-linux-musl"
for f in openvpn-2.6.23.tar.gz openssl-3.5.10.tar.gz libcap-ng-0.8.5.tar.gz openvpn-2.6.23.tar.gz.asc build.sh SOURCES.txt COPYING.openvpn COPYRIGHT.GPL LICENSE.openssl.txt COPYING.libcap-ng.LGPL-2.1 NOTICE.txt SHA256SUMS SHA256SUMS.sig RELEASE-NOTES.md; do
  check "the folder has $f" test -s "$D/$f"
done
check "SHA256SUMS verifies with sha256sum" sh -c "cd '$D' && sha256sum -c SHA256SUMS"
check "SHA256SUMS lists the binary" grep -q 'openvpn-2.6.23-x86_64-linux-musl$' "$D/SHA256SUMS"
check "SHA256SUMS lists the three source archives" sh -c "grep -q 'openvpn-2.6.23.tar.gz$' '$D/SHA256SUMS' && grep -q 'openssl-3.5.10.tar.gz$' '$D/SHA256SUMS' && grep -q 'libcap-ng-0.8.5.tar.gz$' '$D/SHA256SUMS'"
check "SHA256SUMS lists the licence texts and NOTICE" sh -c "grep -q 'COPYING.openvpn$' '$D/SHA256SUMS' && grep -q 'NOTICE.txt$' '$D/SHA256SUMS'"
check "the signature verifies against the public key" sh -c ". '$HERE/release-lib.sh'; verify_sig '$PUB' '$D/SHA256SUMS' '$D/SHA256SUMS.sig'"
check_not "a changed SHA256SUMS no longer verifies" sh -c ". '$HERE/release-lib.sh'; cp '$D/SHA256SUMS' '$TMP/x'; echo more >> '$TMP/x'; verify_sig '$PUB' '$TMP/x' '$D/SHA256SUMS.sig'"
SUM="$(sha256sum "$B/openvpn" | cut -d' ' -f1)"
check "NOTICE says GPLv2" grep -qi 'GNU General Public License' "$D/NOTICE.txt"
check "NOTICE says where the source is" grep -q 'openvpn-2.6.23.tar.gz' "$D/NOTICE.txt"
check "NOTICE promises the source for at least three years" grep -qi 'three years' "$D/NOTICE.txt"
check "NOTICE names the build recipe" grep -q 'build.sh' "$D/NOTICE.txt"
check "NOTICE says it is not part of the image and is installed only by the person's click" sh -c "grep -qi 'not part of IYAKKI' '$D/NOTICE.txt' && grep -qi 'click' '$D/NOTICE.txt'"
check "NOTICE carries the SHA-256 of the binary" grep -q "$SUM" "$D/NOTICE.txt"
check "notes carry the title" grep -q 'OpenVPN 2.6.23 for IYAKKI (separate download)' "$D/RELEASE-NOTES.md"
check "notes carry the tag" grep -q 'tools-openvpn-2.6.23' "$D/RELEASE-NOTES.md"
check "notes carry the SHA-256" grep -q "$SUM" "$D/RELEASE-NOTES.md"
check "SOURCES.txt records the pinned hashes of the archives" sh -c "grep -q '$OVPN_SHA256' '$D/SOURCES.txt' && grep -q '$SSL_SHA256' '$D/SOURCES.txt' && grep -q '$CAP_SHA256' '$D/SOURCES.txt'"
check "nothing was downloaded" test ! -e "$TMP/curl.log"
check "the key is never printed" sh -c "! grep -q '$SEED' '$TMP/last.txt' && ! grep -rq '$SEED' '$D'"
# a second run gives the same bytes (reproducible assembly)
cp "$D/SHA256SUMS" "$TMP/sums1"; rm -rf "$TMP/out"
check "a second run works" run
check "and gives the identical SHA256SUMS" cmp "$TMP/sums1" "$D/SHA256SUMS"
# refusals
check_not "refuses a folder that already exists" run
rm -rf "$TMP/out"
check_not "refuses a source archive with another hash" env OVPN_SHA256=0000000000000000000000000000000000000000000000000000000000000000 sh "$ASSET" --build "$B" --sources "$S" --out "$TMP/out"
OVPN_SHA256=0000000000000000000000000000000000000000000000000000000000000000 sh "$ASSET" --build "$B" --sources "$S" --out "$TMP/out" > "$TMP/bad.txt" 2>&1
check "and says which archive" grep -q 'openvpn-2.6.23.tar.gz' "$TMP/bad.txt"
rm -rf "$TMP/out"
mv "$B/COPYING.openvpn" "$TMP/c.save"; check_not "refuses a missing licence text" run; mv "$TMP/c.save" "$B/COPYING.openvpn"; rm -rf "$TMP/out"
mv "$B/openvpn" "$TMP/o.save"; check_not "refuses a missing binary" run; mv "$TMP/o.save" "$B/openvpn"; rm -rf "$TMP/out"
mv "$S/openssl-3.5.10.tar.gz" "$TMP/s.save"; check_not "a missing archive is fetched only from the vendor, and a failed fetch stops" run; check "the fetch went to the vendor's own site" grep -q 'github.com/openssl/openssl' "$TMP/curl.log"; mv "$TMP/s.save" "$S/openssl-3.5.10.tar.gz"; rm -rf "$TMP/out"
check_not "refuses without a key" env -u IYAKKI_RELEASE_KEY HOME="$TMP/nohome" sh "$ASSET" --build "$B" --sources "$S" --out "$TMP/out"
rm -rf "$TMP/out"
cp "$KEY" "$TMP/open.key"; chmod 644 "$TMP/open.key"; check_not "refuses a world-readable key" env IYAKKI_RELEASE_KEY="$TMP/open.key" sh "$ASSET" --build "$B" --sources "$S" --out "$TMP/out"; rm -rf "$TMP/out"
printf '# other\n%s\n' 0000000000000000000000000000000000000000000000000000000000000001 > "$TMP/other.pub"
check_not "refuses a key that is not the published one" env IYAKKI_RELEASE_PUBKEY="$TMP/other.pub" sh "$ASSET" --build "$B" --sources "$S" --out "$TMP/out"; rm -rf "$TMP/out"
check "the real published key file exists in the repository" test -s "$HERE/../../legal/downloads-manifest.pub"
done_tests
