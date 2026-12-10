# Shared fixtures for the release tooling tests (sourced, not run). Fakes only: a fake `gh` on PATH, temp folders, a made-up
# signing key (RFC 8032 test vector 2, public, worthless), tiny files standing in for images. Nothing here touches GitHub.
# Remove together with the tests that source it.
HERE="$(cd "$(dirname "$0")" && pwd)"
TMP="$(mktemp -d "${TMPDIR:-/tmp}/relt-XXXXXX")"
trap '[ -n "${IYAKKI_TEST_KEEP:-}" ] || rm -rf "$TMP"' EXIT
PASS=0; FAIL=0
ok()   { PASS=$((PASS+1)); echo "ok   $1"; }
bad()  { FAIL=$((FAIL+1)); echo "FAIL $1"; }
# check NAME COMMAND...  passes when the command succeeds; check_not passes when it fails
check() { n="$1"; shift; if "$@" >/dev/null 2>&1; then ok "$n"; else bad "$n"; fi; }
check_not() { n="$1"; shift; if "$@" >/dev/null 2>&1; then bad "$n"; else ok "$n"; fi; }
done_tests() { echo "passed $PASS, failed $FAIL"; [ "$FAIL" = 0 ]; }
# RFC 8032 section 7.1, test 2: seed, public key, and the signature of the one-byte message "r" (0x72).
SEED=4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb
PUB=3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c
SIG_ONEBYTE=92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00
VER=0.1.0-alpha.14; TAG=v$VER
# the tests sign with a made-up key: the stage tool's published-key guard is switched off here and tested on its own in test-stage-release.sh
export IYAKKI_RELEASE_PUBKEY=none
# the security section of the notes: a fixed fake (the real one runs cargo deny); security-notes.sh and the gate have their own tests
printf '## Security check\n\n* Date: 2026-01-01 (fake).\n' > "$TMP/security.md"; export IYAKKI_SECURITY_FILE="$TMP/security.md"
mkkey()  { printf '%s\n' "$SEED" > "$TMP/rel.key"; chmod 600 "$TMP/rel.key"; KEY="$TMP/rel.key"; }
mkpub()  { printf '# test public key\n%s\n' "$PUB" > "$TMP/rel.pub"; PUBF="$TMP/rel.pub"; }
# fixture folder of "built images": small files with distinct content
mkimages() {
  d="$1"; mkdir -p "$d"
  for n in x86_64-lean pi5 kv260; do printf 'image %s\n%s\n' "$n" "$(seq 1 200)" > "$d/iyakki-$VER-$n.img.zst"; done
  printf 'legal info\n' > "$d/iyakki-$VER-legal-info.tar.zst"
  printf '#!/bin/sh\necho usbwrite\n' > "$TMP/usbwrite.bin"; chmod 755 "$TMP/usbwrite.bin"
  printf '#!/bin/sh\n# fake installer\nDEFAULT_VERSION="@VERSION@"\n' > "$TMP/install.sh"
  UW="$TMP/usbwrite.bin"; INS="$TMP/install.sh"
}
# fake gh on PATH: logs every call; keeps a "created" flag; `release edit` and anything unexpected fails with 99
mkgh() {
  mkdir -p "$TMP/bin" "$TMP/ghstate"; rm -f "$TMP/ghstate/created"; GHLOG="$TMP/gh.log"; : > "$GHLOG"
  cat > "$TMP/bin/gh" <<'GH'
#!/bin/sh
echo "$*" >> "$GH_LOG"
S="$GH_STATE"
case "$1 $2" in
  "auth status") exit 0 ;;
  "release view")
    [ -f "$S/created" ] || exit 1
    case "$*" in *isDraft*) echo "${GH_FAKE_DRAFT:-true}" ;; *) echo "release" ;; esac; exit 0 ;;
  "release create") touch "$S/created"; exit 0 ;;
  "release upload") [ -f "$S/created" ] || exit 1; exit 0 ;;
esac
echo "fake gh: refused $*" >&2; exit 99
GH
  chmod 755 "$TMP/bin/gh"; export GH_LOG="$GHLOG" GH_STATE="$TMP/ghstate"
  case ":$PATH:" in *":$TMP/bin:"*) ;; *) PATH="$TMP/bin:$PATH" ;; esac
}
