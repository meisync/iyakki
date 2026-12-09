#!/bin/sh
# Write the layer records into a root tree and copy them out for the store (F-UPD-32, F-UPD-36).
#   layer-record-wire.sh ROOT OUTJSON [layer-record.py options, e.g. --rules FILE]
# Called by lean-image.sh before the layers are cut. Settings from the environment:
#   IYAKKI_VERSION (required: the workspace version, build.sh exports it), IYAKKI_IMAGE_PROFILE (release or empty = device),
#   IYAKKI_LAYER_RECORD_TARGET (default x86_64-unknown-linux-musl), IYAKKI_LAYER_RECORD_REPO (default the repository of this script),
#   IYAKKI_LAYER_RECORD_BUILT (unix seconds, default now), IYAKKI_HOST_CLASS (a class of host, never a machine name).
# OUTJSON is the file `iyakki store component publish --layers` takes. A failing step stops the build.
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT_DIR="${1:-}"; OUT="${2:-}"
[ -n "$ROOT_DIR" ] && [ -n "$OUT" ] || { echo "layer-record-wire: usage: layer-record-wire.sh ROOT OUTJSON [options]" >&2; exit 2; }
shift 2
[ -n "${IYAKKI_VERSION:-}" ] || { echo "layer-record-wire: IYAKKI_VERSION is not set: the record needs the version, not a guess" >&2; exit 1; }
PROFILE="${IYAKKI_IMAGE_PROFILE:-}"; [ -n "$PROFILE" ] || PROFILE=device
REPO="${IYAKKI_LAYER_RECORD_REPO:-$(cd "$HERE/../.." && pwd)}"
set -- "$@"
[ -z "${IYAKKI_LAYER_RECORD_BUILT:-}" ] || set -- "$@" --built "$IYAKKI_LAYER_RECORD_BUILT"
python3 -I "$HERE/layer-record.py" "$ROOT_DIR" --profile "$PROFILE" --target "${IYAKKI_LAYER_RECORD_TARGET:-x86_64-unknown-linux-musl}" \
  --version "$IYAKKI_VERSION" --repo "$REPO" --host-class "${IYAKKI_HOST_CLASS:-build}" "$@" >/dev/null
[ -s "$ROOT_DIR/etc/iyakki/layers.json" ] || { echo "layer-record-wire: no record was written" >&2; exit 1; }
cp "$ROOT_DIR/etc/iyakki/layers.json" "$OUT.tmp" && mv "$OUT.tmp" "$OUT"
