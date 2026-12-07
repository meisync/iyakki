#!/usr/bin/env bash
# F-SDK-2463 / F-SDK-5801: checks (no build, no board) that the aarch64 "rpi5web" recipe is wired: the fragment exists and carries the pieces of the
# full web engine for a Pi 5, build.sh knows the variant and refuses the x86-only options for it, and the Pi image script takes the web userland.
#   dist/buildroot/test-rpi5web.sh        exit 0 = all present, 1 = a piece is missing (the message names it)
# Written BEFORE the fragment and the build.sh change: the first run failed with "missing: dist/buildroot/configs/iyakki_web_rpi5.fragment".
set -u
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
bad=0
need() { # need FILE PATTERN WHY
  if [ ! -f "$1" ]; then echo "missing: ${1#$ROOT/}"; bad=1; return; fi
  grep -Eq -- "$2" "$1" || { echo "missing in ${1#$ROOT/}: $3"; bad=1; }
}
FR="$HERE/configs/iyakki_web_rpi5.fragment"
need "$FR" '^BR2_PACKAGE_MESA3D_GALLIUM_DRIVER_LLVMPIPE=y|^# llvmpipe is already' "software rendering (llvmpipe) stays the renderer; V3D is later"
need "$FR" '^# BR2_PACKAGE_MESA3D_GALLIUM_DRIVER_RADEONSI is not set' "no AMD GPU driver on a Pi (saves build time)"
need "$FR" '^# BR2_PACKAGE_MESA3D_GALLIUM_DRIVER_V3D' "the V3D line is present as a comment (GPU later), never on by default"
need "$FR" 'F-SDK-2463' "the row id is named in the fragment"
if grep -Eq '^BR2_PACKAGE_MESA3D_GALLIUM_DRIVER_V3D=y' "$FR" 2>/dev/null; then echo "V3D must not be on by default in $FR"; bad=1; fi
B="$HERE/build.sh"
need "$B" 'rpi5web' "build.sh does not know the rpi5web variant"
need "$B" 'iyakki_web_rpi5\.fragment' "build.sh does not append the Pi 5 web fragment"
need "$B" 'iyakki_web\.fragment' "build.sh does not append the generic web fragment"
need "$B" 'rpi5web.*aarch64 only|aarch64 only.*rpi5web' "build.sh does not refuse rpi5web on x86_64"
need "$B" 'WEB_IRIS.*rpi5web|rpi5web.*WEB_IRIS' "build.sh does not refuse the Intel options for rpi5web"
# the helper package and the engine pieces the generic web fragment names must still be there (the Pi recipe appends it)
need "$HERE/configs/iyakki_web.fragment" '^BR2_PACKAGE_WPEWEBKIT=y' "WPE WebKit"
need "$HERE/configs/iyakki_web.fragment" '^BR2_PACKAGE_IYAKKI_WEBVIEW_HELPER=y' "the helper package"
# the Pi image script takes any finished aarch64 build's images/ as --userland: the web build is passed the same way
need "$ROOT/dist/rpi/make-pi-image.sh" '--userland' "make-pi-image.sh takes --userland"
need "$ROOT/dist/rpi/make-pi-image.sh" 'webview-helper' "make-pi-image.sh checks or reports the web helper in the userland"
# F-BOOTARM-06: the Pi image script can take its boot texts from the board table's generator and refuses a disagreement
need "$ROOT/dist/rpi/make-pi-image.sh" '--board-cfg' "make-pi-image.sh has no --board-cfg option"
need "$ROOT/dist/rpi/make-pi-image.sh" 'board-cfg and iyakki-usb disagree' "make-pi-image.sh does not refuse a generator disagreement"
[ "$bad" = 0 ] && echo "rpi5web: the fragment, the build.sh variant and the image script hook are all present"
exit "$bad"
