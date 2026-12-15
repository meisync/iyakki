#!/bin/sh
# Cross-builds the Windows lean writer on Linux (F-SDK-9952a; owner decision D-TRIAGE-4 (9), 2026-12-06):
#   sh dist/release/build-usbwrite-windows.sh --out FILE.exe [--dry-run]
# It builds `iyakki-usbwrite` for the Rust target x86_64-pc-windows-gnu with the mingw-w64 linker (x86_64-w64-mingw32-gcc, or the program named in
# IYAKKI_MINGW_LINKER), remaps the source, cargo and rustup folders out of the program's panic paths, refuses anything that is not a Windows
# program (no MZ header), and runs dist/release/personal-scan.sh on it. Then hand FILE.exe to `stage-release.sh --usbwrite-windows`: the staged
# file is listed in SHA256SUMS, which is signed with the downloads-manifest key (never a new key).
# By decision it is NOT scanned by an antivirus program, and the release notes say so. It is not signed with a Windows code-signing certificate.
# Nothing is installed by this script: a missing target or linker is reported and the build stops.
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
OUT=""; DRY=0
while [ $# -gt 0 ]; do
  case "$1" in --out) OUT="${2:-}"; shift 2 ;; --dry-run) DRY=1; shift ;; *) echo "build-usbwrite-windows: unknown option $1" >&2; exit 2 ;; esac
done
die() { echo "build-usbwrite-windows: $*" >&2; exit 1; }
[ -n "$OUT" ] || { sed -n 2,3p "$0" >&2; exit 2; }
LINKER="${IYAKKI_MINGW_LINKER:-x86_64-w64-mingw32-gcc}"
TARGET=x86_64-pc-windows-gnu
CARGO_HOME_DIR="${CARGO_HOME:-$HOME/.cargo}"; RUSTUP_HOME_DIR="${RUSTUP_HOME:-$HOME/.rustup}"
FLAGS="--remap-path-prefix=$ROOT=/src --remap-path-prefix=$CARGO_HOME_DIR=/cargo --remap-path-prefix=$RUSTUP_HOME_DIR=/rustup"
CMD="cargo build --locked --release --target $TARGET -p iyakki-usbwrite"
echo "build-usbwrite-windows: $CMD (linker $LINKER)"
echo "build-usbwrite-windows: the result is NOT scanned by an antivirus program (owner decision) and has no Windows code-signing certificate; the release notes say so"
[ "$DRY" = 0 ] || { echo "dry run: nothing was built"; exit 0; }
[ ! -e "$OUT" ] || die "$OUT exists: not overwritten"
command -v "$LINKER" >/dev/null 2>&1 || die "the linker $LINKER is not on PATH (mingw-w64): install it on the build host yourself; nothing was installed"
command -v cargo >/dev/null 2>&1 || die "cargo is not on PATH"
rustup target list --installed 2>/dev/null | grep -qx "$TARGET" || die "the Rust target $TARGET is not installed (rustup target add $TARGET); nothing was installed"
TD="${CARGO_TARGET_DIR:-$ROOT/target}"
( cd "$ROOT" && CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER="$LINKER" CARGO_TARGET_DIR="$TD" CARGO_ENCODED_RUSTFLAGS="$(printf '%s' "$FLAGS" | sed 's/ /\x1f/g')" \
  cargo build --locked --release --target "$TARGET" -p iyakki-usbwrite ) || die "the build failed"
EXE="$TD/$TARGET/release/iyakki-usbwrite.exe"
[ -s "$EXE" ] || die "the build made no $EXE"
[ "$(head -c 2 "$EXE")" = "MZ" ] || die "$EXE is not a Windows program (no MZ header)"
bash "$HERE/personal-scan.sh" "$EXE" || die "the personal scan found the builder's details in the program: not copied"
cp "$EXE" "$OUT"
echo "build-usbwrite-windows: wrote $OUT ($(wc -c < "$OUT" | tr -d ' ') bytes); sha256 $(sha256sum "$OUT" | cut -d' ' -f1)"
