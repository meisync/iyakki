# Manual real-run log, lane t7-kv260, 2026-12-14

**For:** anyone who has to repeat, check or automate these runs. Machine: AMD Kria KV260 (dev name `kv260`, 192.168.68.111), image IYAKKI 0.1.0-alpha.16 variant kv260-aarch64 built 2026-12-09, kernel 6.12.40, core 0.1.0-alpha.16, screen 640x480 (KI-9995 display size), developer mode on, trusted computer, signed dev requests work. Client `target/debug/iyakki dev --device kv260` (info, state, click, key, text, tap, swipe, screenshot, logs, files, shell). `dev state` was read before every input; text was typed only into a field `dev state` named as focused. Evidence (screenshots, pulled files) in ~/iyakki-work/kv260-t7/ (outside the repo). The board was left on CAMERAS, as found.

No Test number was raised: every row below keeps its number and its Notes say what ran and what did not.

| Entry | Rows | Steps | Seen | Not covered |
|---|---|---|---|---|
| t7-1 | F-SDK-941 | CAMERAS (the usual tile) > `a` > typed name and an http address > Save > Cancel | Add form opens; Save answers red `no cameras`, form stays (KI-10705); nothing saved | the SDK app (not switched on), a camera |
| t7-2 | F-SDK-960 | Home > LINUX WINDOW > Install Linux windows | job fails in 5 s: `unshare: Invalid argument`, kernel has no `CONFIG_NAMESPACES` (read in `/proc/config.gz`) KI-10703; the install then restarts every 10 s (33 times in 6 min) KI-10702 | picture, keys, resize |
| t7-3 | F-SDK-923 | NET SCAN: Scan, Stop; `t` typed 192.168.68.1; `t` 8.8.8.8; machine pane; Devices: Trust, Name, Forget, Watch off and on; `n` This machine; full scan; Model servers tab | see F-SDK-923 Notes; KI-10706 (wrong name for the Name box), KI-10707 (no Add to models button) | Trust all, Add to models, Copy address |
| t7-4 | F-SDK-902, F-SDK-905 | DOCTOR: Check again, Share diagnostics, Save in my home folder (pulled, 5288 bytes, mode 600, no addresses; removed), Manual tests: Computer: Other computer, Cannot test, Export | see Notes; KI-10701 | a finding with a fix button, Import, answers filed |
| t7-5 | F-SDK-924 | DISKS: the SD card as system drive, partitions, Refresh | system drive protected in words | a second drive, mount, eject |
| t7-6 | F-SDK-1270 | Settings (`s` on Home) > search `experimental` > Appearance; read the whole page from `dev state` | 27 per-app rows plus the master switch | each switch opening its app |
| t7-7 | F-SDK-7495 | F6 and Tab on NET SCAN and DOCTOR, screenshots compared | no ring moved (matches KI-9700, KI-9760), nothing to count | a real keyboard |

## Mistake and repair (read this before repeating t7-6)
`dev input swipe` scrolled the Appearance page but also pressed the control under its start point. Eight audit lines `settings.display.type tabular on/off`, `look iconstyle outline`, `look labels off` (twice), `look launcher grid`, `look dock left` and one `dock pin` (a tap on Pin an app, 7 pinned) came from it. Put back one by one with taps read from screenshots: Tabular off, Icon style Gradient, Names under icons on, Launcher Paged, Dock Bottom, Take the last app out (6 pinned again), then Look: Default (the Look box said `My look` until that). The Home screen after the repair has the paged launcher, names under icons and the gradient icons as at the start. Widget test bench was not touched. Found as KI-10704.

## Left on the board
`/home/admin/manual-tests/machine.json` (Other computer) and `manual-tests/export/manual-evidence-other-2026-12-14.json` (count 0); the Linux windows quick install keeps failing every 10 s (KI-10702, marker `/var/lib/iyakki/quick-install/linux-windows.failed`); NET SCAN's device list lost one unknown device (Forget) that came back as new, and the router 78:8c:b5:14:c2:13 is trusted. A PC-side Python web server and two stubs started for the camera and model-server tries were stopped; the PC firewall blocked them, so no network camera and no stub model server was seen.
