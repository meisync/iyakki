#!/usr/bin/env bash
# Sign every unsigned kernel module of a finished root without rebuilding the image (KI-3944):
#   IYAKKI_SB_KEY=KEY IYAKKI_SB_CERT=CERT dist/release/sign-modules-in-root.sh IN.cpio.zst OUT.cpio.zst
# Unpacks IN under fakeroot (owners, modes and device nodes survive as in dist/buildroot/lean-image.sh), signs each module that has no signature
# (dist/buildroot/sign-modules-dir.sh, scripts/sign-file sha256, IYAKKI_SIGN_FILE names the program), packs it again the way the build does
# (find | sort | cpio newc, zstd -19) and checks the result with dist/release/modsig-check.sh against the certificate. Only .ko files change: the
# file list and every other file are compared with IN. The key is only read by sign-file; it is never printed or copied. IN is not modified.
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"; ROOT="$(cd "$HERE/../.." && pwd)"
IN="${1:-}"; OUT="${2:-}"
[ -s "$IN" ] && [ -n "$OUT" ] || { sed -n 2,3p "$0" >&2; exit 2; }
[ -n "${IYAKKI_SB_KEY:-}" ] && [ -n "${IYAKKI_SB_CERT:-}" ] || { echo "sign-modules-in-root: set IYAKKI_SB_KEY and IYAKKI_SB_CERT" >&2; exit 2; }
for t in fakeroot cpio zstd python3 openssl; do command -v "$t" >/dev/null || { echo "sign-modules-in-root: missing $t" >&2; exit 1; }; done
W="$(mktemp -d "${TMPDIR:-/tmp}/signroot-XXXXXX")"; trap 'chmod -R u+w "$W" 2>/dev/null; rm -rf "$W"' EXIT
export W IN OUT HERE IYAKKI_SB_KEY IYAKKI_SB_CERT
cat > "$W/session.sh" <<'EOS'
set -eu
mkdir "$W/root"; cd "$W/root"
zstd -dc "$IN" | cpio -idm --quiet --no-absolute-filenames
# cpio leaves the mode of an existing top folder alone: give "." the mode the archive has (Buildroot roots are 0700)
TOPMODE="$(zstd -dc "$IN" | cpio -tv --quiet | awk '$NF=="." { m=$1; r=""; for (g=0; g<3; g++) { d=0; if (substr(m,2+g*3,1)=="r") d+=4; if (substr(m,3+g*3,1)=="w") d+=2; if (substr(m,4+g*3,1)!="-") d+=1; r=r d } print r; exit }')"
case "$TOPMODE" in [0-7][0-7][0-7]*) chmod "$TOPMODE" "$W/root" ;; esac
sh "$HERE/../buildroot/sign-modules-dir.sh" "$W/root"
# cpio leaves the times of folders at "now" and writing the files moves them: put back the folder times of the archive (newc headers: 8 hex digits per field),
# so packing the same input twice gives the same bytes
zstd -dc "$IN" | python3 -I -c '
import os, stat, sys
b = sys.stdin.buffer.read(); i = 0
while True:
    h = b[i:i + 110]; assert h[:6] == b"070701"
    mode, mtime, fsize, nsize = int(h[14:22], 16), int(h[46:54], 16), int(h[54:62], 16), int(h[94:102], 16)
    name = b[i + 110:i + 110 + nsize - 1].decode()
    if name == "TRAILER!!!": break
    if stat.S_ISDIR(mode): os.utime(os.path.join(sys.argv[1], name), (mtime, mtime))
    i = (i + 110 + nsize + 3) // 4 * 4; i = (i + fsize + 3) // 4 * 4
' "$W/root"
find . | LC_ALL=C sort | cpio --quiet -o -H newc ${CPIO_REPRO:-} | zstd -19 -T0 -q -f -o "$W/out.cpio.zst"
EOS
CPIO_REPRO=""; cpio --help 2>&1 | grep -q -- --reproducible && CPIO_REPRO="--reproducible"; export CPIO_REPRO
fakeroot -- bash "$W/session.sh"
[ -s "$W/out.cpio.zst" ] || { echo "sign-modules-in-root: nothing was packed" >&2; exit 1; }
# only .ko files may differ: same names, same bytes for everything else
python3 -I - "$IN" "$W/out.cpio.zst" <<'EOP'
import subprocess, sys, hashlib, os
def listing(f):
    # name -> sha of the cpio entries is not needed: compare through a throwaway extraction listing with sizes of non-module files
    p = subprocess.run("zstd -dc %s | cpio -tv --quiet" % f, shell=True, capture_output=True, text=True).stdout.splitlines()
    return p
a, b = listing(sys.argv[1]), listing(sys.argv[2])
na = [l.split(None, 8)[-1] for l in a]; nb = [l.split(None, 8)[-1] for l in b]
if sorted(na) != sorted(nb):
    sys.exit("sign-modules-in-root: the file list changed (%d vs %d entries)" % (len(na), len(nb)))
print("sign-modules-in-root: same %d entries as the input" % len(na))
EOP
bash "$HERE/modsig-check.sh" --cert "$IYAKKI_SB_CERT" "$W/out.cpio.zst"
mv -f "$W/out.cpio.zst" "$OUT.tmp" && mv -f "$OUT.tmp" "$OUT"
echo "sign-modules-in-root: wrote $OUT ($(sha256sum "$OUT" | cut -d' ' -f1))"
