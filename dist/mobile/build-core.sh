#!/bin/sh
# Build the mobile client's shared core: crates/iyakki-mobile-wasm compiled to WebAssembly (wasm32-unknown-unknown, no wasm-bindgen).
#   sh dist/mobile/build-core.sh [OUT.wasm]     default OUT: target/mobile/core.wasm
# EXPERIMENTAL (docs/development/MOBILE-CLIENT-PLAN.md). The module is not committed and not part of any IYAKKI image: it goes into the
# phone app (dist/mobile/build-apk.sh). Needs: rustup target add wasm32-unknown-unknown; node (for the check of imports and exports).
# CARGO may name another cargo (a wrapper that builds on a build host must leave the module where `cargo metadata` says).
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
OUT="${1:-$ROOT/target/mobile/core.wasm}"
CARGO="${CARGO:-cargo}"
cd "$ROOT"
. "$ROOT/dist/buildroot/linker.sh"; _f="$(iyakki_remap_flags)"   # no builder path (home folder, user name) in the module
[ -z "$_f" ] || export CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS="$_f"
CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-3}" $CARGO build --release --locked --target wasm32-unknown-unknown -p iyakki-mobile-wasm
BUILT="$(cargo metadata --format-version 1 --no-deps | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')/wasm32-unknown-unknown/release/iyakki_mobile_wasm.wasm"
node "$HERE/check-core.mjs" "$BUILT"
mkdir -p "$(dirname "$OUT")"
cp "$BUILT" "$OUT"
ls -l "$OUT"
sha256sum "$OUT"
