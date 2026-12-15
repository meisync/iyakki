#!/bin/sh
# Make the engine layer (F-BROW-106): the whole web engine as one signed component for a store, from two finished image builds of the
# same tree and release, the web one and its base.
#
#   sh dist/webview/make-engine-layer.sh --version 2026.12-1 --key-file PATH --out DIR \
#        [--arch aarch64] [--web-target DIR] [--base-target DIR] [--iyakki PATH] [--source URL] [--built-for TEXT] [--strict]
#
# For aarch64 the trees default to target/buildroot-rpi5web-aarch64/target and target/buildroot-rpi5-aarch64/target; for x86_64 to
# target/buildroot-web/target and target/buildroot-libre/target. Steps:
#   1. make-engine-layer.py writes the archive of what the web build adds (and a report of what it left out, beside the archive);
#   2. `iyakki engine-layer build` unpacks it, applies the checks a device applies, and writes DIR/browser/<arch>/engine.tar.zst and
#      engine.json, signed with the store key in PATH (64 hexadecimal characters; never printed).
# Without --key-file it stops after step 1 and `iyakki engine-layer check`: an unsigned archive for looking at, nothing for a store.
# Nothing is uploaded: put DIR on the store yourself. The engine is other people's software (WPE WebKit, GStreamer, Mesa and their
# libraries): the store must offer their licence texts and source, see legal/downloads.txt (browser-engine-layer).
set -eu
VERSION=""; KEY=""; OUT=""; ARCH=$(uname -m); WEB=""; BASE=""; IYAKKI=iyakki; SOURCE=""; BUILT_FOR=""; STRICT=""
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
while [ $# -gt 0 ]; do
  case "$1" in
    --version) VERSION=$2; shift 2;;
    --key-file) KEY=$2; shift 2;;
    --out) OUT=$2; shift 2;;
    --arch) ARCH=$2; shift 2;;
    --web-target) WEB=$2; shift 2;;
    --base-target) BASE=$2; shift 2;;
    --iyakki) IYAKKI=$2; shift 2;;
    --source) SOURCE=$2; shift 2;;
    --built-for) BUILT_FOR=$2; shift 2;;
    --strict) STRICT=--strict; shift;;
    *) echo "unknown option $1" >&2; exit 2;;
  esac
done
[ "$ARCH" != arm64 ] || ARCH=aarch64
[ -n "$VERSION" ] && [ -n "$OUT" ] || { echo "usage: make-engine-layer.sh --version V --out DIR [--key-file PATH] [--arch A] [--web-target DIR] [--base-target DIR] [--iyakki PATH] [--source URL] [--built-for TEXT] [--strict]" >&2; exit 2; }
case "$ARCH" in
  aarch64) : "${WEB:=$ROOT/target/buildroot-rpi5web-aarch64/target}" "${BASE:=$ROOT/target/buildroot-rpi5-aarch64/target}";;
  x86_64) : "${WEB:=$ROOT/target/buildroot-web/target}" "${BASE:=$ROOT/target/buildroot-libre/target}";;
  *) echo "the architecture is aarch64 or x86_64" >&2; exit 2;;
esac
[ -d "$WEB/usr" ] || { echo "no web build at $WEB: build it first (dist/webview/build-engine-aarch64.sh, or build.sh web) or pass --web-target" >&2; exit 2; }
[ -d "$BASE/usr" ] || { echo "no base build at $BASE: build it first or pass --base-target" >&2; exit 2; }
mkdir -p "$OUT/work"
ARCHIVE="$OUT/work/engine-$ARCH.tar.zst"
# the licence texts of what the web build adds come from the two builds' legal-info folders (build.sh runs `make legal-info` last);
# an archive that is signed for a store must carry them
WEB_LEGAL="$(dirname "$WEB")/legal-info"; BASE_LEGAL="$(dirname "$BASE")/legal-info"
LEGAL=""
if [ -d "$WEB_LEGAL/licenses" ] && [ -d "$BASE_LEGAL/licenses" ]; then LEGAL=yes; fi
[ -z "$KEY" ] || [ -n "$LEGAL" ] || { echo "no legal-info folders beside the two builds ($WEB_LEGAL, $BASE_LEGAL): a signed layer must carry the licence texts; let build.sh finish (it runs legal-info last)" >&2; exit 2; }
set -- --web-target "$WEB" --base-target "$BASE" --out "$ARCHIVE" --arch "$ARCH" --report "$OUT/work/engine-$ARCH.report.txt" $STRICT
[ -z "$LEGAL" ] || set -- "$@" --web-legal "$WEB_LEGAL" --base-legal "$BASE_LEGAL"
[ -z "$KEY" ] || set -- "$@" --for-store
python3 "$HERE/make-engine-layer.py" "$@"
# what the description says: the engine's version from the build, the graphics words from the marker inside, the C library of the tree
ENGINE=$(ls "$WEB/usr/lib" | sed -n 's/^libWPEWebKit-\([0-9.]*\)\.so\.\([0-9.]*\)$/wpewebkit api \1 library \2/p' | sort | tail -1)
GRAPHICS=$(cat "$WEB/usr/share/iyakki/web-gl-drivers" 2>/dev/null || echo software)
if ls "$WEB"/lib/ld-musl-* >/dev/null 2>&1; then LIBC=musl; else LIBC=gnu; fi
[ -n "$BUILT_FOR" ] || BUILT_FOR=$(sed -n 's/^VERSION_ID=//p' "$BASE/etc/os-release" 2>/dev/null | tr -d '"' | head -1)
LICENCES="LGPL-2.1-or-later,BSD-2-Clause,MIT,LGPL-2.0-or-later,Apache-2.0,Unicode-3.0,OFL-1.1"
if [ -z "$KEY" ]; then
  "$IYAKKI" engine-layer check --archive "$ARCHIVE" --arch "$ARCH" --libc "$LIBC" --graphics "$GRAPHICS"
  echo "no --key-file: the archive is at $ARCHIVE, not signed and not for a store"
  exit 0
fi
exec "$IYAKKI" engine-layer build --archive "$ARCHIVE" --version "$VERSION" --key-file "$KEY" --out "$OUT" --arch "$ARCH" --libc "$LIBC" \
  --engine "$ENGINE" --graphics "$GRAPHICS" --licences "$LICENCES" --source "$SOURCE" --built-for "$BUILT_FOR"
