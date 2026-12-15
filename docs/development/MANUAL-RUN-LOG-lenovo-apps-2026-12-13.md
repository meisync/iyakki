# Manual real-run log, lane lenovo-apps, 2026-12-13

Pattern of MANUAL-RUN-LOG-2026-12-13.md. Machine: Lenovo Legion Pro 5 16ARX8, dev name `lenovo-105` (192.168.68.105), image alpha.12, core 0.1.0-beta.1, 2560x1600, dev client `state` before every input.

| Row | Result | How it was run | What was seen | Not covered | Evidence |
|---|---|---|---|---|---|
| F-SDK-3400 removing software, an item that something else needs | 70 to 100 | Home > Devices & System > STORE > Setup; Install Kokoro (plan page, Install); Details Lemonade (`Needed by: Kokoro, Voice: Whisper tiny + Kokoro`); Remove Lemonade; Remove pressed with the blocker; `Remove what needs it first: yes`, Remove; Details Kokoro, Remove Kokoro, Also delete its data yes, Delete it | Kokoro installed in about 20 s; the Lemonade review said `Kokoro needs this and is installed` and Remove did nothing while blocked; with the choice on, Remove answered `Kokoro is only its own data, so it is removed only when you choose to delete the data too. Nothing was changed.` (KI-10040); Kokoro removed on its own card with the last question; Lemonade pod stayed Running (`dev kube get pods -A`); the card was back to Not installed | a removal that fails half-way (F-SDK-7443) | dev client output of this run |
| F-SDK-3401 Show all AI tools switch | stay 70 | Setup page read | no switch is drawn: nothing is hidden on the Lenovo (both graphics cards listed) | the switch | none |

Not run: F-SDK-3402 sign-in note and F-SDK-3404 second cluster (one cluster, no sign-in card), F-SDK-981 pod busy answer (By service still one host group, KI-8401).
