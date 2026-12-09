<p align="center">
  <img src="crates/iyakki-shell/assets/logo.png" alt="IYAKKI logo" width="160">
</p>

<h1 align="center">IYAKKI: an OS for agents</h1>

<p align="center">
  A small, memory-safe operating system written in Rust, built around an AI assistant<br>
  that can <em>do</em> things on your computer, only with your permission, in plain sight.<br><br>
  <a href="LICENSE">Apache-2.0</a> · <a href="release-notes/README.md">Release notes</a> · <a href="https://meisync.github.io/iyakki/progress.html">Progress page</a> · <a href="docs/INDEX.md">Documentation</a>
</p>

> **Alpha, for developers and testers. Not for production.** Data formats and upgrade paths are not promised to stay stable. The USB writer **erases the whole drive you pick**: use a spare stick or SSD. Read [`KNOWN-ISSUES.md`](KNOWN-ISSUES.md) first.

## What it is

IYAKKI is an operating system where the assistant is a first-class citizen. It can read your files, run tools, open web pages and start containers, but everything it touches goes through one permission model: risky steps stop and ask (*Allow once / Allow for this session / Deny*), every decision is written to a tamper-evident log, and untrusted code runs in a sandbox. It runs on your own machine and talks only to the models you connect (a local Ollama, a server on your network, or a cloud provider with your own key in an encrypted vault). IYAKKI ships no model.

More about the idea, the architecture and the base OS: [`docs/PROJECT-OVERVIEW.md`](docs/PROJECT-OVERVIEW.md).

## Install

There is one image to download, the **lean x86-64 image**. Get these files from the [latest release](https://github.com/meisync/iyakki/releases):

| File | What it is |
|---|---|
| `iyakki-<version>-x86_64-lean.img.zst` | the stick image (compressed) |
| `SHA256SUMS` and `SHA256SUMS.sig` | checksums and their signature |
| `install.sh` | downloads, checks and writes the image for you |
| `iyakki-usbwrite-<version>-linux-x86_64` | the disk writer (Linux; a macOS build exists too) |

**1. Write the stick** (a spare USB stick or SSD of 4 GB or more; it will be erased). The easy way, on Linux or a Mac:

```
sh install.sh x86_64
```

It downloads the image, checks the signature and the sums, shows the disks it found, and asks you to type the name of the disk you want erased (the writer asks a second time). By hand on Linux: unpack with `zstd -d`, check with `sha256sum -c SHA256SUMS --ignore-missing`, then `sudo iyakki-usbwrite write IMAGE DISK`. There is no Windows writer yet. Never pick your computer's own disk.

**2. Start from the stick** (the firmware boot menu; on an Intel Mac hold the Option key). With Secure Boot on, enrol the project's key once (see [`docs/SECURE-BOOT.md`](docs/SECURE-BOOT.md)) or turn Secure Boot off.

**3. First start.** A welcome card asks you to make the administrator account. Then you sign in and see Home: tiles for every app. The first start also gives the stick its own data volume, so your account and files are still there after a restart.

**4. Connect a model.** Settings, Models: add an Ollama or other server, or a cloud key you own.

Other ways in: a **Raspberry Pi 5** or **AMD Kria KV260** card image (separate downloads: [`docs/BOARD-RPI5-FIRST-BOOT.md`](docs/BOARD-RPI5-FIRST-BOOT.md), [`docs/BOARD-KV260-FIRST-BOOT.md`](docs/BOARD-KV260-FIRST-BOOT.md)), a **virtual machine** with QEMU ([`docs/QUICKSTART.md`](docs/QUICKSTART.md)), or **from source** on a Linux PC: `./run.sh window` opens the shell in a desktop window ([`CONTRIBUTING.md`](CONTRIBUTING.md)). Which machines were tried and what worked: [`docs/TESTED-HARDWARE.md`](docs/TESTED-HARDWARE.md). Something wrong: [`docs/TROUBLESHOOTING.md`](docs/TROUBLESHOOTING.md) and [`docs/RECOVERY-GUIDE.md`](docs/RECOVERY-GUIDE.md).

## The phone app (experimental)

An Android app (APK, Android 10 or newer) connects your phone to an IYAKKI computer. Download `iyakki-mobile-<version>-experimental-debug.apk` from the release and install it (copy it to the phone and open it, or `adb install -r FILE.apk`). It is signed with a debug key, so it is a tester build, not a store build.

* **Connect.** On the computer: Settings, Remote access, Connect a client, make a one-time link or QR code. In the app: scan it, or type the computer's address. The link carries the one-time certificate check, so nothing else is typed. If the phone uses an OpenVPN app to reach home, the app hands off to it.
* **Two ways to look at a computer.** *Remote screen* shows the computer's own picture. *Mobile view* draws the same Home, tiles and apps on the phone itself and talks to the computer for the work, so it is lighter. You choose per computer. Mobile view is off by default for a phone: switch it on at the computer (Settings, Remote access, Connect a client, the phone's tile) or tap *Ask the computer* in the app, and the person at the computer approves it.
* **What you can do.** Files (browse, upload, download), the clipboard shared with the computer, the AI IDE's agent inbox (answer an agent's question from the phone), and optional notifications when an agent needs you (off by default, costs battery). A long press on a computer in *My computers* offers Forget. The phone stays signed in for a number of days you set at the computer.
* **Where it stands.** Tried on one Android phone and an emulator. There is no iPhone app. Details: [`docs/development/MOBILE-CLIENT-PLAN.md`](docs/development/MOBILE-CLIENT-PLAN.md).

## Linking computers: master and host (experimental)

Two or more IYAKKI computers can be paired into a group. From the **master** you can look at and use a **host** computer's screen with your own keyboard and mouse (the Machines switcher), and send work to hosts: a build or test run goes to a member of the group, which reports progress back. Pair the computers in Settings (Fleet and Remote access), choose which one is the master, and approve the request on each computer. The host shows a notice while its screen is shared, with a button to stop sharing. Built and run over loopback sockets and fakes; the run between two real machines is still to be done. Plans and the wire design: [`docs/development/MULTI-MACHINE-SWITCH-PLAN.md`](docs/development/MULTI-MACHINE-SWITCH-PLAN.md), [`docs/development/FLEET-AND-MODEL-ROUTER-PLAN.md`](docs/development/FLEET-AND-MODEL-ROUTER-PLAN.md).

## How far along it is

Each feature is a row in [`FEATURES.md`](FEATURES.md) with two numbers:

* **Implemented** is how much of the feature's behaviour has been written (code written).
* **Tested** is how much has actually been run: 30 means parts or fakes, 50 is the most a run against fakes can reach, 70 means run against the real thing in part, 100 means fully run for real.

Snapshot of **2026-12-06** (3020 rows: 433 done, 2453 partial, 108 not started, 26 parked or replaced):

| Area | Implemented | Tested |
|---|---|---|
| Everything | 96.9% | 61.2% |
| Core (the system program) | 100% | 70.5% |
| UI SDK | 95.2% | 52.3% |
| Apps | 99.2% | 52.0% |

The numbers move daily; the live version, with every area, is on the [progress page](https://meisync.github.io/iyakki/progress.html). "Tested" rises only when something was run on a real machine or against the real service, so it moves more slowly than "Implemented". What is known to be broken or never tried is in [`KNOWN-ISSUES.md`](KNOWN-ISSUES.md) and [`docs/KNOWN-LIMITS.md`](docs/KNOWN-LIMITS.md).

## Releases

All release notes are in [`release-notes/`](release-notes/README.md) (newest: [0.1.0-alpha.14](release-notes/RELEASE-NOTES-0.1.0-alpha.14.md)). The running list of changes is [`CHANGELOG.md`](CHANGELOG.md).

## More

* All documentation: [`docs/INDEX.md`](docs/INDEX.md). Users: [`docs/USER-GUIDE.md`](docs/USER-GUIDE.md), [`docs/FAQ.md`](docs/FAQ.md). Administrators: [`docs/ADMIN-GUIDE.md`](docs/ADMIN-GUIDE.md). Builders: [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md), [`CONTRIBUTING.md`](CONTRIBUTING.md), [`BOUNDARY.md`](BOUNDARY.md).
* Questions and ideas: GitHub **Discussions**. Bugs and hardware reports: GitHub **Issues** (attach the output of `iyakki doctor`, see [`docs/DOCTOR.md`](docs/DOCTOR.md)). Security problems: [`SECURITY.md`](SECURITY.md), not a public issue. More in [`SUPPORT.md`](SUPPORT.md). Community rules: [`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md).
* **Licence:** [Apache-2.0](LICENSE), free for any use, commercial too; dependencies are permissive only. Images carry GPL and LGPL base programs as separate executables; the sources come with each release. See [`LICENSING.md`](LICENSING.md).
