#!/bin/sh
# Build the full web engine for aarch64 (F-BROW-106, F-BROW-107) and make its engine layer: two image builds of this tree, the base
# (rpi5) and the same with the engine (rpi5web), then dist/webview/make-engine-layer.sh over their target trees.
#
#   sh dist/webview/build-engine-aarch64.sh --version 2026.12-1 [--out DIR] [--key-file PATH] [--v3d] [--source URL] [--strict]
#
# WHERE: an aarch64 Linux machine only (Buildroot builds for the machine it runs on fastest, and WPE WebKit is hours of C++): a
# Linux virtual machine on an Apple Silicon Mac, a builder pod on an aarch64 k3s node, or an aarch64 board with 8 GB or more.
# It refuses macOS itself and any x86_64 machine with status 3 before anything is built: the x86_64 PC is the release gate's.
# It needs the usual Buildroot host tools, python3, zstd, rustup with the aarch64 musl target, and about 60 GB free.
#
# Both builds are incremental: a finished build is not started again, a broken one continues where it stopped (never --clean).
# --v3d adds Mesa's v3d driver (WEB_V3D=1, F-BROW-110): the layer then says `software v3d`.
# Without --key-file the layer is made and checked but not signed. Nothing is uploaded.
set -eu
VERSION=""; OUT=""; KEY=""; V3D=0; SOURCE=""; STRICT=""
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
while [ $# -gt 0 ]; do
  case "$1" in
    --version) VERSION=$2; shift 2;;
    --out) OUT=$2; shift 2;;
    --key-file) KEY=$2; shift 2;;
    --v3d) V3D=1; shift;;
    --source) SOURCE=$2; shift 2;;
    --strict) STRICT=--strict; shift;;
    *) echo "unknown option $1" >&2; exit 2;;
  esac
done
# the host: `uname -s -m` (IYAKKI_FAKE_UNAME is for dist/buildroot/test-engine-layer.sh only)
HOST=${IYAKKI_FAKE_UNAME:-$(uname -s -m)}
case "$HOST" in
  "Linux aarch64"|"Linux arm64") ;;
  *) echo "build-engine-aarch64.sh builds on aarch64 Linux only (this is: $HOST). Use a Linux virtual machine on an Apple Silicon Mac, an aarch64 builder pod or an aarch64 board." >&2; exit 3;;
esac
[ -n "$VERSION" ] || { echo "usage: build-engine-aarch64.sh --version V [--out DIR] [--key-file PATH] [--v3d] [--source URL] [--strict]" >&2; exit 2; }
[ -n "$OUT" ] || OUT="$ROOT/target/engine-layer"
for tool in python3 zstd make gcc; do
  command -v "$tool" >/dev/null 2>&1 || { echo "missing on this machine: $tool" >&2; exit 2; }
done
BASE_OUT="$ROOT/target/buildroot-rpi5-aarch64"
WEB_OUT="$ROOT/target/buildroot-rpi5web-aarch64"
echo "[1/3] the base image tree (rpi5): $BASE_OUT"
ARCH=aarch64 "$ROOT/dist/buildroot/build.sh" rpi5 "$BASE_OUT"
echo "[2/3] the same tree with the web engine (rpi5web$( [ "$V3D" = 1 ] && echo ', with the v3d driver' )): $WEB_OUT (hours the first time)"
ARCH=aarch64 WEB_V3D=$V3D "$ROOT/dist/buildroot/build.sh" rpi5web "$WEB_OUT"
echo "[3/3] the engine layer"
set -- --version "$VERSION" --out "$OUT" --arch aarch64 --web-target "$WEB_OUT/target" --base-target "$BASE_OUT/target" --source "$SOURCE" $STRICT
[ -z "$KEY" ] || set -- "$@" --key-file "$KEY"
# the program that checks and signs: the one the image build just made for this machine (it is an aarch64 Linux program too)
IYAKKI_BIN="$WEB_OUT/target/usr/bin/iyakki"
[ ! -x "$IYAKKI_BIN" ] || set -- "$@" --iyakki "$IYAKKI_BIN"
exec sh "$HERE/make-engine-layer.sh" "$@"
