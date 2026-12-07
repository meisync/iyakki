#!/bin/sh
# Tests of build-usbwrite-windows.sh with fakes only (a fake mingw linker and a fake cargo on PATH). F-SDK-9952a.
# Run: sh dist/release/test-build-usbwrite-windows.sh
. "$(dirname "$0")/release-test-lib.sh"
B="$HERE/build-usbwrite-windows.sh"
mkdir -p "$TMP/fb" "$TMP/nolink"
# a fake cargo: writes $FAKE_EXE_BODY as the program and logs its arguments and the linker it was given
cat > "$TMP/fb/cargo" <<'CG'
#!/bin/sh
echo "$*" >> "$CARGO_LOG"
echo "linker=$CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER flags=$CARGO_ENCODED_RUSTFLAGS$RUSTFLAGS" >> "$CARGO_LOG"
d="${CARGO_TARGET_DIR:?}/x86_64-pc-windows-gnu/release"; mkdir -p "$d"
printf '%s' "$FAKE_EXE_BODY" > "$d/iyakki-usbwrite.exe"
CG
chmod 755 "$TMP/fb/cargo"
printf '#!/bin/sh\nexit 0\n' > "$TMP/fb/x86_64-w64-mingw32-gcc"; chmod 755 "$TMP/fb/x86_64-w64-mingw32-gcc"
# a fake rustup that says the target is installed
printf '#!/bin/sh\necho x86_64-pc-windows-gnu\n' > "$TMP/fb/rustup"; chmod 755 "$TMP/fb/rustup"
export CARGO_LOG="$TMP/cargo.log" IYAKKI_PUBLIC_DENYLIST="$TMP/nodeny"
: > "$CARGO_LOG"
SYS="/usr/bin:/bin"

run() { PATH="$TMP/fb:$SYS" CARGO_TARGET_DIR="$TMP/tgt" FAKE_EXE_BODY="$BODY" sh "$B" "$@"; }

BODY="$(printf 'MZ\220\000 a windows program')"
check "dry run prints the cargo line and builds nothing" sh -c "PATH='$TMP/fb:$SYS' sh '$B' --out '$TMP/o1.exe' --dry-run | grep -q 'x86_64-pc-windows-gnu' && test ! -e '$TMP/o1.exe' && test ! -s '$CARGO_LOG'"
check "dry run says the file is not scanned by an antivirus program" sh -c "PATH='$TMP/fb:$SYS' sh '$B' --out '$TMP/o1.exe' --dry-run | grep -qi 'not scanned by an antivirus'"
check_not "no mingw linker: refused" env PATH="$TMP/nolink:$SYS" sh "$B" --out "$TMP/o2.exe"
PATH="$TMP/nolink:$SYS" sh "$B" --out "$TMP/o2.exe" > "$TMP/r2.txt" 2>&1
check "the refusal names the linker and says nothing was installed" sh -c "grep -q 'x86_64-w64-mingw32-gcc' '$TMP/r2.txt' && grep -qi 'nothing was installed' '$TMP/r2.txt'"
check_not "no output path: refused" env PATH="$TMP/fb:$SYS" sh "$B"
check "a build with the fake tools makes the program" run --out "$TMP/o3.exe"
check "it is the program the fake cargo wrote" sh -c "head -c 2 '$TMP/o3.exe' | grep -q MZ"
check "cargo got the Windows target, release, the usbwrite package and --locked" sh -c "grep -q -- '--target x86_64-pc-windows-gnu' '$CARGO_LOG' && grep -q -- '--release' '$CARGO_LOG' && grep -q -- '-p iyakki-usbwrite' '$CARGO_LOG' && grep -q -- '--locked' '$CARGO_LOG'"
check "the linker is the mingw one and the source paths are remapped" sh -c "grep -q 'linker=x86_64-w64-mingw32-gcc' '$CARGO_LOG' && grep -q 'remap-path-prefix' '$CARGO_LOG'"
BODY="not a windows program"
rm -f "$TMP/o4.exe"
check_not "a result that is not a Windows program (no MZ) is refused" run --out "$TMP/o4.exe"
check "and nothing is left at the output path" test ! -e "$TMP/o4.exe"
BODY="$(printf 'MZ\220\000 built in %s/work' "$HOME")"
rm -f "$TMP/o5.exe"
check_not "a program that carries the builder's home path is refused by the personal scan" run --out "$TMP/o5.exe"
check "and nothing is left at that output path" test ! -e "$TMP/o5.exe"
check_not "an existing output file is not overwritten" run --out "$TMP/o3.exe"
done_tests
