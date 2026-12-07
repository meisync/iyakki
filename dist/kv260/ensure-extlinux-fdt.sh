#!/usr/bin/env bash
# Gives every extlinux entry of the KV260 card the rev B `fdt` line when it has none, except the entry "iyakki" (the board's own tree, on
# purpose). Without the line U-Boot hands over its own tree and the display probe fails (KI-1031).
#   ensure-extlinux-fdt.sh FILE          rewrite FILE in place
#   ensure-extlinux-fdt.sh --check FILE  exit 1 when the DEFAULT entry has no fdt line (and is not "iyakki"), 0 otherwise
set -eu
if [ "${1:-}" = "--check" ]; then
  awk '/^default /{d=$2} /^label /{l=$2} /^[ \t]*fdt /{has[l]=1} END{ exit !(d=="iyakki" || has[d]) }' "${2:?file}"; exit $?
fi
[ -f "${1:-}" ] || { echo "usage: ensure-extlinux-fdt.sh [--check] FILE" >&2; exit 2; }
awk -v fdt="  fdt /dtb/zynqmp-smk-k26-revA-sck-kv-g-revB.dtb" '
  NR==FNR { if ($1=="label") l=$2; if ($1=="fdt") has[l]=1; next }
  $1=="label" { l=$2 }
  { print }
  $1=="initrd" && l!="iyakki" && !has[l] { print fdt }' "$1" "$1" > "$1.new"
mv "$1.new" "$1"
