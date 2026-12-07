#!/bin/sh
# Build the Mobile view's apps module: crates/iyakki-mobile-apps compiled to WebAssembly (wasm32-unknown-unknown, no wasm-bindgen).
#   sh dist/mobile/build-apps.sh            writes crates/iyakki-client-engine/assets/iyakki-mobile-apps.wasm
#   sh dist/mobile/build-apps.sh --check    builds to a temporary place and fails if the committed file differs in its exports or imports
# EXPERIMENTAL (docs/development/MOBILE-CLIENT-PLAN.md section 16, F-MOB-49). The result is committed, like the client engine's module: a
# computer serves it to its own client page (`/connect/mobile-apps.wasm`), where the SDK apps run ON the phone and ask the computer.
# Needs: rustup target add wasm32-unknown-unknown; node (for the check of imports, exports and size).
# CARGO may name another cargo (a wrapper that builds on a build host must leave the module where `cargo metadata` says).
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
OUT="$ROOT/crates/iyakki-client-engine/assets/iyakki-mobile-apps.wasm"
CARGO="${CARGO:-cargo}"
cd "$ROOT"
. "$ROOT/dist/buildroot/linker.sh"; _f="$(iyakki_remap_flags)"   # no builder path (home folder, user name) in the committed module
_f="$_f -C link-arg=--strip-all"                                  # no name section; the exports the page calls stay
export CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS="$_f"
CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-3}" $CARGO build --release --locked --target wasm32-unknown-unknown -p iyakki-mobile-apps
BUILT="$(cargo metadata --format-version 1 --no-deps | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')/wasm32-unknown-unknown/release/iyakki_mobile_apps.wasm"
if [ "${1:-}" = "--check" ]; then
  node "$HERE/check-apps.mjs" "$BUILT" "$OUT"
else
  cp "$BUILT" "$OUT"
  node "$HERE/check-apps.mjs" "$OUT"
  ls -l "$OUT"
  sha256sum "$OUT"
fi
