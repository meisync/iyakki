# Round 4 device lane log, apps-macmini-disk (Mac mini 2018), 2026-12-14

Machine `macmini-disk`, core b85d43dffd89, UI ui-6650f7b9ed83, 3840x2160. The machine also runs build pods; nothing of them was touched. State-only (`IYAKKI_DEVTEST_NO_PICTURE=1`).

Start state: SAMPLE opened the SAMPLE app (so the Widget test bench switch was off); FLOWS opened the usual screen (so the Flows new-screens switch was off). End state: the scenario turned the Flows switch on and off again; SAMPLE still opens SAMPLE; the Flows list is empty. The other new-screens switches could not be read (the switches have no readable state) and were not touched.

| Scenario | Result | What it ran |
|---|---|---|
| r4-flows-whole-page (dist/devtest/scenarios/r4_flows.py) | 67 of 68 checks pass, one FAIL (finding) | templates (13, asks), a flow made, step list editing with typed text, number field, Undo/Redo, graph tools, Text view, Save, Publish twice, History, Go back to version, a real run (HTTP 200) with Output/Log/Attempts/Input/Timing/Graph/QA report, Export, Import, webhook made and Turn on asked, Delete asks and deletes |

The failing check is KI-14101: the webhook of a deleted flow stays on the Webhooks page as `(flow removed)`. The fix is in code (test first: red on a Mac, then green); the device still runs the old core, so the three to four orphan rows made by this lane's runs stay on the machine until a core with the fix is installed.

Rows raised: none. The seven APPS rows under Test 70 (F-SDK-7442, 960, 3604, 1064, 7424, 6300, 7701) need a finger drag, a Linux sandbox that installs (KI-9581, KI-9490), the older tile that was deleted, a microphone, or a picture model: not provable on this machine with the dev client. The rows at 70 (FLOWS 1161, 1540, 1160, 1543) had their evidence lines added in their Notes but still name parts the dev client cannot send (drag, pan, wheel, pinch) or that were not run, so they stay at 70.

Other findings: KI-14102 (the confirm button of the Publish question is drawn `Publi…`), KI-14103 (Publish with no change is asked and then refused). `iyakki-agent` test `cloudflows::tests::replicas_starting_at_the_same_instant_on_a_real_volume_never_both_lead` failed once in the Mac run of the `flows::` group (a timing test on a real volume; not touched by this change).
