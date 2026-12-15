#!/usr/bin/env bash
# Builds the aarch64 programs of a Raspberry Pi 5 card from THIS worktree on the Linux build host (rcargo, one cargo at a time) and fetches them:
#   target/aarch64-unknown-linux-musl/device/{iyakki,iyakki-ui,iyakki-stage1}   and the host tool target/device/iyakki-usb (x86_64, writes the boot files)
# The cross compiler is the Buildroot aarch64 musl toolchain that is already on the build host (BR_TC, default /mnt/iyakki-build/rpi/tc), the same one the
# images use. The core is the device profile WITHOUT the shell thread (`--no-default-features --features iyakki-core/device`), the UI its own program
# (`iyakki-ui-bin --features socket-shell`, dist/buildroot/ui-program.sh does the same on an image build).
#   dist/rpi/build-pi-programs.sh [RCARGO]       RCARGO: the wrapper (default: rcargo on PATH); max two cargo builds on the host in total: check first
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"; ROOT="$(cd "$HERE/../.." && pwd)"
RC="${1:-rcargo}"; TC="${BR_TC:-/mnt/iyakki-build/rpi/tc}"; NAME="$(basename "$ROOT")"
T=aarch64-unknown-linux-musl
CC="$TC/bin/aarch64-buildroot-linux-musl-gcc"
# no builder path in the programs (dist/buildroot/linker.sh does the same with environment flags; rcargo takes no environment, so --config)
FLAGS="[\"-C\",\"link-arg=-Wl,-z,stack-size=8388608\",\"--remap-path-prefix=/mnt/iyakki-build/src/$NAME=/build/iyakki\",\"--remap-path-prefix=/home=/home/builder\"]"
CFG=(--config "target.$T.linker=\"$CC\"" --config "target.$T.rustflags=$FLAGS" --config "env.CC_aarch64_unknown_linux_musl=\"$CC\"" --config "env.AR_aarch64_unknown_linux_musl=\"${CC%gcc}ar\"")
cd "$ROOT"
# the program of each step is fetched by rcargo after a successful `build`
"$RC" "$ROOT" build --locked --profile device --target "$T" -p iyakki-stage1 "${CFG[@]}"
"$RC" "$ROOT" build --locked --profile device --target "$T" -p iyakki-core --no-default-features --features iyakki-core/device "${CFG[@]}"
"$RC" "$ROOT" build --locked --profile device --target "$T" -p iyakki-ui-bin --features socket-shell "${CFG[@]}"
"$RC" "$ROOT" build --locked --profile device -p iyakki-usb
ls -la "target/$T/device/iyakki" "target/$T/device/iyakki-ui" "target/$T/device/iyakki-stage1" target/device/iyakki-usb
