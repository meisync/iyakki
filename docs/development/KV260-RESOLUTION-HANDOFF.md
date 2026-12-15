# Hand-off: the KV260 does not switch screen resolution (KI-9532)

Written 2026-12-13 for the Fable model. Owner's words: "KV260 still not switching resolution" and, earlier, "Do we have to restart after changing resolution? We never do in any OS". The rule: a size change applies AT ONCE on any computer, with a "Keep this size?" confirmation and an automatic revert.

## The symptom
- Device: Kria KV260 (dev device `kv260`, 192.168.68.111, aarch64, 4 GB RAM, 4 cpu), image IYAKKI 0.1.0-alpha.16 variant kv260-aarch64 built 2026-12-09, kernel 6.12.40, graphics card0 driver zynqmp-dpsub with one output `card0-DP-1`.
- The monitor gives an EMPTY EDID, so the kernel offers only fallback modes. The owner's monitor supports HD (lane kv260-display, KI-7963, chose 1920x1080 when no mode list exists).
- Settings > Displays > Size: the owner chose 1024x768 (and tried other sizes). The page says the size is kept for the next start. It applies at once only when Screen features is "Always on" (the shell drives the screen itself); otherwise the picture stays at the size the firmware chose (simple framebuffer, 640x480) and a restart is needed. The owner pressed "Keep this size" once; after the restart the size still did not apply in one try (KV260 restart did not apply 1024x768 because Keep had not been pressed; later reports say "still not switching").
- Stretched display seen earlier at 1024x768 chosen on a screen drawn at another size.

## What is known
- KI-9532 in KNOWN-ISSUES.md (open): needs a restart on a firmware framebuffer board; the rule is a live apply. Closes by: on the KV260, choosing 1024x768 changes the picture at once, then back, with the Keep/revert card.
- Lane `alpha.17/kv260-display` (worktree ~/iyakki-work/kv260-display, KI-7963): mode choice when the monitor gives no mode list.
- Hardware notes: docs/BOARD-KV260-FIRST-BOOT.md, docs/BOARD-KV260-LOADER.md. The Pi 5 has the same kind of Settings > Displays page.
- A stopped lane (aq) had only started reading: it found where the shell picks the kms backend and the "Automatic" decision. It produced no commit.

## What to do
1. Read KI-9532, KI-7963, the Settings > Displays page code (grep 'Screen features', 'Always on', 'kms', 'zynqmp', 'fbdev', 'modeset' in crates/iyakki-shell, iyakki-drivers, iyakki-app-settings-* and iyakki-apps/src/apps/settings_*) and how the shell chooses between the kms backend and the framebuffer ("Automatic").
2. Diagnose on the device read-only first: `dev info|state|logs --system|dmesg`, `dev config list`. For root facts use a hot patch with a `post` shell step (runs as root on apply; write to /tmp/iyakki-dev/NAME.txt, chmod 644; a patch needs one file op; remove your patch after). Questions: which backend draws now; can the zynqmp-dpsub driver change mode live with the empty EDID (DRM modeset with a user-given mode, `video=` options, the DP link training at that size); does the saved size reach the shell; why 'Always on' did not change it (the 2026-12-12 test).
3. Fix test first (docs/development/TDD-RULE.md): the page applies the size live, or switches Screen features to Always on itself with the person's OK and says what it did; the Keep/revert card works; the setting is core-owned and reachable by chat.
4. Prove on the real KV260: two sizes applied at once (dev screenshot, `dev state` screen size), revert after no confirmation. Raise the Displays row (F-DEV-22 or the row the page names) only to what ran; close KI-9532 only with that proof.

## Rules
- aarch64 device builds cannot link on the Mac hosts (no musl cross compiler). Build on the AMD PC between gates, or with dist/buildhost/devbuild.py on a paired computer. A gate runs on the AMD PC on 2026-12-13 (check ~/iyakki-work/gate-beta2.log and ~/iyakki-work/green/run-*): NO builds there while it runs.
- Signed dev requests may be refused on aarch64: see how the Pi 5 and KV260 lanes did it (BRANCH-TRACKER lines, docs/BOARD-*-FIRST-BOOT.md).
- Never claim a cause that is not proven: write "not known". Never print or store secrets. See also section 12 of .claude/skills/iyakki-os-development/SKILL.md ("Things the lead keeps missing").
