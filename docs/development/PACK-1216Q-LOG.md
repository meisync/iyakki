# Pack 0.1.0-beta.1-pack1216q

Built from the merge line integration/beta.2-m3 head c6eef81da (branch lane/pack1216q), GRUB-keeping route (dist/buildroot/grubpack.sh, recovery mode), same procedure as pack 1216p. 2026-12-17/18.

Carries since 1216p: KI-39970 (the bundle card says a left-out member is left out) and KI-39950 (a tile app's saveFile writes a file into Downloads through the core files or fails honestly), on top of everything in 1216p (HP, Lab and Voice fixes).

## Build
Profile device, musl, --locked (the lock file needed no change), CARGO_BUILD_JOBS=4, shared target /mnt/iyakki-build/target-main: UI and core both rc=0. Sizes: core 151069256 bytes, UI 125901928 bytes.
Build outputs sha256 (before packing): core 3ee7368cd5f935c3f4135c45bf97bc80b506f0573c7da5f1438b375ad479688d, UI 32aa167df2ba457e2e2364561ad8d2f34803c8d8b6012d1ec8aea23b74044695.
Pack manifest: `secure_boot: true` (key and certificate through the environment only).
In the image and on the devices (the pack strips the programs): iyakki (core) `79945e7aa9dc224f632869e353561b9ff85f144800e180de2024b51c9f511fdc`, iyakki-ui `83ea205906150c8e2270f42541baed326ccaadf9a56128983bc9b9569ab4c624` (read out of root.sfs of the lean image with unsquashfs; equal on all four devices).

## QEMU
- grubpack-update-test.py phases 1-4 (baseline pack1216p): rc 0, GRUB as first stage boots to the sign-in screen.
- bundle_battery.py in ONE clean guest: 13 of 13 PASS. The check install_card_of_a_bundle_is_grouped_by_member now asserts a `left out` line under `Also brings Hologram (hologram)` and none under the other members (KI-39970 proven).
- saveFile (KI-39950): scratch probe tile (dev install --open), SaveFile then `Choose where...`: the app got `saved` and /home/admin/Downloads/probe-out.txt exists, 16 bytes `hello from probe`. The failing-write path was not run in the guest (unit tests only).
- qemu85 batches on a second clean guest: boot_status_file PASS, chat_without_a_model_keeps_the_message_pending PASS, header_rules_are_a_table PASS; btrfs_zstd_mounts needed c.btrfs_gz set by hand (harness note: the ctx has no default), then PASS; usb_attach_card_and_second_drive FAILED once (`still mounted after Unmount`, first run in that guest) and PASSED on the rerun in the same guest (39 s); the first failure was not investigated, so it is a possible flake.

## Devices (dev update, dev reboot, one sign-in from the owner-given file only at the sign-in screen)
| device | update | after reboot | sha256 core/UI vs image | panic lines in the persistent kernel log | notes |
|---|---|---|---|---|---|
| HP (hp-t7) | exit 0 | Sign in, then Home | match | 0 (only the `panic=20` command line word) | model.chat lemonade/qwen3-coder-30b, model.vision lemonade/Gemma-4-E2B-it-GGUF unchanged |
| Lenovo (lenovo-105) | exit 0 | Sign in, then Home | match | 0 | |
| Mac mini 2018 (macmini-disk) | exit 0 | Sign in, then Store (restored app) | match | 0 | |
| Mac mini 2014 (mini2012) | exit 0 | no screen (monitor undetected, as before) | match via dev shell | 0 | dev info: built 2026-12-18, up after reboot; no sign-in typed |
Not pushed: MacBook Pro, Pi 5, KV260.

## Rows
- KI-39970 and KI-39950 moved to docs/development/KNOWN-ISSUES-FIXED.md with the evidence above.
- F-CORE-15 stays Test 70 (the update and remove all-or-none paths ran only in unit tests); F-APPS-45 stays 70 (other gaps open). Notes added to both rows. No Test number raised.
- migrate-impl-test.py: partial 2659, partial-ceiling.txt = 2659 (unchanged).
