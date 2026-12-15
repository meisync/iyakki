# Getting confident that code proven on fakes works for real (owner ask 2026-12-02; start 2026-12-03)

Problem: most of today's rows are Test 30 or 50 (fakes only), written by AI lanes. A passing fake test shows the code is consistent with the fake, not with the real thing. Goal: make the gap measurable and shrink it.

## Queue for 2026-12-03 morning, in this order

1. **Real-device evidence sweep (no code).** `dist/autotest/evidence-run.py RESULTS --device NAME --client PATH` (DOCTOR always; the widget panes where the "new screens everywhere" switch is on and the Widgets app is open) on every paired machine: Pi 5, Mac mini 2018, MacBook Pro, HP, Lenovo. Results under `~/iyakki-work/evidence/<date>/<device>/`. A passing check cited by a row raises that row's Test honestly (never above what ran). Tonight: DOCTOR-only run on the HP and the MacBook Pro (read-only).
2. **Conformance harness (a lane).** One test body per port trait, generic over the implementation, run on the in-memory fake AND the real adapter (a temp folder, a real socket, a recording runner). First ten ports: UpdateCentre, RunLogPort, GitPort, CalendarFacet, FilesPort, ModelsPort, VaultPort, ChatDeskPort, JobsPort, CamerasAdminPort. A disagreement means the fake lied: fix the fake or the adapter, and say which. Pattern to copy: `crates/iyakki-compose/tests/update_centre_real.rs`.
3. **Mutation check (a script, in-house).** `dist/scripts/mutate.py CRATE`: for the lines a lane added, flip a comparison, drop a call or return early, run that crate's tests, report the mutants that survive. Run on a sample of today's lanes to measure how often the tests catch real breakage. No third-party tool.
4. **Independent review.** A fresh agent per merged lane reads the diff and tries to break it (security-sensitive lanes first: Hands-off, board runner, app roots, containers, audio objects).
5. **QEMU smoke on every push** (existing `dist/qemu/tilewalk-run.sh`, `session-checks.py`): the scenario code of lanes R6 and Z is written, not run.

## Rules that stay
Test is only what ran (30 fakes, 50 ceiling for fakes, 70 against the real thing in part, 100 a real run). Each fake gets a one-line fidelity note: which real behaviours it leaves out.
