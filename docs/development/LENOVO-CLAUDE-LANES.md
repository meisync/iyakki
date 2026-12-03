# Hand-off for a coding agent on the Lenovo (written 2026-12-01)

Context: the owner's targets for Sunday 2026-12-06 06:00 are in [SUNDAY-TARGETS-2026-12-06.md](SUNDAY-TARGETS-2026-12-06.md) (Impl toward 99.7%, Test 80%, core and SDK tests
100%). Run `python3 dist/features/progress-stats.py` for the numbers and `--gap` for the rows under Impl 100. Other lanes are already running (STORE, LAB and CHAT on the
SDK, the AgentSettings facade); the lanes below do not overlap them.

## Your lanes (one branch each, from `release/alpha.13`)

1. **`lenovo/sdk-board-tales`**: BOARD on the UI SDK (F-SDK-1221, 1222, 1223 partial; 3101, 3103 planned) and TALES on the UI SDK (F-SDK-1101 partial; 3110 planned).
2. **`lenovo/sdk-pdf-runs`**: PDF on the UI SDK (F-SDK-998 partial; 3600, 3601 planned) and RUNS (F-SDK-283, 329 partial; 285, 330 planned).
3. If you finish both: the long tail. `python3 dist/features/progress-stats.py --gap` lists every row under Impl 100; pick rows whose feature text names an app or a port
   and that no lane above holds; say in the row's notes what you did.

## How to work (the same rules as every lane)

* Read `docs/development/IDE-HANDOFF-SPLIT.md` (the pattern for anything the core serves), the skills in `.claude/skills/` (`iyakki-app-development`, `iyakki-sdk-component`,
  `iyakki-feature-rows`) and `AGENTS`-style rules in `CONTRIBUTING.md`.
* Tests first. Impl is how much is written; Test only for what you RAN (30 fakes, 50 the ceiling for fakes only, 70 and 100 need a real run: never raise it for something
  that was not run). A part you cannot build is split into a NEW planned row (the next free `F-SDK-n`) and the built part stays, but a part that is only a real run (a device, a cluster, a parity run) is NOT split off: leave Test low and Manual `needed`. Park, never deprecate.
* Edit your own rows and new rows only. Do not touch the Totals line, `docs/development/partial-ceiling*.txt` or other lanes' rows; the lead reconciles them after a merge.
* The Lenovo has no Rust toolchain on the host: build and test in Jobs in your developer namespace (the K8s and Tasks tabs of the AI IDE; `rust:1.99`, the `src` and
  `build` claims; `cargo test -p <crate>`; app crates need `--features testing`). One `-p` at a time.
* Never put a personal name, a home path, a host address, a token or a key in a file or a commit. No push to a public remote; commit on your branch and hand the branch to
  the lead (a push to the owner's own Git server if the person allows it, otherwise `git bundle`).
* Security-sensitive or cross-crate design decisions: stop and ask. Report honestly what ran and what did not.

## What the lead needs back

Per row: Impl and Test before and after, what ran (the exact command), any new rows, anything left. The lead reads every diff before it enters `release/alpha.13`.

To ship a skill, tile app or tool to the private store for a test on a device, follow [AGENT-PUBLISH-TO-PRIVATE-STORE.md](AGENT-PUBLISH-TO-PRIVATE-STORE.md).

## Test-driven development (standing rule, owner 2026-12-01)

Every new feature and every fix is made test first:

1. **Red.** Write the test that describes the behaviour (a unit test, a golden frame, a real-socket test) BEFORE the code. Run it and see it FAIL for the right reason (not a typo or a missing import). A bug fix starts with a test that reproduces the bug.
2. **Green.** Write the smallest code that makes it pass. Run it and see it pass.
3. **Refactor** with the tests green. Run the neighbouring tests of the crate again.

Report both runs (the failing one and the passing one, with the exact command). A row's Impl is not raised for code that has no test that failed first, and Test is still only what was RUN (30 fakes, 50 the ceiling for fakes, 70 against the real thing in part, 100 a real run). When a test cannot be written first (a screen, a device, real hardware), say so in the row and mark Manual `needed`; do not skip the tests that can be.
