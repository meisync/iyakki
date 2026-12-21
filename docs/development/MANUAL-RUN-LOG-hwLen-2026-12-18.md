# Manual real-run log, lane hwLen, 2026-12-18

Machine: Lenovo Legion Pro 5 `lenovo-105` (82WM, 2560x1600, image 0.1.0-beta.1 pack1216), `dev` client from the paired computer with the Trusted dev computer switch on; `dev state` read before every input. Screens and pulled files were kept outside the repository and deleted afterwards (pictures, the video, the saved snapshot).

| Id | Row | Steps | What was seen | Not covered |
|---|---|---|---|---|
| hw-1 | F-CAM-16 | CAMERAS, Allow just this once, Snapshot, Allow, Close; again, Back while live | live room picture; 1280x720 JPEG saved, pulled, valid, removed; audit `camera.view`, `camera.snapshot`, `cameras.close` in the same second as Close and as Back | saved network cameras, vault, other holders, kernel-level hold (dev shell is not root) |
| hw-2 | F-HW-03 | `dev shell` read of /sys/bus/usb, `dev logs --kernel` | camera 30c9:00ac not in the table, `uvcvideo` loaded by name at boot, quirks parameter unset, no quirk line | a listed camera, hot plug, a failing probe |
| hw-3 | F-CAM-60 | Settings, Cameras, press Use for Browser calls, then Stop using | state words changed, audit `cameras.webrtc browser_calls` then `browser_none`, each written twice (KI-41901); left Off | sender, Always allow, restart |
| hw-4 | F-CAM-07 | CAMERA tile: brightness plus twice, minus twice, timer 3 s, Take photo, Video Record about 4.6 s | `Brightness: 152` then `128`; photo came about 6 s after the press (KI-41900); AVI 1280x720 MJPEG, 47 frames, first frame a real picture; removed | unplug, contrast, flash, viewer |
| hw-5 | F-SND-10, F-SND-09 | Settings, Sound, Play a test chime with the mixer on and off, PCM status and processes read every 0.15 s | pcm0p RUNNING, DRAINING, closed; `aplay -D plughw:1,0 -q` only during the chime, in both modes | which route carried it, hearing it |
| hw-6 | F-SCRN-03 | Screen saver page, Preview now; When idle Turn the screen off, Idle 1 min, 2.5 min no input | log `kept on by developer mode`; dpms stayed On; settings put back | needs developer mode off and a person |
| hw-7 | F-VOICE-82 | VOICE: three tabs, Start reading, F1 to F4 | layout as the row says; F2 and F3 work, F1 is Help and F4 is Battery (KI-41903), Help card clipped (KI-41904), Finished reading with no server (KI-41902) | Start recording and Talk (microphone), small layouts |
| hw-8 | F-CORE-35, F-CORE-36 | `dev touch probe --seconds 5`, `dev pad trace` | ELAN06FA touchpad found, 0 reports and 0 events, no pad decision | a finger (no person, no uinput) |

Skipped because they need a person or an owner-held switch: touchpad sweeps and finger taps (F-CORE-34/35/36, F-SDK-443, F-DISP-*), the Trusted dev computer switch off for the refused card press (F-SDK-8915), the microphone steps (Start recording, Talk, CHECK-UP microphone, F-VOICE-71 error banner), lock and unlock (vault closes; F-LIFE-13), suspend (F-LIFE-01), the owner's phone Galaxy F15 (Bluetooth rows), the broken NVIDIA device plugin in kube-system (GPU rows need a cluster-level change), and 17 extra cameras for the scrolling list (F-SDK-942; the machine has one camera and a camera sound has no speaker path in the app, F-SDK-7907).

Left clean: no files in Pictures or Videos from this lane, mixer on, Screen saver 10 min, Cameras browser-call switch off, Voice text cleared, device on Home.
