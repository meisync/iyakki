#!/bin/sh
# Tests of check-runtime-budgets.py with made-up measurements and budget files (no QEMU, no image): ok, over, unmeasured, no budget, --strict, bad files.
# Run: sh dist/release/test-runtime-budgets.sh
. "$(dirname "$0")/release-test-lib.sh"
CHK="$HERE/check-runtime-budgets.py"
cat > "$TMP/budgets.json" <<'J'
{"metrics": [
 {"id": "pid1_idle_cpu_pct", "unit": "%", "max": 5, "source": "measured on QEMU 2026-12-20"},
 {"id": "idle_ram_mib", "unit": "MiB", "max": 900, "source": "measured on QEMU 2026-12-20"},
 {"id": "ui_event_max_ms", "unit": "ms", "max": null, "source": "not measured yet"}
]}
J
echo '{"metrics": {"pid1_idle_cpu_pct": 2.0, "idle_ram_mib": 800, "ui_event_max_ms": 12}}' > "$TMP/good.json"
echo '{"metrics": {"pid1_idle_cpu_pct": 9.5, "idle_ram_mib": 800}, "unmeasured": {"ui_event_max_ms": "no slow lines read"}}' > "$TMP/bad.json"
echo '{"metrics": {"idle_ram_mib": 800}, "unmeasured": {"pid1_idle_cpu_pct": "no root door"}}' > "$TMP/part.json"
run() { python3 "$CHK" --budgets "$TMP/budgets.json" "$@" > "$TMP/last.txt" 2>&1; }
check "a run inside every budget exits 0" run --results "$TMP/good.json"
check "the ok line names the figure and the ceiling" grep -q 'ok .*pid1_idle_cpu_pct.*2.0 of 5' "$TMP/last.txt"
check "a metric without a ceiling is reported as no budget" grep -q 'no budget .*ui_event_max_ms' "$TMP/last.txt"
check_not "a metric over its ceiling exits 1" run --results "$TMP/bad.json"
check "the over line names the metric and where the ceiling was measured" grep -q 'over .*pid1_idle_cpu_pct.*measured on QEMU' "$TMP/last.txt"
check "a missing metric is unmeasured with the reason, never ok" run --results "$TMP/part.json"
check "the unmeasured line carries the reason" grep -q 'unmeasured .*pid1_idle_cpu_pct.*no root door' "$TMP/last.txt"
check_not "--strict fails on an unmeasured metric" run --results "$TMP/part.json" --strict
check "--suggest prints a ceiling for a measured metric" sh -c "python3 '$CHK' --budgets '$TMP/budgets.json' --results '$TMP/good.json' --suggest | grep -q 'idle_ram_mib: \"measured\": 800, \"max\": 1200'"
run --results "$TMP/nothere.json"; rc=$?
check "a missing results file exits 2" test "$rc" = 2
echo 'not json' > "$TMP/junk.json"
run --results "$TMP/junk.json"; rc=$?
check "a results file that is not JSON exits 2" test "$rc" = 2
check "the shipped budget file lists every metric the measurement script writes" sh -c "for id in boot_to_sign_in_s pid1_idle_cpu_pct pid1_top_thread_cpu_pct ui_idle_cpu_pct idle_write_kib_s_total idle_write_kib_s_top_process idle_ram_mib app_open_ms_max ui_cpu_pointer_pct ui_event_max_ms ui_event_p95_ms; do grep -q \"\\\"\$id\\\"\" '$HERE/runtime-budgets.json' || exit 1; done"
done_tests
