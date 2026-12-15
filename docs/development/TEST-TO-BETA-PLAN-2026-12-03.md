# Test to beta: the plan (owner, 2026-12-03: "if there is a will, there is a way"; target mid next week, around 2026-12-09)

Where we are (2026-12-03): Impl 95.7%, Test 59.8% over all rows; SDK building blocks Impl 93.7%, Test 47.6%; CORE Impl 100%, Test 70.5%; APPS Impl 95.9%, Test 43.3%.
Beta gate 2 in `BETA-GOAL.md` says Test 75% or more; the owner wants the number as high as honestly possible (the word was 99.99%). Test is only what RAN (0, 30, 50, 70, 100; 100 is a real run, 70 the real thing in part, 50 the ceiling for fakes).
The rule that does not move: a row's Test is raised only from a result that exists (a test, a scenario, a result file); a row that needs hardware we do not have stays `Manual needed` with the reason.

## The levers, in the order of cost

| # | Lever | What moves | Who runs it | When |
|---|---|---|---|---|
| 1 | Real-run sweeps on every machine: DOCTOR and the Widgets panes (`dist/autotest/evidence-run.py`, needs Settings > Appearance > WIDGETS test bench on; panes need the scroll fix) | widget, port, DOCTOR rows to 70 (some 100) | the lead on each paired machine | HP, KV260, Pi 5 done; Lenovo, Mac mini 2018, MBP next |
| 2 | Conformance harness: one test body run against the fake AND the real implementation of a port (first ten ports) | fakes become proven, 50 to 70 | a Sonnet lane per five ports | 2026-12-04 |
| 3 | QEMU scenarios on the gate image: one boot, named checks per feature row (`QEMU-TESTS.md`) | hundreds of core and SDK rows at once to 70 | a lane writes scenarios, the gate runs them | 2026-12-04 to 12-06 |
| 4 | Real-socket tests in place of fakes for the served objects | 50 to 70 for core and SDK rows | lanes by area | 2026-12-04 to 12-07 |
| 5 | Mutation script (change one line, see a test fail) | proves a Test number is earned; finds tests that cannot fail | one lane | 2026-12-04 |
| 6 | Hardware rounds: the five machines, the person in the loop (pairing, power, cards, a phone, a screen) | the 100s | the owner and the lead together | 2026-12-06 to 12-08 |
| 7 | The full gate on Sunday 2026-12-06 (both layers, flakes told from failures, the signed lean image and its QEMU boot) | the green gate of beta gate 3 | the lead, AMD host to itself | Sunday |

## Daily target (all rows, Test)

2026-12-03 evening 62% (sweeps), 12-04 70%, 12-05 78%, 12-06 (gate) 84%, 12-07 90%, 12-08 95%, 12-09 as high as the evidence honestly allows; the remainder is listed row by row with its reason (a machine we do not own, a person's eyes, a vendor service). The number is reported after every batch.

## Rows that cannot reach 100 without things we do not have

Mac mini 2014 and the MacBook Pro (Apple hardware rows), Apple Silicon (VM route), a camera, a TPM, a Thunderbolt link, the vendor DPU design (K1), the full web engine on the Pi 5 (needs a documented aarch64 builder), the Jetson Nano. They are `Manual needed`, never an invented 100.
