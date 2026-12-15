# alpha.14: the plan (opened 2026-12-03, from the alpha.13 cut `c8c2ceb46`; the workspace version stays 0.1.0-alpha.13 until the alpha.14 cut)

Owner rules in force: the full release gate runs on Sunday 2026-12-06 (before that: smart tests on what changed); Test is targeted mid next week for beta; park, never deprecate; test first; everything reachable by chat with approvals; everything the app layer needs from Linux goes through the core.

## First items (the owner asked for them)

1. **Keyless try-it model providers** (Kilo AI Gateway free models, OVHcloud AI Endpoints): off by default, a per-person consent card, audited by service and model only, limits said in words. Lane K (`lane-k`). Endpoints and terms are verified from the providers' own pages, not from memory.
2. **Hari's widget board, status bar and stock bar** (Q-HARI-WIDGETS): rebuilt through the core, the quotes' key in the vault; the old commit carries a key-shaped file that the owner must revoke and replace.
3. **Store SDK and Bluetooth screens** (`UX-REVIEW-2026-12-03-STORE-BLUETOOTH.md`, 38 faults): the privacy fault first (a sign-in account address printed in the Claude Code row), then the cut-off titles, the contradicting "pairing closed" note, the catalogue switch with no button, one phone state in two cards.
4. **Bluetooth name** `iyakki-<machine name>-<number>` (Q-BTNAME) and the **audio lag** (Q-AUDIO-LAG).

## SDK to 100 (the triage doc `SDK-100-TRIAGE-2026-12-03.md`)

Done in alpha.13: lanes W6-1 (widgets: radial fills, scroll, MultiLine, RichText, fling), W6-2 (Settings panels), W6-3 (FIREWALL tile ABI 3, CHAT My documents), W6-5 (files, USB, storage). Still to do: W6-7 (boot, Pi, real time), W6-8 (app screens and migrations), and the carry-over branches:
* `lane-w6-4-wip-unverified` (background-app inbox lines F-SDK-7412, helper adoption F-SDK-4902): never compiled, finish `livechildren::plan` and `keep_running`, then test; NOT to be merged as it is.
* `lane-w6-6` (the touch bar module moved into `iyakki-core-local`, F-SDK-1380): never build-checked; run `-p iyakki-apps --lib --features testing`, `-p iyakki-shell` and the matrix before merging.
* W6-3's unfinished `revise`, `versions`, `restore` for TALES (F-SDK-9400): a saved patch in the lane's scratch notes.
* Owner decisions asked by the lanes: how an open-link request is approved (F-SDK-3904: a new core API call and a card per link, web links only?); whether app ids may be kept for people who did not turn the resume switch on (F-SDK-4901, a privacy decision); which version and refusal code an unknown `Hello.mode` gets (F-SDK-6501); where the commit identity of the Git wizard is kept (F-SDK-7804).

## Test to beta (`TEST-TO-BETA-PLAN-2026-12-03.md`)

Levers: real-run sweeps on every machine (HP, KV260, Pi 5 done; Lenovo, Mac mini 2018, MacBook Pro next; the sweep needs the Widgets bench switch and a scroll fix in the runner), the conformance harness, QEMU scenarios, real-socket tests, the mutation script, hardware rounds. Daily targets in the plan; the full gate on Sunday 2026-12-06.

## Devices and boards

Pi 5: Wi-Fi join, the full web engine (needs a documented aarch64 builder first, Q-PI5WEB), the card image v2 is the base. Jetson Nano: parked (the board still has `DEFAULT iyakki` on its eMMC extlinux; restore steps in `JETSON-NANO-PLAN.md` section 10). KV260: the vendor DPU check K1 waits for a design.

## Housekeeping

* The runner `dist/autotest/evidence-run.py`: scroll to buttons below the fold and fix the stale "Form rows" expectation.
* `rcargo test -p iyakki-apps` without the feature set does not compile at the tip (story_tests fields); the companions' workspaces go stale (they cannot fetch): hand them a bundle, not a row already done.
* The private tag `v0.1.0-alpha.13` on the Git server points at `c28085d77` (before the public-export fixes); moving it needs the owner's explicit yes.
