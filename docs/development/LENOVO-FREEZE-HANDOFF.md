# Hand-off: why the Lenovo screen freezes after a remote LAB picture (KI-9533)

Written 2026-12-12 for the Fable model, to work on 2026-12-13. Owner's words: "Remote call is like async it cannot freeze. It should be something else." So a blocked wait on the server is NOT assumed. Find the real cause from evidence, then fix it.

## The symptom
- Machine: Lenovo 82WM (paired as `lenovo-105`, 192.168.68.105), IYAKKI image with the UI program (`iyakki-ui`, built with `--features socket-shell`) plus a core patch (`aa-realrun-core-1212`, core sha256 9f26841f...).
- Steps: Settings > Models has provider `lab-lemonade` (http://192.168.68.100:31435, key stored, plain http allowed after the consent card, F-AI-20). Open LAB > Picture, model SD-Turbo, 512x512, prompt "a small red lighthouse on a green hill at sunrise", press Send, press Allow on the "Send this to another computer?" card.
- About 6 s after Send the screen stops: `dev state` says "no screen is being drawn", screenshot times out, mouse move wakes nothing. It stayed so 15+ minutes. Happened twice, both times on this request. A chat call to the same server did not freeze it.
- While frozen: `dev info`, `dev ps`, `dev dmesg`, `dev shell --system` all answer. `iyakki-ui` pid 480 alive, ALL threads in state S (sleeping, not spinning), wchan not readable. Memory fine (10 GB free), core fine, 8 TCP sockets established. Shell frame stats stopped after up 269 s. Previous boot crashlog: "last session ended unexpectedly (up 379 s)". dmesg has an NVRM GPU init failure line (graphics card 1002:164e is the AMD iGPU; there is also an NVIDIA card with CUDA installed) - not proven related.
- Audit log: `lab.remote_ok lab-lemonade`, then `lab.picture SD-Turbo on lab-lemonade`, then nothing.

## What is already known about the server (separate problem, fixed today)
The lab server (k3s deployment `lemonade-server`, namespace `meisync-lemonade`, on the AMD PC 192.168.68.100) was broken during both freezes: the AMD PC's NVIDIA kernel module (595.99) did not match its libraries (595.112), `sd-server` segfaulted (exit 139) when loading SD-Turbo and the router then hung. So the Lenovo's request got no answer for a long time. After a reboot of the AMD PC the server answers and a direct SD-Turbo call from another PC returns a 788 KB picture in 59 s (first call loads the model). This explains why the request was slow. It does NOT explain a frozen screen: the picture request runs on a worker thread (`crates/iyakki-tile-lab/src/app.rs`, `self.start("Drawing", ...)`, with Progress and Cancel), so the UI should have stayed alive.

## New evidence, later on 2026-12-12 (KI-9540, lane aa)
- The screen stopped within 5 s of Generate for SDXL-Base-1.0, for SDXL-Turbo and for the first SD-Turbo try after the owner's restart (so it is not specific to SD-Turbo), while the lab server was still broken (no answer).
- It came back BY ITSELF when the call ended with "no HTTP status" after 310 to 319 s. Stop could not be pressed while it was stuck.
- Meanwhile the Lenovo answered `info`, `ps`, `dmesg`, `shell`; all UI and core threads were sleeping and there was ONE open connection to the lab server.
- This strongly points at something on the screen's path waiting for the whole HTTP call (the screen frozen exactly as long as the call lasts, about 5 minutes = the call's timeout), not at the GPU. Find which thread waits: candidates are the core socket call the UI makes for the picture (core proxies the request and the UI waits for the reply on the draw thread), or `backend.draw` being called on the UI thread in the SDK shell adapter instead of the worker. Check `Rig::picture` for the device build (not the fake used in unit tests).
- When the server answers in 59 s (healthy), the same page worked: F-SDK-7425 went to Test 70 on the Lenovo with a real picture (HTTP 200, 556 KB, 269 ms, "Made on another computer"). So a slow or dead server blocks the screen; a fast one does not.
- Evidence: `~/iyakki-work/aa-run/freeze2-*.txt` and `freeze3-*.txt`.

## Evidence saved
- `~/iyakki-work/aa-run/freeze2/` : dmesg.txt, ps.txt, state.txt, system.txt (logs --system), threads.txt (thread states), time.txt.
- `~/iyakki-work/aa-run/freeze2-*.txt` : same, as first captured.
- `~/iyakki-work/aa-run/*.png` : screenshots of the chat/consent/lab pages.
- KNOWN-ISSUES.md: KI-9533 (cause not known), KI-9481 (lab server context is 4096 tokens), KI-9462.

## Candidates not yet separated
1. The UI program stuck in the draw/decode path after the first frame of the picture request (for example the picture decode on the screen thread, a lock held by the LAB page, a channel `send` that blocks because the receiver is not draining).
2. The consent card path: the freeze begins right after Allow; the request and the card both touch the core. A blocking call from the UI to the core (socket read with no timeout) while the core waits on the UI would stall every thread in S state.
3. Display/GPU driver: the frame present call blocked in the kernel (all threads asleep fits a blocked ioctl). The NVRM init failure line may matter. Check whether the freeze also happens with a different request type or a local (non-remote) picture.
4. The new UI build used by lane aa (compare with the older UI build in `~/iyakki-work/aa-run/old-ui-q` - same request).

## How to test (cheap order)
1. With the server healthy, repeat the same request on the Lenovo. Press Cancel at about 30 s. If the screen freezes, do NOT restart; capture `dev dmesg`, `dev logs --system`, `ps`, per-thread stacks (`/proc/<pid>/task/*/stack` need root: use a patch with a `post` shell step, or `dev patch`), `dev state`.
2. If it does not freeze now: the freeze needed a server that never answers. Then reproduce with a server that accepts the connection and never replies (a tiny local listener on the Mac mini or this PC pointed at by a test provider) and look at which thread blocks. That is the real bug: the UI must stay responsive and offer Cancel/timeout for any server speed.
3. Read the code path: Send > `ask_consent` > `Then::Picture` > `self.start("Drawing", ...)` > `backend.draw(&req)` (rig picture backend) and the core socket calls it makes. Look for any call made on the UI thread (provider test, model list refresh, audit write, secret lookup) that waits for the core.
4. Fix, add a test (TDD: red first) that drives the page against a backend that never returns and asserts the draw loop still runs and Cancel works.

## Rules
- Lenovo and Mac mini 2018 are free to use for tests. No builds on the AMD PC while a gate runs (use the Lenovo/Macs; see `docs/BUILD-PRACTICE.md`).
- Do not claim a cause in rows or notes until it is proven by a run on the real Lenovo. KI-9533 stays "cause not known" until then.
- Key for the lab server: never print or copy it (file path in the owner's home, line 5). The provider on the Lenovo already holds it.
- Lane aa (agent a3bbe8ea87f6c418b) was resumed to re-run the picture on the Lenovo; coordinate with its report (branch `alpha.17/apps-realrun-aa`).
