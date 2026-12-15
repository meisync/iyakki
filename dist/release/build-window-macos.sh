#!/bin/bash
# build-window-macos.sh [OUTDIR]  Builds the macOS window program (iyakki-desktop) for aarch64 and x86_64 on the Mac build hosts (mcargo),
# joins them with lipo, strips, ad-hoc signs (NOT notarised, NOT signed with the release key) and packs
# OUTDIR/iyakki-window-VERSION-macos-universal.tar.gz + SHA256SUMS (default OUTDIR ~/iyakki-work/macwindow-release). F-CLIENT-10.
# The x86_64 slice needs `rustup target add x86_64-apple-darwin` on the host that builds it (MAC_HOST_X86, default the first of MAC_BUILD_HOSTS).
set -eu
ROOT=$(cd "$(dirname "$0")/../.." && pwd); cd "$ROOT"
. "${IYAKKI_BUILDHOSTS_ENV:-$HOME/.config/iyakki/buildhosts.env}"
OUT=${1:-$HOME/iyakki-work/macwindow-release}; mkdir -p "$OUT"
H_ARM=${MAC_HOST_ARM:-$(echo $MAC_BUILD_HOSTS | awk '{print $1}')}; H_X86=${MAC_HOST_X86:-$H_ARM}
VER=$(sed -n 's/^version = "\(.*\)"/\1/p' crates/iyakki-gui/Cargo.toml | head -n 1)
NAME=iyakki-window-$VER-macos-universal
MC=${MCARGO:-$HOME/iyakki-work/bin/mcargo}; WT=$(basename "$ROOT")
build() { # host target deployment-target
  RH=$(ssh -o BatchMode=yes "$1" 'echo $HOME')
  FL="\"--remap-path-prefix=$RH/iyakki-work/m-$WT=/build\",\"--remap-path-prefix=$RH/.cargo=/cargo\",\"--remap-path-prefix=$RH/.rustup=/rustup\",\"--remap-path-prefix=$RH=/home/build\""
  MAC_HOST=$1 "$MC" "$ROOT" build --release --locked --target "$2" --manifest-path crates/iyakki-gui/Cargo.toml --bin iyakki-desktop \
    --config "build.rustflags=[$FL]" --config "env.MACOSX_DEPLOYMENT_TARGET=\"$3\""
}
build "$H_ARM" aarch64-apple-darwin 11.0
build "$H_X86" x86_64-apple-darwin 10.13
RH=$(ssh -o BatchMode=yes "$H_ARM" 'echo $HOME'); RX=$(ssh -o BatchMode=yes "$H_X86" 'echo $HOME')
STAGE=$(mktemp -d "$OUT/.stage.XXXXXX"); mkdir -p "$STAGE/$NAME"
scp -q "$H_ARM:$RH/iyakki-work/m-target/$WT/aarch64-apple-darwin/release/iyakki-desktop" "$STAGE/arm64"
scp -q "$H_X86:$RX/iyakki-work/m-target/$WT/x86_64-apple-darwin/release/iyakki-desktop" "$STAGE/x86_64"
# lipo/strip/codesign exist only on a Mac: do them on the arm host in a scratch folder under ~/iyakki-work
RD=$RH/iyakki-work/macwindow-lipo.$$
ssh -o BatchMode=yes "$H_ARM" "mkdir -p $RD"
scp -q "$STAGE/arm64" "$STAGE/x86_64" "$H_ARM:$RD/"
ssh -o BatchMode=yes "$H_ARM" "cd $RD && lipo -create arm64 x86_64 -output iyakki-desktop && strip iyakki-desktop && codesign -s - --force iyakki-desktop && codesign -v iyakki-desktop && lipo -info iyakki-desktop"
scp -q "$H_ARM:$RD/iyakki-desktop" "$STAGE/$NAME/iyakki-desktop"; ssh -o BatchMode=yes "$H_ARM" "rm -rf $RD"
cp dist/release/macwindow/run-window.sh "$STAGE/$NAME/"; cp dist/release/macwindow/README-MACOS.md "$STAGE/$NAME/README.md"
cp LICENSE NOTICE "$STAGE/$NAME/" 2>/dev/null || true
bash dist/release/personal-scan.sh "$STAGE/$NAME/iyakki-desktop" || { echo "the personal scan found the builder's details in the program: not packed" >&2; exit 1; }
chmod +x "$STAGE/$NAME/iyakki-desktop" "$STAGE/$NAME/run-window.sh"
( cd "$STAGE" && tar czf "$OUT/$NAME.tar.gz" "$NAME" )
( cd "$OUT" && sha256sum "$NAME.tar.gz" > SHA256SUMS )
rm -rf "$STAGE"
echo "built: $OUT/$NAME.tar.gz ($(wc -c < "$OUT/$NAME.tar.gz") bytes); SHA256SUMS written (unsigned: the release key stays with the lead)"
