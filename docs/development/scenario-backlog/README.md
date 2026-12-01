# Scenario backlog triage (2026-11-25)

**For:** the lanes that write autotest scenarios and the owner who sets the Test target. **You will get:** which of the 351 rows at Test 50 with Manual: none and no scenario can be proved by a screen scenario, and why most cannot.

The 351 rows were read by four reviewers (one slice each, `triage-slice1.md` to `triage-slice4.md`; nothing was run, strings were checked against the Rust source). Classes: **A** one scenario proves every clause of the row; **B** one visible clause can be proved (the row needs an `a`/`b` split first); **C** cannot be proved by a screen or a QEMU guest; **D** unclear.

| Class | Rows |
|---|---|
| A | 0 |
| B | 65 (13 already have their `a` sub-row scenario) |
| C | 282 |
| D | 4 |

**What it means for the Test average.** A split adds a new sub-row; one more row near the average moves it by about +0.002 points, so about 52 splits are worth about +0.1. The parents keep their API clauses and stay at 50. The average moves only when a row that already exists rises: the sub-rows that already have scenarios (about 25, worth about +0.5 together) and nothing else a scenario can reach today.

**What blocks the C rows** (in slice files, row by row): a cluster or sandbox (about 25), a chat model, model server or fake service because the `net` profile does not exist (about 25), real hardware, a cloud tenant, a library or host command with no screen, a clean guest that cannot start with data already in it (a dashboard, a flow, a workspace with a board), no fake Git host. Building the runner features (a fake cluster, fake services, seeded guests) is the way to make about 100 of them provable; that is development work, not test writing.

**Stale rows noticed** (for the matrix lane): F-HOTSPOT-15 (Bluetooth sharing is said to be "not built" and `crates/iyakki-devctl/src/nap_server.rs` exists), F-EDIT-15 (lists a language server as not done), F-CORE-18 and F-CORE-26 (Notes say not started, Impl is 100), F-GEMVOICE-07 (Notes say Impl 70, the row says 100).

Weak sub-rows ("this card is present", F-INST-16, F-INST-17, F-INST-22) prove very little and should not be created just to reach a rung.
