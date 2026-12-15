#!/bin/sh
# stage1-fresh.sh BIN [CRATE_DIR]: is the first-stage program BIN built from the source in CRATE_DIR (default: crates/iyakki-stage1)?
#
# KI-7652: the image of 2026-12-08 carried a first stage built from source older than 2026-12-04. It did not read iyakki.bootpart=, so
# with two IYAKKI disks in a computer it took the first disk's volumes whatever the firmware had started (HP Pavilion, 2026-12-10).
# lean-image.sh took target/x86_64-unknown-linux-musl/release/iyakki-stage1 as it found it and nothing compared it with the source.
# The crate's build.rs puts `iyakki-stage1-source-id=<id>` into the program; stage1-source-id.py works the id out from the tree.
# Exit 0: same source. Exit 1: another source, no id at all, or no program; the reason and the build command go to stderr.
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"
BIN="${1:-}"; CRATE="${2:-$HERE/../../crates/iyakki-stage1}"
HOW="build it from this source: cargo build --release --target x86_64-unknown-linux-musl -p iyakki-stage1 (or give the right program with --stage1)"
[ -n "$BIN" ] || { echo "usage: stage1-fresh.sh BIN [CRATE_DIR]" >&2; exit 2; }
[ -f "$BIN" ] || { echo "stage1-fresh: there is no first-stage program at $BIN; $HOW" >&2; exit 1; }
WANT="$(python3 -I "$HERE/stage1-source-id.py" "$CRATE")" || { echo "stage1-fresh: the source id of $CRATE could not be worked out" >&2; exit 1; }
HAVE="$(LC_ALL=C grep -a -o 'iyakki-stage1-source-id=[0-9a-f]\{16\}' "$BIN" | head -n 1 | cut -d= -f2 || true)"
if [ -z "$HAVE" ]; then
  echo "stage1-fresh: $BIN carries no source id: it was built before 2026-12-10 and may not know iyakki.bootpart= (it would start another disk's system); $HOW" >&2
  exit 1
fi
if [ "$HAVE" != "$WANT" ]; then
  echo "stage1-fresh: $BIN was built from other source (it carries id $HAVE, this tree is $WANT): the image would start with a first stage that is not this code; $HOW" >&2
  exit 1
fi
echo "stage1-fresh: $BIN is built from this source (id $WANT)"
