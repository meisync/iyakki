# The smart gate: test only what a change can have broken

**For:** anyone who runs or changes the release gate. **You will get:** what `release-green --smart` selects, what it never skips, how a smart pass differs from a full green gate, and what is not proven yet.

## Why

The full gate runs every test of the 160 crates (about 45 minutes on the build host). After a change to a few crates most of that run repeats results that cannot have changed. The smart gate runs the crates a change can reach and leaves the rest for the full gate that a release still needs.

## What it does

`./run.sh release-green --smart [--base REV] [--commit REV]` works like the full gate, with one difference: each layer (core, apps) tests only the crates named by `dist/release/affected-crates.py`.

* **Base.** `--base REV`, or by default the commit of the newest `RESULT: PASS` run under `~/iyakki-work/green` (a smart pass and a pass with flakes never count as a base). With no base every crate is tested.
* **Which crates.** A crate is affected when a changed file lies under its folder, or when it depends (normal, dev or build) on an affected crate. The graph comes from `cargo metadata --offline` (no build).
* **What widens the run.** A change to `Cargo.toml`, `Cargo.lock`, the toolchain, `.cargo/`, or the gate's own scripts and lists (`dist/release/known-flaky.txt`, `test-layer.sh`, `test-with-rerun.sh`, `release-green.sh`, `dist/scripts/testlayers.py`) tests every crate.
* **What always runs for a document.** A change to `FEATURES.md`, `KNOWN-ISSUES.md`, `docs/`, `legal/` or the ratchet data of `iyakki-core` adds `iyakki-core` and `iyakki-core-api` (the contract tests of the core layer, which read those files), but not their dependents.
* **Python tests.** A change under `dist/autotest/`, `dist/scripts/` or `dist/features/` runs `python3 -m unittest discover -s dist/autotest/tests` and `dist/release/test_affected_crates.py`.
* **Unmapped files.** A changed file that belongs to no crate and to none of the groups above is listed as `UNMAPPED` by `affected-crates.py`. With `--strict` it counts as a change to every crate. The smart gate does not use `--strict` yet: look at the list when a new kind of file appears.
* **The same rerun logic.** Failures are run again alone (`test-with-rerun.sh`); a flake that is not in `known-flaky.txt` still fails the run.

## What a smart pass is not

* The verdict is `PASS-SMART`, never `PASS`, and `RESULT.txt` says which crates were tested. It writes no stamp.
* `--image` refuses a smart run: an image, a tag or a cut needs a full `PASS`.
* It cannot see a test that reads a file of another crate without depending on it, or a change in the environment. Files of kinds the table does not know show up as UNMAPPED for that reason. A full run is still required for the cut and should run nightly.

## Look at the selection without running anything

```
python3 dist/release/affected-crates.py --base REV --explain      # each crate and why it is in
python3 dist/release/affected-crates.py --base REV --layer apps --p   # the `-p a -p b` for cargo
```

## Tested and not tested

* `dist/release/test_affected_crates.py`: 13 tests of the selection on a synthetic workspace (file to crate, longest folder wins, transitive dependents, cycles, document and Python changes, unmapped files).
* Run on the real workspace 2026-11-25: 43 changed files since `17d1c75fb` selected 23 of about 160 crates.
* **Not yet run end to end** on the build host: `release-green --smart` itself (the shell wiring was checked with `bash -n` and with an empty selection in `test-layer.sh`). First real run: see the row F-QA-18.
