#!/bin/sh
# Tests of stage-release.sh, verify-release.sh and release-lib.sh with fakes only (fake gh, made-up key, tiny files).
# Run: sh dist/release/test-stage-release.sh
. "$(dirname "$0")/release-test-lib.sh"
STAGE="$HERE/stage-release.sh"; VERIFY="$HERE/verify-release.sh"
mkimages "$TMP/img"; mkkey; mkpub; mkgh
# run_stage [extra args]: the key comes from KEYVAR (default the good key); output to $TMP/last.txt
run_stage() { IYAKKI_RELEASE_KEY="${KEYVAR-$KEY}" sh "$STAGE" --tag "$TAG" --images "$TMP/img" --usbwrite "$UW" --install "$INS" --out "$TMP/out" "$@" > "$TMP/last.txt" 2>&1; }

# the guard of 2026-12-04: a draft was once signed with release.key although the published key is the downloads-manifest key (users verifying with
# legal/downloads-manifest.pub got "signature does NOT match"). The tool refuses a key whose public half is not the published one.
printf '# a different published key\n%s\n' 0000000000000000000000000000000000000000000000000000000000000001 > "$TMP/other.pub"
check_not "refuses a signing key that is not the published public key" env IYAKKI_RELEASE_PUBKEY="$TMP/other.pub" IYAKKI_RELEASE_KEY="$KEY" sh "$STAGE" --tag "$TAG" --images "$TMP/img" --usbwrite "$UW" --install "$INS" --out "$TMP/og" --dry-run
env IYAKKI_RELEASE_PUBKEY="$TMP/other.pub" IYAKKI_RELEASE_KEY="$KEY" sh "$STAGE" --tag "$TAG" --images "$TMP/img" --usbwrite "$UW" --install "$INS" --out "$TMP/og2" --dry-run > "$TMP/guard.txt" 2>&1
check "and the refusal says which key to use" grep -q 'dlmanifest.key' "$TMP/guard.txt"
check_not "and the refusal never prints the key" grep -q "$SEED" "$TMP/guard.txt"
check "accepts the key whose public half is the published one" env IYAKKI_RELEASE_PUBKEY="$PUBF" IYAKKI_RELEASE_KEY="$KEY" sh "$STAGE" --tag "$TAG" --images "$TMP/img" --usbwrite "$UW" --install "$INS" --out "$TMP/og3" --dry-run
# key refusals: no gh call may happen
unset IYAKKI_RELEASE_KEY
check_not "refuses when IYAKKI_RELEASE_KEY is unset" sh "$STAGE" --tag "$TAG" --images "$TMP/img" --usbwrite "$UW" --install "$INS" --out "$TMP/o1"
KEYVAR="$TMP/nokey"; check_not "refuses when the key file is missing" run_stage
cp "$KEY" "$TMP/open.key"; chmod 644 "$TMP/open.key"
KEYVAR="$TMP/open.key"; check_not "refuses a world-readable key" run_stage
check_not "a refusal never prints the key" grep -q "$SEED" "$TMP/last.txt"
check "no gh call after the refusals" test ! -s "$GHLOG"
KEYVAR="$KEY"

# missing or empty input files
mv "$TMP/img/iyakki-$VER-pi5.img.zst" "$TMP/pi5.save"
check_not "refuses a missing pi5 image" run_stage
check "the missing file is named" grep -q "iyakki-$VER-pi5.img.zst" "$TMP/last.txt"
: > "$TMP/img/iyakki-$VER-pi5.img.zst"
check_not "refuses an empty image" run_stage
mv "$TMP/pi5.save" "$TMP/img/iyakki-$VER-pi5.img.zst"
mv "$TMP/img/iyakki-$VER-legal-info.tar.zst" "$TMP/legal.save"
check_not "refuses without legal-info" run_stage
for p in x86_64 pi5 kv260; do printf 'l\n' > "$TMP/img/iyakki-$VER-$p-legal-info.tar.zst"; done
check "per-image legal-info is accepted" run_stage --dry-run
rm -f "$TMP"/img/iyakki-$VER-*-legal-info.tar.zst; mv "$TMP/legal.save" "$TMP/img/iyakki-$VER-legal-info.tar.zst"
check_not "refuses a bad tag" env IYAKKI_RELEASE_KEY="$KEY" sh "$STAGE" --tag notatag --images "$TMP/img" --usbwrite "$UW" --install "$INS" --out "$TMP/o2"

# a draft with only some platforms (--platforms): the others are not needed, are not in the assets and the notes say so (owner decision 2026-12-04: x86_64 first)
mv "$TMP/img/iyakki-$VER-pi5.img.zst" "$TMP/pi5.save"; mv "$TMP/img/iyakki-$VER-kv260.img.zst" "$TMP/kv.save"
check_not "without --platforms a missing platform is still refused" run_stage --dry-run
check "--platforms x86_64 needs only the x86_64 image" run_stage --dry-run --platforms x86_64
check "the plan lists the x86_64 image" grep -q "iyakki-$VER-x86_64-lean.img.zst" "$TMP/last.txt"
check "the plan does not list the pi5 image" sh -c "! grep -q 'iyakki-$VER-pi5.img.zst' '$TMP/last.txt'"
check_not "an unknown platform is refused" run_stage --dry-run --platforms x86_64,amiga
rm -rf "$TMP/out"; : > "$GHLOG"
check "a real staging with only x86_64 succeeds" run_stage --platforms x86_64
check "SHA256SUMS lists no pi5 or kv260 file" sh -c "! grep -qE 'pi5|kv260' '$TMP/out/SHA256SUMS'"
check "notes say the Pi 5 image is not in this release" grep -q 'Raspberry Pi 5.*not in this release' "$TMP/out/RELEASE-NOTES.md"
check "notes say the KV260 image is not in this release" grep -q 'KV260.*not in this release' "$TMP/out/RELEASE-NOTES.md"
check "notes do not list the pi5 file as an asset" sh -c "! grep -q 'iyakki-$VER-pi5.img.zst' '$TMP/out/RELEASE-NOTES.md'"
rm -rf "$TMP/out"; rm -f "$TMP/ghstate/created"; : > "$GHLOG"; mv "$TMP/pi5.save" "$TMP/img/iyakki-$VER-pi5.img.zst"; mv "$TMP/kv.save" "$TMP/img/iyakki-$VER-kv260.img.zst"

# dry run: plan only, nothing against gh, nothing written
IYAKKI_PART_BYTES=300 run_stage --dry-run; rc=$?
check "dry run succeeds" test $rc = 0
check "dry run did not call gh" test ! -s "$GHLOG"
check "dry run wrote nothing" test ! -e "$TMP/out"
check "dry run shows the gh plan" grep -q 'release create' "$TMP/last.txt"
check "dry run shows the parts" grep -q 'part-aa' "$TMP/last.txt"

# real staging with a small part size so every image is split
IYAKKI_PART_BYTES=300 run_stage; rc=$?
check "staging succeeds" test $rc = 0
O="$TMP/out"
check "parts are made" test -s "$O/iyakki-$VER-x86_64-lean.img.zst.part-aa" -a -s "$O/iyakki-$VER-x86_64-lean.img.zst.part-ab"
check "the whole big file is not an asset" test ! -e "$O/iyakki-$VER-x86_64-lean.img.zst"
cat "$O"/iyakki-$VER-x86_64-lean.img.zst.part-* > "$TMP/joined"
check "parts join to the original" cmp "$TMP/joined" "$TMP/img/iyakki-$VER-x86_64-lean.img.zst"
check "a small file stays whole" test -s "$O/iyakki-$VER-legal-info.tar.zst"
check "usbwrite binary has its fixed name" test -x "$O/iyakki-usbwrite-$VER-linux-x86_64"
check "install.sh is stamped with the version" grep -q "DEFAULT_VERSION=\"$VER\"" "$O/install.sh"
check "SHA256SUMS checks out" sh -c "cd '$O' && sha256sum -c SHA256SUMS"
missing=0
for f in "$O"/*; do b="$(basename "$f")"
  case "$b" in SHA256SUMS|SHA256SUMS.sig|RELEASE-NOTES.md) continue ;; esac
  grep -q "  $b\$" "$O/SHA256SUMS" || missing=1; done
check "SHA256SUMS lists every asset" test $missing = 0
check "SHA256SUMS-joined holds the whole-file sums" grep -q "iyakki-$VER-x86_64-lean.img.zst\$" "$O/SHA256SUMS-joined"
check "signature file is 128 hex" grep -Eq '^[0-9a-f]{128}$' "$O/SHA256SUMS.sig"
check "verify-release accepts the staged folder" sh "$VERIFY" --pubkey "$PUBF" "$O"
N="$O/RELEASE-NOTES.md"
check "notes: join command" grep -qF "cat iyakki-$VER-x86_64-lean.img.zst.part-* > iyakki-$VER-x86_64-lean.img.zst" "$N"
check "notes: firmware not included" grep -qi 'firmware' "$N"
check "notes: codecs not included" grep -q 'H.264' "$N"
check "notes: verify" grep -q 'sha256sum -c' "$N"
check "notes: usbwrite" grep -q 'iyakki-usbwrite' "$N"
check "notes: source offer" grep -qi 'source' "$N"
check "notes: macOS and Windows" grep -q 'macOS' "$N"
check "notes: Secure Boot enrol" grep -q 'Enroll key from disk' "$N"
check "notes: alpha warning" grep -qi 'alpha' "$N"
check "notes: untested is said" grep -qi 'not tested' "$N"
check "gh create is a draft prerelease" grep -Eq "^release create $TAG .*--draft.*--prerelease" "$GHLOG"
check "gh upload ran" grep -q "^release upload $TAG" "$GHLOG"
check_not "never draft=false" grep -q 'draft=false' "$GHLOG"
check_not "never release edit" grep -q 'release edit' "$GHLOG"
check_not "the key never appears in output" grep -q "$SEED" "$TMP/last.txt"
check_not "the key never appears in a staged file" grep -rq "$SEED" "$O"

# verify-release: tampering is caught
cp -r "$O" "$TMP/dl"
check "verify passes on a copy" sh "$VERIFY" --pubkey "$PUBF" "$TMP/dl"
printf 'x' >> "$TMP/dl/iyakki-$VER-pi5.img.zst.part-aa"
check_not "verify catches a changed asset" sh "$VERIFY" --pubkey "$PUBF" "$TMP/dl"
rm -rf "$TMP/dl"; cp -r "$O" "$TMP/dl"
sed -i '1s/^./Z/' "$TMP/dl/SHA256SUMS"
check_not "verify catches a changed SHA256SUMS (signature)" sh "$VERIFY" --pubkey "$PUBF" "$TMP/dl"
rm -rf "$TMP/dl"; cp -r "$O" "$TMP/dl"
check_not "verify without a public key refuses" sh "$VERIFY" "$TMP/dl"
check "verify with an explicit sums-only passes" sh "$VERIFY" --sums-only "$TMP/dl"
rm "$TMP/dl/SHA256SUMS.sig"
check_not "verify refuses a missing signature" sh "$VERIFY" --pubkey "$PUBF" "$TMP/dl"
rm -rf "$TMP/dl"; cp -r "$O" "$TMP/dl"
rm "$TMP/dl/iyakki-$VER-kv260.img.zst.part-ab"
check_not "verify catches a missing part" sh "$VERIFY" --pubkey "$PUBF" "$TMP/dl"

# interop with the existing downloads-manifest signature (ed25519, 128 hex over the exact bytes): the RFC 8032 vector
printf r > "$TMP/empty"; printf "%s\n" "$SIG_ONEBYTE" > "$TMP/empty.sig"
check "the known one-byte-message signature verifies" sh -c ". '$HERE/release-lib.sh'; verify_sig '$PUB' '$TMP/empty' '$TMP/empty.sig'"
check "signing the one-byte file gives the known signature" sh -c ". '$HERE/release-lib.sh'; sign_file '$KEY' '$TMP/empty' '$TMP/empty.out' && [ \"\$(cat '$TMP/empty.out')\" = '$SIG_ONEBYTE' ]"

# the draft safety
mkgh
GH_FAKE_DRAFT=false run_stage --out "$TMP/out2"; rc=$?
check "refuses when gh reports the release is public" test $rc != 0
check_not "no upload after a public report" grep -q 'release upload' "$GHLOG"
check_not "still no release edit" grep -q 'release edit' "$GHLOG"
mkgh; touch "$TMP/ghstate/created"
check_not "refuses when the release already exists" run_stage --out "$TMP/out3"
check_not "no create on an existing release" grep -q 'release create' "$GHLOG"
# static: the scripts cannot publish
for f in stage-release.sh verify-release.sh release-lib.sh; do
  check_not "$f has no publish switch" grep -Eq 'draft=false|release edit|--draft=|--latest' "$HERE/$f"
done

# F-SDK-9952: the Windows writer and the PowerShell installer are staged only when they are given; the Linux and macOS line is unchanged
printf 'MZ fake windows writer\n' > "$TMP/uw.exe"
printf '$DefaultVersion = "@VERSION@"\n' > "$TMP/install.ps1"
mkgh; rm -rf "$TMP/outw"
check "without the Windows files the plan has no Windows line" sh -c "! IYAKKI_RELEASE_KEY='$KEY' sh '$STAGE' --tag '$TAG' --images '$TMP/img' --usbwrite '$UW' --install '$INS' --out '$TMP/outw' --dry-run | grep -q windows"
check "with them the plan names the Windows writer" sh -c "IYAKKI_RELEASE_KEY='$KEY' sh '$STAGE' --tag '$TAG' --images '$TMP/img' --usbwrite '$UW' --install '$INS' --usbwrite-windows '$TMP/uw.exe' --install-ps1 '$TMP/install.ps1' --out '$TMP/outw' --dry-run | grep -q 'iyakki-usbwrite-$VER-windows-x86_64.exe'"
check_not "an empty or missing Windows writer is refused" env IYAKKI_RELEASE_KEY="$KEY" sh "$STAGE" --tag "$TAG" --images "$TMP/img" --usbwrite "$UW" --install "$INS" --usbwrite-windows "$TMP/nothing.exe" --out "$TMP/outw" --dry-run
IYAKKI_RELEASE_KEY="$KEY" sh "$STAGE" --tag "$TAG" --images "$TMP/img" --usbwrite "$UW" --install "$INS" --usbwrite-windows "$TMP/uw.exe" --install-ps1 "$TMP/install.ps1" --out "$TMP/outw" > "$TMP/lastw.txt" 2>&1; rc=$?
check "staging with the Windows files succeeds" test $rc = 0
W="$TMP/outw"
check "the Windows writer has its fixed name" cmp "$W/iyakki-usbwrite-$VER-windows-x86_64.exe" "$TMP/uw.exe"
check "install.ps1 is stamped with the version" grep -q "DefaultVersion = \"$VER\"" "$W/install.ps1"
check "SHA256SUMS lists the Windows writer and install.ps1" sh -c "grep -q 'windows-x86_64.exe\$' '$W/SHA256SUMS' && grep -q ' install.ps1\$' '$W/SHA256SUMS'"
check "SHA256SUMS of the Windows draft checks out and verifies" sh -c "cd '$W' && sha256sum -c SHA256SUMS && sh '$VERIFY' --pubkey '$PUBF' '$W'"
check "the notes have a Windows section" grep -q '^## Windows' "$W/RELEASE-NOTES.md"
check "the Linux assets are still there" test -x "$W/iyakki-usbwrite-$VER-linux-x86_64" -a -s "$W/install.sh"
check "the draft without them has no Windows section" sh -c "! grep -q '^## Windows' '$TMP/out/RELEASE-NOTES.md'"
# F-SDK-9981: the macOS writer (universal) is staged when given, under its fixed name; the notes say what it is
printf 'fake mach-o universal writer\n' > "$TMP/uwm"; chmod 755 "$TMP/uwm"
mkgh; rm -rf "$TMP/outm"
check "without the macOS file the plan has no macOS writer line" sh -c "! IYAKKI_RELEASE_KEY='$KEY' sh '$STAGE' --tag '$TAG' --images '$TMP/img' --usbwrite '$UW' --install '$INS' --out '$TMP/outm' --dry-run | grep -q macos-universal"
check "with it the plan names the macOS writer" sh -c "IYAKKI_RELEASE_KEY='$KEY' sh '$STAGE' --tag '$TAG' --images '$TMP/img' --usbwrite '$UW' --install '$INS' --usbwrite-macos '$TMP/uwm' --out '$TMP/outm' --dry-run | grep -q 'iyakki-usbwrite-$VER-macos-universal'"
check_not "an empty or missing macOS writer is refused" env IYAKKI_RELEASE_KEY="$KEY" sh "$STAGE" --tag "$TAG" --images "$TMP/img" --usbwrite "$UW" --install "$INS" --usbwrite-macos "$TMP/nothing" --out "$TMP/outm" --dry-run
IYAKKI_RELEASE_KEY="$KEY" sh "$STAGE" --tag "$TAG" --images "$TMP/img" --usbwrite "$UW" --install "$INS" --usbwrite-macos "$TMP/uwm" --out "$TMP/outm" > "$TMP/lastm.txt" 2>&1; rc=$?
check "staging with the macOS writer succeeds" test $rc = 0
M="$TMP/outm"
check "the macOS writer has its fixed name and is executable" sh -c "cmp '$M/iyakki-usbwrite-$VER-macos-universal' '$TMP/uwm' && test -x '$M/iyakki-usbwrite-$VER-macos-universal'"
check "SHA256SUMS lists the macOS writer and verifies" sh -c "grep -q 'macos-universal\$' '$M/SHA256SUMS' && cd '$M' && sha256sum -c SHA256SUMS && sh '$VERIFY' --pubkey '$PUBF' '$M'"
check "the notes say the macOS writer is not notarised" grep -qi 'not notarised' "$M/RELEASE-NOTES.md"
check "the notes no longer say macOS has no writer" sh -c "! grep -q 'Writers for macOS and Windows do not exist yet' '$M/RELEASE-NOTES.md'"
check "the draft without it does not claim a macOS file" sh -c "! grep -q 'not notarised' '$TMP/out/RELEASE-NOTES.md'"

# F-CLIENT-10: the macOS window program (a tarball of the universal iyakki-desktop) is staged when given, under its fixed name; the notes say it is experimental and not notarised
printf 'fake window tarball\n' > "$TMP/wmac"
mkgh; rm -rf "$TMP/outwm"
check "without the window file the plan has no window line" sh -c "! IYAKKI_RELEASE_KEY='$KEY' sh '$STAGE' --tag '$TAG' --images '$TMP/img' --usbwrite '$UW' --install '$INS' --out '$TMP/outwm' --dry-run | grep -q 'window-macos'"
check "with it the plan names the macOS window tarball" sh -c "IYAKKI_RELEASE_KEY='$KEY' sh '$STAGE' --tag '$TAG' --images '$TMP/img' --usbwrite '$UW' --install '$INS' --window-macos '$TMP/wmac' --out '$TMP/outwm' --dry-run | grep -q 'iyakki-window-$VER-macos-universal.tar.gz'"
check_not "an empty or missing window file is refused" env IYAKKI_RELEASE_KEY="$KEY" sh "$STAGE" --tag "$TAG" --images "$TMP/img" --usbwrite "$UW" --install "$INS" --window-macos "$TMP/nothing" --out "$TMP/outwm" --dry-run
IYAKKI_RELEASE_KEY="$KEY" sh "$STAGE" --tag "$TAG" --images "$TMP/img" --usbwrite "$UW" --install "$INS" --window-macos "$TMP/wmac" --out "$TMP/outwm" > "$TMP/lastwm.txt" 2>&1; rc=$?
check "staging with the window tarball succeeds" test $rc = 0
WM="$TMP/outwm"
check "the window tarball has its fixed name" cmp "$WM/iyakki-window-$VER-macos-universal.tar.gz" "$TMP/wmac"
check "SHA256SUMS lists the window tarball and verifies" sh -c "grep -q 'window-$VER-macos-universal.tar.gz\$' '$WM/SHA256SUMS' && cd '$WM' && sha256sum -c SHA256SUMS && sh '$VERIFY' --pubkey '$PUBF' '$WM'"
check "the notes call the window experimental and not notarised" sh -c "grep -q '^## macOS window' '$WM/RELEASE-NOTES.md' && grep -qi 'experimental' '$WM/RELEASE-NOTES.md' && grep -qi 'not notarised' '$WM/RELEASE-NOTES.md'"
check "the draft without it has no window section" sh -c "! grep -q '^## macOS window' '$TMP/out/RELEASE-NOTES.md'"

# D-TRIAGE-4 (9): the Windows file is cross-built, listed in the signed manifest, and NOT scanned by an antivirus program; the notes say so
check "the Windows notes say the program was cross-built and not scanned" sh -c "grep -qi 'cross-built' '$W/RELEASE-NOTES.md' && grep -qi 'not scanned by an antivirus' '$W/RELEASE-NOTES.md'"
check "the Windows notes say it has not run on real Windows by the project" grep -qi 'has not been run on real' "$W/RELEASE-NOTES.md"
# D-GH-UPDATE-1: component files for updates from GitHub Releases (--components), covered by the signed SHA256SUMS
mkdir -p "$TMP/comp"; rm -rf "$TMP/outc"
printf 'blob one\n' > "$TMP/blobsrc"; BSHA="$(sha256sum "$TMP/blobsrc" | cut -d' ' -f1)"
cp "$TMP/blobsrc" "$TMP/comp/iyakki-blob-$BSHA"; printf '{"v":1}\n' > "$TMP/comp/iyakki-$VER-components-x86_64.json"
mkgh
check "--components shows the files in the plan" sh -c "IYAKKI_RELEASE_KEY='$KEY' sh '$STAGE' --tag '$TAG' --images '$TMP/img' --usbwrite '$UW' --install '$INS' --components '$TMP/comp' --out '$TMP/outc' --dry-run | grep -q 'iyakki-blob-$BSHA'"
IYAKKI_RELEASE_KEY="$KEY" sh "$STAGE" --tag "$TAG" --images "$TMP/img" --usbwrite "$UW" --install "$INS" --components "$TMP/comp" --out "$TMP/outc" > "$TMP/lastc.txt" 2>&1; rc=$?
check "staging with components succeeds" test $rc = 0
C="$TMP/outc"
check "the components file and the blob are staged and listed in the signed SHA256SUMS" sh -c "grep -q 'iyakki-blob-$BSHA\$' '$C/SHA256SUMS' && grep -q 'components-x86_64.json\$' '$C/SHA256SUMS' && cd '$C' && sha256sum -c SHA256SUMS && sh '$VERIFY' --pubkey '$PUBF' '$C'"
check "the draft without --components has none" sh -c "! grep -q 'components' '$TMP/out/SHA256SUMS'"
printf '{"v":1,"apps":[]}\n' > "$TMP/comp/iyakki-$VER-apps.json"
check "an apps file in the components folder is accepted by the dry run (F-UPD-39)" sh -c "IYAKKI_RELEASE_KEY='$KEY' sh '$STAGE' --tag '$TAG' --images '$TMP/img' --usbwrite '$UW' --install '$INS' --components '$TMP/comp' --out '$TMP/outa' --dry-run >/dev/null"
rm -f "$TMP/comp/iyakki-$VER-apps.json"
printf 'tampered\n' > "$TMP/comp/iyakki-blob-$BSHA"
check_not "a blob that does not match its name is refused" env IYAKKI_RELEASE_KEY="$KEY" sh "$STAGE" --tag "$TAG" --images "$TMP/img" --usbwrite "$UW" --install "$INS" --components "$TMP/comp" --out "$TMP/outc2" --dry-run
rm -f "$TMP/comp/iyakki-$VER-components-x86_64.json"
check_not "a components folder without the components file is refused" env IYAKKI_RELEASE_KEY="$KEY" sh "$STAGE" --tag "$TAG" --images "$TMP/img" --usbwrite "$UW" --install "$INS" --components "$TMP/comp" --out "$TMP/outc3" --dry-run
# F-UPD-38: end to end, the folder build-components.sh makes is the folder --components takes, and the signed list covers every file of it
mkdir -p "$TMP/layers2"; printf 'kernel two\n' > "$TMP/layers2/kernel"; printf 'core two\n' > "$TMP/layers2/core"
check "build-components.sh makes the folder for the draft" sh "$HERE/build-components.sh" --version "$VER" --arch x86_64 --layers "$TMP/layers2" --out "$TMP/comp2" --built-from abc123
rm -rf "$TMP/oute"; mkgh
IYAKKI_RELEASE_KEY="$KEY" sh "$STAGE" --tag "$TAG" --images "$TMP/img" --usbwrite "$UW" --install "$INS" --components "$TMP/comp2" --out "$TMP/oute" > "$TMP/laste.txt" 2>&1; rc=$?
check "staging the built component files succeeds" test $rc = 0
E="$TMP/oute"
staged_all() { for f in "$TMP"/comp2/*; do b="$(basename "$f")"; grep -q "  $b\$" "$E/SHA256SUMS" && cmp -s "$f" "$E/$b" || return 1; done; }
check "every file build-components.sh made is staged and listed in the signed SHA256SUMS" staged_all
check "and the staged folder checks and verifies against the published key" sh -c "cd '$E' && sha256sum -c SHA256SUMS && sh '$VERIFY' --pubkey '$PUBF' '$E'"
mkdir -p "$TMP/nodeny"; printf '#!/bin/sh\nexit 1\n' > "$TMP/nodeny/cargo"; chmod 755 "$TMP/nodeny/cargo"

# owner 2026-12-09: the notes always carry the "## Security check" section; when it cannot be made, nothing is staged
check "the notes carry the Security check section" grep -q '^## Security check' "$TMP/out/RELEASE-NOTES.md"
check "the Security check section is the given one" grep -q 'Date: 2026-01-01 (fake)' "$TMP/out/RELEASE-NOTES.md"
printf 'no heading here\n' > "$TMP/badsec.md"
check_not "refuses a security file that has no Security check heading" run_stage --security-file "$TMP/badsec.md" --out "$TMP/outsec1"
SAVEF="$IYAKKI_SECURITY_FILE"; unset IYAKKI_SECURITY_FILE
check_not "refuses to stage when security-notes.sh cannot run (a fake cargo-deny that fails)" env PATH="$TMP/nodeny:$PATH" IYAKKI_RELEASE_KEY="$KEY" sh "$STAGE" --tag "$TAG" --images "$TMP/img" --usbwrite "$UW" --install "$INS" --out "$TMP/outsec2"
check "and wrote nothing" test ! -e "$TMP/outsec2/SHA256SUMS"
export IYAKKI_SECURITY_FILE="$SAVEF"

done_tests
