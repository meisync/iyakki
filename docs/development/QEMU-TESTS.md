# QEMU session tests

**For:** anyone who wants a feature row proved against the real image instead of fakes. **Status:** opt-in; not part of the test layers (`test-core`, `test-apps`) or of `alpha-check`.

A QEMU boot of the built image is an honest real run for software behaviour (the real kernel, the real program, the real developer-mode channel). It is not a run on
real hardware: cameras, GPUs, Wi-Fi, touch and a real display stay with the hardware tests. A row is raised to Test 70 only for what a check below actually ran.

## What it does

`dist/qemu/session-checks.py` boots an existing image **once** (reusing `dist/devtest/qemu_guest.py`: a scratch account made by typing, developer mode switched on from Settings,
this computer paired with the code read off the guest's screen, the shell approval answered on the guest's own screen), then runs every check of
`dist/qemu/session-checks.list` and prints `PASS`, `FAIL` or `SKIP` per row id with the evidence. A check looks at the guest three ways: the serial console log, the
developer-mode API (`iyakki dev info|doctor|diag|status|state|...`) and commands run inside the guest (`iyakki dev shell`, as the restricted account).
Everything is on 127.0.0.1; the guest is deleted at the end; no real machine is touched.

## Profiles and screen driving

The list file groups checks by **profile**; one boot per profile serves all of its checks (`profile: ram`, `profile: data`, `profile: clock`).

| Profile | The guest | For |
|---|---|---|
| `ram` | the image, no data volume (the session lives in RAM; `/var/lib/iyakki` is readable by the guest shell, which runs as an unprivileged user) | most checks |
| `data` | an ext4 volume labelled `IYAKKI-DATA` on a virtio disk (made with `mkfs.ext4`, no `iyakki-usb` needed), so `/home/admin` exists | checks that save into the home folder (editor, DOCTOR share) |
| `clock` | the virtual hardware clock set to 2024-01-01 (`-rtc`) | the clock floor at boot |

A check can drive the guest's own screen the way a person does: `dist/qemu/session_ui.py` wraps `iyakki dev input key|text|click|tap` and `dev state` (open a tile through its group, open a Settings page through its search box, click by label, tap a drawn line by its place, wait for text). The guard rules of `dist/devtest/devui.py` apply: never a password, never Esc, q, o, p or r on Home, never an approval card by dev input. The pictures used as evidence come from `dev screenshot` (the shell's own picture) or, for what only the display shows (the screen saver, pane frames), from QEMU's `screendump` through the monitor. Text drawn by an engine (the editor, the Browser tile) is read with `tesseract` on a cropped, enlarged picture, or compared pixel by pixel. Pages for the Browser tile are served by the guest itself through Settings, Shared folders (website mode).

## Run it

```
./run.sh test-qemu --list                          # the checks and the rows each one proves
./run.sh test-qemu [BUILD_DIR]                     # one boot, every check
./run.sh test-qemu --only pkg_trust_levels,device_name BUILD_DIR   # one boot, some checks
```

`BUILD_DIR` (or `$IYAKKI_QEMU_BUILD`) holds `images/bzImage` and `images/rootfs.cpio.zst` (a lean-image output folder works; `iyakki-install-x86_64.img` and `iyakki-usb`
are used for a data disk only when present). `$IYAKKI_CLIENT` is a built `iyakki` (the runner builds nothing). Needs `qemu-system-x86_64` (KVM recommended),
python3 with Pillow and `tesseract`. Set `TMPDIR` to a folder on a disk with space (never `/tmp`). The boot and pairing take about a minute with KVM, the checks seconds.
Exit status: 0 all selected checks passed, 1 a check failed, 2 the guest could not be started or paired.

Evidence goes to `~/iyakki-work/qemu-session-runs/<date-time>/` (`latest` links to the newest): `results.json`, one `NAME.txt` per check, and `serial.log`.

## As Rust tests

`crates/iyakki-core/tests/qemu_session.rs` has one `#[ignore]`d test per check (same name), so a row's Tests column can cite `iyakki-core::qemu_session::NAME`.
`IYAKKI_QEMU_RESULTS=<run folder> cargo test -p iyakki-core --test qemu_session -- --ignored` reads the run's `results.json` and asserts each check passed: the tests
boot nothing, so one boot serves all. `run_all_in_qemu` starts the runner itself. Two tests that are not ignored keep the list, the Python functions and the Rust tests in step,
and check that the default layers do not run this.

## Add a check

1. Write `check_NAME(s)` in `dist/qemu/session_checks_defs.py` (serial, dev API, shell commands) or `dist/qemu/session_checks_ui_defs.py` (screen driving) (`s.serial()`, `s.dev(...)`, `s.sh("...")`; return the evidence, `raise Fail` or `Skip`).
2. Add a line to `dist/qemu/session-checks.list` under its `profile:` header: `NAME | F-ROW,F-ROW | what it looks at`.
3. Add `#[test] #[ignore] fn NAME() { status_of("NAME"); }` to `qemu_session.rs`.
4. Run it. Only a row whose check printed PASS goes from Test 50 to 70: cite the script and the Rust test in Tests and write in Notes what ran and what did not.

## Row proofs: add a proof without writing Python (2026-11-27)

The plan for raising the Test column honestly is in `docs/development/TEST-RAISE-PLAN.md`. The table-driven way to add a proof is `dist/qemu/row-proofs.list` (one line: `ROW[,ROW] | PROOF | ram or data | what it shows and what it does not`) and one file `dist/qemu/proofs.d/PROOF.proof`:

* a shell proof: `--- run` (lines for the guest's shell, in a fresh folder `$W`, `iyakki` on the path) and `--- expect` with `must REGEX` and `not REGEX` lines over the output;
* a screen proof: `--- ui` with the steps `settings PAGE`, `tile GROUP | TILE`, `home`, `key NAME`, `click LABEL`, `wait REGEX` (use `(?m)^TEXT$` for a whole line), `snap` (keep the screen text), `buttons` (keep the button labels), then `--- expect`. Steps that sign out, power off, delete or type are refused by the file parser. A page that opens and lists its controls proves that, not what the controls do: say so in the list line.

`python3 dist/qemu/row-proofs.py BUILD_DIR` boots the image once per profile, runs every proof, and writes `results.json` (PASS, FAIL or SKIP per proof and per row, with the evidence line, the guest's kernel and release, the image commit) and `NAME.txt` per proof under `~/iyakki-work/row-proof-runs/<date-time>/`. `--list`, `--only NAME,NAME`, and `--host BIN_DIR` (run the shell proofs on this computer with a built `iyakki` while writing them; the result says `host` and is never accepted for a raise) exist.

`python3 dist/features/propose-raise.py RESULTS1.json [RESULTS2.json]` prints the FEATURES.md raise to Test 70 for the rows that passed in EVERY result file given (two boots is the rule for 70), and writes it only with `--apply`; the Notes get the date, the proof, the image commit and the evidence line, and say that the rest of the row was not run. A failing proof never lowers a row: it prints a draft KNOWN-ISSUES entry. Afterwards run `python3 dist/features/migrate-impl-test.py` and the `feature_matrix` test. Tests of the factory: `python3 -m unittest discover dist/features/tests`.

## Layering

The runner is a third layer in waiting: `dist/release/test-qemu.sh` is the entry point a layer stamp can call later (the first two layers are `test-core` and `test-apps`,
`dist/scripts/crate-layers.txt`). Nothing in `test-layer.sh`, `alpha-check` or `run.sh`'s default paths calls it today.

## Not covered by this harness

A data volume (no `iyakki-usb` in the run, so the session lives in RAM), a second boot (reboots, updates, unclean power-off: see the single-purpose scripts in `dist/qemu/README.md`),
the dev cluster (not in the lean image), models, audio you can hear, anything that needs a camera, GPU, Wi-Fi or touch.

## Planned checks: app events (F-SDK-209)

For the QEMU agent to write (profile `ram` unless said). SAMPLE is the built-in app that holds the event scopes, so its Events pane is the thing to look at (`dev state` text, or the shell's own screenshot).

| Check name | Rows | What it does and looks at |
|---|---|---|
| `app_events_connectivity` | F-SDK-195, F-SDK-190 | Open SAMPLE, tab Events (`Network: online` or `not heard yet`). Take the guest's link down (QEMU monitor `set_link net0 off`), wait a few seconds of ticks, read `Network: offline` and a line `network offline` without `(late)`. Link up again: `online`. |
| `app_events_late_after_away` | F-SDK-188, F-SDK-190 | Open the Events pane, go Home (Esc is not allowed: use the dock/Home click), change the link while SAMPLE is closed, open SAMPLE again: the line says `(late)` and no note appears in the inbox. |
| `app_events_survive_restart` | F-SDK-190 | With SAMPLE closed, change the link (events wait), write `appevents/` file names with `iyakki dev shell` (`ls` of the data folder shows `<user>.sample.json`), restart the guest session (dev reboot, same data volume: profile `data`), open SAMPLE: the waiting event arrives `(late)` and the registration was kept. |
| `app_events_lock` | F-SDK-196 | Lock the screen (Super+L is a key chord: use the Power menu), unlock by typing the scratch account's password (allowed only for the scratch account made by the runner), read `Session: locked` then `Session: unlocked` in SAMPLE's Events pane (SAMPLE now registers for `session.changed`). |
| `app_events_settings_switch` | F-SDK-192 | Settings, App events: the row `sample: connectivity.changed` is there; turn it off by label (`Turn off`), change the link, SAMPLE shows nothing new; `app_events_list` through chat shows `switched off`. |
| `app_events_flow_and_settings` | F-SDK-199 | Change a setting by Settings (for example the time server) with SAMPLE open on a registered `settings.changed`; read `Last setting changed: ...` in SAMPLE's Events pane (SAMPLE now registers for `settings.changed`). |

Notes for whoever writes them: the pane polls once a tick and the sources look at most once a second, so wait two seconds of guest time after a change. The Events pane is drawn text, so read it with `dev state`. Never type a password except for the scratch account. A check passes a row from Test 50 to 70 only for what it printed PASS for.

More checks, written 2026-11-18 (F-SDK-209; they are in `dist/qemu/session-checks.list` and `dist/qemu/session_checks_ui_defs.py`, none has been run yet, so each stays Test as it was until a run says PASS):

| Check name | Rows | What it does and looks at |
|---|---|---|
| `app_events_foreground` | F-SDK-188, F-SDK-209 | Open SAMPLE's Events pane, Home, Settings, App events, and SAMPLE again: the Heard log has an `app <name> foreground` or `background` line (`app.lifecycle`, scope `events.apps`, which SAMPLE holds). |
| `app_events_volume` | F-SDK-197, F-SDK-209 | The host makes a small ext2 image; the QEMU monitor hot-plugs it (`drive_add`, `device_add virtio-blk-pci`); the guest mounts it through `dev shell` and unmounts it; the Heard log has `volume <mount point> mounted` then `unmounted` (`storage.volume`). A host without `mkfs.ext2` or a guest without the bus is a SKIP. |
| `app_events_usb` | F-SDK-203, F-SDK-209 | The monitor plugs a `usb-mouse` in (`device_add`) and takes it out (`device_del`); the Heard log has `usb added <product> (<ids>)` then `usb removed` (`usb.device`, scope `events.devices`, which SAMPLE now holds). Needs a USB controller in the guest: without one it is a SKIP. |

Not drivable from a QEMU guest, so they stay unit tests: the sign of sharing (`sharing.changed` needs a paired client device), the zone from the network (`location.changed` needs the person to let the network choose), an app's own storage (`storage.quota`), an app asking to be woken (`app.wake`), and the tool request an app makes (`app_actions_pending`; restart keeps it, covered by `iyakki-agent` tests).

## The default (split) image against the old way, 2026-11-28

One test agent ran the default image (the UI program `iyakki-ui` beside the core, built from `a4983277d`, laid over the base root as `dist/devtest/qemu-current.sh` does) and the same image with `ui-thread.enabled` or `iyakki.ui=thread` as the control. Evidence is outside the repository under `~/iyakki-work/ux-test/` (`runs/` and `logs/`). New runners: `dist/qemu/device-scenarios-session.py` (the device UI scenarios on a guest paired the way the session checks pair it; `dist/devtest/run.py --qemu` skips every scenario when its own pairing fails) and `dist/qemu/bench-audit.py` (the WIDGETS bench, see [UI-SDK-UX-AUDIT.md](UI-SDK-UX-AUDIT.md)).

| Run | Default image | Old way (control) | Verdict |
|---|---|---|---|
| `ui_default_*` at `d683af8ad` (before F-SDK-720 and F-SDK-723) | 7 of 7 pass | n/a | good |
| `ui_default_*` at `a4983277d`, twice | first run 8 of 10 `ui_default_*` fail, second run the five that were run again (`tree`, `input`, `scenarios`, `socket`, `resume`) fail again: after the session's restart the approval card is open again; `thread_way_back`, `restart` and the four `ui_devpage_*` pass | not run: the checks are about the program | cause found 2026-11-28, a fault of the runner and not of the product: `restart_guest` pressed `e` on the Developer mode page, which since F-SDK-720 switches developer mode (it was already on), so the core ended its listener and forgot the shell grant; fixed (KI-1078 in KNOWN-ISSUES-FIXED.md; test `dist/qemu/tests/test_session_lib.py`); RERUN on the fixed runner: see the section below |
| Device UI scenarios (13) | 4 pass, 4 skip, 1 error, 4 fail; `settings-sdk-touch-write` and `search-deeplink` pass | identical result | stale scenarios and the known wheel fault, not the split: KI-1080 |
| Row proofs (`row-proofs.py`) | 27 of 33 pass | 33 of 33 pass | six proofs fail only on the default: KI-1079 |
| `firewall_presets`, `router_page`, `shared_folders` | fail, `dev state --json` times out after 40 s, alone too | pass in 14, 6, 24 s | cause found 2026-11-28: the Firewall page built a second firewall engine inside the program and its Apply cut the guest off (KI-1081, fixed); what the pages cannot do on the default build is KI-1088 (firewall) and KI-1089 (Shared folders) |
| `./run.sh test-qemu` (ram profile) | stopped after 39 results: 22 pass, 17 fail, the failures read here are the same state timeout | not run in full | the later failures followed the firewall lockout of `firewall_presets` (guest cut off); not run in full again since the fix |

The pairing of a plain guest on the default build works now (F-SDK-720). The control for a run is the flag file `ui-thread.enabled` (or `iyakki.ui=thread`) on the same image, not an image without the program: an image made by overlaying only the core on the base root of `qemu-current` was seen to start an older `iyakki-ui` that the base root already carries, so it is not a control.

### Rerun on the fixed runner and the fixed program, 2026-11-28

Image: the base root of `qemu-current-fc96e3a47` with the core and `iyakki-ui` built from this tree (default, no `iyakki.ui` on the command line). Evidence outside the repository: `~/iyakki-work/ki1078/run7/` (all three profiles in one run) and `run6/`.

| Check | Result |
|---|---|
| `ui_default_*` (ten checks: thread_way_back, tree, input, scenarios, socket, restart, resume, app_data_restart, files_view, terminal_view) | 10 of 10 PASS |
| `ui_devpage_*` (four checks) | 4 of 4 PASS |
| `router_page` | PASS in 6.0 s (was a 126.1 s timeout) |
| `firewall_presets` | SKIP in 6.2 s: the page says the core keeps the firewall (KI-1088); since 2026-11-28 (S2) the check no longer skips, it waits for the mirror and fails if the page cannot read the core; run pending |
| `shared_folders` | SKIP in 11.0 s: Save of a share answers "this core does not serve this call" (KI-1089); since 2026-11-28 (S2) the check fails instead of skipping; run pending |

Two causes were found by bisecting by behaviour, not by building every commit: (1) `Session.restart_guest` pressed `e` on the Developer mode page, which since F-SDK-720 really switches developer mode, so a guest that kept it on had it switched off (the serial log shows `developer mode: listener stopped`, then `listening`) and the core forgot the shell grant (KI-1078, a runner fault); (2) the Firewall page in the program built its own firewall engine whose Apply put a table without the developer-mode allowance in the kernel, so every later `dev state` timed out (KI-1081, a product fault: one process-wide engine inside the second program). `ui_default_resume` also left the core's resume ticket behind, so the next kill put the person back instead of at the sign-in screen: the check now removes it and the sign-in helper accepts a person who is already back.


## The split proof: one run on the default image (written 2026-11-29, not run)

The owner's rule (2026-11-29): the split closes at Impl 100 first and its proof follows within the week. This section is that proof as ONE run of the default image (the UI program `iyakki-ui` beside the core, no `iyakki.ui=` on the command line). Lane Q wrote the checks; **no QEMU boot has been started for them**, so every row they belong to keeps Test 0 until a run prints PASS (KI-1890: labels and page texts were inferred from the source and may need one correction on the first run).

### The command (one QEMU at a time)

```
export TMPDIR=$HOME/iyakki-work/tmp            # a disk with at least 12 GB free, never /tmp
dist/qemu/run-split-proof.sh IMAGE_DIR ROOT_KEY [--client BIN] [--live-builds DIR] [--out DIR]
```

`IMAGE_DIR` holds `images/bzImage` and `images/rootfs.cpio.zst` of the default image; `ROOT_KEY` is the private key whose public half is in the image's `/etc/iyakki/authorized_keys` (the checks' root door, `iyakki.ssh=1`); `--live-builds` is the folder of `$IYAKKI_LIVE_BUILDS` for the hot-push group (without it the group is recorded as SKIPPED with that reason, never left out). The script builds nothing; it refuses to start while another `qemu-system-x86_64` runs, on `/tmp`, or with under 12 GB free. Results go to `~/iyakki-work/split-proof/<YYYY-MM-DD>/` (`-HHMM` added when it exists): `results.json` (every check, its status, seconds, evidence, the group exit codes), `summary.md` (one page) and one folder and log per group. Exit 0 only when every check passed or SKIPped with its reason; 1 on any FAIL, on any check a group did not report (MISSING) or on a guest that could not be booted; 2 when it could not start. `python3 dist/qemu/split_proof_summary.py OUT` redoes the merge. Unit tests of the merge: `python3 -m unittest discover -s dist/qemu/tests`.

**How long (an estimate from the existing profiles, nothing measured):** each group boots one guest and pairs it (3 to 5 minutes with KVM); the groups are `ui_default` (13 checks, about 20 minutes, `ui_last_resort` waits through a 30 s pause), `ui_devpage` (5 checks, about 10), `ui_split` (21 checks, about 25), `ui_web` (4 checks, about 15), `ui_live` (6 checks, about 20 and only with `--live-builds`) and the Browser engine pages (`ram`, about 8). Plan on one and a half to two hours.

### The groups, in order, and what each check asserts

| Group (profile) | Check | Rows | What it reads |
|---|---|---|---|
| `ui_default` | the existing `ui_default_*` and `ui_last_resort` | F-SPLIT-03, F-SDK-721, F-SDK-723 | process tree, input, socket modes, restart, resume, vault, app data, Files and Terminal views, S1 cloud and braille, the last resort (existing) |
| `ui_devpage` | the existing `ui_devpage_*` | F-SDK-720, F-SDK-1302 | the Developer mode page of the program (existing; `ui_devpage_uisocket_truth` was read and found sound) |
| `ui_split` | `split_s1_system_host_facts` | F-SDK-1303 | the SYSTEM tile's Processes list against the guest's own `ps` (`iyakki-ui` among them) |
| | `split_s1_host_beyond_power` | F-SDK-1303 | Settings Computer shows the DMI product the guest's `/sys` holds; Power agrees with the batteries in `/sys/class/power_supply` |
| | `split_s1_monitors` | F-SDK-1303 | Displays shows the width and height of the program's own screenshot |
| | `split_s1_media_server_switch` | F-SDK-1303 | Shared folders, key m: on after its question, the port the page names listens in the guest; off, the port closes |
| | `split_s1_audio_route` | F-SDK-1303 | Sound names a card of `/proc/asound/cards` |
| | `split_s10_devtools_read` | F-SDK-1462 | DEV TOOLS `@/path` formats the file's content; audit `files.port.read` by name, no content; `/etc/shadow` refused in words |
| | `split_s10_pdf_downloads` | F-SDK-1462 | a real PDF in Downloads is listed and opened; audit read of its name |
| | `split_s10_skills_file` | F-SDK-1462 | SKILLS takes a skill file by path; the core's read line (nothing installed) |
| | `split_s10_lab_picture` | F-SDK-1462 | LAB takes a PNG as its source; the core's read line |
| | `split_s10_rag_delete` | F-SDK-1462 | a document is indexed and deleted: the file is gone from the disk, `files.port.remove` in the audit |
| | `split_s10_doctor_media_folders` | F-SDK-1462 | a folder made in `~/media` is named by DOCTOR |
| | `split_s10_mesh_config` | F-SDK-1462 | the address saved as administrator is in the guest's `mesh.json`; `files.port.config.set mesh` (a guest account's refusal is not covered) |
| | `split_s10_linuxwin_usage` | F-SDK-1462 | a Linux window shows its use; SKIPs when the image offers no program to start |
| | `split_s10_voice_mic_truth` | F-SDK-1462 | no T2 card in the guest and no T2 explanation on the VOICE page |
| | `split_boot_status_file` | F-SDK-1481, F-SDK-1840 | `/run/iyakki/boot-status` is exactly phase, percent, stage; ready at 100; the serial indicator line precedes the UI-program line |
| | `split_boot_screen_handover` | F-SDK-1482, F-SDK-1840 | status ready; `iyakki-ui` (child of process 1) holds the display device; `dev state` shows its screen |
| | `split_uisocket_page_matches_core` | F-SDK-1302, F-SDK-1390, F-SDK-1841 | the page's UI socket line says on while the socket file exists and the program is connected |
| | `split_web_engine_profile_and_limits` | F-SDK-1400, F-SDK-1401, F-SDK-1842 | the engine helper is a child of process 1 with `web-profile/admin` (0700) as its working directory; no more than eight tabs; SKIPs without the optional engine |
| | `split_mode1_frame_page`, `split_mode3_connect_window`, `split_mode_picker` | F-SDK-1425, F-SDK-1846 to 1848 | skeletons: SKIP with the reason until the feature lands |
| `ui_web` (`iyakki.web=http:8080`) | `split_web_pixel_stream` | F-SDK-1425, F-SDK-1843 | sign in, a real picture from `iyakki-ui` (at least 640x400, more than 8 colours), a typed key changes it, `/run/iyakki/web/*.fb` mode 0600, audit open and close, no password in the audit |
| | `split_web_wrong_token_refused` | F-SDK-1425, F-SDK-1844 | wrong password 401, no cookie 401, forged cookie WebSocket 401, wrong CSRF 403, foreign origin 403; no session opened |
| | `split_web_session_limits` | F-SDK-1425, F-SDK-1844 | two windows per person, the third refused with `web.session.refused`, a closed window gives its place back |
| | `split_web_program_killed` | F-SDK-1425, F-SDK-1845 | `kill -9` of `iyakki-ui`: the page's connection ends, `web.session.lost` or `close`, the program returns, a new sign-in gets a picture |
| `ui_live` | the existing `live_*` | F-SPLIT-02, F-SPLIT-06, F-SDK-1372 | hot push of the UI program and the core, rollback (existing, needs `--live-builds`) |
| `ram` | the existing `browser_engine_pages` | F-BROW-29 | pixels of pages served by the guest in the Browser tile (existing) |

The web checks need the root door and the core's web front end on the plain port 8080; the stand-in browser is `dist/qemu/split_web_client.py` (standard library plus Pillow). It reaches the guest by a QEMU forward and, if the guest's firewall keeps that out, an SSH forward over the root door (KI-1892). Each check is also a `#[ignore]`d Rust test in `crates/iyakki-core/tests/qemu_session.rs` that reads `results.json` (`IYAKKI_QEMU_RESULTS=OUT/<group>`), and the list-sync test keeps the list, the Python functions (now in four files) and the Rust tests in step.

Not covered, named (KI-1893): an embedded media view and an embedded browser view of the home folder, the Mesh refusal of a guest account, a Linux window's use without a program to start, a hidden T2 microphone, modes 1 and 3 and the picker (skeletons only, KI-1891).
