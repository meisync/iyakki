#!/bin/sh
# Make the component update files of a release from the finished layer outputs of a build (F-UPD-38, D-GH-UPDATE-1).
#
#   sh dist/release/build-components.sh --version 0.1.0-alpha.16 --arch x86_64 --layers DIR --out OUTDIR
#        [--variant pc] [--built-from COMMIT] [--component-version COMPONENT=VERSION]... [--kernel-layer-path /absolute/path]
#
#   --layers   a folder with the finished files, named by component (at least one): kernel (the bzImage), boot (the start RAM disk),
#              base (the root image, root.sfs), core (the iyakki program), kernel-layer (needs --kernel-layer-path: it has no default place).
#              Any other file name in the folder is refused, so nothing is dropped without a word.
#   --out      an empty or new folder; it gets iyakki-VERSION-components-ARCH.json and one iyakki-blob-SHA256 per distinct file (named by its own
#              SHA-256), the folder `stage-release.sh --components` takes. The format is in docs/development/GITHUB-RELEASE-UPDATES.md.
#   --component-version  the version of one component when it differs from the release version (digits and dots, optional -pre)
#
# Whole files only: no delta is made here (a device downloads the whole file; `delta` is written empty). Nothing is signed here:
# stage-release.sh puts every file into the signed SHA256SUMS. Nothing is written outside --out.
set -eu
die() { echo "build-components: $*" >&2; exit 1; }
VER=""; ARCH=""; LAYERS=""; OUT=""; VARIANT="pc"; FROM=""; KLP=""; CV=""
while [ $# -gt 0 ]; do
  case "$1" in
    --version) VER="${2:-}"; shift 2 ;; --arch) ARCH="${2:-}"; shift 2 ;; --layers) LAYERS="${2:-}"; shift 2 ;; --out) OUT="${2:-}"; shift 2 ;;
    --variant) VARIANT="${2:-}"; shift 2 ;; --built-from) FROM="${2:-}"; shift 2 ;; --kernel-layer-path) KLP="${2:-}"; shift 2 ;;
    --component-version) CV="$CV ${2:-}"; shift 2 ;;
    *) die "unknown option $1" ;;
  esac
done
[ -n "$VER" ] && [ -n "$ARCH" ] && [ -n "$LAYERS" ] && [ -n "$OUT" ] || die "--version, --arch, --layers and --out are required"
valid_version() { printf '%s' "$1" | grep -Eq '^[0-9]+(\.[0-9]+)*(-[A-Za-z0-9.-]+)?$' && [ "${#1}" -le 32 ]; }
valid_version "$VER" || die "the version $VER is digits and dots with an optional -pre part"
case "$ARCH" in x86_64|aarch64) ;; *) die "the architecture is x86_64 or aarch64 (as uname -m says), not $ARCH" ;; esac
printf '%s' "$VARIANT" | grep -Eq '^[A-Za-z0-9_-]{1,24}$' || die "the variant is 1 to 24 letters, digits, dashes"
[ -z "$FROM" ] || printf '%s' "$FROM" | grep -Eq '^[A-Za-z0-9._-]{1,64}$' || die "--built-from is a commit id"
[ -d "$LAYERS" ] || die "no layers folder $LAYERS"
if [ -e "$OUT" ]; then [ -d "$OUT" ] && [ -z "$(ls -A "$OUT")" ] || die "$OUT is not empty"; fi

sha() { if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi; }
# the install path of a component's file ("" means the device's default for that component)
path_of() {
  case "$1" in
    kernel-layer) [ -n "$KLP" ] || die "kernel-layer needs --kernel-layer-path (it has no default place)"
      printf '%s' "$KLP" | grep -Eq '^/([A-Za-z0-9._+~@-]+/){0,10}[A-Za-z0-9._+~@-]+$' || die "--kernel-layer-path is a plain absolute path"
      case "$KLP" in /var/lib/iyakki|/var/lib/iyakki/*|/home/*|/mnt/data/*|/data/*|/root/*) die "--kernel-layer-path $KLP is in your data; an update never writes there" ;; esac
      printf '%s' "$KLP" ;;
    *) printf '' ;;
  esac
}
version_of() {
  for kv in $CV; do case "$kv" in "$1"=*) v="${kv#*=}"; valid_version "$v" || die "the version $v of $1 is digits and dots with an optional -pre part"; printf '%s' "$v"; return ;; esac; done
  printf '%s' "$VER"
}
for kv in $CV; do
  case "$kv" in kernel=*|boot=*|base=*|core=*|kernel-layer=*) ;; *) die "--component-version $kv: the components are kernel, boot, base, core, kernel-layer" ;; esac
done
# refuse a file that is not a component, and an empty or missing one
N=0
for f in "$LAYERS"/*; do
  [ -e "$f" ] || continue
  b="$(basename "$f")"
  case "$b" in kernel|boot|base|core|kernel-layer) ;; *) die "unexpected file in the layers folder: $b (the components are kernel, boot, base, core, kernel-layer)" ;; esac
  [ -f "$f" ] && [ -s "$f" ] || die "$b is not a file or is empty"
  N=$((N+1))
done
[ "$N" -gt 0 ] || die "$LAYERS holds no layer files"
[ -z "$KLP" ] || [ -f "$LAYERS/kernel-layer" ] || die "--kernel-layer-path is given but there is no kernel-layer file"

mkdir -p "$OUT"
JSON="$OUT/iyakki-$VER-components-$ARCH.json"
printf '{"v":1,"release":{"version":"%s","variant":"%s"},"components":[' "$VER" "$VARIANT" > "$JSON.tmp"
first=1
for c in kernel boot base core kernel-layer; do
  f="$LAYERS/$c"; [ -f "$f" ] || continue
  h="$(sha "$f")"; size="$(wc -c < "$f" | tr -d ' ')"; cv="$(version_of "$c")"; ip="$(path_of "$c")"
  [ -e "$OUT/iyakki-blob-$h" ] || cp "$f" "$OUT/iyakki-blob-$h"
  [ "$(sha "$OUT/iyakki-blob-$h")" = "$h" ] || die "copying $c changed it"
  [ "$first" = 1 ] || printf ',' >> "$JSON.tmp"; first=0
  printf '{"component":"%s","version":"%s","sha256":"%s","size":%s,"requires":{},"channel":"release","built_from":"%s","delta":[],"install_path":"%s","added":0}' "$c" "$cv" "$h" "$size" "$FROM" "$ip" >> "$JSON.tmp"
  echo "  $c $cv $size bytes iyakki-blob-$h"
done
printf ']}\n' >> "$JSON.tmp"
mv "$JSON.tmp" "$JSON"
chmod 644 "$OUT"/*
echo "wrote $JSON ($N component(s)); stage it with: stage-release.sh --components $OUT"
