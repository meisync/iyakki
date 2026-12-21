#!/bin/bash
# lane imgpack: signed lean pack from the merge head with the freshly built programs
set -e
export WEB_IRIS=1
M=$HOME/meisyc-wrk/meisync-iyakki/target
P=/mnt/iyakki-build/target-pack/x86_64-unknown-linux-musl/device
export IYAKKI_SB_KEY=$HOME/.config/iyakki/secureboot/iyakki-sb.key IYAKKI_SB_CERT=$HOME/.config/iyakki/secureboot/iyakki-sb.crt
export BR_DIR=$M/buildroot-src/buildroot-2026.02.3 IYAKKI_REPACK_CACHE=$M/repack-cache
export IYAKKI_STORE_SERVER_BIN=$M/x86_64-unknown-linux-musl/device/iyakki-store-server IYAKKI_AUDIODEC_BIN=$M/x86_64-unknown-linux-musl/device/iyakki-audiodec
export IYAKKI_STAGE1=$M/x86_64-unknown-linux-musl/release/iyakki-stage1
export TMPDIR=$HOME/.cache/iyakki-tmp-gate IYAKKI_IMAGE_PROFILE=
export PATH="$HOME/.cache/gnuinstall:$PATH"
cd ~/iyakki-work/lane-merge-m3
exec dist/buildroot/quick-push.sh --lean --lean-level 3 --bin $P/iyakki --ui-bin $P/iyakki-ui --base $M/buildroot-web --kernel-from $M/buildroot-mac --out ~/iyakki-work/imgpack/out --version 0.1.0-beta.1-pack1216 -o ~/iyakki-work/imgpack/pack
