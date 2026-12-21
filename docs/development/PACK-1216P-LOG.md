# Pack 0.1.0-beta.1-pack1216p

Built from the merge line integration/beta.2-m3 head 9b5669468 plus one commit that brings Cargo.lock up to the workspace (internal members only; the build uses --locked), GRUB-keeping route (dist/buildroot/grubpack.sh, recovery mode). 2026-12-17/18.

Carries since 1216o: Voice three-tab redesign and speed presets, Lab fixes (Browse, vision model, clipboard list, Screen parked), camera fix for the Lab, touch two- and three-finger swipes, model-load stall line, STT picker, chatpending, disksold, bridgetools2 live tool offer, ratchet and gate-fix changes.

- Build (profile device, musl, --locked, CARGO_BUILD_JOBS=4): core (`-p iyakki-core --no-default-features --features iyakki-core/device`) and UI (`-p iyakki-ui-bin --bin iyakki-ui --features socket-shell`): both rc=0. Sizes: core 151069256 bytes, UI 125922408 bytes (not a stub; core not 208 MB).
- Build outputs sha256 (before image packing): core 19b0bada8c54..., UI 34a97201ae4b...
- Pack manifest: `secure_boot: true` (signing key and certificate through the environment only).
- In the image / on the devices: iyakki (core) `375a6db7345fc7e062ee21673299f8c47ce33b7b5d3b6f706e33462fe77a894b`, iyakki-ui `b6b27c61d0fb36c2f89cc5f0f5a6e724f24efa910be339832a872985f9ad694b`.

## QEMU boot test (grubpack-update-test.py, before any push)
Phases 1-4 passed (rc 0): baseline boot and pairing (baseline label pack1216o), `dev update` on a GRUB volume, reboot onto the new version, GRUB as first stage boots to the sign-in screen.

## QEMU batteries (one guest of this pack's lean image, KVM, paired, root door; machine=QEMU)
- dist/devtest/core/bundle_battery.py: refusals, members, automatic migration, WASM migrator, pending wizards listed: PASS. wizard_runs_on_the_screen: PASS on the fresh guest (w twice opens the setup form; KI-37401 seen fixed). apps_access_page_lists_approvals_and_the_brokers_log and apps_access_revoke_on_the_screen: PASS in a second run (KI-37400 seen fixed). In the first run the access page check failed only because the open wizard form was still on the screen; in the second run the wizard check failed because the earlier run's waiting wizards come first for w. Each of the 8 checks passed at least once on this pack.
- dist/devtest/qemu85 (batch_a, batch_b): boot_status_file PASS, btrfs_zstd_mounts PASS, chat_without_a_model_keeps_the_message_pending PASS (KI-37600 seen fixed), header_rules_are_a_table PASS after the check was changed to read the column titles as text lines (the page now draws the table with Sort by buttons; KI-37601 seen fixed). usb_attach_card_and_second_drive FAIL (twice: a ssh banner timeout once, the attach card did not come up once); not investigated, no row raised for it.
- Evidence: res-*.json, driver.log, qemu-grubpack.out in the pack working folder (outside the repository).
- Rows raised: F-SDK-3706, F-SDK-7496 and F-SDK-8303 Test 50 to 70. F-CORE-12, 13, 15, 24, 25, 28 stay at 70 (notes added): the wizard form was only opened, not answered to its end, the install card and the Cameras hub were not run. feature_matrix (5 passed) and known_issues (1 passed) ran on the AMD PC; partial ceiling unchanged (2662).

## Devices (dev update + dev reboot + one sign-in from the owner-given file)
| device | update | after reboot | sha256 core/UI vs image | panic lines in system log | models |
|---|---|---|---|---|---|
| HP (hp-t7) | exit 0 | Sign in, then Home | match | 0 | chat lemonade/qwen3-coder-30b, vision lemonade/Gemma-4-E2B-it-GGUF unchanged |
| Lenovo | exit 0 | Sign in, then Home | match | 0 | not read |
| Mac mini 2018 | exit 0 | Sign in, then Settings (restored app) | match | 0 | not read |
| Mac mini 2014 | exit 0 | no screen: see below | match (via dev shell) | 0 | not read |

Mac mini 2014: core back on the new version (dev info: built 2026-12-18), hashes equal, no panic. There was no screen before the update either (no monitor detected; /dev/fb0 does not exist, the splash retries log it). No sign-in typed. The owner needs to plug in or wake a monitor to confirm the UI.

Not pushed: MacBook Pro, Pi 5, KV260.

## Core Test lane core100q (2026-12-17, QEMU on the AMD PC, same lean image of this pack)
- bundle_battery.py in ONE clean guest: refusals, members, automatic migration, WASM migrator, pending wizards listed, wizard answered to its end (2 letter name refused, form, 'Run the setup' list, Run, summary, Done, data moved from a snapshot), Apps access page, revoke, Store install card of a signed package with core access (card in words, nothing installed before Install anyway, `store.approve` in the audit), a failing wizard migration put back: 10 of 10 PASS.
- usb_attach_card_and_second_drive: passes in a fresh guest; it failed on a second run in the same guest because the earlier stick stayed plugged on the QEMU side (KI-39940, harness fault, fixed: old sticks are unplugged first and the monitor replies are read). Three runs in a row passed after the change. The earlier ssh banner timeout did not come back.
- Rollback pair (qemu-rollback-test.sh, OLD pack 1216o, NEW pack 1216p): PASS, five boots; REQUIRE_MIGRATION=1 fails because the pair has no migration.
- Rows: F-CORE-12, F-CORE-24 and F-CORE-28 Test 70 -> 100 (done). F-CORE-13, 15, 21, 25 stay at 70 with the gaps named in their Notes.

## Core Test lane core100r (2026-12-17, QEMU on the AMD PC, lean image of pack 1216p)
- bundle_battery.py grew three checks for the F-CORE-15 gaps; all 13 checks PASS in ONE clean guest: install card of a bundle (members with their own access, nothing before Install anyway), a member failing at install takes every member back (flow draft and theme undone), unknown wizard step kind refused on the screen when it runs. First attempts failed only on the harness side (a modal time-zone prompt on the card, a stale module in the repl, ssh banner timeout right after boot: the battery now waits for the root door).
- Gap found: the default UI card does not say an unknown optional member is left out (KI-39970).
- Rollback pair OLD pack 1215, NEW pack 1216p, QEMU_MEM=4096: PASS without REQUIRE_MIGRATION; with it, FAIL at boot 3 (no schema change in the pair). No pair with a real migration at hand, not built.
- No Test numbers raised: F-CORE-15 stays 70 (KI-39970), F-CORE-25 (needs a model), F-CORE-13 (camera), F-CORE-21 (no migration pair) stay 70.
