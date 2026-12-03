#!/usr/bin/env bash
# Test: the shipped extlinux.conf, and an old one without fdt lines run through ensure-extlinux-fdt.sh, give every entry but "iyakki" an fdt line.
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"; T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
SRC="$HERE/../buildroot/board/iyakki-kv260/extlinux.conf"
fail() { echo "FAIL: $*" >&2; exit 1; }
chk() { awk '$1=="label"{l=$2} $1=="fdt"{h[l]=1} $1=="label"{all[$2]=1} END{for(k in all) if(k!="iyakki" && !h[k]){print k; bad=1} exit bad}' "$1"; }
chk "$SRC" || fail "shipped extlinux.conf has an entry without fdt"
"$HERE/ensure-extlinux-fdt.sh" --check "$SRC" || fail "default entry of the shipped file has no fdt"
awk '$1!="fdt"' "$SRC" > "$T/old.conf"; sed -i 's/^default .*/default iyakki-ssh/' "$T/old.conf"
"$HERE/ensure-extlinux-fdt.sh" --check "$T/old.conf" && fail "check passed an old file without fdt"
"$HERE/ensure-extlinux-fdt.sh" "$T/old.conf"
"$HERE/ensure-extlinux-fdt.sh" --check "$T/old.conf" || fail "default still without fdt after the fix"
grep -c '^  fdt ' "$T/old.conf" | grep -qx 5 || fail "expected 5 fdt lines (all but iyakki), got $(grep -c '^  fdt ' "$T/old.conf")"
awk '$1=="label"{l=$2} $1=="fdt"&&l=="iyakki"{exit 1}' "$T/old.conf" || fail "iyakki got an fdt"
cp "$T/old.conf" "$T/again.conf"; "$HERE/ensure-extlinux-fdt.sh" "$T/again.conf"; cmp "$T/old.conf" "$T/again.conf" || fail "not idempotent"
echo "test-extlinux-fdt: ok"
