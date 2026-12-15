# IYAKKI 0.1.0-alpha.12: release notes

*An OS for agents.* The release after [alpha.11](RELEASE-NOTES-0.1.0-alpha.11.md), cut on 2026-12-01. This is an alpha: it promises nothing about stability, data formats or
upgrade paths (see [SECURITY.md](../SECURITY.md) and [KNOWN-ISSUES.md](../KNOWN-ISSUES.md)). What is only partly true is listed in the known issues; an item below is not a
promise that it was tried on real hardware.

## A compressed build volume

Builds in a container need room, and a `target` folder is large. alpha.12 can keep the dev cluster's build storage on a compressed volume:

* The kernel carries Btrfs (and F2FS, XFS, exFAT, NTFS3, UDF, HFS+, CIFS, EROFS and FUSE) as **loadable modules**, never built in; nothing loads until it is needed.
* The image carries an empty Btrfs template made at image-build time (no Btrfs tools in the image). The core makes a sparse image file under the data folder, mounts it with
  `compress=zstd:3`, and points the dev cluster's local-path storage at it. A build's `target` folder takes three to five times less room (a plan figure, not yet measured
  on a real build) and can never fill the disk that holds the person's data.
* Three core actions, each reachable by chat: `build_volume_status` (free), `build_volume_make` and `build_volume_grow` (administrator only, always asks, audited by
  names, no path from the caller). The volume is mounted again at start, off the boot path, and a failed mount never blocks boot.
* `dist/buildhost/devbuild.py` builds on the compressed claim when the volume exists and on plain storage when it does not.
* The KVM host modules (`kvm`, `kvm_intel`, `kvm_amd`) ship in the kernel layer, about 3.7 MB unpacked. Nothing uses them yet (virtual machines are a later item,
  F-SDK-6601). The module aliases could let the system's hardware scan load them at start on a CPU with virtualization support; on the Mac mini 2018 they were
  **not** loaded after a restart.

Checked on the Mac mini 2018 (real image, real core, real kernel modules): `build_volume_make` of 8 GB answered that the volume was mounted with `compress=zstd:3`
and the cluster's storage pointed at it; a new claim's volume was created under it (`build-z`, on the compressed folder, while the other claims stay on plain storage);
`build_volume_status` reported it; and after a restart of the machine the volume was **mounted again by the core at start**. **Not checked:** a real build's
compression ratio, `build_volume_grow`, KVM itself (no virtual machine was started), and `kube load` into the compressed volume (it refuses, see Not done).

## The assistants can check in work

The core's `git_stage`, `git_unstage`, `git_commit` and `git_push_work` tools (work branches only, `origin` only, never a force) are offered to external agents such as
GitHub Copilot and Claude Code through the approval bridge; each asks the person.

## More of the screen program's facade is served by the core

Served this way since alpha.11, each with the golden list of the facade and, where it could run, a real-socket test: `helpers_b4` (22 of 32 methods), the direct-link
(USB-C) engine, the Browser's custom headers (values only go in, the core adds the headers; the full web engine applies no custom headers until it has a per-account
rule set), the Browser sound status words, and the earlier items listed in the changelog. The Radio play calls are guarded by a test (they were lost in the split once).

## Fixed

* A workspace lock of an earlier run of the same process id is stale (KI-3907).
* The developer-namespace builds survive the cluster losing the status of a finished job (KI-3908).
* A pushed program patch is bound to the image it was made on, so an image update retires it (KI-3909).
* The Copilot login test no longer depends on the build host being signed in; the boot prefetch test no longer depends on the host's disk pressure.

## Not done, and not proven (read this)

* **Part of the split is still open (KI-1097).** Four generated facade traits (`AgentChat`, `AgentSettings`, `AgentSound`, `AgentVault`) have 46 methods, about 37 called by
  pages, all at the quiet default; `story`, `tool_wraps` and the audio-owned calls wait for the core to own speech and playback (decided, queued); ten `helpers_b4`
  methods need a core lookup of the workspace; six live-object helper methods and `computer_hooks`/`tool_wraps_b3` (no page calls them) stay quiet.
* `kube load` refuses a volume that is not under the cluster's own plain storage, so a developer-computer build cannot load its source into the compressed claim yet.
* About 25 real-socket tests of the new served objects ran on Linux in the gate; none of the new calls ran against real touch screens, casting players, USB-C cables
  or Thunderbolt hardware.
* **The alpha.12 image did not reach the sign-in screen on the Lenovo Legion Pro 5** (menu and loading screen, then blank). The same disk boots to a running system in
  QEMU (loader, kernel, first stage, new root, supervisor, network), and the files on it match the build byte for byte, so the cause is either the screen program or
  something specific to that machine's GPUs; it was rolled back to the previous version. It was not tried on other hardware with this image.
* Everything in alpha.11's list that is not repeated above is unchanged.
