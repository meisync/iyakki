#!/usr/bin/env bash
# F-BROW-106: checks (no build, no board) that the engine layer's recipe is wired: the scripts exist and are valid shell, the aarch64
# build script refuses any host that cannot build it, the optional V3D driver is a fragment of its own that is never on by default,
# and the graphics marker names every driver that was built in.
#   dist/buildroot/test-engine-layer.sh        exit 0 = all present, 1 = a piece is missing (the message names it)
# Written BEFORE the scripts: the first run failed with "missing: dist/webview/make-engine-layer.sh".
set -u
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
bad=0
need() { # need FILE PATTERN WHY
  if [ ! -f "$1" ]; then echo "missing: ${1#$ROOT/}"; bad=1; return; fi
  grep -Eq -- "$2" "$1" || { echo "missing in ${1#$ROOT/}: $3"; bad=1; }
}
W="$ROOT/dist/webview"
for s in "$W/make-engine-layer.sh" "$W/build-engine-aarch64.sh"; do
  if [ ! -f "$s" ]; then echo "missing: ${s#$ROOT/}"; bad=1; continue; fi
  sh -n "$s" || { echo "not valid shell: ${s#$ROOT/}"; bad=1; }
done
need "$W/make-engine-layer.sh" 'make-engine-layer\.py' "the archive is made by make-engine-layer.py"
need "$W/make-engine-layer.sh" 'engine-layer build' "the archive is checked and signed by iyakki engine-layer build"
need "$W/make-engine-layer.sh" '--key-file' "the store key comes from a file named at run time"
need "$W/build-engine-aarch64.sh" 'rpi5web' "the engine is the rpi5web build"
need "$W/build-engine-aarch64.sh" 'build\.sh" rpi5 ' "the base is the rpi5 build of the same tree"
need "$W/build-engine-aarch64.sh" 'aarch64' "it names the architecture it builds"
# it must refuse where it cannot work, before anything is built: a host that is not aarch64 Linux, and an x86_64 gate machine
if [ -f "$W/build-engine-aarch64.sh" ]; then
  out=$(IYAKKI_FAKE_UNAME="Linux x86_64" sh "$W/build-engine-aarch64.sh" --version 1 2>&1); rc=$?
  [ "$rc" = 3 ] && echo "$out" | grep -q 'aarch64 Linux' || { echo "build-engine-aarch64.sh must refuse an x86_64 host with status 3 (got $rc: $out)"; bad=1; }
  out=$(IYAKKI_FAKE_UNAME="Darwin arm64" sh "$W/build-engine-aarch64.sh" --version 1 2>&1); rc=$?
  [ "$rc" = 3 ] && echo "$out" | grep -q 'Linux' || { echo "build-engine-aarch64.sh must refuse macOS itself with status 3 (got $rc: $out)"; bad=1; }
  out=$(IYAKKI_FAKE_UNAME="Linux aarch64" sh "$W/build-engine-aarch64.sh" 2>&1); rc=$?
  [ "$rc" = 2 ] || { echo "build-engine-aarch64.sh without --version must end with status 2 (got $rc: $out)"; bad=1; }
fi
# the Pi's own graphics driver: a fragment of its own, on only by WEB_V3D=1, and the marker says so
V="$HERE/configs/iyakki_web_rpi5_v3d.fragment"
need "$V" '^BR2_PACKAGE_MESA3D_GALLIUM_DRIVER_V3D=y' "the V3D driver"
need "$V" 'F-BROW-110' "the row id is named in the fragment"
B="$HERE/build.sh"
need "$B" 'WEB_V3D' "build.sh does not know WEB_V3D"
need "$B" 'iyakki_web_rpi5_v3d\.fragment' "build.sh does not append the V3D fragment"
need "$B" 'WEB_V3D.*rpi5web|rpi5web.*WEB_V3D' "build.sh does not keep WEB_V3D to rpi5web"
need "$B" 'IYAKKI_WEB_V3D' "build.sh does not tell the post-build script about V3D"
if grep -Eq '^BR2_PACKAGE_MESA3D_GALLIUM_DRIVER_V3D=y' "$HERE/configs/iyakki_web_rpi5.fragment" 2>/dev/null; then echo "V3D must not be on by default"; bad=1; fi
P="$HERE/board/iyakki-web/web-post-build.sh"
need "$P" 'IYAKKI_WEB_V3D' "the graphics marker does not name the V3D driver"
# the marker line by itself: every combination gives the words the shell reads (webengine.rs force_software_gl)
line=$(grep -E 'web-gl-drivers"?$' "$P" | grep -E 'IYAKKI_WEB' | head -1)
if [ -n "$line" ]; then
  t=$(mktemp -d); mkdir -p "$t/usr/share/iyakki"
  for c in "0 0 software" "1 0 intel" "0 1 software v3d" "1 1 intel v3d"; do
    set -- $c; i=$1; v=$2; shift 2; want="$*"
    ( TARGET_DIR="$t" IYAKKI_WEB_INTEL_GL=$i IYAKKI_WEB_V3D=$v; eval "$line" )
    got=$(cat "$t/usr/share/iyakki/web-gl-drivers")
    [ "$got" = "$want" ] || { echo "marker for intel=$i v3d=$v is '$got', expected '$want'"; bad=1; }
  done
  rm -rf "$t"
else
  echo "missing in ${P#$ROOT/}: the line that writes web-gl-drivers"; bad=1
fi
[ "$bad" = 0 ] && echo "engine layer: the scripts, the refusals, the V3D fragment and the marker are all present"
exit "$bad"
