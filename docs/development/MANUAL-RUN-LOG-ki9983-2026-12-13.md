# Manual real-run log, lane ki9983-device, 2026-12-13

Goal: see the KI-9983 fix (FilesView: Rename and Delete need a chosen row, integration/beta.2 at 6705501d4) work on real devices. Machines: Lenovo `lenovo-105` (192.168.68.105) and Mac mini 2018 `macmini-disk` (192.168.68.102). `state` read before every input.

## Build and push
- UI program built from a fresh detached worktree of 6705501d4 on the Lenovo build pod (devbuild copy with a `lenovo-105` entry, claim `build-z`, `cargo build --profile device --target x86_64-unknown-linux-musl -p iyakki-ui-bin --features socket-shell --locked`, old binary deleted first, exit 0, 2 m 02 s incremental). Fetched with `dev kube pull build-z --from o2`; sha256 6ba11a03d78a... Nothing was built on the AMD PC or a Mac.
- Old `/usr/bin/iyakki-ui` of each device copied by `dev shell --system -- cp` to `/tmp/iyakki-dev`, pulled, used as `--against`. `push-apps --layer live-ui`: Mac mini 2018 delta 37953 KB, live in 11.0 s; Lenovo delta 21461 KB, live in 3.1 s. `dev ps` on both: `/run/iyakki/live/ui-6ba11a03d78a/iyakki-ui`.
- The push signed the person out on the Lenovo; signed in at the sign-in screen with the owner-given password file (not printed or stored).

## Runs (SAMPLE > Files, Widget test bench OFF, scratch folder `ki9983-scratch` with `aa-one` and `bb-two` inside, made through the cards)
| Id | Machine | Steps | What was seen |
|---|---|---|---|
| kf-1 | Mac mini 2018 | folder opened, no row chosen: `click "Rename"` (empty field) | nothing renamed, no field, `Choose a row first.` |
| kf-2 | Mac mini 2018 | same, `click "Delete"` | no card, both rows still listed, `Choose a row first.` |
| kf-3 | Mac mini 2018 | `key Down`, `click "Rename"`, field `aa-one`, typed `aa-renamed`, Allow; `key Down`, `click "Delete"`, card named `ki9983-scratch/bb-two`, Allow | renamed and deleted the chosen rows |
| kf-4 | Lenovo | same as kf-1, kf-2 | nothing renamed, nothing deleted, no card, `Choose a row first.` |
| kf-5 | Lenovo | same as kf-3 | renamed `aa-one` to `aa-renamed`, deleted `bb-two` |
Every card named a path in `ki9983-scratch`; no card was allowed for a default folder. Scratch removed afterwards on both (card `delete "ki9983-scratch"`); the listing is back to audio, cache, document, download, photo, settings, temp, video.

Note: after a delete the next Delete (without a new arrow press) asked about the next row (`aa-renamed`, and after `Up` the folder just left): the selection stays as chosen in the folder and after `Up` is the folder left; no default row is taken in a freshly opened folder. Test levels unchanged (F-SDK-101 stays Test 70).
