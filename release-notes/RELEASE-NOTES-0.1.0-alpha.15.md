# IYAKKI 0.1.0-alpha.15: release notes

*An OS for agents.* The release after [alpha.14](RELEASE-NOTES-0.1.0-alpha.14.md), cut on 2026-12-09. This is an alpha: it promises nothing about stability, data formats or
upgrade paths (see [SECURITY.md](../SECURITY.md) and [KNOWN-ISSUES.md](../KNOWN-ISSUES.md)). What is only partly true is listed in the known issues; an item below is not a
promise that it was tried on real hardware.

**Gate status, stated plainly:** the full release gate was NOT green on this tag. The last full gate on this line (commit 566e497ee, 2026-12-09) ended `PASS-WITH-FLAKES`: no
test failed alone; five tests failed only under parallel load (cloudvoice microphone, fan service, the real-Chrome tiles test, the Bluetooth pane, the clip scan). Their
causes were fixed in the tests afterwards, but those fixes were not run through a full gate, and the image was not built from this tag. The owner cut the line on
2026-12-09 and moved to alpha.16. The next gate runs on the alpha.16 line.

## What is in it

* **Machines and the fleet.** Listing, approval and typing between paired computers, leaving work; the host picture is still flat (KI-6003) and the Machines tile sits in no Home group (KI-6002).
* **UI SDK.** More apps and widgets on the SDK: the Work pane, dialogs on the Material Dialog (24 of 26 sites), a step-file test runner that also runs against a device, the Files family (Disks opens Files at a mounted drive), object-storage vault reading (fakes only), quiet hours for the morning brief (off by default).
* **Chat.** The stock widget tools are now offered when a message names stocks or a widget (owner bug 36); one approval for a bulk copy to a server place, recorded in the activity log.
* **Phone app.** Pairing, Home, the QR page and a wallet; the Home QR tile no longer also presses the tile under it.
* **Hardware runs.** Dated notes on a Lenovo, an HP, a MacBook Pro, a Mac mini and a Raspberry Pi 5 (see docs/TESTED-HARDWARE.md).
* **Tests.** Test numbers rose on about thirty SDK rows (fakes only, so 50 at most); a ticker-typing bug on the home stock panel was found and fixed.

## Known problems worth knowing

* Settings > Developer mode shows a raw "I/O error (os error 5)" when the USB stick is pulled, with no message to reconnect it (owner bug 37, queued).
* The time zone card's top edge overlaps the top-bar chips (KI-6005).
* The calendar now opens the SDK version by default; the old calendar tile is still reachable by choice and not yet removed.
* Not seen on real hardware yet: the Bluetooth popup, the sound test, Ctrl+Alt+S, a real host picture, the dialog fades.

The full lists are in [KNOWN-ISSUES.md](../KNOWN-ISSUES.md) and [FEATURES.md](../FEATURES.md).
