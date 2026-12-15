#!/bin/sh
# Test of dist/release/harden-root.sh on a fake root tree: no build, no network, nothing outside a temporary folder.
#   dist/release/test-harden-root.sh
# (security review 2026-12-04, S-1 / S-2 / S-3: the RC3 image had a setuid-root busybox, root with an EMPTY password, and a baked-in SSH key.)
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"
H="$HERE/harden-root.sh"
W="$(mktemp -d)"; trap 'rm -rf "$W"' EXIT
fail() { echo "test-harden-root: FAIL: $*" >&2; exit 1; }
ok() { echo "test-harden-root: ok: $*"; }
[ -f "$H" ] || fail "$H does not exist"

mkroot() { # a root as Buildroot makes it: setuid busybox, root without a password, one baked SSH key
  R="$1"; rm -rf "$R"; mkdir -p "$R/bin" "$R/etc/iyakki" "$R/usr/bin" "$R/tmp"
  echo x > "$R/bin/busybox"; chmod 4755 "$R/bin/busybox"
  echo y > "$R/usr/bin/other-suid"; chmod 6755 "$R/usr/bin/other-suid"
  printf 'root::10933:0:99999:7:::\ndaemon:*:10933:0:99999:7:::\nnobody:*:10933:0:99999:7:::\n' > "$R/etc/shadow"; chmod 600 "$R/etc/shadow"
  printf 'ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIfake diag\n' > "$R/etc/iyakki/authorized_keys"
}

# 1. verify names every problem of an unhardened root
mkroot "$W/r1"
if sh "$H" verify "$W/r1" >"$W/v1.out" 2>&1; then fail "verify accepted a root with a setuid file and an empty root password"; fi
grep -q 'setuid' "$W/v1.out" && grep -q 'bin/busybox' "$W/v1.out" || fail "verify did not name the setuid busybox: $(cat "$W/v1.out")"
grep -q 'other-suid' "$W/v1.out" || fail "verify did not name the second setuid file"
grep -q 'empty password' "$W/v1.out" && grep -q 'root' "$W/v1.out" || fail "verify did not name the empty root password: $(cat "$W/v1.out")"
ok "verify names the setuid files and the empty password"

# 2. the baked key is only a problem for a release
if sh "$H" verify --release "$W/r1" >"$W/v2.out" 2>&1; then fail "verify --release accepted a baked SSH key"; fi
grep -q 'authorized_keys' "$W/v2.out" || fail "verify --release did not name the baked key: $(cat "$W/v2.out")"
ok "a baked authorized_keys is refused for a release"

# 3. apply removes the setuid bits and locks the empty password; the key is left to the caller (it is the image's choice, not a default)
sh "$H" apply "$W/r1" >"$W/a.out" 2>&1 || fail "apply failed: $(cat "$W/a.out")"
[ ! -u "$W/r1/bin/busybox" ] && [ ! -u "$W/r1/usr/bin/other-suid" ] && [ ! -g "$W/r1/usr/bin/other-suid" ] || fail "a setuid or setgid bit is left"
[ -x "$W/r1/bin/busybox" ] || fail "busybox lost its execute bit"
grep -q '^root:\*:' "$W/r1/etc/shadow" || fail "root is not locked: $(head -1 "$W/r1/etc/shadow")"
grep -q '^daemon:\*:' "$W/r1/etc/shadow" || fail "another line of shadow changed"
[ "$(stat -c %a "$W/r1/etc/shadow")" = 600 ] || fail "shadow changed mode"
sh "$H" verify "$W/r1" >/dev/null 2>&1 || fail "verify refuses the tree apply made"
[ -s "$W/r1/etc/iyakki/authorized_keys" ] || fail "apply removed the SSH key (it must not decide that)"
ok "apply clears setuid and setgid, locks root, keeps everything else"

# 4. apply twice changes nothing; a root with a real hash keeps it
sh "$H" apply "$W/r1" >/dev/null 2>&1 || fail "second apply failed"
mkroot "$W/r2"; printf 'root:$6$salt$hash:10933:0:99999:7:::\nnobody:*:1:0:99999:7:::\n' > "$W/r2/etc/shadow"
sh "$H" apply "$W/r2" >/dev/null 2>&1; grep -q '^root:\$6\$salt\$hash:' "$W/r2/etc/shadow" || fail "a real password hash was replaced"
ok "apply is repeatable and keeps a real password"

# 5. a root with no key and nothing wrong passes the release check
rm -f "$W/r1/etc/iyakki/authorized_keys"
sh "$H" verify --release "$W/r1" >/dev/null 2>&1 || fail "verify --release refuses a clean root"
: > "$W/r1/etc/iyakki/authorized_keys"
sh "$H" verify --release "$W/r1" >/dev/null 2>&1 || fail "an empty authorized_keys is no key"
ok "a clean root passes, an empty key file is no key"

# 6. a missing tree is an error, not a pass
if sh "$H" verify "$W/nothing" >/dev/null 2>&1; then fail "verify passed a tree that is not there"; fi
ok "all checks passed"
echo "test-harden-root: all checks passed"
