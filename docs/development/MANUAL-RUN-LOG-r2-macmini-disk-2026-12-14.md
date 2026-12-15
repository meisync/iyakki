# Round 2 device lane log, macmini-disk (Mac mini 2018), 2026-12-14

**Machine:** `macmini-disk`, core of image alpha.11, UI program patched during the run from ui-be36000d3d10 to ui-6650f7b9ed83 (`dev ps` checked). Driven with `target/debug/iyakki dev --device macmini-disk` from a private dev home. The machine was left in SAMPLE as found; nothing was installed or changed.

**Runner:** `./run.sh device-ui --device macmini-disk` could not take a single screenshot, before or after the UI patch (`the screen did not answer in time`, KI-9564 persists with the new UI). The first run errored on every scenario. A state-only mode was added (`IYAKKI_DEVTEST_NO_PICTURE=1`, test in `dist/devtest/tests/test_devui.py`): checks read `dev state` text and button names, picture checks are skipped and said so.

| Scenario (new, `dist/devtest/scenarios`) | Result on the machine (state only) |
|---|---|
| runs-tabs | PASS |
| flows-templates | PASS on its own run (the first run in the full list ERRORED: the app did not show in time while the machine was loaded) |
| dash-open | PASS |
| lab-tabs | PASS |
| voice-read-aloud | PASS (text of the app is hidden; button names and the picture-free text check) |
| sample-tabs | PASS |

Existing scenarios on this machine: git-app-clone-form PASS; every scenario that waits for a Settings page (`wait ... page=X`) ERRORED because this core's `dev state` gives no page name; home-launcher, model-picker, ide-* FAIL only because they need pictures or OCR. 6 passed, 16 failed, 2 skipped in the full list.

**Fixes checked by hand**
* KI-9962 SAMPLE editor typing: SAMPLE, Edit tab, a touch tap on the first line gave `focused: a text field`; `input text QZ` arrived in the editor line (`Try the wallpaper pickerQZ`); Undo put it back. The WIDGETS bench Editor view itself was not tried (the bench stays off by the brief), so the KI stays `fixed in code` with this note.
* KI-10401 sound test result: not provable here, the machine has no microphone (`No microphone found: plug in a USB microphone...`). The chime test showed `Started: playing a test sound.` that stayed on screen while the next line said `last test: Played a short chime on plughw:0,0.` (the status line does not change to an end line).
* KI-10201 Firewall: Settings, Firewall, Presets, Apply with the firewall OFF says `There is nothing to apply: the rules in force are what you see.` while the page says FIREWALL OFF and `Choose Standard to protect this computer`. Not fixed in the sense of the KI: nothing is applied, no Keep or Undo countdown. Nothing was changed on the machine.

**Findings (for KNOWN-ISSUES, no ids added to rows from this lane):** screenshots never answer on this machine (KI-9564, still, with the new UI); `dev state` has no `page` line, so page scenarios cannot run here; the chime status line stays at Started; Firewall Apply says nothing to apply while the engine is off. No crash or odd drawing of the new UI was seen (UI 275 to 490 MB, running).

**Rows raised:** none. The scenarios prove tiles open and their tabs are drawn; every row in this group has a clause beyond that, so no Test value was raised.
