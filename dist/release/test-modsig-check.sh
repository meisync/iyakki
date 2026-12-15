#!/bin/bash
# Tests for the module signature gate (KI-3944): dist/release/modsig-check.sh, dist/buildroot/sign-modules-dir.sh, and the refusal of lean-image.sh and
# repack.sh to make an unsigned RELEASE image. Fake modules (the sign-file trailer layout) always; a real signature made with a throwaway key when a
# kernel scripts/sign-file is found (IYAKKI_SIGN_FILE, or a target/buildroot-*/build/linux-*/scripts/sign-file of this or the main checkout).
set -u
HERE="$(cd "$(dirname "$0")" && pwd)"; ROOT="$(cd "$HERE/../.." && pwd)"
W="$(mktemp -d)"; [ -n "${KEEP:-}" ] || trap 'rm -rf "$W"' EXIT; echo "work $W" >&2
fail=0; ok() { echo "ok   $*"; }; bad() { echo "FAIL $*"; fail=1; }
MARK='~Module signature appended~'
fake_signed() { printf '%s' "BODY$2" > "$1"; printf 'SIGNATURE' | head -c 8 >> "$1"; printf '\000\000\000\000\000\000\000\000\000\000\000\010' >> "$1"; printf '%s\n' "$MARK" >> "$1"; }
mkroot() { mkdir -p "$1/lib/modules/6.12/kernel/drivers"; }
CHK="bash $HERE/modsig-check.sh"

# 1. an all-unsigned root fails, names the files and the count
mkroot "$W/u"; printf 'ELF-a' > "$W/u/lib/modules/6.12/kernel/drivers/i2c-hid.ko"; printf 'ELF-b' > "$W/u/lib/modules/6.12/kernel/drivers/i2c-designware.ko"
out="$($CHK "$W/u" 2>&1)"; rc=$?
{ [ "$rc" = 1 ] && echo "$out" | grep -q "2 of 2 modules carry no signature" && echo "$out" | grep -q "i2c-hid.ko"; } && ok "unsigned root fails (rc 1, count and names)" || bad "unsigned root: rc=$rc $out"

# 2. one unsigned among signed fails; all fake-signed passes
mkroot "$W/m"; fake_signed "$W/m/lib/modules/6.12/kernel/drivers/a.ko" A; printf 'ELF' > "$W/m/lib/modules/6.12/kernel/drivers/b.ko"
$CHK "$W/m" >/dev/null 2>&1; [ $? = 1 ] && ok "one unsigned module among signed fails" || bad "mixed root passed"
rm "$W/m/lib/modules/6.12/kernel/drivers/b.ko"; fake_signed "$W/m/lib/modules/6.12/kernel/drivers/b.ko" B
# a fake signature is not a PKCS#7 one: the signer reads "?" but the marker check passes
$CHK "$W/m" >/dev/null 2>&1; [ $? = 0 ] && ok "all signed passes" || bad "all-signed root failed"

# 3. a root with no module, a missing path, and no argument are errors, not passes
mkdir -p "$W/e"; $CHK "$W/e" >/dev/null 2>&1; [ $? = 2 ] && ok "no module at all is an error (rc 2)" || bad "empty root did not rc 2"
$CHK "$W/nonexistent" >/dev/null 2>&1; [ $? = 2 ] && ok "missing path rc 2" || bad "missing path"
$CHK >/dev/null 2>&1; [ $? = 2 ] && ok "no argument rc 2" || bad "no argument"

# 4. a cpio.zst is read the way the image is
( cd "$W/u" && find . | cpio --quiet -o -H newc | zstd -q -o "$W/u.cpio.zst" ) 2>/dev/null
out="$($CHK "$W/u.cpio.zst" 2>&1)"; [ $? = 1 ] && echo "$out" | grep -q "2 of 2" && ok "cpio.zst unsigned fails" || bad "cpio.zst: $out"
( cd "$W/m" && find . | cpio --quiet -o -H newc | zstd -q -o "$W/m.cpio.zst" ) 2>/dev/null
$CHK "$W/m.cpio.zst" >/dev/null 2>&1; [ $? = 0 ] && ok "cpio.zst signed passes" || bad "cpio.zst signed failed"

# 5. a real signature (throwaway key; the Secure Boot key is never used here)
SF="${IYAKKI_SIGN_FILE:-}"
if [ -z "$SF" ]; then for c in "$ROOT"/target/buildroot-*/build/linux-[0-9]*/scripts/sign-file "$(dirname "$(git -C "$ROOT" rev-parse --git-common-dir)")"/target/buildroot-*/build/linux-[0-9]*/scripts/sign-file; do [ -x "$c" ] && { SF="$c"; break; }; done; fi
if [ -n "$SF" ] && [ -x "$SF" ] && command -v openssl >/dev/null; then
  mkdir -p "$W/k"; for n in one two; do openssl req -new -x509 -newkey rsa:2048 -nodes -days 2 -subj "/CN=modsig test $n" -keyout "$W/k/$n.key" -out "$W/k/$n.crt" >/dev/null 2>&1; done
  openssl x509 -in "$W/k/one.crt" -outform DER -out "$W/k/one.cer"
  export IYAKKI_SIGN_FILE="$SF"
  # without the key the signer refuses
  env -u IYAKKI_SB_KEY -u IYAKKI_SB_CERT sh "$ROOT/dist/buildroot/sign-modules-dir.sh" "$W/u" >/dev/null 2>&1; [ $? = 1 ] && ok "sign-modules-dir refuses without a key" || bad "sign-modules-dir ran without a key"
  # sign the unsigned tree; a module already signed stays as it is
  cp "$W/u/lib/modules/6.12/kernel/drivers/i2c-hid.ko" "$W/before.ko"
  IYAKKI_SB_KEY="$W/k/one.key" IYAKKI_SB_CERT="$W/k/one.crt" sh "$ROOT/dist/buildroot/sign-modules-dir.sh" "$W/u" | grep -q "2 kernel module(s) signed, 0 already" && ok "sign-modules-dir signs both" || bad "sign-modules-dir count"
  out="$($CHK --cert "$W/k/one.crt" "$W/u" 2>&1)"; rc=$?
  { [ $rc = 0 ] && echo "$out" | grep -q "issuer=CN *= *modsig test one\|issuer=CN=modsig test one"; } && ok "real signatures pass, signer printed, matches the certificate (PEM)" || bad "real sig: rc=$rc $out"
  $CHK --cert "$W/k/one.cer" "$W/u" >/dev/null 2>&1; [ $? = 0 ] && ok "certificate in DER form matches too" || bad "DER cert"
  out="$($CHK --cert "$W/k/two.crt" "$W/u" 2>&1)"; [ $? = 1 ] && echo "$out" | grep -q "not by the enrolled certificate" && ok "another certificate's modules are refused" || bad "foreign signer accepted: $out"
  sum1="$(sha256sum "$W/u/lib/modules/6.12/kernel/drivers/i2c-hid.ko")"
  IYAKKI_SB_KEY="$W/k/two.key" IYAKKI_SB_CERT="$W/k/two.crt" sh "$ROOT/dist/buildroot/sign-modules-dir.sh" "$W/u" | grep -q "0 kernel module(s) signed, 2 already" && [ "$sum1" = "$(sha256sum "$W/u/lib/modules/6.12/kernel/drivers/i2c-hid.ko")" ] && ok "an already signed module is left alone" || bad "re-sign changed a signed module"
  # the signed module is the unsigned one plus a trailer
  head -c "$(stat -c %s "$W/before.ko")" "$W/u/lib/modules/6.12/kernel/drivers/i2c-hid.ko" | cmp -s - "$W/before.ko" && ok "signing only appends" || bad "module body changed"
  # sign-modules-in-root: an unsigned cpio.zst root comes out signed, with the same entries and the same bytes in the other files
  mkdir -p "$W/r/lib/modules/6.12/kernel/drivers" "$W/r/etc"; printf 'ELF-x' > "$W/r/lib/modules/6.12/kernel/drivers/x.ko"; printf 'hello\n' > "$W/r/etc/motd"; chmod 0640 "$W/r/etc/motd"
  chmod 0700 "$W/r"; ( cd "$W/r" && find . | LC_ALL=C sort | cpio --quiet -o -H newc | zstd -q -o "$W/r.cpio.zst" ) 2>/dev/null
  out="$(IYAKKI_SB_KEY="$W/k/one.key" IYAKKI_SB_CERT="$W/k/one.crt" bash "$ROOT/dist/release/sign-modules-in-root.sh" "$W/r.cpio.zst" "$W/r-signed.cpio.zst" 2>&1)"; rc=$?
  [ $rc = 0 ] && echo "$out" | grep -q "same .* entries" && ok "sign-modules-in-root signs a cpio.zst root" || bad "sign-modules-in-root: rc=$rc $out"
  $CHK --cert "$W/k/one.crt" "$W/r-signed.cpio.zst" >/dev/null 2>&1 && ok "its output passes the gate" || bad "output fails the gate"
  mkdir "$W/rx"; ( cd "$W/rx" && zstd -dc "$W/r-signed.cpio.zst" | cpio -idm --quiet ) 2>/dev/null
  zstd -dc "$W/r-signed.cpio.zst" | cpio -tv --quiet 2>/dev/null | awk '$NF=="." {print $1}' | grep -q '^drwx------$' && ok "the top folder keeps its mode (0700)" || bad "top folder mode changed"
  [ "$(cat "$W/rx/etc/motd")" = hello ] && [ "$(stat -c %a "$W/rx/etc/motd")" = 640 ] && ok "other files keep bytes and mode" || bad "other file changed"
  IYAKKI_SB_KEY="$W/k/one.key" IYAKKI_SB_CERT="$W/k/one.crt" bash "$ROOT/dist/release/sign-modules-in-root.sh" "$W/r.cpio.zst" "$W/r-signed2.cpio.zst" >/dev/null 2>&1; cmp -s "$W/r-signed.cpio.zst" "$W/r-signed2.cpio.zst" && ok "the repack is deterministic" || bad "two runs of sign-modules-in-root differ"
else echo "skip real signature tests: no scripts/sign-file (set IYAKKI_SIGN_FILE)"; fi

# 6. lean-image.sh and repack.sh refuse to make an unsigned RELEASE image
mkdir -p "$W/img"
out="$(env -u IYAKKI_SB_KEY -u IYAKKI_SB_CERT IYAKKI_IMAGE_PROFILE=release bash "$ROOT/dist/buildroot/lean-image.sh" "$W/img" "$W/out" 2>&1)"; rc=$?
{ [ $rc != 0 ] && echo "$out" | grep -q "Secure Boot key"; } && ok "lean-image refuses a release image without the key" || bad "lean-image release without key: rc=$rc $out"
out="$(env -u IYAKKI_SB_KEY -u IYAKKI_SB_CERT IYAKKI_IMAGE_PROFILE=release sh "$ROOT/dist/buildroot/repack.sh" pc "$W/ro" --base "$W/nobase" 2>&1)"; rc=$?
{ [ $rc != 0 ] && echo "$out" | grep -q "Secure Boot key"; } && ok "repack refuses a release image without the key" || bad "repack release without key: rc=$rc $out"
# a dry run (the plan only) is still allowed
env -u IYAKKI_SB_KEY -u IYAKKI_SB_CERT IYAKKI_IMAGE_PROFILE=release sh "$ROOT/dist/buildroot/repack.sh" pc --dry-run >/dev/null 2>&1; [ $? != 2 ] && ok "repack --dry-run is not blocked" || bad "dry run blocked"

# 7. the gates call the check
grep -q "modsig-check.sh" "$ROOT/dist/release/image-gate.sh" && ok "image-gate.sh calls modsig-check" || bad "image-gate.sh does not call modsig-check"
grep -q "modsig" "$ROOT/dist/buildroot/lean-image.sh" && ok "lean-image.sh checks modules" || bad "lean-image.sh does not check modules"
[ "$fail" = 0 ] && echo "test-modsig-check: ok" || { echo "test-modsig-check: FAILED"; exit 1; }
