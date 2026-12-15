#!/usr/bin/env bash
# Self-test of the distributed gate (F-REL-14): the python tests of gate-shards.py (fake hosts, fake cargo), the preflight test, and the release-green.sh wiring.
# Nothing real is built and no host is contacted.
set -euo pipefail
rc=0
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
python3 -W ignore -m unittest "$here/test_gate_shards.py" -q 2>&1 | tail -3 | grep -q '^OK' || { echo "FAIL: python tests of gate-shards.py"; python3 -W ignore -m unittest "$here/test_gate_shards.py" 2>&1 | tail -30; exit 1; }
"$here/test-gate-preflight.sh"
bash -n "$here/release-green.sh" "$here/gate-mac.sh" "$here/gate-devbuild.sh" "$here/gate-probe.sh" "$here/gate-preflight.sh"
grep -q -- '--distributed) DIST=1' "$here/release-green.sh" || { echo "FAIL: release-green.sh has no --distributed option"; exit 1; }
out="$(IYAKKI_GREEN_LOCK="$(mktemp -u)" "$here/release-green.sh" --distributed --smart 2>&1)" && { echo "FAIL: --distributed with --smart was accepted"; exit 1; }
grep -q 'cannot be combined' <<<"$out" || { echo "FAIL: no message for --distributed --smart: $out"; exit 1; }
# gate-mac.sh with a fake ssh and rsync: the remote command raises the open-file limit, makes the throwaway repository and runs cargo with the arguments; ssh down = exit 97
w="$(mktemp -d)"; trap 'rm -rf "$w"' EXIT; mkdir -p "$w/bin" "$w/wt"; : > "$w/wt/Cargo.toml"
cat >"$w/bin/ssh" <<'F'
#!/usr/bin/env bash
[ -n "${FAKE_SSH_DOWN:-}" ] && exit 255
for last; do :; done
case "$last" in 'echo $HOME') echo /Users/fake ;; *) echo "$last" >> "$FAKE_LOG" ;; esac
F
printf '#!/usr/bin/env bash\nexit 0\n' >"$w/bin/rsync"; chmod +x "$w/bin/ssh" "$w/bin/rsync"
FAKE_LOG="$w/log" GATE_WT="$w/wt" PATH="$w/bin:$PATH" IYAKKI_BUILDHOSTS_ENV=/nonexistent "$here/gate-mac.sh" u@h test -p a --locked -- --skip x::y >/dev/null 2>&1 || { echo "FAIL: gate-mac.sh failed with a fake ssh"; exit 1; }
grep -q 'ulimit -n 10240' "$w/log" && grep -q 'git init' "$w/log" && grep -q 'cargo test -p a --locked -- --skip x::y' "$w/log" || { echo "FAIL: the remote command is wrong: $(cat "$w/log")"; exit 1; }
FAKE_SSH_DOWN=1 GATE_WT="$w/wt" PATH="$w/bin:$PATH" IYAKKI_BUILDHOSTS_ENV=/nonexistent "$here/gate-mac.sh" u@h test >/dev/null 2>&1 || rc=$?; [ "${rc:-0}" = 97 ] || { echo "FAIL: ssh down must be exit 97"; exit 1; }
echo "gate shards: ok"
