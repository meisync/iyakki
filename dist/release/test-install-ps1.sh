#!/bin/sh
# Tests of install.ps1 (F-SDK-9952). Two groups:
#  1. checks that need no PowerShell: the rules of install.sh are in the script (signature never skipped silently, the disk comes only from the person's typed answer, no yes flag,
#     the list runs before the question), the public key equals the published one, the version stamp works;
#  2. a run in PowerShell (pwsh) with a made-up key, a file:// release folder made by stage-release.sh and a fake writer. If pwsh is missing, group 2 prints SKIP and says so:
#     it is NOT counted as passed. Run: sh dist/release/test-install-ps1.sh
. "$(dirname "$0")/release-test-lib.sh"
PS1F="$HERE/install.ps1"; STAGE="$HERE/stage-release.sh"
check "install.ps1 exists" test -s "$PS1F"
# 1. static rules
PSKEY="$(sed -n 's/^\$DefaultPubKey = "\([0-9a-f]*\)".*/\1/p' "$PS1F")"
SHKEY="$(sed -n 's/^DEFAULT_PUBKEY="\([0-9a-f]*\)".*/\1/p' "$HERE/install.sh")"
PUBREL="$(grep -v '^[[:space:]]*#' "$HERE/../../legal/downloads-manifest.pub" | tr -d ' \t\r\n' | head -c 64)"
check "the public key in install.ps1 is 64 hex characters" test "${#PSKEY}" -eq 64
check "the key in install.ps1 equals the one in install.sh" test "$PSKEY" = "$SHKEY"
check "the key in install.ps1 equals legal/downloads-manifest.pub" test "$PSKEY" = "$PUBREL"
check "the version stamp line is there" grep -q '^\$DefaultVersion = "@VERSION@"' "$PS1F"
sed "s/@VERSION@/$VER/g" "$PS1F" > "$TMP/stamped.ps1"
check "stamping fills the version and leaves the unstamped guard" sh -c "grep -q 'DefaultVersion = \"$VER\"' '$TMP/stamped.ps1' && grep -q '\"@\" + \"VERSION@\"' '$TMP/stamped.ps1'"
check "a bad signature stops the install" grep -q 'does NOT match the public key: stopping, nothing was written' "$PS1F"
check "the signature check is skipped only by -NoVerify or IYAKKI_NO_VERIFY, and says so" sh -c "grep -q 'if (\$NoVerifyOn)' '$PS1F' && grep -q 'WARNING: the signature of SHA256SUMS is NOT being checked' '$PS1F'"
check "nothing else switches the signature check off" sh -c "[ \$(grep -c 'NoVerifyOn' '$PS1F') -eq 2 ]"
check "the disk name is read from the person with Read-Host" grep -q '= Read-Host "Type the name of the disk to ERASE' "$PS1F"
check "an empty answer writes nothing" grep -q 'no disk named: nothing was written' "$PS1F"
check "the writer gets exactly the image and the typed name" grep -q '^& \$Writer write \$Image \$disk$' "$PS1F"
check_not "no yes flag is ever passed to the writer" grep -Eq -- '--yes| -y |--allow-non-removable|--force' "$PS1F"
check "the list runs before the question" sh -c "[ \$(grep -n '^& \$Writer list' '$PS1F' | cut -d: -f1) -lt \$(grep -n 'Read-Host' '$PS1F' | cut -d: -f1) ]"
check "the sums are checked before the writer runs" sh -c "[ \$(grep -n 'does not match SHA256SUMS: stopping' '$PS1F' | head -1 | cut -d: -f1) -lt \$(grep -n '^& \$Writer write' '$PS1F' | cut -d: -f1) ]"
check_not "the script never reads or prints a password" grep -qi 'password\|SecureString\|Get-Credential' "$PS1F"
check "the Windows writer file name is the one stage-release.sh stages" sh -c "grep -q 'iyakki-usbwrite-\$Version-windows-x86_64.exe' '$PS1F' && grep -q 'iyakki-usbwrite-\$VER-windows-x86_64.exe' '$STAGE'"

# 2. a run in PowerShell
PWSH="$(command -v pwsh || true)"
if [ -z "$PWSH" ]; then
  echo "SKIP the PowerShell run: pwsh is not installed here. The Ed25519 check and the download flow of install.ps1 were NOT run by this script."
  done_tests; exit $?
fi
mkimages "$TMP/img"; mkkey; mkpub; mkgh
printf 'MZ fake windows writer\n' > "$TMP/uw.exe"
IYAKKI_PART_BYTES=300 IYAKKI_RELEASE_KEY="$KEY" sh "$STAGE" --tag "$TAG" --images "$TMP/img" --usbwrite "$UW" --install "$INS" --usbwrite-windows "$TMP/uw.exe" --install-ps1 "$PS1F" --out "$TMP/rel/$TAG" >/dev/null 2>&1
check "the release folder was staged with install.ps1" test -s "$TMP/rel/$TAG/install.ps1"
# the RFC 8032 vector through the functions alone
check "the known signature verifies in PowerShell" env IYAKKI_PS_LIBONLY=1 "$PWSH" -NoProfile -Command ". '$PS1F'; if (-not (Test-Ed25519 '$PUB' '$SIG_ONEBYTE' ([byte[]](0x72)))) { exit 1 }"
check_not "a changed message does not verify in PowerShell" env IYAKKI_PS_LIBONLY=1 "$PWSH" -NoProfile -Command ". '$PS1F'; if (-not (Test-Ed25519 '$PUB' '$SIG_ONEBYTE' ([byte[]](0x73)))) { exit 1 }"
cat > "$TMP/fake-usbwrite" <<'FU'
#!/bin/sh
echo "$*" >> "$UW_LOG"
case "$1" in list) echo "PhysicalDrive9  16 GB  FAKE STICK" ;; write) cmp -s "$2" "$UW_EXPECT" && echo "image matches" >> "$UW_LOG" ;; esac
exit 0
FU
chmod 755 "$TMP/fake-usbwrite"
export UW_LOG="$TMP/uw.log" UW_EXPECT="$TMP/img/iyakki-$VER-x86_64-lean.img.zst"
psinst() { # psinst DISKINPUT ARGS...
  disk="$1"; shift; : > "$UW_LOG"
  printf '%s\n' "$disk" | IYAKKI_RELEASE_BASE="file://$TMP/rel" IYAKKI_PUBKEY="$PUBK" IYAKKI_WORKDIR="$TMP/work" IYAKKI_USBWRITE="$TMP/fake-usbwrite" \
    "$PWSH" -NoProfile -File "$TMP/rel/$TAG/install.ps1" "$@" > "$TMP/psinst.txt" 2>&1; }
rm -rf "$TMP/work"; PUBK="$PUBF"; psinst PhysicalDrive9 x86_64 "$VER"; rc=$?
check "the install with a good signature succeeds" test $rc = 0
check "the signature was checked" grep -qi 'signature ok' "$TMP/psinst.txt"
check "list ran first" sh -c "[ \"\$(head -1 '$UW_LOG')\" = list ]"
check "write got the joined image and the typed disk" grep -q "^write .*iyakki-$VER-x86_64-lean.img.zst PhysicalDrive9\$" "$UW_LOG"
check "the joined image equals the original" grep -q 'image matches' "$UW_LOG"
rm -rf "$TMP/work"; psinst "" x86_64 "$VER"
check_not "an empty answer writes nothing" grep -q '^write ' "$UW_LOG"
PUBK="$TMP/wrong.pub"; printf '%s\n' 0000000000000000000000000000000000000000000000000000000000000001 > "$PUBK"
rm -rf "$TMP/work"; psinst PhysicalDrive9 x86_64 "$VER"; rc=$?
check "a key that does not match stops the install" test $rc != 0
check_not "and nothing is written" grep -q '^write ' "$UW_LOG"
done_tests
