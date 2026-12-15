## Test-driven development (standing rule, owner 2026-12-01)

Every new feature and every fix is made test first:

1. **Red.** Write the test that describes the behaviour (a unit test, a golden frame, a real-socket test) BEFORE the code. Run it and see it FAIL for the right reason (not a typo or a missing import). A bug fix starts with a test that reproduces the bug.
2. **Green.** Write the smallest code that makes it pass. Run it and see it pass.
3. **Refactor** with the tests green. Run the neighbouring tests of the crate again.

Report both runs (the failing one and the passing one, with the exact command). A row's Impl is not raised for code that has no test that failed first, and Test is still only what was RUN (30 fakes, 50 the ceiling for fakes, 70 against the real thing in part, 100 a real run). When a test cannot be written first (a screen, a device, real hardware), say so in the row and mark Manual `needed`; do not skip the tests that can be.

## Every fix and test is tracked (owner rule, 2026-12-11)

A fix or a test that exists only on a branch is a fix that can be lost. For every fix, feature or test lane, from the day it starts:

1. **A line in `docs/development/BRANCH-TRACKER.md` before the first commit**: branch, what it holds, status (HELD, BETA2, LANE, CUT, MERGED) and the merge condition. `dist/release/branch-tracker.sh` fails when an unmerged `alpha.17/*` or `release/*` branch has no line, and the release gate (`release-green.sh`) runs it, so a forgotten branch fails the gate.
2. **A fix for something that used to work gets a guard in the gate**: a test in the normal layers, and a name in a checked-in list when the thing is a set (for example `dist/release/chat-tools-required.txt` for the tools every assistant must be offered), so the next loss fails a layer and not a person.
3. **Merge in the open**: after a merge run `python3 dist/features/migrate-impl-test.py`, look for duplicate row and KI ids, run `feature_matrix` and `known_issues`, set the header counts of KNOWN-ISSUES.md from what the test prints, and move the branch's line to the merged list in the tracker.
4. **A branch that is deliberately not merged says why** (HELD) and who decides; it is never just left.
