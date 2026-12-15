# Manual real-run log, lane hp-real, 2026-12-13

Machine: HP Pavilion Laptop 16-af0xxx (board 8CB6, BIOS F.11), dev name `hp-t7` (192.168.68.54), image IYAKKI 0.1.0-beta.1 (built 2026-12-11, variant pc-x86_64, kernel 6.12.112), booted from the T7 SSD, up 1 d 3 h, signed in as admin, developer mode on with the Trusted computer switch (nothing built or installed; client binary only, no cargo). The other HP name (hp-test, .64) was ignored. Every key and text was sent only after `dev state` showed the app and the focused field; no password was typed or read. The autotest runner (`run.py --profile machine hp-t7`) refused to start: "the release gate holds its lock", so the two written scenarios have not run (not bypassed).

## Steps (in order)

| # | Step | Result |
|---|---|---|
| 1 | `dev info` | HP Pavilion 16, i915/xe card0 with eDP-1 1920x1200, touch ELAN2513 (0 events in 14 h: nobody touched it), sound HDA Intel PCH, wlan0 192.168.68.54, WD NVMe 2 TB plus PSSD T7 1 TB |
| 2 | `dev state` | app Home, 1920x1200, nothing focused |
| 3 | `dev shell`: sysfs | backlight intel_backlight 34560 / 192000; BAT1 100 % Discharging; ACAD online=1; /dev/video0 and video1 (HP True Vision FHD Camera, USB 05c8:0445); hci0 present; modules rtw89_8852be, btusb/btrtl, uvcvideo, snd_hda_codec_realtek, xe and nvidia loaded; the nouveau and nvidia modules are both loaded (not looked at further) |
| 4 | X2APIC / IRQ boot notes | `/proc/cpuinfo` flags carry x2apic; `/proc/interrupts` names the lines `IR-IO-APIC` (interrupt remapping is on); 14 CPUs online; the machine has run for more than a day on this kernel. `dev dmesg` no longer holds the boot lines (the ring is full of shell frame lines), so the "DMAR-IR: Enabled IRQ remapping in x2apic mode" text was not read here |
| 5 | GPU / display | card0-eDP-1 connected 1920x1200; DP-1..4 and HDMI-A-1 disconnected; the graphics-mode line says hardware, card 8086:7d45 |
| 6 | SAMPLE: Home, `click "group Build"`, 2 s, `click "SAMPLE"` (Widget test bench was not touched, SAMPLE opened as the app) | tabs Notes, Browser, Files, Terminal, Edit, Cameras, Machines, Media, Events, Features, Map, Phone |
| 7 | SAMPLE > Cameras | card "sample (Sample) wants to show 1 camera: HP True Vision FHD Camera: HP T / Live pictures only. Nothing is recorded or saved by the view." with Allow and Deny. Deny: "Not shown / You said no." and the audit line `cameras.consent sample denied`. Back to the list, ticked the camera, Show 1 camera: the card again. Allow: `cameras.consent sample allowed`, `camera.view`, the Live sign. Two screenshots 3 s apart differ, but the picture is the camera's own "camera off" icon on black (the HP privacy shutter / key is closed; a person has to open it). Snapshot asked again; Allow saved a 24.8 KB 1280x720 jpg in Pictures (pulled: the same icon); the jpg was removed with `dev files rm`. Close ended the view |
| 8 | SAMPLE > Files | listed "Its own folder" with audio, cache, document, download, photo, settings, temp, video; photo/ opened, Up came back. New folder, Rename, Delete not run |
| 9 | SAMPLE > Terminal | `echo hp-t7 ok` ran at once and printed; `uname -r` showed an approval card (Allow) and then "uname: command not found" (the pane is the IYAKKI command line) |
| 10 | SAMPLE > Edit | a tap on line 2 focused a text field, `HP-` appeared in the line, Undo removed it; nothing saved. Back left SAMPLE with no close card |
| 11 | Settings > Battery | 100 % Discharging; "About 24 h 49 min until empty"; Health 84 % (49.65 / 59.16 Wh = 83.9 %, right); Li-ion; maker/model GD03059XL; Power adapter Connected. Status and time against the connected adapter: KI-9970 |
| 12 | Settings > Display brightness | page said 18 %; sysfs 34560. `input tap` on + (the text at 1893,358 had just been read from `dev state`): sysfs 44160, page 23 %; the page moved down a row; tap on - at the new place: sysfs 34560, page 18 %. Restored |
| 13 | Settings > Sound | "playing on Speakers/headphones (HDA Intel PCH) · automatic". Play a test chime: "Started: playing a test sound."; /proc/asound/card0/pcm0p/sub0/status read DRAINING with the sound program as owner, hw_params S16_LE 2 channels 48000 Hz. Test the microphone: "Started: listening", then the line "ALC245 Analog opened but it is silent (peak 32)" (nobody spoke; the capture side opened, closed again afterwards). Nothing was heard by a person |
| 14 | Settings > Bluetooth | Off, "Controller hci0: Realtek", powered off. Switch on (tap at 1870,121 from the screenshot): "Bluetooth is on", powered on; log `settings.bluetooth bluetooth switch on`. Scan: "Scanning for devices ..." then "No new device was found." (Rescan / OK). Switch off again: Off, powered off (as found). The paired Galaxy F15 5G stayed Not connected, Tether not pressed |
| 15 | Settings > Network | "The connection in use: Wi-Fi mutratakaaar on wlan0", Joined, 192.168.68.54 (the dev session itself rides on it); no scan or join was done |
| 16 | Settings > Keyboard | the page draws (fn, tap, scroll and speed rows); nothing changed. The touchpad (SYNA32F8 06CB:CFC5) and the keyboard are in /proc/bus/input/devices; a real touch or key by a person was not possible remotely |
| 17 | Home apps: Chat (dock), Browser (dock), Edit (dock), CLI (dock) | each opened to its own screen. Chat: "No chat model selected yet", text field focused, no model so no answer. Browser: `example.com` typed into the address field landed in an existing address (a page of en.wikipedia.org), which loaded over TLS (Secure, a full page with pictures): the page path works; the typed text was appended, not replacing the field |
| 18 | Clean-up | Bluetooth off, brightness 34560, Pictures empty, SAMPLE and the other apps left with Back, the device is on Home signed in, developer mode untouched |

## Not run

The brightness keys, the touchpad and the keyboard by a person, the touch screen, the speakers heard by a person, speech into the microphone, a face in the camera (the privacy shutter was closed), the real Files and Editor apps beyond opening, the Chat with a model, Wi-Fi join and scan, Bluetooth pairing, GPU compute, suspend, unplugging the charger. The Widget test bench was left off.

## Rows

F-KBD-03 and F-NET-05: Test 50 to 70 (see their Notes). Notes only (Test unchanged at 70): F-SDK-160, F-SDK-163, F-SDK-100, F-SDK-102, F-SDK-104, F-BATT-04, F-SND-02. New: KI-9970. Scenarios written: `dist/autotest/scenarios/F-KBD-03.scn`, `F-NET-05.scn` (target `real hw:hppavilion16`; parse checked with `run.py --dry-run`; not run, the gate lock). Screenshots and the pulled jpg are outside the repository in `~/iyakki-work/hp-run/`.
