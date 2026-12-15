# Manual real-run log, lane ki9985-device, 2026-12-13

Goal: see the KI-9985 fix (SAMPLE Terminal calls `TerminalView::key_at`, branch alpha.17/sample-real, now in integration/beta.2 at b7e61ec52) work on real devices. Machines: Lenovo Legion Pro 5 `lenovo-105` (192.168.68.105) and Mac mini 2018 `macmini-disk` (192.168.68.102). Dev client `target/debug/iyakki dev --device NAME`; `state` read before every input.

## Build and push
- UI program built from a fresh worktree of b7e61ec52 on the Lenovo build pod (devbuild.py copy with a `lenovo-105` entry, claim `build-z`, `cargo build --profile device --target x86_64-unknown-linux-musl -p iyakki-ui-bin --features socket-shell --locked`, exit 0, 2 m 01 s incremental; `iyakki-app-sample` and `iyakki-ui-bin` recompiled). Fetched with `dev kube pull build-z --from o2 --to o2.tar`. sha256 71331d025486...; nothing was built on the AMD PC or a Mac.
- Delta base: `/usr/bin/iyakki-ui` copied by `dev shell --system -- cp` to `/tmp/iyakki-dev` and pulled (`files pull` refuses /usr/bin directly). `dev push-apps --bin iyakki-ui --target /usr/bin/iyakki-ui --against OLD --layer live-ui`: Lenovo delta 21057 KB, live in 3.0 s; Mac mini 2018 delta 38031 KB, live in 10.8 s. `dev ps` on both: `/run/iyakki/live/ui-71331d025486/iyakki-ui`.
- The push signed the person out on the Lenovo; signed in at the sign-in screen with the owner-given password file (not printed or stored).

## Runs
| Id | Row | Machine | Steps | What was seen |
|---|---|---|---|---|
| kd-1 | F-SDK-7520 / KI-9985 SAMPLE Terminal | Mac mini 2018 | SAMPLE (Widget test bench setting OFF), `click "Terminal"`, `click "Full"`, `click "Allow"` (Leave and the hint shown), `input key Escape` x8 about 0.3 s apart | the session closed: Leave and the hint gone, back to the pane (before the fix: still open on the same steps) |
| kd-2 | same | Lenovo | Home, `click "group Build"`, 2 s, `click "SAMPLE"`, same steps | the session closed after the eight presses |
| kd-3 | F-SDK-7520 CLI Full | Mac mini 2018 | Settings > Appearance > Terminal (new screens) ON, Home, `click "CLI"`, `click "Full"`, `click "Allow"`, `input key Escape` x6 about 0.4 s apart | left the session (Leave gone, Full back). The setting was switched OFF again afterwards |

F-SDK-7520 Test stays 70 (levels are 0/30/50/70/100; no raise without a physical held key). Not covered: a physical key held down on a keyboard (separate presses from the dev client), five or fewer presses, LINUXWIN (the Linux pane was not run), the Lenovo CLI run, F-SDK-960 style notes.
