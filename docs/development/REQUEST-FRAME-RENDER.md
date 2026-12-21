# Request-frame rendering (design note, 2026-12-20)

## Why

The Stereo, Cameras and Radio apps made the whole screen lag (mouse cursor, 2026-12-20, Lenovo): a view called its port inside `tick()`, on the
thread that draws and reads the mouse. A camera picture is a few megabytes handed over in 40 KB pieces (one socket round trip each), a stereo
picture is three images, the core held a lock while it matched a picture (about half a second at 1920 x 1080 an eye, measured), and Radio read
eight values of the audio engine at every mouse move.

## The contract (done today, `iyakki-ui-sdk::bgport`)

* `tick()` never blocks: it only reads mailboxes. A worker thread per wrapped port (`BgStereo`, `BgCameras`) asks the real port at its own
  pace and keeps ONLY the newest result; an older picture is dropped for a newer one, nothing is queued.
* `draw` uses the last data and never waits for fresh data.
* The worker runs only while somebody asks (a hidden or closed view costs nothing, the worker ends two seconds after the last ask) and ends
  with the wrapper.
* What a person presses (mark, calibrate, snapshot) goes straight to the port so the answer is exact; quick reads (`state`, `overlay`,
  `events`, `marks`, `calibration`) are tried without waiting and the last answer is given while the worker is mid-call.
* The host times every event an app is given: `host::longest_event_ms(app, tick)` and a log line `iyakki-ui: slow tick in <app>` for 50 ms or more.
* Radio reads the engine on the heartbeat and on presses and keys, not at every mouse move.

## Not done: the frame clock (planned row F-SDK-8998)

Like `requestAnimationFrame`: the shell owns one clock per display frame; a view asks for the next frame (`wants_frame`), is called once per
display frame with the clock, and draws optimistically from the last mailbox data while animating (dial, bars, fades) from the clock. An idle
app asks for nothing and costs nothing. Open points: the shell's frame cadence on the three real screens (the Mac mini and the Lenovo differ),
how the existing `tick` heartbeat maps onto it (the heartbeat stays for apps that do not ask), whether Radio's spectrum moves into a mailbox
fed by the audio engine instead of being read, and the browser/client path (the display list is sent only when something changed).
