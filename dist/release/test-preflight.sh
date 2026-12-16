#!/usr/bin/env bash
# Self-test of dist/release/preflight.sh with a fake df, du and systemctl on PATH and throwaway folders (docs/development/GATE-STABILITY.md):
# a roomy quiet machine passes; too little space, needs added up on one volume, a long temp path with no short override, a too long short
# override, stale worktrees and temp over the limit, and another active gate unit are each refused with the reason; nothing is removed.
set -uo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
w="$(mktemp -d)"; trap 'rm -rf "$w"' EXIT
mkdir -p "$w/bin" "$w/home/iyakki-work" "$w/wt/target" "$w/t" "$w/s"
# fake df: the table $FAKE_DF holds `path-prefix device free_gb`, the longest matching prefix wins
cat >"$w/bin/df" <<'F'
#!/usr/bin/env bash
p="${@: -1}"; best=""; line=""
while read -r pre dev gb; do case "$p" in "$pre"*) [ "${#pre}" -ge "${#best}" ] && { best="$pre"; line="$dev $gb"; } ;; esac; done < "$FAKE_DF"
[ -n "$line" ] || exit 1
set -- $line
echo "Filesystem 1024-blocks Used Available Capacity Mounted on"; echo "$1 0 0 $(( $2 * 1048576 )) 1% /x"
F
# fake du: the table $FAKE_DU holds `path gb`; anything else is empty
cat >"$w/bin/du" <<'F'
#!/usr/bin/env bash
p="${@: -1}"; gb=0
[ -f "$FAKE_DU" ] && while read -r path g; do [ "$path" = "$p" ] && gb="$g"; done < "$FAKE_DU"
echo "$(( gb * 1048576 )) $p"
F
# fake systemctl: prints the lines of $FAKE_UNITS for list-units
cat >"$w/bin/systemctl" <<'F'
#!/usr/bin/env bash
case "$*" in *list-units*) [ -f "$FAKE_UNITS" ] && cat "$FAKE_UNITS" ;; esac
exit 0
F
chmod +x "$w/bin/df" "$w/bin/du" "$w/bin/systemctl"
export FAKE_DF="$w/df.txt" FAKE_DU="$w/du.txt" FAKE_UNITS="$w/units.txt"
fails=0
# run NAME WANT_RC PATTERN [ENV=VALUE ...] : the script's exit code and one line of its output
run() {
  local name="$1" want="$2" pat="$3"; shift 3
  local out rc
  out="$(env -u IYAKKI_TMPDIR -u IYAKKI_SHORT_TMP -u CARGO_TARGET_DIR PATH="$w/bin:$PATH" HOME="$w/home" "$@" "$here/preflight.sh" --wt "$w/wt" --tmp "$w/t" 2>&1)"; rc=$?
  if [ "$rc" != "$want" ] || ! grep -qE "$pat" <<<"$out"; then fails=$((fails + 1)); echo "FAIL $name: exit $rc (wanted $want), no line like /$pat/ in:"; sed 's/^/    /' <<<"$out"; else echo "ok   $name"; fi
}
roomy() { printf '%s\n' "$w/wt build 400" "$w/t tmp 100" "$w/home root 50" "/tmp ram 40" > "$FAKE_DF"; : > "$FAKE_DU"; : > "$FAKE_UNITS"; rm -rf "$w/home/iyakki-work"/green-wt-* "$w/t"/*; }

roomy; run "a roomy quiet machine may start" 0 '^preflight: the gate may start$'
roomy; printf '%s\n' "$w/wt build 149" "$w/t tmp 100" "$w/home root 50" "/tmp ram 40" > "$FAKE_DF"
run "149 GB for an empty build is refused" 1 '^REFUSED space: build has 149 GB free, the gate needs 150 GB'
roomy; mkdir -p "$w/wt/target/debug/deps"; touch "$w/wt/target/debug/deps/x"; printf '%s\n' "$w/wt build 60" "$w/t tmp 100" "$w/home root 50" "/tmp ram 40" > "$FAKE_DF"
run "a built target needs only 50 GB" 0 'ok space: build has 60 GB free, needed 50 GB'
rm -rf "$w/wt/target/debug"
roomy; printf '%s\n' "$w one 200" "/tmp ram 40" > "$FAKE_DF"
run "build, temp and home on one volume are added up" 1 '^REFUSED space: one has 200 GB free, the gate needs 230 GB'
roomy; printf '%s\n' "$w/wt build 400" "$w/t tmp 59" "$w/home root 50" "/tmp ram 40" > "$FAKE_DF"
run "59 GB for temp is refused" 1 '^REFUSED space: tmp has 59 GB free, the gate needs 60 GB'
roomy; run "a temp path over the limit with no short folder is refused" 1 '^REFUSED tmpdir: the temp folder .* over 8: .*SUN_LEN' IYAKKI_GATE_MAX_TMPDIR_LEN=8
roomy; echo "/ slash 30" >> "$FAKE_DF"; run "a short override lets a long temp path pass" 0 '^note tmpdir: .*IYAKKI_SHORT_TMP=/s is the short override' IYAKKI_GATE_MAX_TMPDIR_LEN=8 IYAKKI_SHORT_TMP=/s
roomy; run "a short override that is too long is refused" 1 '^REFUSED tmpdir: IYAKKI_SHORT_TMP=.* would fall back to /tmp' IYAKKI_SHORT_TMP=/a/folder/that/is/much/too/long
roomy; mkdir -p "$w/home/iyakki-work/green-wt-old1" "$w/home/iyakki-work/green-wt-old2"; printf '%s\n' "$w/home/iyakki-work/green-wt-old1 4" "$w/home/iyakki-work/green-wt-old2 3" > "$FAKE_DU"
run "7 GB of finished gate worktrees are refused and listed" 1 '^REFUSED stale: 7 GB of finished gate worktrees and temp are left'
[ -d "$w/home/iyakki-work/green-wt-old1" ] && [ -d "$w/home/iyakki-work/green-wt-old2" ] || { fails=$((fails + 1)); echo "FAIL: the preflight removed a worktree"; }
printf '%s\n' "$w/home/iyakki-work/green-wt-old1 1" > "$FAKE_DU"
run "a small leftover is only noted" 0 '^note stale: 1 GB left by earlier gates'
roomy; mkdir "$w/t/run-abc"; printf '%s\n' "$w/t 46" > "$FAKE_DU"
run "46 GB left in the temp folder are refused" 1 "GB  $w/t   \(1 entries left by earlier runs"
[ -d "$w/t/run-abc" ] || { fails=$((fails + 1)); echo "FAIL: the preflight emptied the temp folder"; }
roomy; echo "iyakki-gate.service loaded active running a gate" > "$FAKE_UNITS"
run "another active gate unit is refused" 1 '^REFUSED gate: the unit iyakki-gate.service is active'
roomy; echo "x 1" > "$FAKE_DF"
run "no answer from df is refused, not passed" 1 '^REFUSED space: df gave no answer'
[ "$fails" = 0 ] || { echo "preflight self-test: $fails FAILED"; exit 1; }
echo "preflight self-test: ok"
