# Pack 0.1.0-beta.1-pack1216o

Built from merge line integration/beta.2-m3 head 257c008fe (GRUB-keeping route, dist/buildroot/grubpack.sh, recovery mode). 2026-12-17.

Carries since 1216n: coreux (installation keys with slashes, wizard backend served by the core: KI-37400/37401), bridgetools (Claude Code offered every installed app's tools; New chat starts on the Settings model: KI-37500/37300), qemu85 test-script changes only.

- Build: core (`-p iyakki-core --no-default-features --features iyakki-core/device`) and UI (`-p iyakki-ui-bin --features socket-shell`), profile device, musl: both rc=0.
- Pack manifest: `secure_boot: true`.
- Build outputs sha256 (before image packing): core 335b9855..., UI 1f9bb87b...
- In the image / on the devices: iyakki (core) `ca813f62eebcd048f739e78e66cc2d34f7a607862c8c3fb064e2328ea94cd896`, iyakki-ui `350000fc30ea93220d043d97181a2064bad1501f36684394a7c7d10ba310fcc6`.

## QEMU (grubpack-update-test.py, scratch account, before any push)
Phases 1-4 ran to the end (rc 0): baseline boot and pairing (baseline version pack1216n), `dev update` on a GRUB volume, reboot onto the new version (sign-in screen reached), GRUB as first stage boots to sign-in. No donor baseline image, so no "previous version" entry in the QEMU run.

## Devices (dev update + dev reboot + one sign-in from the owner-given file)
| device | update | after reboot | sha256 core/UI | panic lines in system log |
|---|---|---|---|---|
| HP | exit 0 | Sign in, then Home | match | 0 |
| Lenovo | exit 0 | Sign in, then Home | match | 0 |
| Mac mini 2018 | exit 0 | Sign in, then Settings | match | 0 |
| Mac mini 2014 | exit 0 | no screen: see below | match (via dev shell) | 0 |

Mac mini 2014: the core came back on the new version (dev info: built 2026-12-18, peer heard), sha256 of both programs equals the image's, no panic. The UI program could not start: the display probe found all four connectors disconnected ("no monitor detected after 40 probes"), `/dev/fb0` did not exist, the UI gave up after repeated quick exits and the last-resort rounds. This looks like no monitor attached or awake, not a pack fault, but it was not confirmed on a screen. No sign-in was typed (no screen to check first).

Not pushed: MacBook Pro, Pi 5, KV260 (signed update refused on aarch64).
Chat with models was not tested (another lane does device checks).
