#!/usr/bin/env bash
# gate-devbuild.sh HOST CARGO_ARGS...   (cwd = the worktree)  one gate shard on a paired Linux builder (dist/buildhost/devbuild.py HOST).
# devbuild prints only the last 400 lines of the pod's output, so the cargo output is cut down inside the pod to the lines the gate reads
# (programs, `test result`, FAILED, `---- X stdout ----`, errors) and ends with `GATE-CARGO-EXIT n`; this script exits with that n. No marker (the claim
# was held, the pod never started, a network error) = exit 97: the runner tries another host. A builder runs one pod at a time: a held claim is
# retried a few times here (GATE_DEVBUILD_TRIES, default 6, 60 s apart), never killed.
set -u
HOST="${1:?usage: gate-devbuild.sh HOST CARGO_ARGS...}"; shift
WT="${GATE_WT:-$PWD}"
inner="{ cargo$(printf ' %q' "$@"); echo \"GATE-CARGO-EXIT \$?\"; } 2>&1 | grep -E '^(     Running|   Doc-tests|test result:|test .* FAILED$|---- .* stdout ----$|error|GATE-CARGO-EXIT|.*IYAKKI-SKIP)'; true"
for try in $(seq 1 "${GATE_DEVBUILD_TRIES:-6}"); do
  log="$(mktemp)"
  IYAKKI_CLIENT="${IYAKKI_CLIENT:-iyakki}" python3 "$(dirname "${BASH_SOURCE[0]}")/../buildhost/devbuild.py" "$HOST" "$WT" -- "$inner" >"$log" 2>&1
  code="$(sed -n 's/^GATE-CARGO-EXIT \([0-9]*\).*/\1/p' "$log" | tail -1)"
  grep -v '^GATE-CARGO-EXIT' "$log"; rm -f "$log"
  [ -n "$code" ] && exit "$code"
  [ "$try" -lt "${GATE_DEVBUILD_TRIES:-6}" ] && sleep "${GATE_DEVBUILD_WAIT:-60}"
done
echo "gate-devbuild: $HOST gave no cargo result" >&2
exit 97
