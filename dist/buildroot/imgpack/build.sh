#!/bin/bash
# builds UI + core from the merge head, one cargo at a time
set -e
cd ~/iyakki-work/lane-merge-m3
run() { systemd-run --user --wait --collect -p MemoryMax=14G -E CARGO_TARGET_DIR=/mnt/iyakki-build/target-pack -E TMPDIR=$HOME/.cache/iyakki-tmp-gate -E PATH="$PATH" -E HOME="$HOME" -p WorkingDirectory=$PWD cargo build --profile device --target x86_64-unknown-linux-musl --locked "$@"; }
run -p iyakki-ui-bin --bin iyakki-ui --features socket-shell
run -p iyakki-core --no-default-features --features iyakki-core/device --bin iyakki
echo BUILD-DONE
