# Rules for an agent lane (written 2026-12-02, for the "SDK Impl 90 tonight, 100 tomorrow" push)

Target (owner): SDK Impl 90% by midnight 2026-12-02, 100% by the night of 2026-12-03. The number is Impl of the rows `progress-stats.py` counts as SDK.

## The two things that move the number

1. **Finish rows.** A row counts when its behaviour is written. Take the rows nearest 100 first, then planned rows with a clear code part.
2. **Do not add rows.** Every new planned row is one more row at Impl 0 and lowers the number (today's 100 split rows cost about 8 points). Split a part off only when it truly needs hardware, a real cluster or an owner decision; say which in the row note. Never narrow a row's text just to reach 100.

## How to work

* Start: `git fetch <the lead's checkout> release/alpha.13 && git reset --hard FETCH_HEAD`, then your own branch.
* Read `docs/development/IDE-HANDOFF-SPLIT.md`, `docs/development/ALPHA-8-DECISIONS.md` (section 2026-12-02), `docs/development/TDD-RULE.md`, `CONTRIBUTING.md` and the skills `.claude/skills/iyakki-app-development`, `iyakki-sdk-component`, `iyakki-feature-rows`.
* Test first: failing test, run it, see it fail for the right reason, smallest code, run green. Report both runs with the exact command and say plainly where there was no clean red. Comments on everything you add (what, why, how to remove).
* Impl is what is written (name the code and a test that runs it). Test is only what ran: 30 fakes, 50 ceiling for fakes, 70 real in part, 100 a real run. Park, never deprecate.
* Build and test: `~/iyakki-work/bin/rcargo "$PWD" test -p <crate>` strictly one run after another in your worktree; app crates need `--features testing` (shell tests also `--features iyakki-agent/testing`); touch edited files before a build; goldens through rcargo with `--config 'env.IYAKKI_GOLDEN_WRITE="1"'` (chat: `IYAKKI_BLESS=1`, core surface: `IYAKKI_CORE_SURFACE_WRITE=1`), then copy the file back from `/mnt/iyakki-build/src/<worktree>/` with scp. Everything runs in the background with output to a file; no foreground call over about 100 s; no `pkill -f`.
* Before you finish run `-p iyakki-core --test dependency_ratchet`, `--test boundary`, `--test layer_split` (a new crate needs a line in `dist/scripts/crate-layers.txt`), `--test feature_matrix`, and `python3 dist/sdk/gen-widget-docs.py` if you added an SDK module (add it to a PAGES entry). Ratchets only go down; a migrated tile names `AppCx` only at the App trait's entry points.
* FEATURES.md: edit only your rows. Do NOT touch the Totals line, `docs/development/partial-ceiling*.txt` or `LANE-LEDGER.txt`; the lead reconciles. Run `python3 dist/features/migrate-impl-test.py` and the matrix test, then restore the Totals and ceiling files.
* Security: stricter choice when a plan is silent, and say so in the row note. No personal names, home paths, hosts, tokens or keys in files or commits.
* Commit often on your branch, message ending `Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>`. Do not push.
* Keep going until your context is nearly used or the rows are done, not after the first few. Report: per row Impl/Test before and after, exact commands, what was left and why, commit ids.

## Two build hosts (added 13:55: the AMD host was at load 49 on 16 cores, builds took 10 minutes)

* Crates that build on macOS (the SDK and the pure Rust crates: `iyakki-ui-sdk`, `iyakki-app-*`, `iyakki-settings-*`, `iyakki-shared`, `iyakki-core-api`, `iyakki-uikit`, `iyakki-approot`, `iyakki-picdecode`, ...) run on the two Apple Silicon Macs: `mcargo "$PWD" test -p <crate>` (the wrapper from the build-host folder) (same arguments as rcargo; it picks the less loaded Mac). Their golden writes land on the Mac: copy back with `scp <user>@<mac>:<mac work folder>/m-<worktree-name>/<path> <path>` (the host is printed on stderr).
* Linux-only crates (`iyakki-agent`, `iyakki-apps`, `iyakki-shell`, `iyakki-compose`, `iyakki-core` ratchets, anything that needs `--features iyakki-agent/testing`) stay on `rcargo`.
* If `mcargo` fails to compile a crate for a macOS reason, fall back to `rcargo` for that crate and say so in the report.

## Never block the UI thread (added 2026-12-20)

A change that calls a port, the core, a model, a file or the network from `tick()`, an event handler or a click handler is wrong. Use a background reader or a job with progress, draw from the last data, and test with a deliberately slow fake port. Details and the checklist: docs/development/NEVER-BLOCK-THE-UI.md.
