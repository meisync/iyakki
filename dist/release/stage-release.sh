#!/bin/sh
# Stages a DRAFT GitHub pre-release of IYAKKI images (owner decision 2026-12-03, runbook: docs/development/RELEASE-ALPHA-14-RUNBOOK.md).
# It builds NOTHING and publishes NOTHING: it checks the finished files, splits any file over 1.9 GiB, writes SHA256SUMS, signs it,
# writes the release notes, and asks `gh` to create a draft pre-release and upload the files. The owner reads the draft on GitHub and
# publishes it by hand there. This script has no way to publish: it never asks for a non-draft release, never edits a release, and
# stops when `gh` reports the release is not a draft.
#
#   IYAKKI_RELEASE_KEY=/path/to/key sh dist/release/stage-release.sh --tag v0.1.0-alpha.14 --images DIR --usbwrite FILE --install FILE
#        --out STAGEDIR [--usbwrite-macos FILE] [--window-macos FILE] [--usbwrite-windows FILE] [--install-ps1 FILE] [--repo OWNER/REPO] [--title TEXT] [--tested-file FILE] [--platforms LIST] [--components DIR] [--security-file FILE] [--dry-run]
#
#   --tag         vX.Y.Z or vX.Y.Z-label; VERSION below is the tag without the v
#   --images      folder with the finished files (exact names): iyakki-VERSION-x86_64-lean.img.zst, iyakki-VERSION-pi5.img.zst,
#                 iyakki-VERSION-kv260.img.zst and legal-info: iyakki-VERSION-legal-info.tar.zst, or one
#                 iyakki-VERSION-PLATFORM-legal-info.tar.zst for each of x86_64, pi5, kv260
#   --usbwrite    the static iyakki-usbwrite binary (published as iyakki-usbwrite-VERSION-linux-x86_64)
#   --install     install.sh (published as install.sh; a line DEFAULT_VERSION="@VERSION@" is stamped with VERSION)
#   --usbwrite-macos    optional: the universal macOS writer (published as iyakki-usbwrite-VERSION-macos-universal, ad-hoc signed, not notarised); F-SDK-9981
#   --window-macos      optional: the tarball of the universal macOS window program (published as iyakki-window-VERSION-macos-universal.tar.gz, ad-hoc signed, not notarised, experimental); F-CLIENT-10
#   --usbwrite-windows  optional: the Windows writer (published as iyakki-usbwrite-VERSION-windows-x86_64.exe); F-SDK-9952
#   --install-ps1 optional: install.ps1, the PowerShell installer (published as install.ps1; a line $DefaultVersion = "@VERSION@" is stamped with VERSION)
#   --out         an empty or new folder: the staged assets, SHA256SUMS, SHA256SUMS.sig, RELEASE-NOTES.md
#   --tested-file text (markdown) saying what was really tested on which hardware for THIS release; without it the notes say not tested
#   --platforms   comma list of the platforms in THIS draft: x86_64, pi5, kv260 (default: all three). The others are not needed and the notes say they are
#                 not in this release yet. (Owner 2026-12-04: the x86_64 image first.)
#   --components optional: a folder with iyakki-VERSION-components-ARCH.json, the iyakki-blob-SHA256 files it names and, optionally, iyakki-VERSION-apps.json (the apps the release lists, F-UPD-39) (docs/development/GITHUB-RELEASE-UPDATES.md);
#                 they are staged with the images, so SHA256SUMS and its signature cover them (a device updates from them without the full image)
#   --security-file FILE  the "## Security check" section for the notes (default: run dist/release/security-notes.sh; IYAKKI_SECURITY_FILE does the same).
#                 The release notes always carry that section; when the check cannot run, staging stops (owner 2026-12-09).
#   --dry-run     check, print the plan, run nothing against gh and write nothing
# Environment: IYAKKI_RELEASE_KEY = path of the signing key file (the downloads-manifest signing key: 64 hex characters, kept outside the
# repository, mode 600). It is never printed. IYAKKI_PART_BYTES = part size (default 2040109465 = 1.9 GiB; tests use a small one).
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"
. "$HERE/release-lib.sh"
TAG=""; IMAGES=""; UW=""; UWM=""; WMAC=""; UWW=""; PS1=""; INS=""; OUT=""; REPO=""; TITLE=""; TESTED=""; COMP=""; DRY=0; PLATFORMS="x86_64,pi5,kv260"; SECF="${IYAKKI_SECURITY_FILE:-}"
while [ $# -gt 0 ]; do
  case "$1" in
    --tag) TAG="${2:-}"; shift 2 ;; --images) IMAGES="${2:-}"; shift 2 ;; --usbwrite) UW="${2:-}"; shift 2 ;;
    --install) INS="${2:-}"; shift 2 ;; --window-macos) WMAC="${2:-}"; shift 2 ;; --usbwrite-windows) UWW="${2:-}"; shift 2 ;; --usbwrite-macos) UWM="${2:-}"; shift 2 ;; --install-ps1) PS1="${2:-}"; shift 2 ;; --out) OUT="${2:-}"; shift 2 ;; --repo) REPO="${2:-}"; shift 2 ;;
    --title) TITLE="${2:-}"; shift 2 ;; --tested-file) TESTED="${2:-}"; shift 2 ;; --platforms) PLATFORMS="${2:-}"; shift 2 ;; --components) COMP="${2:-}"; shift 2 ;; --security-file) SECF="${2:-}"; shift 2 ;; --dry-run) DRY=1; shift ;;
    *) echo "stage-release: unknown option $1" >&2; exit 2 ;;
  esac
done
die() { echo "stage-release: $*" >&2; exit 1; }
[ -n "$TAG" ] && [ -n "$IMAGES" ] && [ -n "$UW" ] && [ -n "$INS" ] && [ -n "$OUT" ] || { sed -n '2,26p' "$0" >&2; exit 2; }
case "$TAG" in v[0-9]*.[0-9]*.[0-9]*) ;; *) die "the tag must look like v0.1.0-alpha.14, not $TAG" ;; esac
case "$TAG" in *[!A-Za-z0-9.+-]*) die "the tag has odd characters: $TAG" ;; esac
VER="${TAG#v}"
PLATS="$(printf %s "$PLATFORMS" | tr ',' ' ')"
[ -n "$PLATS" ] || die "--platforms needs at least one of x86_64, pi5, kv260"
for p in $PLATS; do case "$p" in x86_64|pi5|kv260) ;; *) die "unknown platform $p (x86_64, pi5 or kv260)" ;; esac; done
has_plat() { case " $PLATS " in *" $1 "*) return 0 ;; esac; return 1; }
LIMIT="${IYAKKI_PART_BYTES:-2040109465}"
need_tools || exit 1

# 1. the key: unset, missing or readable by others stops everything, before any file is touched
[ -n "${IYAKKI_RELEASE_KEY:-}" ] || die "IYAKKI_RELEASE_KEY is not set (the path of the signing key file)"
check_key_file "$IYAKKI_RELEASE_KEY" || die "the signing key is not usable (see above)"
# the key must be the one whose public half is published (legal/downloads-manifest.pub): a draft signed with another key makes every
# verification with the published key fail ("signature does NOT match", found 2026-12-04). IYAKKI_RELEASE_PUBKEY=none signs with another key on purpose.
PUBREF="${IYAKKI_RELEASE_PUBKEY:-$HERE/../../legal/downloads-manifest.pub}"
if [ "$PUBREF" != none ] && [ -f "$PUBREF" ]; then
  want="$(grep -v '^[[:space:]]*#' "$PUBREF" | tr -d ' \t\r\n' | head -c 64)"
  have="$(public_of_key "$IYAKKI_RELEASE_KEY")"
  [ -n "$have" ] && [ "$want" = "$have" ] || die "the public half of this signing key ($(printf %s "$have" | head -c 16)...) is not the published key in $PUBREF ($(printf %s "$want" | head -c 16)...): sign with the downloads-manifest key (~/.config/iyakki/signing/dlmanifest.key), or set IYAKKI_RELEASE_PUBKEY=none to sign with another key on purpose"
fi

# 2. every expected file exists and is not empty
[ -d "$IMAGES" ] || die "no images folder $IMAGES"
need_file() { [ -f "$1" ] && [ -s "$1" ] || die "missing or empty: $1"; }
LIST=""
for p in $PLATS; do f="$p"; [ "$p" != x86_64 ] || f="x86_64-lean"; need_file "$IMAGES/iyakki-$VER-$f.img.zst"; LIST="$LIST iyakki-$VER-$f.img.zst"; done
if [ -f "$IMAGES/iyakki-$VER-legal-info.tar.zst" ]; then
  need_file "$IMAGES/iyakki-$VER-legal-info.tar.zst"; LIST="$LIST iyakki-$VER-legal-info.tar.zst"
else
  for p in $PLATS; do
    [ -f "$IMAGES/iyakki-$VER-$p-legal-info.tar.zst" ] || die "missing legal-info: give iyakki-$VER-legal-info.tar.zst, or iyakki-$VER-PLATFORM-legal-info.tar.zst for x86_64, pi5 and kv260 (not found: iyakki-$VER-$p-legal-info.tar.zst)"
    need_file "$IMAGES/iyakki-$VER-$p-legal-info.tar.zst"; LIST="$LIST iyakki-$VER-$p-legal-info.tar.zst"
  done
fi
need_file "$UW"; [ -x "$UW" ] || die "the iyakki-usbwrite file is not executable: $UW"
need_file "$INS"
if [ -n "$UWM" ]; then need_file "$UWM"; fi
if [ -n "$WMAC" ]; then need_file "$WMAC"; fi
if [ -n "$UWW" ]; then need_file "$UWW"; fi
if [ -n "$PS1" ]; then need_file "$PS1"; fi
[ -z "$TESTED" ] || need_file "$TESTED"
if [ -n "$COMP" ]; then
  [ -d "$COMP" ] || die "no components folder $COMP"
  ls "$COMP"/iyakki-"$VER"-components-*.json >/dev/null 2>&1 || die "$COMP has no iyakki-$VER-components-ARCH.json"
  for f in "$COMP"/*; do
    b="$(basename "$f")"
    case "$b" in
      iyakki-"$VER"-components-*.json) need_file "$f" ;;
      iyakki-"$VER"-apps.json) need_file "$f" ;;
      iyakki-blob-*) need_file "$f"; [ "$(sha256sum "$f" | cut -d' ' -f1)" = "${b#iyakki-blob-}" ] || die "$b does not match its name (a blob is named by its SHA-256)" ;;
      *) die "unexpected file in the components folder: $b" ;;
    esac
  done
fi
UWNAME="iyakki-usbwrite-$VER-linux-x86_64"
UWMNAME="iyakki-usbwrite-$VER-macos-universal"
WMNAME="iyakki-window-$VER-macos-universal.tar.gz"
UWWNAME="iyakki-usbwrite-$VER-windows-x86_64.exe"
size_of() { wc -c < "$1" | tr -d ' '; }

# the plan (also the dry-run output)
echo "stage-release plan for $TAG (version $VER)"
for f in $LIST; do
  s="$(size_of "$IMAGES/$f")"
  if [ "$s" -gt "$LIMIT" ]; then echo "  $f: $s bytes, over the limit $LIMIT: split into $f.part-aa, $f.part-ab, ..."; else echo "  $f: $s bytes"; fi
done
echo "  $UWNAME (from the given binary)"; echo "  install.sh"
if [ -n "$UWM" ]; then echo "  $UWMNAME (from the given macOS binary)"; fi
if [ -n "$WMAC" ]; then echo "  $WMNAME (from the given macOS window tarball)"; fi
if [ -n "$UWW" ]; then echo "  $UWWNAME (from the given Windows binary)"; fi
if [ -n "$PS1" ]; then echo "  install.ps1"; fi
if [ -n "$COMP" ]; then for f in "$COMP"/*; do echo "  $(basename "$f") (component update file)"; done; fi
echo "  the notes carry a \"Security check\" section ($([ -n "$SECF" ] && echo "from $SECF" || echo "made by security-notes.sh"))"
echo "  SHA256SUMS, SHA256SUMS.sig (signed with the key in IYAKKI_RELEASE_KEY, not printed), RELEASE-NOTES.md"
GHR=""; [ -z "$REPO" ] || GHR="--repo $REPO"
TITLE="${TITLE:-IYAKKI $VER (alpha, pre-release)}"
echo "  gh release create $TAG --draft --prerelease --title \"$TITLE\" --notes-file RELEASE-NOTES.md $GHR"
echo "  gh release upload $TAG <every asset> $GHR"
echo "  the draft stays a draft: publishing is done by the owner on GitHub, never by this script"
if [ "$DRY" = 1 ]; then echo "dry run: nothing was written and gh was not called"; exit 0; fi

# 3. gh must exist and the release must not exist yet
command -v gh >/dev/null 2>&1 || die "gh (the GitHub command line) is not installed"
if gh release view "$TAG" $GHR >/dev/null 2>&1; then die "a release $TAG already exists on GitHub: stage a new tag, or delete the draft by hand"; fi

# 3b. the security section of the notes: made before anything is written; when the check cannot run, nothing is staged
SECTXT="$(mktemp "${TMPDIR:-/tmp}/relsec-XXXXXX")"
trap 'rm -f "$SECTXT"' EXIT
if [ -n "$SECF" ]; then
  need_file "$SECF"; grep -q '^## Security check' "$SECF" || die "$SECF does not start a '## Security check' section"
  cp "$SECF" "$SECTXT"
else
  sh "$HERE/security-notes.sh" --current-tag "$TAG" > "$SECTXT" || die "the security check could not run (security-notes.sh failed, see above): fix it or give --security-file"
fi

# 4. stage the files
if [ -e "$OUT" ] && [ -n "$(ls -A "$OUT" 2>/dev/null)" ]; then die "$OUT is not empty"; fi
mkdir -p "$OUT"
JOINED=""
for f in $LIST; do
  s="$(size_of "$IMAGES/$f")"
  if [ "$s" -gt "$LIMIT" ]; then
    split -b "$LIMIT" -a 2 "$IMAGES/$f" "$OUT/$f.part-"
    sha256sum "$IMAGES/$f" | sed "s#  .*#  $f#" >> "$OUT/SHA256SUMS-joined"
    JOINED="$JOINED $f"
  else
    ln "$IMAGES/$f" "$OUT/$f" 2>/dev/null || cp "$IMAGES/$f" "$OUT/$f"
  fi
done
cp "$UW" "$OUT/$UWNAME"; chmod 755 "$OUT/$UWNAME"
sed "s/@VERSION@/$VER/g" "$INS" > "$OUT/install.sh"; chmod 755 "$OUT/install.sh"
if [ -n "$UWM" ]; then cp "$UWM" "$OUT/$UWMNAME"; chmod 755 "$OUT/$UWMNAME"; fi
if [ -n "$WMAC" ]; then cp "$WMAC" "$OUT/$WMNAME"; chmod 644 "$OUT/$WMNAME"; fi
if [ -n "$UWW" ]; then cp "$UWW" "$OUT/$UWWNAME"; chmod 644 "$OUT/$UWWNAME"; fi
if [ -n "$PS1" ]; then sed "s/@VERSION@/$VER/g" "$PS1" > "$OUT/install.ps1"; chmod 644 "$OUT/install.ps1"; fi
if [ -n "$COMP" ]; then for f in "$COMP"/*; do cp "$f" "$OUT/$(basename "$f")"; chmod 644 "$OUT/$(basename "$f")"; done; fi

# 5. notes
JOINTXT=""
for f in $JOINED; do JOINTXT="$JOINTXT
    cat $f.part-* > $f"; done
[ -n "$JOINED" ] || JOINTXT="
    (none: no file in this release is over 1.9 GiB)"
if [ -n "$TESTED" ]; then TESTTXT="$(cat "$TESTED")"; else
  TESTTXT="Boot tests of the exact files in this release: not recorded by the person who staged them. Treat every machine as not tested until a line above says otherwise."; fi
cat > "$OUT/RELEASE-NOTES.md" <<'NOTES'
# IYAKKI @VER@ (alpha, pre-release)

**This is an alpha.** It is made for people who want to try IYAKKI on a spare computer and tell us what broke. It will change without
notice, data may be lost, and it is not for a machine you depend on. Write it to a stick or card you can erase.

## Quick install (Linux and macOS)

You need a USB stick of 8 GB or more that you can erase (a card for the Pi 5 or KV260), a computer with Linux or macOS, and about 2 GB of free
space for the download. Windows needs the experimental writer and `install.ps1` when this draft has them (see "Known limits").

1. Download the script (this link works once the release is published):

       curl -fsSL -o install.sh https://github.com/meisync/iyakki/releases/download/v@VER@/install.sh

2. Run it with the platform you want (`x86_64` for a PC or Intel Mac, `pi5`, or `kv260`):

       sh install.sh x86_64

   It downloads the image and the writer for your own system (on a Mac it takes the macOS writer by itself) and checks every checksum. In a
   terminal it then shows the disks it may write as a menu: Up and Down (or `j` and `k`, or Ctrl-N and Ctrl-P) move, Enter chooses, `r` looks
   again (a stick you plugged in meanwhile appears), `q` or Esc stops with nothing written. A second screen shows the image, the disk, the
   partitions that will be erased and the platform; its first choice is `Cancel`, so Enter alone never starts a write. After you choose
   `Erase this disk and write the image`, the writer asks you to type the disk name (on Linux like `sdb`, on a Mac like `disk4`); nothing is
   erased before you type it. A progress bar shows the writing, the flush (do not unplug the stick) and the read-back, and the run ends with
   `verified: the stick matches the image`. Without a terminal (or with `IYAKKI_PLAIN=1`, or `NO_COLOR=1` for no colours) the script prints
   the list and asks you to type the disk name instead. On a Mac, `sudo` asks for your password; the script and the writer never ask for it
   themselves.

3. Start the computer from the stick: press its boot-menu key while it powers on (often F12 on Lenovo and Dell, F9 on HP, Esc or F2 for the firmware
   menu, Option on an Intel Mac) and pick the USB stick. If the computer has Secure Boot on, see "Secure Boot" below.

By hand, without the script, see "Write a stick or card" below.

## What is in this release

One image per platform, each compressed with zstd (`.img.zst`):

* `iyakki-@VER@-x86_64-lean.img.zst`: one image for 64-bit Intel and AMD computers (the lean image: fast start, compressed filesystem).
* `iyakki-@VER@-pi5.img.zst`: Raspberry Pi 5.
* `iyakki-@VER@-kv260.img.zst`: AMD Kria KV260 Starter Kit.
* `iyakki-usbwrite-@VER@-linux-x86_64`: the writer (a static program for Linux on x86-64) that makes a stick or card from an image.
* `install.sh`: a small script that downloads the image of your platform, checks it and calls the writer.
* `iyakki-@VER@-*legal-info*`: licence texts and the corresponding source of the GPL and LGPL parts (see "Source").
* `SHA256SUMS`, `SHA256SUMS.sig` (and `SHA256SUMS-joined` when a file was split): the checksums and their signature.

## What is NOT in the images, and where to get it

The images carry only Apache-2.0, permissive or otherwise clearly non-violating items (docs/development/RELEASE-IMAGE-PROFILE.md in the source).

* **Firmware** (GPU, Wi-Fi, Bluetooth and Ethernet files from linux-firmware, NVIDIA GSP files): not included. Install it on the running
  computer with the button in Store, Setup, Hardware firmware (`iyakki quick-install fw-hardware`). Until then the screen uses the firmware
  framebuffer and software rendering, and Wi-Fi and Bluetooth that need firmware do not work; a cable or a USB adapter does.
* **Apple Wi-Fi, Bluetooth and camera firmware**: never shipped; taken from your own Mac through the Mac drivers page.
* **H.264, AAC and MP3 codecs**: not included (patents). The audio and video add-on in Store, Setup builds them on your machine.
* **Widevine** (Netflix, Prime Video): not shipped, those do not play.
* The Raspberry Pi 5 needs no Raspberry Pi firmware files on the card (its EEPROM has them).

## Check what you downloaded

Put all downloaded files in one folder.

    sha256sum -c SHA256SUMS

The signature is an ed25519 signature over SHA256SUMS (128 hex characters in `SHA256SUMS.sig`), made with the same key as the IYAKKI
downloads manifest. `verify-release.sh` from the source (`dist/release/verify-release.sh`) checks the sums, the parts and the signature:

    sh verify-release.sh --pubkey iyakki-release.pub FOLDER

Where the public key is published is **not decided yet** for this release: do not trust a key that arrived with the same download.
Without the public key the sums only show that the files are complete.

## Big files are split

GitHub allows 2 GiB per file. A file over 1.9 GiB is uploaded as parts. Join them (in this order, the names sort correctly) before use:
@JOINTXT@

`install.sh` does this for you. `iyakki-usbwrite` takes the joined `.img.zst` directly.

## Write a stick or card

The quick way is `sh install.sh x86_64` (see "Quick install" above). By hand:

    iyakki-usbwrite list
    sudo iyakki-usbwrite write iyakki-@VER@-x86_64-lean.img.zst sdX

The writer erases the disk. It shows what will be erased and waits for you to type the device name; there is no yes flag. It refuses the disk the
system runs from, any mounted disk, and internal drives. After writing it reads the disk back and prints `verified` only on a match.

## Secure Boot

Images are not accepted by a PC with Secure Boot on until the project key is enrolled once: start the stick, press a key within 10 seconds when
"Press any key to perform MOK management" shows, choose "Enroll key from disk", then EFI, IYAKKI, `iyakki-mok.cer`, compare the fingerprint,
then Continue, Yes, Reboot. No password is asked. Or switch Secure Boot off. This has been done on the HP and Lenovo laptops of the project
with a key enrolled; it was never walked through by a newcomer from a public release (docs/SECURE-BOOT.md in the source).

## Known limits

@WRITERLIMIT@
* Apple Silicon Macs are not supported on bare metal. Other ARM boards, VirtualBox, VMware and Hyper-V are untested.
* The built-in browser engine has no video decoding and shows some scripts as boxes; the full web engine plays YouTube.
* Netflix, Prime Video and H.264 video do not play (see above). Wake phrase for the voice assistant is experimental and off.
* Other known issues: KNOWN-ISSUES.md in the source.

## What was tested, on which hardware

Earlier builds of this line were run by the project owner on: Mac mini 2018 and 2014, MacBook Pro 14,1 and 16,2, HP Pavilion 16-af0,
Lenovo Legion Pro 5 16ARX8, and, in a first run only, a Raspberry Pi 5 and a KV260 (docs/TESTED-HARDWARE.md in the source: where it and this
text differ, it wins). A machine that is not listed there is not tested, not unsupported.

@TESTTXT@

## Source

The images contain GPL and LGPL software. The corresponding source and the licence texts are in the legal-info file(s) of this release
(iyakki-@VER@-legal-info.tar.zst or the three per-platform files). IYAKKI's own code is Apache-2.0.
NOTES
# fill the placeholders (values may contain / and newlines: do it with awk reading them from the environment)
VER="$VER" JOINTXT="$JOINTXT" TESTTXT="$TESTTXT" awk '{
  gsub(/@VER@/, ENVIRON["VER"]);
  if ($0 == "@JOINTXT@") print ENVIRON["JOINTXT"]; else if ($0 == "@TESTTXT@") print ENVIRON["TESTTXT"]; else print }' \
  "$OUT/RELEASE-NOTES.md" > "$OUT/RELEASE-NOTES.md.new"
mv "$OUT/RELEASE-NOTES.md.new" "$OUT/RELEASE-NOTES.md"
# the known-limits line about the writers says what this draft really has
if [ -n "$UWM" ]; then MACL="the macOS writer is ad-hoc signed and not notarised"; else MACL="there is no macOS writer in this draft (use \`diskutil unmountDisk\` and \`dd\`)"; fi
if [ -n "$UWW" ]; then WINL="the Windows writer is experimental and has not been run on real Windows by the project"; else WINL="there is no Windows writer in this draft (use WSL or a Linux computer)"; fi
LIMITTXT="* Writers: $MACL; $WINL." LIMITTXT="$LIMITTXT" awk '{ if ($0 == "@WRITERLIMIT@") print ENVIRON["LIMITTXT"]; else print }' "$OUT/RELEASE-NOTES.md" > "$OUT/RELEASE-NOTES.md.new"
mv "$OUT/RELEASE-NOTES.md.new" "$OUT/RELEASE-NOTES.md"
# a Windows writer and its installer are in the draft only when they were given: then the notes say how to use them
if [ -n "$UWW" ] && [ -n "$PS1" ]; then
  cat >> "$OUT/RELEASE-NOTES.md" <<WIN

## Windows (experimental)

Download \`install.ps1\` and run it in PowerShell as an administrator: \`powershell -ExecutionPolicy Bypass -File install.ps1 x86_64\`. It checks the
signature of SHA256SUMS with the public key carried in the script, checks every sum, joins the parts, runs \`$UWWNAME list\`, asks you to type the disk
name (for example \`PhysicalDrive2\`) and then writes. The Windows writer has not been run on real Windows hardware by the project yet.

How it was made: \`$UWWNAME\` is cross-built on Linux with the Rust target \`x86_64-pc-windows-gnu\`. It is listed in \`SHA256SUMS\`, which is signed
with the project's downloads-manifest key, so you can check it came from us unchanged. It was not scanned by an antivirus program, and it is not
signed with a Windows code-signing certificate: Windows SmartScreen or your antivirus program may warn about it. Check the signature and the sums
before you run it, and do not run it if they do not match.
WIN
fi
# the macOS writer: when it is given the notes say what it is (and the known-limits line about missing writers is replaced)
if [ -n "$UWM" ]; then
  cat >> "$OUT/RELEASE-NOTES.md" <<MAC

## macOS writer

\`$UWMNAME\` is one program for Apple Silicon and Intel Macs. It is ad-hoc signed and not notarised, so Gatekeeper may say it cannot be
checked: \`install.sh\` fetches it with \`curl\` (no quarantine flag), and a copy you download in a browser needs \`xattr -d com.apple.quarantine FILE\` once.
It was run for real on one Apple Silicon Mac (macOS 27) with one USB stick; Intel Macs and older macOS were not tried.
MAC
fi
# the macOS window program: only when given; experimental, never notarised
if [ -n "$WMAC" ]; then
  cat >> "$OUT/RELEASE-NOTES.md" <<WMN

## macOS window (experimental)

\`$WMNAME\` holds \`iyakki-desktop\`, the IYAKKI desktop in a window, as one program for Apple Silicon and Intel Macs, with \`run-window.sh\` and a README. It is
experimental: it is ad-hoc signed and not notarised, so Gatekeeper may refuse it. Right-click the program and choose Open, or run
\`xattr -d com.apple.quarantine iyakki-desktop\` once. Download it, check it against \`SHA256SUMS\` (signed with the project's downloads-manifest key), unpack it
with \`tar xzf\` and run \`./run-window.sh\`. Linux-only parts (apps for Linux, VPN, hotspot, Bluetooth, USB, cameras, disk management) are not available in it.
WMN
fi
# platforms that are not in this draft: their bullet becomes a "not in this release" line (never listed as an asset)
if ! has_plat pi5; then sed -i "s#^\* \`iyakki-$VER-pi5.img.zst\`: Raspberry Pi 5\.#* Raspberry Pi 5: not in this release yet (the board image is still being rebuilt and checked).#" "$OUT/RELEASE-NOTES.md"; fi
if ! has_plat kv260; then sed -i "s#^\* \`iyakki-$VER-kv260.img.zst\`: AMD Kria KV260 Starter Kit\.#* AMD Kria KV260 Starter Kit (KV260): not in this release yet (the board image is still being rebuilt and checked).#" "$OUT/RELEASE-NOTES.md"; fi

# 6. sums and signature (over every asset; the notes are the release body, not an asset)
# the security check section (what was checked, which crates were bumped, which advisories remain)
{ echo; cat "$SECTXT"; } >> "$OUT/RELEASE-NOTES.md"
( cd "$OUT" && LC_ALL=C ls | grep -v -E '^(SHA256SUMS|SHA256SUMS\.sig|RELEASE-NOTES\.md)$' | while read -r f; do sha256sum "$f"; done > SHA256SUMS )
sign_file "$IYAKKI_RELEASE_KEY" "$OUT/SHA256SUMS" "$OUT/SHA256SUMS.sig" || die "signing failed"
PUBHEX="$(public_of_key "$IYAKKI_RELEASE_KEY")"
verify_sig "$PUBHEX" "$OUT/SHA256SUMS" "$OUT/SHA256SUMS.sig" || die "the new signature does not verify (stopping before gh)"
echo "signed SHA256SUMS; the signing key was checked against legal/downloads-manifest.pub by this script: $PUBHEX"

# 7. the draft: create, check it is a draft, upload, check again
is_draft() { [ "$(gh release view "$TAG" $GHR --json isDraft -q .isDraft 2>/dev/null)" = true ]; }
gh release create "$TAG" --draft --prerelease --title "$TITLE" --notes-file "$OUT/RELEASE-NOTES.md" $GHR
is_draft || die "STOP: gh does not report $TAG as a draft. Nothing was uploaded. Open the release on GitHub and delete or fix it by hand."
ASSETS="$(cd "$OUT" && LC_ALL=C ls | grep -v -E '^RELEASE-NOTES\.md$')"
set --
for a in $ASSETS; do set -- "$@" "$OUT/$a"; done
gh release upload "$TAG" "$@" $GHR
is_draft || die "STOP: gh no longer reports $TAG as a draft after the upload. Open the release on GitHub now."
echo "draft pre-release $TAG created and filled. It is NOT published: read it on GitHub; only the owner publishes it there."
