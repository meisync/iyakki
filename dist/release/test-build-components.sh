#!/bin/sh
# Tests of build-components.sh with small fake layer files. No network, no key.
# Run: sh dist/release/test-build-components.sh
. "$(dirname "$0")/release-test-lib.sh"
BC="$HERE/build-components.sh"
L="$TMP/layers"; mkdir -p "$L"
printf 'kernel bytes\n' > "$L/kernel"; printf 'boot bytes\n' > "$L/boot"; printf 'base bytes\n' > "$L/base"; printf 'core bytes\n' > "$L/core"
bc() { sh "$BC" --version "$VER" --arch x86_64 --layers "$L" "$@"; }
check "makes the components file and the blobs" bc --out "$TMP/o1" --built-from abc123
J="$TMP/o1/iyakki-$VER-components-x86_64.json"
check "the file is named iyakki-VERSION-components-ARCH.json" test -f "$J"
KSHA="$(sha256sum "$L/kernel" 2>/dev/null | cut -d' ' -f1)"; [ -n "$KSHA" ] || KSHA="$(shasum -a 256 "$L/kernel" | cut -d' ' -f1)"
check "each blob is named by its own SHA-256 and holds the layer" cmp "$L/kernel" "$TMP/o1/iyakki-blob-$KSHA"
check "four blobs and the components file, nothing else" sh -c "[ \$(ls '$TMP/o1' | wc -l) -eq 5 ] && [ \$(ls '$TMP/o1' | grep -c '^iyakki-blob-') -eq 4 ]"
if command -v python3 >/dev/null 2>&1; then
  check "the file is JSON in the documented shape (v, release, components with every field the device reads)" python3 -I - "$J" "$VER" <<'PY'
import json, sys, os
d = json.load(open(sys.argv[1]))
assert d["v"] == 1 and d["release"] == {"version": sys.argv[2], "variant": "pc"}
names = [c["component"] for c in d["components"]]
assert names == ["kernel", "boot", "base", "core"], names
for c in d["components"]:
    assert set(c) == {"component", "version", "sha256", "size", "requires", "channel", "built_from", "delta", "install_path", "added"}, c
    assert c["version"] == sys.argv[2] and c["channel"] == "release" and c["built_from"] == "abc123" and c["delta"] == [] and c["install_path"] == ""
    b = os.path.join(os.path.dirname(sys.argv[1]), "iyakki-blob-" + c["sha256"])
    assert os.path.getsize(b) == c["size"] > 0
PY
fi
# one component alone, with its own version
mkdir -p "$TMP/one"; printf 'core only\n' > "$TMP/one/core"
check "one layer alone makes one entry with its own version" sh "$BC" --version "$VER" --arch aarch64 --layers "$TMP/one" --out "$TMP/o2" --component-version core=1108
check "and says the architecture in the file name" test -f "$TMP/o2/iyakki-$VER-components-aarch64.json"
check "and its own version is in the file" grep -q '"component":"core","version":"1108"' "$TMP/o2/iyakki-$VER-components-aarch64.json"
# the same bytes in two layers are one blob
mkdir -p "$TMP/twin"; printf 'same\n' > "$TMP/twin/boot"; printf 'same\n' > "$TMP/twin/base"
sh "$BC" --version "$VER" --arch x86_64 --layers "$TMP/twin" --out "$TMP/o3" >/dev/null
check "two layers with the same bytes share one blob" sh -c "[ \$(ls '$TMP/o3' | grep -c '^iyakki-blob-') -eq 1 ]"
# kernel layer: no default place, so it must say; never in the person's data
mkdir -p "$TMP/kl"; printf 'kl\n' > "$TMP/kl/kernel-layer"
check_not "a kernel layer without its install path is refused" sh "$BC" --version "$VER" --arch x86_64 --layers "$TMP/kl" --out "$TMP/o4"
check "a kernel layer with its install path is made" sh "$BC" --version "$VER" --arch x86_64 --layers "$TMP/kl" --out "$TMP/o5" --kernel-layer-path /usr/lib/iyakki/kernel-layer
check "and the path is in the file" grep -q '"install_path":"/usr/lib/iyakki/kernel-layer"' "$TMP/o5/iyakki-$VER-components-x86_64.json"
check_not "an install path in the data volume is refused" sh "$BC" --version "$VER" --arch x86_64 --layers "$TMP/kl" --out "$TMP/o6" --kernel-layer-path /var/lib/iyakki/vault/x
# refusals: nothing is dropped or written without a word
mkdir -p "$TMP/odd"; printf 'x\n' > "$TMP/odd/core"; printf 'y\n' > "$TMP/odd/notes.txt"
check_not "a file that is not a component is refused" sh "$BC" --version "$VER" --arch x86_64 --layers "$TMP/odd" --out "$TMP/o7"
check "and the refusal names it" sh -c "sh '$BC' --version '$VER' --arch x86_64 --layers '$TMP/odd' --out '$TMP/o7' 2>&1 | grep -q notes.txt"
mkdir -p "$TMP/empty"; : > "$TMP/empty/core"
check_not "an empty layer is refused" sh "$BC" --version "$VER" --arch x86_64 --layers "$TMP/empty" --out "$TMP/o8"
mkdir -p "$TMP/none"
check_not "a folder with no layers is refused" sh "$BC" --version "$VER" --arch x86_64 --layers "$TMP/none" --out "$TMP/o9"
check_not "an unknown architecture is refused" sh "$BC" --version "$VER" --arch riscv --layers "$L" --out "$TMP/o10"
check_not "a bad version is refused" sh "$BC" --version "v1;x" --arch x86_64 --layers "$L" --out "$TMP/o11"
check_not "an output folder that is not empty is refused" sh "$BC" --version "$VER" --arch x86_64 --layers "$L" --out "$TMP/o1"
check_not "an unknown option is refused" sh "$BC" --version "$VER" --arch x86_64 --layers "$L" --out "$TMP/o12" --frobnicate
check_not "a refused run leaves no output folder content" sh -c "ls '$TMP/o10' '$TMP/o11' 2>/dev/null | grep -q ."
# the layers are not changed
check "the layer files are untouched" sh -c "[ \"\$(cat '$L/kernel')\" = 'kernel bytes' ]"
done_tests
