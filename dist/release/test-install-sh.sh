#!/bin/sh
# Tests of install.sh with fakes only: a local file:// release folder made by stage-release.sh (fake gh, made-up key),
# a fake iyakki-usbwrite that only logs. Run: sh dist/release/test-install-sh.sh
. "$(dirname "$0")/release-test-lib.sh"
STAGE="$HERE/stage-release.sh"; INSTALL="$HERE/install.sh"
mkimages "$TMP/img"; mkkey; mkpub; mkgh
# the release folder as GitHub serves it: BASE/TAG/assets. install.sh itself is the real file under test.
cp "$INSTALL" "$TMP/install.sh"
IYAKKI_PART_BYTES=300 IYAKKI_RELEASE_KEY="$KEY" sh "$STAGE" --tag "$TAG" --images "$TMP/img" --usbwrite "$UW" --install "$TMP/install.sh" --out "$TMP/rel/$TAG" >/dev/null 2>&1
check "the release folder was staged" test -s "$TMP/rel/$TAG/SHA256SUMS.sig"
BASE="file://$TMP/rel"
# fake usbwrite: logs its arguments; `list` prints a table
cat > "$TMP/fake-usbwrite" <<'FU'
#!/bin/sh
echo "$*" >> "$UW_LOG"
case "$1" in list) echo "sdz  16 GB  FAKE STICK" ;; write) cmp -s "$2" "$UW_EXPECT" && echo "image matches" >> "$UW_LOG" ;; esac
exit 0
FU
chmod 755 "$TMP/fake-usbwrite"
export UW_LOG="$TMP/uw.log"
inst() { # inst DISKINPUT ARGS...  (stdin is the person's typed disk name)
  disk="$1"; shift; : > "$UW_LOG"
  printf '%s\n' "$disk" | IYAKKI_RELEASE_BASE="$BASE" IYAKKI_PUBKEY="$PUBK" IYAKKI_WORKDIR="$TMP/work" IYAKKI_USBWRITE="$TMP/fake-usbwrite" IYAKKI_SUDO=none \
    sh "$TMP/rel/$TAG/install.sh" "$@" > "$TMP/inst.txt" 2>&1; }

UW_EXPECT="$TMP/img/iyakki-$VER-x86_64-lean.img.zst"; export UW_EXPECT
rm -rf "$TMP/work"; PUBK="$PUBF"; inst sdz x86_64 "$VER"; rc=$?
check "x86_64 install with signature succeeds" test $rc = 0
check "list ran first" sh -c "[ \"\$(head -1 '$UW_LOG')\" = list ]"
check "the list was shown to the person" grep -q 'FAKE STICK' "$TMP/inst.txt"
check "write got the joined image and the typed disk" grep -q "^write .*iyakki-$VER-x86_64-lean.img.zst sdz\$" "$UW_LOG"
check "the joined image equals the original" grep -q 'image matches' "$UW_LOG"
check "the signature was checked" grep -qi 'signature ok' "$TMP/inst.txt"
check_not "no yes flag is ever passed" grep -Eq ' -y| --yes' "$UW_LOG"

UW_EXPECT="$TMP/img/iyakki-$VER-pi5.img.zst"
rm -rf "$TMP/work"; PUBK="$PUBF"; inst sdz pi5 "$VER"
check "pi5 picks the pi5 image" grep -q "iyakki-$VER-pi5.img.zst sdz" "$UW_LOG"
UW_EXPECT="$TMP/img/iyakki-$VER-kv260.img.zst"
rm -rf "$TMP/work"; PUBK="$PUBF"; inst sdz kv260 "$VER"
check "kv260 picks the kv260 image" grep -q "iyakki-$VER-kv260.img.zst sdz" "$UW_LOG"
UW_EXPECT="$TMP/img/iyakki-$VER-x86_64-lean.img.zst"

# default version is the stamped one
rm -rf "$TMP/work"; PUBK="$PUBF"; inst sdz x86_64
check "the stamped default version is used" grep -q "iyakki-$VER-x86_64-lean.img.zst sdz" "$UW_LOG"

# --no-verify: says so loudly, still verifies the sums, still asks (the flag may stand anywhere; IYAKKI_NO_VERIFY=1 does the same)
PUBK="$TMP/wrong.pub"; printf '%s\n' 0000000000000000000000000000000000000000000000000000000000000001 > "$TMP/wrong.pub"
rm -rf "$TMP/work"; inst sdz --no-verify x86_64 "$VER"; rc=$?
check "with --no-verify it goes on even with a key that does not match" test $rc = 0
check "with --no-verify it says loudly that the signature was not checked" grep -q 'WARNING: the signature of SHA256SUMS is NOT being checked' "$TMP/inst.txt"
check_not "with --no-verify it does not claim the signature is ok" grep -qi 'signature ok' "$TMP/inst.txt"
check "with --no-verify the write still happened after the typed disk" grep -q "^write .*sdz\$" "$UW_LOG"
rm -rf "$TMP/work"; inst sdz x86_64 "$VER" --no-verify; rc=$?
check "--no-verify after the version works too" test $rc = 0
rm -rf "$TMP/work"; IYAKKI_NO_VERIFY=1 inst sdz x86_64 "$VER"; rc=$?
check "IYAKKI_NO_VERIFY=1 works as the flag" test $rc = 0
check "and warns" grep -q 'NOT being checked' "$TMP/inst.txt"
# BY DEFAULT (no key given, no flag) the key carried in the script is used: this release was signed by a made-up key, so it must be refused
rm -rf "$TMP/work"; : > "$UW_LOG"
printf 'sdz\n' | env -u IYAKKI_PUBKEY IYAKKI_RELEASE_BASE="$BASE" IYAKKI_WORKDIR="$TMP/work" IYAKKI_USBWRITE="$TMP/fake-usbwrite" IYAKKI_SUDO=none sh "$TMP/rel/$TAG/install.sh" x86_64 "$VER" > "$TMP/inst.txt" 2>&1; rc=$?
check "by default a release signed by another key is refused" test $rc != 0
check "and it says the signature does not match" grep -q 'does NOT match' "$TMP/inst.txt"
check_not "and nothing was written" grep -q '^write' "$UW_LOG"
# the same script with the made-up key in place of the carried one: by default it verifies with the carried key and goes on
sed "s/^DEFAULT_PUBKEY=.*/DEFAULT_PUBKEY=\"$PUB\"/" "$TMP/rel/$TAG/install.sh" > "$TMP/install-carried.sh"
rm -rf "$TMP/work"; : > "$UW_LOG"
printf 'sdz\n' | env -u IYAKKI_PUBKEY IYAKKI_RELEASE_BASE="$BASE" IYAKKI_WORKDIR="$TMP/work" IYAKKI_USBWRITE="$TMP/fake-usbwrite" IYAKKI_SUDO=none sh "$TMP/install-carried.sh" x86_64 "$VER" > "$TMP/inst.txt" 2>&1; rc=$?
check "by default the key carried in the script verifies the release" test $rc = 0
check "and says so" grep -q 'signature ok (SHA256SUMS signed by the IYAKKI release key carried in this script)' "$TMP/inst.txt"
# the carried key is the published key, so the two cannot drift
carried="$(sed -n 's/^DEFAULT_PUBKEY="\([0-9a-f]*\)"$/\1/p' "$INSTALL")"
published="$(grep -v '^[[:space:]]*#' "$HERE/../../legal/downloads-manifest.pub" | tr -d ' \t\r\n')"
check "the key carried in install.sh is 64 hex characters" test "${#carried}" = 64
check "the key carried in install.sh equals legal/downloads-manifest.pub" test "$carried" = "$published"

# the person types nothing: nothing is written
rm -rf "$TMP/work"; PUBK="$PUBF"; inst "" x86_64 "$VER"; rc=$?
check "an empty disk name stops" test $rc != 0
check_not "an empty disk name never calls write" grep -q '^write' "$UW_LOG"

# unknown platform
check_not "unknown platform is refused" inst sdz riscv "$VER"
check_not "no platform is refused" inst sdz

# tampering: nothing may reach usbwrite
cp -r "$TMP/rel" "$TMP/rel-bad"; BASE_SAVE="$BASE"; BASE="file://$TMP/rel-bad"
printf 'x' >> "$TMP/rel-bad/$TAG/iyakki-$VER-x86_64-lean.img.zst.part-ab"
rm -rf "$TMP/work"; PUBK="$PUBF"; inst sdz x86_64 "$VER"; rc=$?
check "a changed part is refused" test $rc != 0
check_not "and usbwrite write never ran" grep -q '^write' "$UW_LOG"
cp "$TMP/rel/$TAG/iyakki-$VER-x86_64-lean.img.zst.part-ab" "$TMP/rel-bad/$TAG/"
sed -i '1s/^./Z/' "$TMP/rel-bad/$TAG/SHA256SUMS"
rm -rf "$TMP/work"; PUBK="$PUBF"; inst sdz x86_64 "$VER"; rc=$?
check "a changed SHA256SUMS fails the signature" test $rc != 0
check_not "and usbwrite write never ran (signature)" grep -q '^write' "$UW_LOG"
BASE="$BASE_SAVE"
# a wrong public key
printf '%s\n' 0000000000000000000000000000000000000000000000000000000000000001 > "$TMP/wrong.pub"
rm -rf "$TMP/work"; PUBK="$TMP/wrong.pub"; inst sdz x86_64 "$VER"; rc=$?
check "a wrong public key is refused" test $rc != 0
check_not "and usbwrite write never ran (wrong key)" grep -q '^write' "$UW_LOG"

# --- the writer is picked by the system install.sh runs on (owner 2026-12-04: Mac people run the same script) ---
# a release folder that also holds a macOS writer (added by hand to the draft, so the sums list is extended here; the signature is then not
# checked in these runs: --no-verify)
RELM="$TMP/relm"; rm -rf "$RELM"; cp -r "$TMP/rel" "$RELM"
cp "$TMP/fake-usbwrite" "$RELM/$TAG/iyakki-usbwrite-$VER-macos-universal"
cp "$TMP/fake-usbwrite" "$RELM/$TAG/iyakki-usbwrite-$VER-linux-x86_64"
( cd "$RELM/$TAG" && grep -v 'iyakki-usbwrite' SHA256SUMS > S.new; sha256sum "iyakki-usbwrite-$VER-macos-universal" "iyakki-usbwrite-$VER-linux-x86_64" >> S.new; mv S.new SHA256SUMS )
instw() { # instw OS ARCH DISK ARGS...  : no IYAKKI_USBWRITE, no writer on PATH, a pretended system
  os="$1"; arch="$2"; disk="$3"; shift 3; : > "$UW_LOG"
  printf '%s\n' "$disk" | PATH="$TMP/nowriter:$PATH" IYAKKI_UNAME_S="$os" IYAKKI_UNAME_M="$arch" IYAKKI_RELEASE_BASE="file://$RELM" IYAKKI_NO_VERIFY=1 \
    IYAKKI_WORKDIR="$TMP/work" IYAKKI_SUDO=none sh "$RELM/$TAG/install.sh" "$@" > "$TMP/inst.txt" 2>&1; }
mkdir -p "$TMP/nowriter"
UW_EXPECT="$TMP/img/iyakki-$VER-x86_64-lean.img.zst"
rm -rf "$TMP/work"; instw Darwin arm64 disk4 x86_64 "$VER"; rc=$?
check "on a Mac (Apple Silicon) it downloads the macOS writer" grep -q "downloading iyakki-usbwrite-$VER-macos-universal" "$TMP/inst.txt"
check_not "on a Mac it does not download the Linux writer" grep -q "iyakki-usbwrite-$VER-linux-x86_64" "$TMP/inst.txt"
check "on a Mac the writer ran list and then write with the typed disk" grep -q "^write .*iyakki-$VER-x86_64-lean.img.zst disk4\$" "$UW_LOG"
check "on a Mac the disk prompt gives a Mac example name" grep -q 'for example disk4' "$TMP/inst.txt"
rm -rf "$TMP/work"; instw Darwin x86_64 disk4 x86_64 "$VER"
check "on an Intel Mac it also downloads the macOS writer" grep -q "downloading iyakki-usbwrite-$VER-macos-universal" "$TMP/inst.txt"
rm -rf "$TMP/work"; instw Linux x86_64 sdz x86_64 "$VER"
check "on Linux x86-64 it downloads the Linux writer" grep -q "downloading iyakki-usbwrite-$VER-linux-x86_64" "$TMP/inst.txt"
check "on Linux the disk prompt keeps the sdb example" grep -q 'for example sdb' "$TMP/inst.txt"
rm -rf "$TMP/work"; instw Linux aarch64 sdz pi5 "$VER"; rc=$?
check "on Linux arm64 it stops: there is no writer for that system" test $rc != 0
check "and the message says so in words" grep -qi 'no iyakki-usbwrite for this system' "$TMP/inst.txt"
check_not "and nothing was written" grep -q '^write' "$UW_LOG"
# a Mac has shasum, not sha256sum
rm -rf "$TMP/work"; IYAKKI_FORCE_SHASUM=1 instw Darwin arm64 disk4 x86_64 "$VER"; rc=$?
check "with shasum instead of sha256sum the install still works" test $rc = 0
check "and the image was written through the checked path" grep -q "^write .*disk4\$" "$UW_LOG"
# a Mac's own openssl (LibreSSL) cannot verify Ed25519 raw signatures: with a public key given it must say so and stop, not call the signature wrong
cat > "$TMP/fake-openssl" <<'FO'
#!/bin/sh
case "$1" in pkeyutl) [ "$2" = "-help" ] && { echo "Usage: pkeyutl [options]"; exit 0; }; exit 1 ;; version) echo "LibreSSL 3.3.6" ;; esac
exit 0
FO
chmod 755 "$TMP/fake-openssl"
rm -rf "$TMP/work"; : > "$UW_LOG"
printf 'disk4\n' | IYAKKI_OPENSSL="$TMP/fake-openssl" IYAKKI_UNAME_S=Darwin IYAKKI_UNAME_M=arm64 IYAKKI_RELEASE_BASE="$BASE" IYAKKI_PUBKEY="$PUBF" IYAKKI_WORKDIR="$TMP/work" \
  IYAKKI_USBWRITE="$TMP/fake-usbwrite" IYAKKI_SUDO=none sh "$TMP/rel/$TAG/install.sh" x86_64 "$VER" > "$TMP/inst.txt" 2>&1; rc=$?
check "an openssl that cannot verify Ed25519 stops the install when the signature is to be checked (the default)" test $rc != 0
check "and says the Mac's own openssl cannot do it, not that the signature is wrong" grep -qi 'cannot verify' "$TMP/inst.txt"
check "and says what to do: brew install openssl, or --no-verify knowingly" grep -q 'brew install openssl.*--no-verify' "$TMP/inst.txt"
check_not "and it does not claim the signature does not match" grep -qi 'does NOT match' "$TMP/inst.txt"
check_not "and nothing was written" grep -q '^write' "$UW_LOG"
# found on a real Apple M6 (2026-12-04): macOS's own sha256sum prints "usage" for `-c` without a file name, so the sums must always be given as a file
mkdir -p "$TMP/strictbin"
cat > "$TMP/strictbin/sha256sum" <<'SS'
#!/bin/sh
# like the one on macOS: `-c` needs a file name; `-c -` is not understood either
[ "$1" = "-c" ] && { [ -n "${2:-}" ] && [ "$2" != "-" ] && [ -f "$2" ] || { echo "usage: sha256sum [-bctwz] [files ...]" >&2; exit 1; }; }
exec /usr/bin/sha256sum "$@"
SS
chmod 755 "$TMP/strictbin/sha256sum"
rm -rf "$TMP/work"; : > "$UW_LOG"
printf 'disk4\n' | PATH="$TMP/strictbin:$TMP/nowriter:$PATH" IYAKKI_UNAME_S=Darwin IYAKKI_UNAME_M=arm64 IYAKKI_RELEASE_BASE="file://$RELM" IYAKKI_NO_VERIFY=1 IYAKKI_WORKDIR="$TMP/work" \
  IYAKKI_SUDO=none sh "$RELM/$TAG/install.sh" x86_64 "$VER" > "$TMP/inst.txt" 2>&1; rc=$?
check "a sha256sum that needs a file name for -c (as on macOS) still works" test $rc = 0
check_not "and it never printed the sha256sum usage text" grep -q 'usage: sha256sum' "$TMP/inst.txt"
check "and the writer was started" grep -q "^write .*disk4\$" "$UW_LOG"
# static
check_not "install.sh has no skip-the-question path" grep -Eq 'USBWRITE_TEST_YES| -y\b|--yes' "$INSTALL"
check "install.sh is POSIX sh" sh -n "$INSTALL"
# --- the terminal menu, the confirmation screen and the progress bar (pty-driven; needs python3) ---
if command -v python3 >/dev/null 2>&1; then
  IYAKKI_TUI_BASE="$BASE" IYAKKI_TUI_VER="$VER" IYAKKI_TUI_PUB="$PUBF" IYAKKI_TUI_INSTALL="$TMP/rel/$TAG/install.sh" python3 -I "$HERE/test-install-tui.py" > "$TMP/tui.txt" 2>&1; rc=$?
  grep -E '^(ok|FAIL)' "$TMP/tui.txt" | sed 's/^/tui: /'; [ "$rc" = 0 ] || sed -n '/^FAIL/,$p' "$TMP/tui.txt" | head -40
  check "the pty tests of the menu and the bar all pass" test "$rc" = 0
else
  echo "NOTE: python3 not found: the terminal menu tests were skipped"
fi
done_tests
