#!/usr/bin/env bash
# Self-test of dist/release/gate-preflight.sh with a fake probe and a fake hosts file (F-REL-14): a quiet host passes; a load above 4, a leftover
# iyakki-jobs-* folder, a `while :` loop, less than 30 GB free and a host that does not answer are each refused with the reason; nothing is killed or removed.
set -uo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
w="$(mktemp -d)"; trap 'rm -rf "$w"' EXIT
cat >"$w/hosts.txt" <<'F'
quiet  linux  true
busy   linux  true
jobs   linux  true
loop   linux  true
small  linux  true
gone   linux  true
macs*  mac    true
F
mkdir -p "$w/keep/iyakki-jobs-1-x"
cat >"$w/probe" <<F
#!/usr/bin/env bash
case "\$1" in
  quiet) echo "load1 0.5"; echo "free_gb 120" ;;
  busy) echo "load1 6.2"; echo "free_gb 120" ;;
  jobs) echo "load1 0.1"; echo "free_gb 120"; echo "leftover $w/keep/iyakki-jobs-1-x" ;;
  loop) echo "load1 0.1"; echo "free_gb 120"; echo "leftover loop: 4242 sh -c while :; do :; done" ;;
  small) echo "load1 0.1"; echo "free_gb 12" ;;
  gone) echo "unreachable ssh" ;;
  macs1) echo "load1 1.5"; echo "free_gb 300" ;;
  *) echo "free_gb 90" ;;   # a paired builder: no load figure
esac
F
chmod +x "$w/probe"
export MAC_BUILD_HOSTS="u@m1"
run() { MAC_BUILD_HOSTS="u@m1" "$here/gate-preflight.sh" --hosts "$w/hosts.txt" --probe "$w/probe" "$@"; }
out="$(run --only quiet,macs1)"; rc=$?
[ "$rc" = 0 ] && grep -q '^ok quiet' <<<"$out" && grep -q '^ok macs1' <<<"$out" && grep -q 'all 2 hosts are quiet' <<<"$out" || { echo "FAIL: quiet hosts were refused: $out"; exit 1; }
for case in "busy:load 6.2 is above 4" "jobs:1 leftover" "loop:1 leftover" "small:only 12 GB free" "gone:does not answer"; do
  n="${case%%:*}"; want="${case#*:}"
  out="$(run --only "$n")"; rc=$?
  [ "$rc" = 1 ] && grep -q "^REFUSED $n: .*$want" <<<"$out" || { echo "FAIL: $n was not refused for '$want' (rc $rc): $out"; exit 1; }
done
out="$(GATE_MAX_LOAD=8 run --only busy)"; [ $? = 0 ] || { echo "FAIL: GATE_MAX_LOAD=8 did not accept load 6.2: $out"; exit 1; }
out="$(GATE_MIN_FREE_GB=10 run --only small)"; [ $? = 0 ] || { echo "FAIL: GATE_MIN_FREE_GB=10 did not accept 12 GB: $out"; exit 1; }
out="$(run)"; [ $? = 1 ] && grep -q 'distributed gate does not start (nothing was killed or removed' <<<"$out" || { echo "FAIL: the full list was not refused: $out"; exit 1; }
[ -d "$w/keep/iyakki-jobs-1-x" ] || { echo "FAIL: the preflight removed a leftover folder"; exit 1; }
grep -nE '(^|[ ;|])(rm|rmdir|pkill|kill|killall) ' "$here/gate-preflight.sh" "$here/gate-probe.sh" | grep -v '^[^:]*:[0-9]*:#' | grep -q . && { echo "FAIL: the preflight or the probe contains a kill or remove command"; exit 1; }
echo "gate preflight: ok"
