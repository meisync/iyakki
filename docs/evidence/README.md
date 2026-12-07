# Real-run evidence

Result files of `dist/autotest/evidence-run.py` from real machines (one folder per machine and day). Each JSON names the check, the app, what was done, what was observed, the screen and the time, and whether it passed, failed or could not run. `python3 dist/autotest/evidence-rows.py docs/evidence/<folder>` lists which FEATURES rows a check could back. A row's Test is raised from such a file only where the real run covers the row's behaviour (70 = the real thing in part, 100 = a real run of the whole row); the row's Notes name the folder.

* `hp-2026-12-03`: HP Pavilion 16, alpha.14 programs, Widgets bench and DOCTOR: 105 checks, 88 passed, 2 failed (the runner expected stale group-page text), 15 could not run (the DOCTOR rule fires only when its condition holds).
* `macmini-2026-12-03`: Mac mini (Macmini8,1), alpha.14 programs, Widgets bench and DOCTOR: 105 checks, 87 passed, 2 failed (the same stale group-page text), 16 could not run (a DOCTOR rule fires only when its condition holds; no camera on this machine).
