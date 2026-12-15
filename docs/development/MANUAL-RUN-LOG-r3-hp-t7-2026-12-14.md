# Round 3 run log, lane r3-hp-t7, 2026-12-14

Machine: HP Pavilion Laptop 16-af0xxx, dev name `hp-t7`, image IYAKKI 0.1.0-beta.1 (built 2026-12-11), UI program `ui-6650f7b9ed83` (the round-2 patch), 1920x1200, signed in as admin, developer mode (Trusted computer). GPU: NVIDIA Ampere (4 GB, about 2.5 GB usable). Client: a copy of the dev client in the lane's own scratch folder, own dev home. The runner of dist/autotest refuses to start above 85 percent disk, so the dist/devtest runner and hand runs were used. Evidence (pictures, run reports) is outside the repository. Unit tests ran on a Mac build host with mcargo (one run at a time, two test threads).

## Scenarios (dist/devtest/scenarios)

| File | Result on hp-t7 | What it does |
|---|---|---|
| store-setup-tile-cards.scn | PASS | Store, Setup: tiles with status words, the machine line, sections |
| settings-fleet-create-dialog.scn | FAIL at the last step (KI-13403) | Fleet page, Create fleet dialog, Save with empty names shows the error line, Esc must close only the dialog; on this image Esc leaves Settings |
| store-setup-show-all-not-recommended.scn | FAIL (KI-13401) | Show all AI tools on, a card must carry `Not recommended: ...`; none does here. The switch was put back off by hand afterwards |

## Hand runs

| Step | Result |
|---|---|
| Store, Setup, Show all AI tools | 26 items become 30; Hardware section lists Vulkan and CUDA; the banner says tools are marked not recommended; no card has the mark (KI-13401) |
| Details of the Vulkan card | the popup says `Not recommended here: the best GPU here (...) has under 6 GB usable for models` |
| Settings, Fleet (experimental) | page drawn; Create fleet dialog, Save empty gives `Give the fleet and this computer a name.`; Esc: see KI-13403 |
| Settings, Platform services | Gitea and Private store listed `not installed`, Read again, Connect an existing service; Upgrade and Remove not run (nothing installed) |
| Store, Installed, Remove on a skill | the question names what it removes and says the skill keeps no data; Cancel (Esc) closes it, nothing removed; the keep or delete choice needs an app with data and this machine has only system tiles (F-SDK-9905 not run) |
| Settings, Cloud mode, Show all AI tools | switched on and off by hand, left off |

## Rows

| Row | Old | New | Evidence |
|---|---|---|---|
| F-SDK-8620 | 100/50 | 100/70 | scenario store-setup-tile-cards PASS, pictures of the grid |
| F-SDK-485 | 100/50 | 100/70 | Fleet page, Create fleet dialog and its validation run; the member actions not run |
| F-SDK-805 | 100/50 | 100/70 | the Material dialog footer, error line and Esc seen in Settings and Store |

## KIs

KI-13401 open (no Not recommended mark on the HP cards; the same driver draws it in a green unit test), KI-13402 fixed (runner), KI-13403 fixed in code (Esc in a Settings dialog); test run on the Mac: `iyakki-app-settings` 71 passed.
