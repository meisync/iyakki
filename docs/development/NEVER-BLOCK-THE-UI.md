# Never block the UI thread (best practice, written 2026-12-20)

**Rule:** the thread that draws the screen and reads the mouse and keys never waits. Not for the core, a model, a file, the network, a camera, a lock or a sleep. If it waits 50 ms the mouse stutters; if it waits seconds the whole system looks frozen.

## What went wrong on 2026-12-20 (real Lenovo, owner report)
- Stereo and Cameras called their port inside `tick()`: each frame was 45 to 75 socket round trips, so a slow call froze the mouse. The Camera app, which took a cheaper path, was fine.
- The core held one shared lock (`st`) for about 500 ms of stereo matching, so every UI request queued behind it, in every app.
- Radio read the audio engine eight times on every mouse move.
- Tales "Create story" waited for the model on the UI thread: the mouse stuck until the story came back.
- The guided calibration thread copied 16 MB per camera frame and kept running 30 minutes after the app closed.
- Memory and CPU were not the cause (CPU 2 percent, 36 percent memory): a blocked thread costs nothing on a graph, it only shows as lag.

## The rules
1. **Reads go through a background reader.** One worker per port polls at its own pace and keeps only the newest result (mailbox, newest wins, no queue). `tick()` only takes the mailbox with `try_lock` / non-blocking receive and draws what it has. See `iyakki-ui-sdk::bgport` (`BgStereo`, `BgCameras`).
2. **Actions are jobs.** A button that can take longer than about 16 ms (model call, file open or save, install, build, network) starts a background job and shows progress: a bar or spinner with a status line and elapsed time, a Cancel button where the core can cancel, the result or the error when it arrives. Never leave the person with a stuck screen.
3. **Draw optimistically.** Draw from the last data you have (last frame, last levels, last status) and animate from the clock; fresh data replaces it on the next frame. Do not wait for data to draw.
4. **Event handlers stay cheap.** Do not read ports or recompute on every mouse move. Refresh on a heartbeat, a press or a key.
5. **Never hold a shared lock across slow work** in the core (model call, matching, file or network IO, a build). Take the lock, copy what you need, release, then work.
6. **Never copy big buffers without a reason.** Ask for the picture size you will draw. Do not copy an unchanged picture again (use "newer than seq").
7. **Stop work when nobody looks.** A worker ends a few seconds after the last ask, when the view is hidden or closed, and when the app closes. Nothing keeps running for 30 minutes after the person left.
8. **Measure.** `Host` records the longest event and tick per app (`host::longest_event_ms`) and prints `slow tick in <app>` for 50 ms or more. Read it before and after a change. Test with a fake slow port (sleep 300 ms): `tick()` must stay under a few milliseconds.
9. **A graph can lie.** Low CPU and free memory do not prove the UI is fine: look for waits (locks, sockets), not only for load.

## Checklist before you say an app is done
- Is there any port call in `tick()`, `event()` or a click handler that can wait? Move it to the reader or a job.
- Does every slow action show progress and a way out?
- Is there a test with a deliberately slow fake port?
- Did you read the slow-tick log on a real device?
