#!/bin/bash
# The entry point of the Kubernetes Job that builds the full web engine for aarch64 inside a developer namespace (F-BROW-107).
# Run by dist/webview/pi5-engine-job.yaml.sh in the container `rust:1.99` (Debian, aarch64, uid 10001, no root: the namespace enforces the
# restricted pod security level). It installs what the image lacks INTO THE CLAIM (/w/tools: apt-get download + dpkg -x, no root needed),
# then runs dist/webview/build-engine-aarch64.sh. Restartable: everything lives in the claim, a finished build is not started again, a
# broken one continues (never --clean). Nothing is installed in any IYAKKI image.
#   /w/src    the source (loaded by `iyakki dev kube load`)      /w/out    the result (engine layer)
#   /w/tools  extra host tools and their wrappers                /w/logs   the build log, appended on every start
#   /w/home   HOME: cargo, rustup, ccache, Buildroot downloads
set -u
export HOME=/w/home RUSTUP_HOME=/w/home/.rustup CARGO_HOME=/w/home/.cargo
export PATH="/w/bin:$CARGO_HOME/bin:/usr/local/cargo/bin:$PATH"
mkdir -p /w/home /w/logs /w/out /w/tools /w/bin /w/apt/lists/partial /w/apt/cache/archives/partial /w/home/dl
LOG=/w/logs/build.log
exec > >(tee -a "$LOG") 2>&1
echo "=== job start $(date -u +%FT%TZ) jobs=${JOBS:-3} host=$(uname -sm) ==="

# 1. host tools the image lacks (Buildroot's mandatory list: cpio, rsync, bc; the script: zstd), as wrappers over unpacked packages
need=""
for t in zstd cpio rsync bc; do [ -x "/w/bin/$t" ] || need="$need $t"; done
if [ -n "$need" ]; then
  APT="-o Dir::State=/w/apt -o Dir::State::lists=/w/apt/lists -o Dir::Cache=/w/apt/cache -o Dir::State::status=/var/lib/dpkg/status -o Debug::NoLocking=1 -o APT::Sandbox::User=_apt"
  apt-get $APT update || { echo "apt update failed"; exit 11; }
  # the packages the simulation says are missing (the closure of what is not installed yet), and nothing that is installed
  pk=$(apt-get $APT install -s --no-install-recommends $need 2>/dev/null | sed -n 's/^Inst \([^ ]*\) .*/\1/p' | tr '\n' ' ')
  [ -n "$pk" ] || { echo "no package list for:$need"; exit 12; }
  echo "downloading: $pk"
  ( cd /w/apt/cache/archives && apt-get $APT download $pk ) || { echo "download failed"; exit 13; }
  for d in /w/apt/cache/archives/*.deb; do dpkg -x "$d" /w/tools; done
  for t in $need; do
    bin=$(ls /w/tools/usr/bin/$t /w/tools/bin/$t /w/tools/usr/sbin/$t 2>/dev/null | head -n1)
    [ -n "$bin" ] || { echo "tool $t not found after unpack"; exit 14; }
    # a wrapper per tool: the extra libraries are seen by this tool only, never by Buildroot's own host programs
    printf '#!/bin/sh\nLD_LIBRARY_PATH=/w/tools/usr/lib/aarch64-linux-gnu:/w/tools/lib/aarch64-linux-gnu${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH} exec %s "$@"\n' "$bin" > "/w/bin/$t"
    chmod 0755 "/w/bin/$t"
  done
fi
for t in zstd cpio rsync bc; do "$t" --version >/dev/null 2>&1 || { echo "tool $t does not run"; exit 15; }; done

# 2. Rust with the aarch64 musl target in a writable rustup home (the image's one is read only)
if [ ! -x "$CARGO_HOME/bin/cargo" ] && [ ! -d "$RUSTUP_HOME/toolchains" ]; then
  mkdir -p "$RUSTUP_HOME" "$CARGO_HOME/bin"
  rustup toolchain install stable --profile minimal -t aarch64-unknown-linux-musl || { echo "rustup failed"; exit 16; }
  rustup default stable
fi
export PATH="$(ls -d $RUSTUP_HOME/toolchains/*/bin 2>/dev/null | head -n1):$PATH"
cargo --version || { echo "no cargo"; exit 17; }

# 3. the build (JOBS caps the compilers; Buildroot downloads and ccache sit in HOME, so a restart reuses them)
export BR2_DL_DIR=/w/home/dl
# target/ lives beside the source, not in it: a new source load (`kube load ... --to src` replaces the folder) must never wipe a build
mkdir -p /w/target
[ -L /w/src/target ] || { rm -rf /w/src/target 2>/dev/null; ln -s /w/target /w/src/target; }
cd /w/src || exit 18
START=$(date +%s)
# ENGINE_V3D (default 1): Mesa's v3d driver for the Pi 5's GPU is built beside llvmpipe (KI-16427); ENGINE_V3D=0 is the software-only engine.
# build.sh rebuilds Mesa alone when its options changed; WebKit and the rest stay as built. No key is read here: the layer is signed on
# the developer computer (`iyakki engine-layer build`) from the archive this leaves in /w/out/work.
V3DARG=""; [ "${ENGINE_V3D:-1}" = 1 ] && V3DARG="--v3d"
sh dist/webview/build-engine-aarch64.sh --version "${ENGINE_VERSION:-2026.12-1}" --out /w/out $V3DARG
rc=$?
echo "=== build-engine-aarch64.sh exit $rc after $(( $(date +%s) - START )) s at $(date -u +%FT%TZ) ==="
exit $rc
