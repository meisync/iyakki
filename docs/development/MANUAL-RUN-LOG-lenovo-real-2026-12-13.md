# Manual real-run log, lane lenovo-real, 2026-12-13

Pattern of MANUAL-RUN-LOG-2026-12-13.md. Not yet an autotest scenario; the scenario to write is `dist/autotest/scenarios/F-SDK-940.scn` (needs a machine with a camera; the QEMU harness has none).

| Row | Result | Machine | How it was run | What was seen | Not covered | Evidence |
|---|---|---|---|---|---|---|
| F-SDK-940 CAMERAS on the SDK | 50 to 70 | Lenovo Legion Pro 5 16ARX8, dev name `lenovo-105` (192.168.68.105), image alpha.12, core 0.1.0-beta.1, built-in "Integrated Camera" (USB 30c9:00ac, /dev/video0) | `iyakki dev --device lenovo-105`: `state` before every input; `input click "go to Media"`, `click "CAMERAS"`, `click "Deny"`, `click "Back to the list"`, `click "Show 1 camera"`, `click "Allow while this app is open"`, two `screenshot`s, `click "Snapshot"`, `click "Allow"`, `files ls Pictures`, `files rm` of the test jpg, `click "Full screen"`, `input key Escape`, `click "Close"`, `click "Back"` | Card before any picture; Deny = "Not shown / You said no."; Allow = real picture with Live sign, frames differ; snapshot card then "Saved ... in Pictures" (115101 bytes); full screen and exit | One camera only (no grid of 2-4), network cameras, touch, Material skin, this commit's UI, Allow-and-remember | ~/iyakki-work/lenovo-real-run/ (cam-denied.png, cam-live.png, cam-live2.png, cam-full.png) |

## Not run, and why
F-SDK-163, F-SDK-140, F-SDK-146, F-SDK-149 (SAMPLE camera and Media panes, core media facet): the image on the Lenovo has no SAMPLE tile (`dev run sample` refused) and the restricted dev shell sees no sound card (`aplay -l`: none; Lenovo sound shows only NVidia HDMI and a generic HDA). They need a UI build of this commit pushed as a delta (Mac build, then `push-apps`), not done in this pass. No Test number raised for them.
