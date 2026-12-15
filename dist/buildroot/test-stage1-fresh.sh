#!/usr/bin/env bash
# Tests of the "which first stage is packed" check (KI-7652): the image of 2026-12-08 carried a first stage built from source older than
# 2026-12-04 (no iyakki.bootpart=), because lean-image.sh takes target/x86_64-unknown-linux-musl/release/iyakki-stage1 as it finds it.
# stage1-fresh.sh BIN [CRATE_DIR] must accept only a program that carries the id of the source tree, and lean-image.sh must call it.
# Needs bash and python3 only; builds nothing.
set -u
HERE="$(cd "$(dirname "$0")" && pwd)"; ROOT="$(cd "$HERE/../.." && pwd)"
W="$(mktemp -d "${TMPDIR:-/tmp}/s1fresh-XXXXXX")"; trap 'rm -rf "$W"' EXIT
pass=0; fail=0
ok() { echo "ok   $1"; pass=$((pass + 1)); }
bad() { echo "FAIL $1"; fail=$((fail + 1)); }
[ -f "$HERE/stage1-source-id.py" ] && ID="$(python3 -I "$HERE/stage1-source-id.py" "$ROOT/crates/iyakki-stage1" 2>/dev/null)" || ID=""
case "$ID" in [0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f]) ok "the source id is 16 hex digits ($ID)" ;; *) bad "stage1-source-id.py gives no 16-digit id (got: '$ID')" ;; esac
# a made-up crate: the id changes when a source file changes, and not when another file does
mkdir -p "$W/crate/src"; printf '[package]\nname = "x"\n' > "$W/crate/Cargo.toml"; echo 'fn main() {}' > "$W/crate/src/main.rs"; echo 'notes' > "$W/crate/README"
A="$(python3 -I "$HERE/stage1-source-id.py" "$W/crate" 2>/dev/null)"; echo 'more' >> "$W/crate/README"
B="$(python3 -I "$HERE/stage1-source-id.py" "$W/crate" 2>/dev/null)"; echo '// changed' >> "$W/crate/src/main.rs"
C="$(python3 -I "$HERE/stage1-source-id.py" "$W/crate" 2>/dev/null)"
[ -n "$A" ] && [ "$A" = "$B" ] && ok "a file that is not source does not change the id" || bad "the id changed with a file that is not source ($A, $B)"
[ -n "$A" ] && [ "$A" != "$C" ] && ok "a changed source file changes the id" || bad "the id did not change with the source ($A, $C)"
# programs: one that carries the tree's id, one built from other source, one from before the id existed (the 2026-12-08 one)
{ head -c 4096 /dev/zero; printf 'iyakki-stage1-source-id=%s' "$C"; head -c 4096 /dev/zero; } > "$W/fresh"
{ head -c 4096 /dev/zero; printf 'iyakki-stage1-source-id=%s' "$A"; head -c 4096 /dev/zero; } > "$W/stale"
{ head -c 4096 /dev/zero; printf 'started; looking for the IYAKKI-BOOT and IYAKKI-DATA volumes'; head -c 4096 /dev/zero; } > "$W/old"
run() { sh "$HERE/stage1-fresh.sh" "$1" "$W/crate" > "$W/out" 2>&1; }
run "$W/fresh" && ok "a program built from this source is accepted" || bad "a program built from this source is refused: $(cat "$W/out" 2>/dev/null)"
if run "$W/stale"; then bad "a program built from OTHER source is accepted (the fault of 2026-12-08)"; else grep -q "other source" "$W/out" && ok "a program built from other source is refused, in plain words" || bad "refused without saying why: $(cat "$W/out")"; fi
if run "$W/old"; then bad "a program without any source id is accepted (the fault of 2026-12-08)"; else grep -q "no source id" "$W/out" && ok "a program without a source id is refused, in plain words" || bad "refused without saying why: $(cat "$W/out")"; fi
if run "$W/missing"; then bad "a missing program is accepted"; else ok "a missing program is refused"; fi
grep -q 'cargo build --release --target x86_64-unknown-linux-musl -p iyakki-stage1' "$W/out" 2>/dev/null || { run "$W/stale"; }
grep -q 'cargo build' "$W/out" && ok "the refusal says how to build the right one" || bad "the refusal does not say how to build the right one"
# the image build calls the check before it packs the first stage, and the Raspberry Pi image build too
grep -q 'stage1-fresh.sh" "\$S1"' "$HERE/lean-image.sh" && ok "lean-image.sh checks the first stage it packs" || bad "lean-image.sh packs whatever first stage it finds"
n1=$(grep -n 'stage1-fresh.sh' "$HERE/lean-image.sh" | head -n1 | cut -d: -f1); n2=$(grep -n 'cp "\$S1" init' "$HERE/lean-image.sh" | head -n1 | cut -d: -f1)
[ -n "${n1:-}" ] && [ -n "${n2:-}" ] && [ "$n1" -lt "$n2" ] && ok "the check runs before the program is copied into the RAM disk" || bad "the check does not run before the program is copied"
echo "test-stage1-fresh: $pass passed, $fail failed"
[ "$fail" = 0 ]
