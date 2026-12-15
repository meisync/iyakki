# IYAKKI 0.1.0-alpha.13: release notes

*An OS for agents.* The release after [alpha.12](RELEASE-NOTES-0.1.0-alpha.12.md), cut on 2026-12-03. This is an alpha: it promises nothing about stability, data formats or
upgrade paths (see [SECURITY.md](../SECURITY.md) and [KNOWN-ISSUES.md](../KNOWN-ISSUES.md)). What is only partly true is listed in the known issues; an item below is not a
promise that it was tried on real hardware.

## Phone sound over Bluetooth plays

On the split image the Settings Bluetooth page runs in the screen program, and that is where the sound hub lived, while the speaker was registered in the core. A phone that
connected got "no speaker set up for Bluetooth audio". Three fixes, found one after another on real machines:

* the core serves its Bluetooth audio route over the socket and registers the speaker at start; the screen program asks the core;
* an app opened from the Home screen is attributed to itself, not to the shell (Settings had no Bluetooth access when opened that way);
* "Let a phone pair" uses a sequence that reads the controller first and, when the kernel refuses a step, says which command and what the controller's settings were.

**Checked:** a Samsung phone paired and played ("playing from Galaxy F15 5G, SBC 44.1 kHz joint stereo") on a Raspberry Pi 5, a Lenovo laptop and an HP laptop (Realtek, MediaTek
and Broadcom controllers). **Not checked:** volume and mute through the mixer, a long play, AAC, and a phone that reconnects before Settings is opened (the listeners start with
the first Bluetooth audio view). There is a little lag (queued: Q-AUDIO-LAG).

## Boards

* **Raspberry Pi 5:** a Quick install item for the Wi-Fi and Bluetooth firmware (the Cypress licence text first, a pinned and checksummed download, nothing shipped; installed as a driver
  pack, with a restart offered), a rebuilt card image, and the board test steps in `docs/development/BOARD-IMAGES-RECIPE.md`. **Checked on the board:** Wi-Fi scans both bands, the
  Bluetooth controller works, tether works, and the DOCTOR sweep passed 44 of 59 checks with none failing (the rest could not run on that hardware).
* **KV260:** the boot menu entries now carry the carrier card's device tree, which fixes the missing display (KI-1031). **Checked:** it boots with the DisplayPort display and the sign-in screen.
* **Jetson Nano:** a plan only (`docs/development/JETSON-NANO-PLAN.md`), with facts read from a real board; nothing boots yet. Parked.

## Fixed

* KI-3937: a clean restart no longer reports "the last session ended unexpectedly". A clean-shutdown marker is written and read; a real crash is still reported (seven new tests).
* The build host: `rcargo` no longer copies the agent worktrees (91 GB) to the build host.
* Five gate ratchets that had drifted (GRUB removal test, flaky patterns, hard-coded colours, session-end list, bare worker threads) are green again.

## The UI SDK and the apps on it

About forty feature rows moved forward in this release, most of them with tests over fakes (not yet run on a device): the Files app (copy, move, share, search), Radio on the tree view, the
Git connection wizard (a test before saving; a step for the commit name and email), the K8S "Launch cloud mode" card, TALES (cover, coverage, picture log; writing a story in the browser tile),
FLOWS and DASH tiles (assistant port, live picture of a run, source form over the tile wire), the Edit tile opening a file another tile asked for, the model chooser widget shared by the
AI IDE and Settings, chat and the assistant's model kept across a core restart, the DOCTOR and evidence results in one store, connection logs of tunnels and the VPN, background apps,
Settings pages that run their tools (Bluetooth, Browser, and 38 more earlier), the USB attach card model, the Desktop folder and the standard folders, and per-folder sharing as a model.
App roots reach tile apps through a read-only door, app containers get a key from the person's vault, and a screen restart hands a session back by account.

Hands-off approval mode for a trusted developer computer (secrets preselected per workspace, own-namespace cluster actions; every auto-answer audited) is in.

## Known limits (see KNOWN-ISSUES.md)

The Jetson Nano and the full web engine on the Pi 5 are not done. The Store and Bluetooth screens need a design pass (queued). The Bluetooth name others see is the chip name (queued).
The real-Chrome test needs Chrome on the build host (environment). Rows that are only a real run on a device stay at a low Test number.
