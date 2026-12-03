# Tasks for the AI IDE agent on the Mac mini 2018 (2026-12-01)

For the coding agent in the AI IDE (workspace `iyakki-src`, repository `meisync-iyakki`). The lead cannot see the IDE's chat, so the work and the report go through git.
Targets and why: [SUNDAY-TARGETS-2026-12-06.md](SUNDAY-TARGETS-2026-12-06.md) (core and SDK tests, real runs). You run on Linux with a real cluster, which is what these rows need.

## Setup (once)

1. `git fetch origin` and start each task from `origin/release/alpha.13`: `git switch -c ide/<task> origin/release/alpha.13`.
2. Read `.claude/skills/iyakki-feature-rows/SKILL.md`, `docs/development/TDD-RULE.md` and `docs/development/LANE-RULES.md`.
3. Build and test in a Job in your developer namespace (the K8s and Tasks tabs; `rust:1.99`; claims `src` and `build`, the compressed `build-z` when it exists; `cargo test -p <crate>`; app crates need `--features testing`). One `-p` at a time.

## Rules

* Tests first: write the test, see it fail for the right reason, then make it pass. Report both runs.
* A row's Test is raised only for what you RAN: 30 fakes, 50 the ceiling for fakes only, 70 against the real thing in part (a real socket, a real process, a real folder), 100 a real run on hardware. Allowed values 0, 30, 50, 70, 100. If a row cannot honestly go up, leave it and say why.
* Edit only your own rows in `FEATURES.md`; after edits run `python3 dist/features/migrate-impl-test.py`. Do not touch the Totals line or `docs/development/partial-ceiling*.txt`.
* Never write a personal name, a home path, a host address, a token or a key into a file or a commit.
* Commit on your branch (one small commit per row group, the message names the rows, what ran with the exact command, Test before and after). Push the BRANCH to `origin` (never `main`, never `release/*`, never a force). Do not merge.
* Stop and say so in the last commit message if a Mac or the cluster runs out of disk. Do not delete other people's folders.

## Task `ide/core-real-tests`: core rows from Test 50 to 70 with real-socket and real-process tests

Rows (each is at 100/50 today): F-CORE-12, F-CORE-13 (access model and broker: the real broker over a real socket and a real second process), F-CORE-14, F-CORE-30 (client session endpoint: a real connection to `/connect`), F-CORE-33 (relay transport: a real outgoing connection to a local listener), F-CORE-16 (compatibility gates: the real scripts on the real repository), F-CORE-07, F-CORE-08, F-CORE-18 (the contract types, the Settings domain and the pushed events through a real socket).
Look at the cited tests of each row in `FEATURES.md`, find what only a fake does today, and add the real-thing test beside it (model: `crates/iyakki-compose/tests/remote_exec_real.rs`). Raise Test to 70 only for a row whose new test passed on the cluster.

## Task `ide/sdk-linux-tests`: Linux-only SDK rows from Test 30 to 50 or 70

Rows (each is at 100/30 today and cannot be tested on a Mac): F-SDK-1412, F-SDK-1413, F-SDK-763, F-SDK-1360, F-SDK-1481, F-SDK-1482, F-SDK-1442, F-SDK-2310, F-SDK-6707, F-SDK-6708, F-SDK-6730.
For each: read the row, write the missing test (a served-object real-socket test where the row says the core serves it; a unit test of the pure check where it is pure), run it on the cluster, and set Test to what ran. A row whose note says only a real device run is left (a camera, a screen) stays at 30 with a note: do not split it into a zero row.

## What the lead does with it

The lead reads each diff before it enters `release/alpha.13`, runs the matrix test and the gate on the merge, and records the numbers. Branches with no push are not seen.
