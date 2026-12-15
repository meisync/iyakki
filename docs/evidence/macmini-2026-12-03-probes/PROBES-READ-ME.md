# Behaviour probes on the Mac mini, 2026-12-03 (first real run)

Build: release/alpha.14 at 4ef143643 (device profile). Run: `evidence-run.py --probes`, 116 checks: pass 88, fail 12, could not run 16.

Of the 11 probes, 1 passed (modalform) and 10 failed. **None of the 10 is evidence that a widget is broken.** In every failing probe the line the probe expected was missing from the `dev state` text both before and after the step (the state text of the Widgets pane does not carry those lines under the guessed wording), so the probe could not see any change. The probe texts were guessed from source (see fixtures/probes.json). No FEATURES.md row was raised or lowered from this run.

Next: read the real state text of each pane once on a device, put the real lines into the probe table, run again.
