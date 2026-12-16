# Manual real-run log, lane apps-a, 2026-12-15

Machine: Lenovo Legion Pro 5 16ARX8, dev name `lenovo-105`, image 0.1.0-beta.1 (built 2026-12-14), 2560x1600, dev client `state` before every input. Evidence: `~/iyakki-work/lane-apps-a-evidence/` (outside the repository).

| Row | Result | How it was run | What was seen | Not covered |
|---|---|---|---|---|
| F-APPS-45 | 50 to 70 | `dev install dist/samples/tiles/calculator --open`; clicks C, 7, +, 8, =; `dev install .../notes`, typed a to-do, Add, Reload | the display read 15; the to-do was still listed after Reload; both tiles removed again with `dev uninstall` | network hosts, clipboard, agent.ask, wasm tile, quota, icon |
| F-LINAPP-06 | 50 to 70 | Home, Devices & System, STORE, Setup, scroll, Install Linux apps (Debian/Ubuntu), Install; Linux apps page; CLI `linux use debian` | card Installed; sandbox `debian` Debian 12, 75 MB; os-release, id (uid 1000), apt 2.6.2 ran inside it | second press, delete then card state; New form fails (KI-21500) |
| F-LINAPP-17 | 50 to 70 | root dev patch ran `iyakki linux-apps --data /var/lib/iyakki --user admin create ubuntu24 ubuntu-24.04`, output read with `dev shell` | line `checked: SHA-256 ... the list's GPG signature was checked against the pinned Ubuntu CD Image key`, sandbox ready, listed on the page; patch removed after | bad, missing or foreign signature, key expiry |
| F-LINAPP-12 | 50 to 70 | LINUX WINDOW, Install Linux windows (job succeeded), XTerm, Start, typed `echo hello-lane-a; uname -n`, Stop | xterm drawn, output `hello-lane-a` and `gui`; white bands over the text area | pointer, clipboard, resize, several windows, Alt keys |
| F-APPS-03 | stays 50 | built and installed a signed echo tool package; asked the chat to call it | package listed by `dev list`; chat could not call it (KI-21501) | the call, approval card, budget |

Not run: F-APPS-49 (needs the in-cluster registry, Quick install of it changes the cluster; the other lane owns F-APPS-48), F-APPSTORE-08 (needs a signed paid package and token), F-APPSTORE-14 (the real root key does not exist), F-APPSTORE-20 (catalogs are switched off on the device; the Installed list does not show developer installs), F-APPLE-01 and F-APPLE-03 (need an Apple Silicon Mac), F-LINAPP-08, F-LINAPP-14, F-LINAPP-15 (need an IDE workspace or the dev cluster Job; not started). The HP was not used.

Left on the Lenovo: sandboxes `debian`, `ubuntu24` and `gui`, the Linux apps installs.
