## Test-driven development (standing rule, owner 2026-12-01)

Every new feature and every fix is made test first:

1. **Red.** Write the test that describes the behaviour (a unit test, a golden frame, a real-socket test) BEFORE the code. Run it and see it FAIL for the right reason (not a typo or a missing import). A bug fix starts with a test that reproduces the bug.
2. **Green.** Write the smallest code that makes it pass. Run it and see it pass.
3. **Refactor** with the tests green. Run the neighbouring tests of the crate again.

Report both runs (the failing one and the passing one, with the exact command). A row's Impl is not raised for code that has no test that failed first, and Test is still only what was RUN (30 fakes, 50 the ceiling for fakes, 70 against the real thing in part, 100 a real run). When a test cannot be written first (a screen, a device, real hardware), say so in the row and mark Manual `needed`; do not skip the tests that can be.
