# Manual real-run log, lane pi5-real, 2026-12-13

Pattern of MANUAL-RUN-LOG-2026-12-13.md. Machine: Raspberry Pi 5 16 GB (Model B Rev 1.1), dev name `pi5`, 192.168.68.108 (Wi-Fi .58), image IYAKKI 0.1.0-alpha.12 rpi5-aarch64 built 2026-12-03, kernel 6.12.115-iyakki-rpi5, core 0.1.0-beta.1, UI program `iyakki-ui` (the split UI, `--fb /dev/fb0`), trusted dev computer muthu-amd-2. HDMI monitor DELL S3222HN, USB keyboard and mouse, USB "3D USB Camera". Client: `target/debug/iyakki dev --device pi5 ...` from the main checkout. `dev state` was read before every input (one lapse, step 14). Evidence: ~/iyakki-work/pi5-real-run/. Not yet an autotest scenario.

| Step | Command (all `iyakki dev --device pi5`) | What was seen |
|---|---|---|
| 1 | `info`, `state`, `screenshot` | up, uptime 2 d 5 h, taint none, 16.7 GB, eth0 1000 Mb/s, wlan0 up, gpu card0 vc4-drm HDMI-A-1 + card1 v3d, no touch device, sound cards vc4-hdmi-0 and -1; app Home (Devices & System group), signed in as admin (home.png) |
| 2 | `ps`, `shell --system -- sh -c ...` | UI is `iyakki-ui --socket ... --fb /dev/fb0 --restore`; hci0 in /sys/class/bluetooth; `BCM4345C0.hcd` and brcmfmac files present in /lib/firmware/brcm; video0/1 = `3D USB Camera`; restricted shell `aplay -l`: no soundcards (known) |
| 3 | `input key s`, `click "Sound"`, `click "Play a test chime"` | Sound page: `playing on HDMI: DELL S3222HN`, volume 15 %, card vc4-hdmi-1 75 %; chime answered `Started: playing a test sound`; heard by nobody. `dmesg` then showed ~25 `empty paths ... cannot be filled` WARN lines a second while the page was open, none on Home or Bluetooth page: KI-9996. Earlier mixer open failures (not repeating now): KI-9997 |
| 4 | `click "Bluetooth"`, `input tap 1870 121`, `input tap 1000 725` (Scan row), `click "OK"`, tap again | controller hci0 `powered off` -> `powered on` -> scan `No new device was found` -> `powered off`; paired phone Galaxy F15 5G listed (bt*.png). F-NET-08 raised |
| 5 | `input click "network"` (top bar) | Ethernet and Wi-Fi rows with the same addresses as `info`, Wi-Fi -48 dBm (network.png) |
| 6 | Settings > Keyboard, `input swipe` to scroll, tap the `Show the on-screen keyboard button` row | Automatic: no keyboard button on screen; Always: 48x48 `keyboard` button bottom right; Automatic again: gone. `Never` row below the screen edge, not run |
| 7 | Media group > CAMERA, tap Take photo, `files ls Pictures`, `files pull`, `files rm` | `photo-20261213-143246.jpg` 148.8 KB, JPEG 1600x600, real picture (photo.jpg); removed after. Camera log line `video0 ... driver uvcvideo, takes pictures`, the pispbe nodes `do not take pictures` |
| 8 | Browser tile | built-in reader only: banner `This site needs the full web engine` on claude.ai/oauth; example.com drew in the reader with a row of empty boxes for the Chinese line (no CJK font, English-first fonts). F-SDK-2463 unchanged (needs an aarch64 web build) |
| 9 | `reboot`, then `info` in a loop, `state`, typing the owner-given password at the Sign in field only (read from the file, never printed) | `the device is restarting` 14:33:29; `info` answered after ~40 s, uptime 26 s, taint none, `Sign in` with a focused password field; after sign-in Home; eth0 and wlan0 addresses back; Bluetooth stack registered; dmesg `brcmfmac ... raspberrypi,5-model-b.bin failed with error -2` (KI-8020, Wi-Fi works via the generic file). The old 'reboot powers the Pi off' did not happen. Step 9 lapse: after the password text I sent Enter without reading `state` first; the screen was already Home and Enter opened the K8S tile (read-only, closed with Back) |

## Rows touched
F-NET-08 Test 70 -> 100, Manual passed (status done). Notes only, Test unchanged: F-CAM-07, F-SDK-2462, F-RPI-08, F-SND-04, F-NET-06.

## Not run, and why
Touch (no touch device), the on-screen keyboard `Never` choice, sound by ear (nobody present), Wi-Fi join and `Tether` (would change the network or need the phone), SAMPLE tile (not looked for on this image), full web engine and the other no-rebuild items that need an image or a build (Pi drivers page, boot menu, firmware pack clicks, KI-9180/9475 cluster items from earlier lanes). Not flashed, no boot settings changed.

## Bugs
KI-9996 (Sound page log spam, UNPROVEN), KI-9997 (mixer open retries, UNPROVEN, ARM).
