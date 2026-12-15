#!/bin/sh
# Tests of advisory-check.py (the advisory gate and the security notes) with saved cargo-deny output and made-up ignore lists. No cargo, no network.
# Run: sh dist/release/test-advisory-check.sh
. "$(dirname "$0")/release-test-lib.sh"
PY="python3 -I $HERE/advisory-check.py"
adv() { printf '{"type":"diagnostic","fields":{"code":"%s","severity":"error","message":"m","advisory":{"id":"%s","package":"%s"}}}\n' "$3" "$1" "$2"; }
adv RUSTSEC-2099-0001 foo vulnerability > "$TMP/a.json"
adv RUSTSEC-2099-0002 bar unmaintained >> "$TMP/a.json"
printf '{"type":"summary","fields":{}}\n' >> "$TMP/a.json"
printf '{"type":"diagnostic","fields":{"code":"yanked","severity":"warning","message":"detected yanked crate"}}\n' > "$TMP/y.json"
printf '# c\nRUSTSEC-2099-0001 | 2026-12-01 | reason one | yes: decide X\nRUSTSEC-2099-0002 | 2026-12-01 | reason two | yes: decide Y\n' > "$TMP/ok.txt"
TODAY=2026-12-09
g() { $PY gate --ignores "$1" --today "${3:-$TODAY}" --json-file "$2" "$TMP"; }
check "gate passes when every advisory is listed and fresh" g "$TMP/ok.txt" "$TMP/a.json"
printf 'RUSTSEC-2099-0001 | 2026-12-01 | reason one | yes: X\n' > "$TMP/one.txt"
check_not "gate fails on an advisory that is not in the list" g "$TMP/one.txt" "$TMP/a.json"
g "$TMP/one.txt" "$TMP/a.json" > "$TMP/o.txt" 2>&1; check "and names it" grep -q 'RUSTSEC-2099-0002' "$TMP/o.txt"
check_not "gate fails on an ignore older than 30 days" g "$TMP/ok.txt" "$TMP/a.json" 2027-01-15
check "an ignore of exactly 30 days is still accepted" g "$TMP/ok.txt" "$TMP/a.json" 2026-12-31
printf 'RUSTSEC-2099-0001 | not-a-date | reason | yes\nRUSTSEC-2099-0002 | 2026-12-01 | only three fields\n' > "$TMP/bad.txt"
check_not "gate fails on a malformed ignore line" g "$TMP/bad.txt" "$TMP/a.json"
check_not "gate fails on a yanked crate" g "$TMP/ok.txt" "$TMP/y.json"
check_not "gate fails when the ignore list is missing" g "$TMP/nofile.txt" "$TMP/a.json"
: > "$TMP/empty.json"
check_not "gate fails (exit 2, not a pass) when no cargo-deny output can be read" g "$TMP/ok.txt" "$TMP/empty.json"
# the notes
$PY notes --ignores "$TMP/ok.txt" --today $TODAY --since-tag v0.0.0-none --json-file "$TMP/a.json" "$TMP" > "$TMP/n.md" 2>&1
check "notes start with the Security check heading" grep -q '^## Security check' "$TMP/n.md"
check "notes give the date" grep -q 'Date: 2026-12-09' "$TMP/n.md"
check "notes list a remaining advisory with reason and owner decision" grep -q 'RUSTSEC-2099-0001.*reason one.*Owner decision needed: yes: decide X' "$TMP/n.md"
check "notes say when the earlier lock file cannot be read" grep -q 'could not be read' "$TMP/n.md"
# crates bumped since a tag: a tiny git repo with two lock files
G="$TMP/repo"; mkdir -p "$G"; ( cd "$G" && git init -q && git config user.email t@t && git config user.name t
  printf '[[package]]\nname = "alpha"\nversion = "1.0.0"\nsource = "registry+x"\n\n[[package]]\nname = "ours"\nversion = "0.1.0"\n\n[[package]]\nname = "gone"\nversion = "2.0.0"\nsource = "registry+x"\n' > Cargo.lock
  git add . && git commit -qm one && git tag v0.1.0-alpha.1
  printf '[[package]]\nname = "alpha"\nversion = "1.0.1"\nsource = "registry+x"\n\n[[package]]\nname = "ours"\nversion = "0.2.0"\n\n[[package]]\nname = "fresh"\nversion = "3.0.0"\nsource = "registry+x"\n' > Cargo.lock
  git commit -qam two )
$PY notes --ignores "$TMP/ok.txt" --today $TODAY --json-file "$TMP/a.json" --current-tag v0.1.0-alpha.2 "$G" > "$TMP/n2.md" 2>&1
check "notes say which crates were bumped since the previous tag" grep -q '^\* alpha 1.0.0 -> 1.0.1' "$TMP/n2.md"
check "notes list added and removed crates" grep -q 'added: fresh 3.0.0' "$TMP/n2.md"
check "notes list removed crates" grep -q 'removed: gone 2.0.0' "$TMP/n2.md"
check_not "our own crates are not listed as bumped" grep -q 'ours' "$TMP/n2.md"
check "notes name the tag they compare with" grep -q 'since v0.1.0-alpha.1' "$TMP/n2.md"
# the real ignore list in the tree is well formed (dates, four fields)
printf '{"type":"summary","fields":{}}\n' > "$TMP/sum.json"
check "the shipped advisory-ignores.txt is well formed (no problem with an empty advisory result)" $PY gate --ignores "$HERE/advisory-ignores.txt" --today 2026-12-09 --json-file "$TMP/sum.json" "$TMP"
done_tests
