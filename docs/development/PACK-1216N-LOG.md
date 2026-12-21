# Pack 0.1.0-beta.1-pack1216n

Built from merge line integration/beta.2-m3 head 9cdbfe624 (GRUB-keeping route, dist/buildroot/grubpack.sh, recovery mode). 2026-12-17.

- Build: core (`-p iyakki-core --no-default-features --features iyakki-core/device`) and UI (`-p iyakki-ui-bin --features socket-shell`), profile device, musl: both rc=0.
- Pack manifest: `secure_boot: true`.
- Build outputs sha256 (before image packing): core 3894bbca..., UI 4cb75868...
- In the image / on the devices: iyakki (core) `741dbf8b225d0396f96286098961becc0f9a36130f892ecb0c33b4009d317d51`, iyakki-ui `94b48d3b300e0b96ec5ba7e9190c5bc4162e8de9382f871bf15bfc7c72678caa`.

## QEMU (grubpack-update-test.py, scratch account, before any push)
Phases 1-4 passed: baseline boot and pairing, `dev update` on a GRUB volume, reboot onto the new version (sign-in screen reached), GRUB as first stage boots to sign-in. No donor baseline image was available, so the baseline had no older kernel/root to replace and the grub.cfg listed no "previous version" entry (the real devices do keep one).

## Devices (dev update + dev reboot + one sign-in from the owner-given file)
| device | update | after reboot | sha256 core/UI | panic lines in system log |
|---|---|---|---|---|
| HP | exit 0 | Sign in, then Home | match | 0 |
| Lenovo | exit 0 | Sign in, then Home | match | 0 |
| Mac mini 2018 | exit 0 | Sign in, then Settings | match | 0 |
| Mac mini 2014 | exit 0 | Sign in, then Home | match | 0 |

Not pushed: MacBook Pro, Pi 5, KV260 (signed update refused on aarch64).

## Agent status checks (KI-37000), read-only system log
HP: `agent claude-code: auth check state=ready decided_by=vault ... env_from=person's home HOME=/home/admin`.
Lenovo: `agent claude-code: auth check state=ready decided_by=program_status exit=0 env_from=person's home`; copilot ready (own_files).
Chat with models was not tested.
