#!/bin/sh
# The phone's Java WireGuard engine against the Rust engine over UDP on the loopback (F-MOB-19). Needs the Rust peer built:
#   dist/buildhost/rcargo . build -p iyakki-wg-engine --examples      (the program is fetched into target/debug/examples/peer)
#   sh dist/mobile/test/wg-loopback.sh [PEER_BINARY]
set -eu
ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"
PEER="${1:-$ROOT/target/debug/examples/peer}"
V="$ROOT/crates/iyakki-wg-engine/tests/data/wg-vectors.txt"
W="$(mktemp -d)"; trap 'kill $PID 2>/dev/null || true; rm -rf "$W"' EXIT
javac -nowarn -d "$W/c" "$ROOT"/dist/mobile/android/src/org/iyakki/mobile/WgCrypto.java "$ROOT"/dist/mobile/android/src/org/iyakki/mobile/WgEngine.java "$ROOT"/dist/mobile/android/test/WgEngineTest.java "$ROOT"/dist/mobile/android/test/WgLoopback.java
"$PEER" "$V" > "$W/peer.out" &
PID=$!
for i in 1 2 3 4 5 6 7 8 9 10; do grep -q '^READY' "$W/peer.out" 2>/dev/null && break; sleep 1; done
PORT="$(sed -n 's/^READY //p' "$W/peer.out")"
[ -n "$PORT" ] || { echo "wg-loopback: the Rust peer did not start" >&2; exit 1; }
java -cp "$W/c" org.iyakki.mobile.WgLoopback "$V" "$PORT"
wait $PID; cat "$W/peer.out"
grep -q '^DONE' "$W/peer.out"
