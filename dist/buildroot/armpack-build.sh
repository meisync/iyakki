#!/usr/bin/env bash
# lane armpack: the aarch64 programs (core with the device features, UI with socket-shell, stage 1) for the Raspberry Pi 5 and the KV260 from this
# worktree, in a FRESH target folder on the build volume, under a memory cap, one cargo at a time. Nothing is sent anywhere.
#   dist/buildroot/armpack-build.sh TARGET_DIR PROGRAMS_OUT [TOOLCHAIN_BIN]
# TOOLCHAIN_BIN: the Buildroot aarch64 musl toolchain (default: the one of the finished rpi5 release build, used read-only).
# The caller deletes TARGET_DIR afterwards.
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"; ROOT="$(cd "$HERE/../.." && pwd)"
TD="${1:?target dir}"; OUT="${2:?programs out}"
TC="${3:-/mnt/iyakki-build/target-main/buildroot-rpi5-aarch64-release/host/bin}"
T=aarch64-unknown-linux-musl
export TMPDIR="${TMPDIR:-$HOME/.cache/iyakki-tmp-gate}"; mkdir -p "$TMPDIR" "$OUT"
export CARGO_TARGET_DIR="$TD"
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER="$TC/aarch64-buildroot-linux-musl-gcc"
export CC_aarch64_unknown_linux_musl="$TC/aarch64-buildroot-linux-musl-gcc" AR_aarch64_unknown_linux_musl="$TC/aarch64-buildroot-linux-musl-ar"
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_RUSTFLAGS="-C link-arg=-Wl,-z,stack-size=8388608 --remap-path-prefix=$ROOT=/build/iyakki --remap-path-prefix=$HOME=/home/builder"
cd "$ROOT"
cargo build --locked --profile device --target $T -p iyakki-core --no-default-features --features iyakki-core/device -j6
cargo build --locked --profile device --target $T -p iyakki-ui-bin --features socket-shell -j6
cargo build --locked --profile device --target $T -p iyakki-stage1 -j6
for p in iyakki iyakki-ui iyakki-stage1; do install -m755 "$TD/$T/device/$p" "$OUT/$p"; done
( cd "$OUT" && sha256sum iyakki iyakki-ui iyakki-stage1 > SHA256 && ls -l && cat SHA256 )
