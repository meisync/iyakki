# IYAKKI 0.1.0-alpha.14: release notes

*An OS for agents.* The release after [alpha.13](RELEASE-NOTES-0.1.0-alpha.13.md), cut on 2026-12-06. This is an alpha: it promises nothing about stability, data formats or
upgrade paths (see [SECURITY.md](../SECURITY.md) and [KNOWN-ISSUES.md](../KNOWN-ISSUES.md)). What is only partly true is listed in the known issues; an item below is not a
promise that it was tried on real hardware.

**Gate status, stated plainly:** the full release gate has NOT been run on this tag. It is planned for Monday 2026-12-07; the result will be added here. The lean x86_64
image of the draft release was built from an earlier commit of this line (486238a67), so it does not contain every change listed here.

## What is in it

* **Phone app and Mobile view (EXPERIMENTAL).** Pair by a one-time link, see the computer's Home and apps on the phone, files, clipboard, the list of computers (long press for
  Forget), keep signed in with a days setting (Off, 1, 7, 14, 30; 14 is the default), and a top bar of icons. A session that was resumed from a saved key cannot answer approval
  cards; those are answered on the computer. Tried on one Android phone only; the new top bar and the long press are not yet seen on a phone.
* **Machines (KVM).** A computer can host its screen to a master computer with shared input rules. Run only in part on real machines.
* **Settings.** Cards, rows and a side navigation, and a search filter that keeps the parent category label on each result.
* **AI IDE.** The agent inbox and subtasks.
* **Touch.** Pinch zoom works in the Browser on an HP touch screen and a Mac mini touch monitor (after a USB-C replug on the Mac mini).
* **Tests.** QEMU scenario runs on the lean image: dated notes on 59 rows; 24 core scenarios still fail and are not yet classified (KI-5251).

## Known problems worth knowing

* The first-run time-zone card covers the bottom-right corner in a small window (KI-5250).
* Touch on the HP can stay silent after a cold boot that follows Windows (cause open).
* The Mac mini touch monitor starts in single-finger mode after a restart until the USB-C cable is replugged.

The full lists are in [KNOWN-ISSUES.md](../KNOWN-ISSUES.md) and [FEATURES.md](../FEATURES.md).
