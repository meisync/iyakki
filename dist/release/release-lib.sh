# Shared helpers for stage-release.sh and verify-release.sh (sourced, POSIX sh). Needs openssl (3.x) and xxd.
#
# The signature method is the one of the downloads manifest (docs/development/DOWNLOADS-MANIFEST.md): a detached ed25519
# signature over the exact bytes of the file, written as 128 hex characters; the private key file holds 64 hex characters (the
# seed) and stays on the owner's computer; the public key is 64 hex characters. The code here only re-encodes those 32 bytes
# for openssl (PKCS#8 / SPKI wrappers), so the same key signs both. The key is read at run time from a path and never printed.

# hex_to_bin: stdin hex -> stdout bytes
hex_to_bin() { xxd -r -p; }

# need_tools: stop with a plain message when openssl or xxd is missing
need_tools() {
  for t in openssl xxd sha256sum; do command -v "$t" >/dev/null 2>&1 || { echo "missing tool: $t" >&2; return 1; }; done
}

# hex_of_file FILE: the first 64 or 128 hex characters found on a non-comment line (whitespace stripped); empty if none
first_hex() { grep -v '^[[:space:]]*#' "$1" 2>/dev/null | tr -d ' \t\r\n' | head -c 128; }

# check_key_file PATH: the owner's key must exist, be a regular file, be readable only by its owner (no group/other bits) and
# hold 64 hex characters. Prints a reason on stderr (never the key) and returns 1 if not.
check_key_file() {
  kf="$1"
  [ -n "$kf" ] || { echo "the signing key path is empty (set IYAKKI_RELEASE_KEY to the key file)" >&2; return 1; }
  [ -f "$kf" ] || { echo "the signing key file does not exist: $kf" >&2; return 1; }
  mode="$(stat -c %a "$kf" 2>/dev/null || stat -f %Lp "$kf" 2>/dev/null || echo 777)"
  case "$mode" in ?00|00|0) ;; *) echo "the signing key file is readable by others (mode $mode): chmod 600 $kf" >&2; return 1 ;; esac
  h="$(first_hex "$kf")"
  case "$h" in
    *[!0-9a-f]*|"") echo "the signing key file does not hold 64 hex characters" >&2; return 1 ;;
  esac
  [ "${#h}" = 64 ] || { echo "the signing key file does not hold 64 hex characters" >&2; return 1; }
}

# sign_file KEYFILE FILE SIGOUT: writes the 128-hex signature of FILE's bytes to SIGOUT. Temporary key material is made with
# umask 077 in a private folder and removed on return.
sign_file() {
  _kf="$1"; _in="$2"; _out="$3"
  check_key_file "$_kf" || return 1
  _t="$(umask 077; mktemp -d "${TMPDIR:-/tmp}/relsign-XXXXXX")" || return 1
  { printf '302e020100300506032b657004220420'; first_hex "$_kf"; } | hex_to_bin > "$_t/k.der"
  if openssl pkeyutl -sign -inkey "$_t/k.der" -keyform DER -rawin -in "$_in" -out "$_t/sig.bin" 2>/dev/null; then
    xxd -p -c 256 "$_t/sig.bin" | tr -d '\n' > "$_out"; echo >> "$_out"; _rc=0
  else
    echo "signing failed (openssl 3 with ed25519 is needed)" >&2; _rc=1
  fi
  rm -rf "$_t"; return $_rc
}

# public_of_key KEYFILE: prints the 64-hex public key (public information)
public_of_key() {
  _t="$(umask 077; mktemp -d "${TMPDIR:-/tmp}/relpub-XXXXXX")" || return 1
  { printf '302e020100300506032b657004220420'; first_hex "$1"; } | hex_to_bin > "$_t/k.der"
  openssl pkey -inform DER -in "$_t/k.der" -pubout -outform DER 2>/dev/null | tail -c 32 | xxd -p -c 64
  _rc=$?; rm -rf "$_t"; return $_rc
}

# verify_sig PUBHEX FILE SIGFILE: succeeds only when SIGFILE (128 hex) is a valid signature of FILE by PUBHEX
verify_sig() {
  _pub="$1"; _in="$2"; _sf="$3"
  case "$_pub" in *[!0-9a-f]*|"") return 1 ;; esac
  [ "${#_pub}" = 64 ] || return 1
  _s="$(first_hex "$_sf")"
  case "$_s" in *[!0-9a-f]*|"") return 1 ;; esac
  [ "${#_s}" = 128 ] || return 1
  _t="$(mktemp -d "${TMPDIR:-/tmp}/relver-XXXXXX")" || return 1
  { printf '302a300506032b6570032100'; printf '%s' "$_pub"; } | hex_to_bin > "$_t/p.der"
  printf '%s' "$_s" | hex_to_bin > "$_t/s.bin"
  openssl pkeyutl -verify -pubin -inkey "$_t/p.der" -keyform DER -rawin -in "$_in" -sigfile "$_t/s.bin" >/dev/null 2>&1
  _rc=$?; rm -rf "$_t"; return $_rc
}
