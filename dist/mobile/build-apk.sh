#!/bin/sh
# Build the IYAKKI mobile client for Android as an installable, debug-signed APK (EXPERIMENTAL; docs/development/MOBILE-CLIENT-PLAN.md).
#   sh dist/mobile/build-apk.sh --core core.wasm --out OUTDIR [--keystore FILE] [--debuggable]
# Writes OUTDIR/iyakki-mobile-VERSION-debug.apk and its .sha256. No Gradle, no library, no Google Play services: the platform's own
# build tools turn two Java files, a few resources and the app's page into the package. python3 with Pillow draws the icons from the
# IYAKKI emblem (make-icons.py) and takes the station list from the instance's own (make-stations.py).
#
# Build-time tools only, none of them shipped in any IYAKKI image or in the APK: a JDK (javac, keytool) and the Android SDK build tools
# and platform (aapt2, d8, zipalign, apksigner, android.jar), installed by the person from the vendor; point ANDROID_HOME at the SDK.
# The debug key is made on first use next to the output (password "android", as every Android debug key): it only lets a phone install
# the package and take updates built with the same key. It is NOT a release key; a store release needs a key the owner keeps.
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
CORE=""; OUT=""; KS=""; DEBUGGABLE=""
while [ $# -gt 0 ]; do
  case "$1" in
    --core) CORE="$2"; shift 2;;
    --out) OUT="$2"; shift 2;;
    --keystore) KS="$2"; shift 2;;
    --debuggable) DEBUGGABLE="--debug-mode"; shift;;
    *) echo "build-apk: unknown argument $1" >&2; exit 2;;
  esac
done
[ -n "$CORE" ] && [ -f "$CORE" ] || { echo "build-apk: --core FILE is needed (make it with dist/mobile/build-core.sh)" >&2; exit 2; }
[ -n "$OUT" ] || { echo "build-apk: --out DIR is needed (outside the repository)" >&2; exit 2; }
SDK="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}"
[ -n "$SDK" ] && [ -d "$SDK/build-tools" ] || { echo "build-apk: set ANDROID_HOME to an Android SDK with build-tools and a platform" >&2; exit 2; }
BT="$(ls -d "$SDK"/build-tools/* | sort -V | tail -1)"
PLATFORM="$(ls -d "$SDK"/platforms/android-* | sort -V | tail -1)"
JAR="$PLATFORM/android.jar"
for t in "$BT/aapt2" "$BT/d8" "$BT/zipalign" "$BT/apksigner" "$JAR"; do [ -e "$t" ] || { echo "build-apk: $t is missing" >&2; exit 2; }; done
# KI-4994: d8 of build-tools 34 fails on class files made by JDK 21 (a NullPointerException on an inner class). A JDK 17 that is installed
# beside it is used instead; with none the build goes on and may fail at d8.
JMAJOR="$(javac -version 2>&1 | sed 's/[^0-9]*\([0-9]*\).*/\1/')"
if [ "${JMAJOR:-0}" -ge 21 ] 2>/dev/null; then
  for j in /usr/lib/jvm/java-17-openjdk-* /usr/lib/jvm/java-17-*; do
    if [ -x "$j/bin/javac" ]; then PATH="$j/bin:$PATH"; export PATH; echo "build-apk: javac is $JMAJOR; using the JDK 17 at $j (KI-4994)"; break; fi
  done
fi
for t in javac java keytool zip sha256sum python3; do command -v "$t" >/dev/null || { echo "build-apk: $t is not installed" >&2; exit 2; }; done
VERSION="$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml")-experimental"
CODE="$(date -u +%y%m%d%H)"
mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"
KS="${KS:-$OUT/iyakki-mobile-debug.keystore}"
W="$(mktemp -d)"
trap 'rm -rf "$W"' EXIT
mkdir -p "$W/assets/app" "$W/gen" "$W/classes" "$W/dex"
cp "$HERE/app/index.html" "$HERE/app/app.js" "$HERE/app/finder.js" "$HERE/app/vpnprofiles.js" "$HERE/app/computermenu.js" "$HERE/app/computerlist.js" "$HERE/app/waitcount.js" "$HERE/app/viewport.js" "$HERE/app/tapguard.js" "$HERE/app/radio-logic.js" "$HERE/app/qrwallet.js" "$HERE/app/radio.js" "$HERE/app/radio.css" "$HERE/app/watchui.js" "$HERE/app/app.css" "$W/assets/app/"
# the eye on password boxes: one source for the computer's pages and the phone app (crates/iyakki-remote/src/secreteye.js and .css)
cp "$HERE/../../crates/iyakki-remote/src/secreteye.js" "$HERE/../../crates/iyakki-remote/src/secreteye.css" "$W/assets/app/"
cp "$CORE" "$W/assets/app/core.wasm"
# the client engine's renderer for the SDK-drawn Home (F-MOB-42): the same three files a computer serves to its client page, taken from
# their one place in the tree (no second copy is committed)
ENGINE="$ROOT/crates/iyakki-client-engine"
cp "$ENGINE/js/engine.js" "$ENGINE/js/uidisplay.js" "$W/assets/app/"
cp "$ENGINE/assets/iyakki-client-engine.wasm" "$W/assets/app/engine.wasm"
# the launcher icons and the header logo from the IYAKKI emblem, and the station list from the instance's own list
cp -r "$HERE/android/res" "$W/res"
python3 "$HERE/make-icons.py" "$W/res" "$W/assets/app"
python3 "$HERE/make-stations.py" "$W/assets/app/stations.json"
"$BT/aapt2" compile --dir "$W/res" -o "$W/res.zip"
"$BT/aapt2" link -o "$W/base.apk" -I "$JAR" --manifest "$HERE/android/AndroidManifest.xml" --java "$W/gen" -A "$W/assets" \
  --min-sdk-version 29 --target-sdk-version 34 --version-code "$CODE" --version-name "$VERSION" $DEBUGGABLE "$W/res.zip"
# Java 8 class files against the platform's own classes; the options lint is quiet because a new JDK calls "8" old
# the rules that need no phone are tested first, in plain Java (NetPickTest): a failure stops the build
mkdir -p "$W/plain"
javac -nowarn -d "$W/plain" "$HERE/android/src/org/iyakki/mobile/NetPick.java" "$HERE/android/test/NetPickTest.java"
java -cp "$W/plain" org.iyakki.mobile.NetPickTest
javac -nowarn -d "$W/plain" "$HERE/android/src/org/iyakki/mobile/Watch.java" "$HERE/android/test/WatchTest.java"
java -cp "$W/plain" org.iyakki.mobile.WatchTest
# the app's own VPN tunnel (F-MOB-19): the profile reader, and the WireGuard engine against the bytes of the independent reference
node --test "$HERE/test/vpnprofiles.test.mjs" >/dev/null || { echo 'build-apk: the VPN profile list tests failed' >&2; exit 1; }
node --test "$HERE/test/computermenu.test.mjs" "$HERE/test/computerlist.test.mjs" "$HERE/test/waitcount.test.mjs" "$HERE/test/viewport.test.mjs" >/dev/null || { echo 'build-apk: the computer menu tests failed' >&2; exit 1; }
javac -nowarn -d "$W/plain" "$HERE/android/src/org/iyakki/mobile/WgConfig.java" "$HERE/android/test/WgConfigTest.java"
java -cp "$W/plain" org.iyakki.mobile.WgConfigTest
javac -nowarn -d "$W/plain" "$HERE/android/src/org/iyakki/mobile/WgCrypto.java" "$HERE/android/src/org/iyakki/mobile/WgEngine.java" "$HERE/android/test/WgEngineTest.java"
java -cp "$W/plain" org.iyakki.mobile.WgEngineTest "$ROOT/crates/iyakki-wg-engine/tests/data/wg-vectors.txt"
javac -nowarn -Xlint:-options -source 8 -target 8 -bootclasspath "$JAR" -d "$W/classes" $(find "$HERE/android/src" "$W/gen" -name '*.java')
"$BT/d8" --release --min-api 29 --lib "$JAR" --output "$W/dex" $(find "$W/classes" -name '*.class')
(cd "$W/dex" && zip -q -X "$W/base.apk" classes.dex)
"$BT/zipalign" -f -p 4 "$W/base.apk" "$W/aligned.apk"
if [ ! -f "$KS" ]; then
  keytool -genkeypair -keystore "$KS" -storepass android -keypass android -alias iyakki-debug -keyalg RSA -keysize 2048 -validity 10000 \
    -dname "CN=IYAKKI mobile debug, O=IYAKKI" >/dev/null 2>&1
  echo "build-apk: made a debug key at $KS (keep it: updates must be signed with the same key)"
fi
# --debuggable: a build whose web views can be inspected over adb (dist/mobile/emutest.mjs on a real phone); never the one that is handed out
APK="$OUT/iyakki-mobile-$VERSION-debug${DEBUGGABLE:+gable}.apk"
"$BT/apksigner" sign --ks "$KS" --ks-pass pass:android --key-pass pass:android --ks-key-alias iyakki-debug --out "$APK" "$W/aligned.apk"
rm -f "$APK.idsig"
"$BT/apksigner" verify --min-sdk-version 29 "$APK"
(cd "$OUT" && sha256sum "$(basename "$APK")" > "$(basename "$APK").sha256")
"$BT/aapt2" dump badging "$APK" | sed -n '1p;/uses-permission/p;/sdkVersion/p;/targetSdkVersion/p'
ls -l "$APK"
cat "$APK.sha256"
