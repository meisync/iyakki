# Manual real-run log, lane ki9982-device, 2026-12-13

Goal: see the KI-9982 fix (Browser page layout uses the real font's advances, integration/beta.2 at 4be99fca2) on the Lenovo `lenovo-105` and the Mac mini 2018 `macmini-disk`. Result: PARTLY done, KI-9982 stays UNPROVEN.

## What happened
- Lenovo `lenovo-105` (192.168.68.105): no route to host (ping 100% loss, `dev kube apply` refused) for the whole run, so no build pod, no push, no run there. Needs the machine switched on.
- Build moved to the Mac mini 2018 pod (claim `build-z`), fresh detached worktree of 4be99fca2, `cargo build --profile device --target x86_64-unknown-linux-musl -p iyakki-ui-bin --features socket-shell`. Two differences from the earlier recipe: (1) `--locked` failed on this HEAD (`cannot update the lock file Cargo.lock`), so the build ran without it (the pod's copy only; the repo Cargo.lock at HEAD looks stale, worth a check); (2) this pod had no musl std, so `rustup target add x86_64-unknown-linux-musl` was run first. Exit 0, 643 s. sha256 be36000d3d10...
- Fetched with `dev kube pull build-z --from o2 --to ki9982.tar` + `dev files pull`; old `/usr/bin/iyakki-ui` copied as delta base; `push-apps --layer live-ui`: delta 38183 KB, live in 11.1 s; `dev ps` path `/run/iyakki/live/ui-be36000d3d10/iyakki-ui`.

## Run (Mac mini 2018, SAMPLE > Browser, `state` read before every input)
| Id | Steps | Seen |
|---|---|---|
| kb-1 | address `https://example.com/`, Enter, text size 1x | `dev state` lists each word as its own item with gaps that follow the word lengths (This 40, domain 84, is 145, for 172, use 207, in 242, documentation 268, examples 391, without 470, needing 540, permission. 610): no joined words, even spaces |
| kb-2 | Find `domain`, Enter | `1 of 1 found`; the match is item `domain` at 84,280 |
| kb-3 | screenshot | `dev screenshot` answered "the screen did not answer in time" on 6 tries, also with input sent during the request; the Find box could not be looked at |
Not done: text size 2x, example.org (no screenshot to compare with the earlier broken pictures in views-real-run/lenovo-v-*.png).

## Open
Find box covering the whole word is only seen in the test, not on a screen. Needs the Lenovo (its screenshots worked on 2026-12-13 earlier) or a Mac mini screenshot that answers. No Test numbers changed (F-SDK-61 note only: Mac mini text positions checked at 1x).
