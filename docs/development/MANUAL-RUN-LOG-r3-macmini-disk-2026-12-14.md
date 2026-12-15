# Round 3 device lane log, macmini-disk (Mac mini 2018), 2026-12-14

**Machine:** `macmini-disk`, core b85d43dffd89, UI ui-6650f7b9ed83. The machine also runs build pods; nothing of them was touched. Driven with the dev client from a private dev home, state-only (`IYAKKI_DEVTEST_NO_PICTURE=1`): a screenshot still never answers here (KI-9564, tried again, 10 s timeout).

| Scenario (`dist/devtest/scenarios/r3_apps.py`) | Result | What it ran |
|---|---|---|
| git-app-changes-and-diff | PASS 9/9 | GIT: four clones listed, one opened, Changes and History, a changed file's diff with Copy diff / Side by side / Back, a commit |
| ide-git-tab-clone-button-and-dialog | PASS 6/6 | AI IDE Git tab: Clone... button, dialog, Cancel |
| ide-git-tab-connections-and-state | PASS 8/8 | Connections view, Add connection, repository table, tab switch keeps the view |
| tales-write-and-library-controls | PASS 11/11 | Write tab controls, Language and Model dialogs, Library tab |
| edit-new-tab-type-undo-find | PASS 10/10 | Open picker, New tab, two keys, Undo, Redo, Find bar |
| files-places-and-drives | PASS 4/4 | places, Drives with Eject; the all-files question was left unanswered |
| settings-power-page-agrees | FAIL (finding) | Balanced is Chosen, the line says the processor is in Performance; the log says `governor performance`: KI-13501 |

First runs errored for harness reasons (the IDE was left in front by hand; the guard refuses a click on a label that says Power and a key before a field has focus; two Back buttons), fixed in the scenarios. Rows raised: F-SDK-7402, F-GIT-12, F-GIT-14, each 50 to 70, with what was not run named in the row. F-SDK-947, F-SDK-967, F-PWR-01 and F-SDK-2465 were exercised but not raised (every clause needs more than the buttons and tabs). Not done on purpose: Allow or Deny on the Files question, a profile click on Power, staging or committing in the real clones. Markdown preview, IDE Browser tab and the Files standard folders could not be checked (the IDE and Edit hide their text; the grant is the person's).
