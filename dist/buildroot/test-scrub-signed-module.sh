#!/bin/sh
# A kernel module that carries the builder's home folder (nvidia.ko records its source paths) is rewritten by the path scrub of post-build, after it
# was signed: the signature no longer matches and Secure Boot refuses it ("Key was rejected by service", Lenovo Legion Pro 5, 2026-11-26, KI-1050).
# The scrub must drop the signature of a module it changes (the repack signs it again) and leave every other module and file as it is.
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"
W="$(mktemp -d)"; trap 'rm -rf "$W"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }
HOMEDIR=/home/someone-else
MARK='~Module signature appended~'

# fake signed module: body + 8 signature bytes + 12-byte trailer (last four bytes = signature length, big endian) + marker line
mk() { # FILE BODY
  printf '%s' "$2" > "$1"
  printf 'SIGNATURE' | head -c 8 >> "$1"
  printf '\000\000\000\000\000\000\000\000\000\000\000\010' >> "$1"
  printf '%s\n' "$MARK" >> "$1"
}
mkdir -p "$W/t/lib/modules/6.12/updates" "$W/t/lib/modules/6.12/kernel"
mk "$W/t/lib/modules/6.12/updates/nvidia.ko" "ELF-body $HOMEDIR/build/nvidia-open/kernel-open/nv.c end"
mk "$W/t/lib/modules/6.12/kernel/clean.ko" "ELF-body with no builder path"
printf 'text %s/x\n' "$HOMEDIR" > "$W/t/notes.txt"
# the folder written with dashes (an agent scratch folder name recorded by icu pkgdata.inc, 2026-12-04)
DASHED="$(printf '%s' "$HOMEDIR" | tr / -)"
printf 'INSTALL_CMD=/tmp/x/%s-proj/gnubin/install -c\n' "$DASHED" > "$W/t/pkgdata.inc"

IYAKKI_SCRUB_HOME="$HOMEDIR" sh "$HERE/board/iyakki/scrub-paths.sh" "$W/t" > /dev/null

N="$W/t/lib/modules/6.12/updates/nvidia.ko"; C="$W/t/lib/modules/6.12/kernel/clean.ko"
grep -qaF -- "$DASHED" "$W/t/pkgdata.inc" && fail "the dashed home folder is still in pkgdata.inc"
grep -qaF "INSTALL_CMD=/tmp/x/" "$W/t/pkgdata.inc" || fail "pkgdata.inc was damaged"
grep -qaF "$HOMEDIR" "$N" && fail "the home folder is still in nvidia.ko"
grep -qaF "$MARK" "$N" && fail "the changed module still carries its old signature"
[ "$(head -c 9 "$N")" = "ELF-body " ] || fail "the module body was damaged"
grep -qaF "$MARK" "$C" || fail "a module the scrub did not change lost its signature"
[ "$(stat -c %s "$C")" = "$(( ${#C} * 0 + $(printf '%s' 'ELF-body with no builder path' | wc -c) + 8 + 12 + $(printf '%s\n' "$MARK" | wc -c) ))" ] || fail "an untouched module changed size"
grep -qaF "$HOMEDIR" "$W/t/notes.txt" && fail "a text file kept the home folder"

# strip-modsig on its own: a signed file loses exactly the signature, an unsigned file is left alone
mk "$W/s.ko" "BODY-ONLY"
sh "$HERE/strip-modsig.sh" "$W/s.ko"
[ "$(cat "$W/s.ko")" = "BODY-ONLY" ] || fail "strip-modsig left more or less than the module body: $(cat "$W/s.ko")"
printf 'unsigned module bytes' > "$W/u.ko"
sh "$HERE/strip-modsig.sh" "$W/u.ko"
[ "$(cat "$W/u.ko")" = "unsigned module bytes" ] || fail "strip-modsig changed an unsigned file"
sh "$HERE/strip-modsig.sh" "$W/s.ko" "$W/u.ko"   # twice is harmless
[ "$(cat "$W/s.ko")" = "BODY-ONLY" ] || fail "strip-modsig is not idempotent"
echo "test-scrub-signed-module: ok"
