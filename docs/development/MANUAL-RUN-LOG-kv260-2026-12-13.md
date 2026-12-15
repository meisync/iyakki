# Manual real-run log, lane kv260-real, 2026-12-13

Machine: AMD Kria KV260 (dev name `kv260`, 192.168.68.111), image IYAKKI 0.1.0-alpha.16 variant kv260-aarch64 built 2026-12-09, kernel 6.12.40, core 0.1.0-alpha.16, up 19 h, 4 cpu, 4.1 GB. Client: `target/debug/iyakki dev --device kv260` (read-only: info, state, status, screenshot, logs, dmesg, `shell --system` one command each, config list, three `input` steps). No flash, no restart, no boot change, no setting changed. Evidence: ~/iyakki-work/kv260-real-run/ (shot1.png, shot-displays.png).

Signed dev requests work on this image (info, state, shell, input all answered): the refusal of KI-1033 was not seen here.

| Step | What ran | What was seen |
|---|---|---|
| 1 | `dev info` | image/variant/kernel as above, taint none, gpu card0 zynqmp-dpsub with output card0-DP-1, sound card `zynqmp_dpsub - DisplayPort`, disk mmcblk1 4.0 GB, /var/lib/iyakki and /home ext4 3.3 GB of 3.6 GB free, eth0 192.168.68.111, no touch device (expected) |
| 2 | `dev state`, `dev screenshot` | app CAMERAS ("No cameras yet", left by an earlier lane), screen 640x480, picture drawn correctly |
| 3 | `dev status` | Graphics ready (card0), Sound ready, UI program running, startup steps ready; k3s missing (not installed), Lemonade/Ollama stopped, Touch screen disabled |
| 4 | `dev dmesg` | shell frame lines every hour, draw 14 ms, clock right within 0.3 s of time.cloudflare.com, update check 0 updates; no errors in the tail |
| 5 | shell: uname, cmdline | aarch64, `console=tty0 console=ttyPS1,115200 earlycon clk_ignore_unused panic=20` |
| 6 | shell: /sys/class/drm | card0-DP-1 connected, enabled; modes 640x480, 1024x768, 800x600 (twice), 848x480 only (empty EDID fallback, no 1920x1080); fb0 `zynqmp-dpsubdrm` 640x480 |
| 7 | `dev logs --system` | 12.9 s: `shell: could not set up the displays (DP-1: SETCRTC: Invalid argument (os error 22)); using the framebuffer` -> KI-9995 |
| 8 | `state`, `input click "settings"` (state showed app CAMERAS, no field needed), search field focused (checked in state) then `input text "Display"`, `click "Displays"`, screenshot, `click "Back"` | Settings > Displays shows the SETCRTC line in orange, Size 640x480, "Kept for the next start: 1024x768" (an earlier owner choice, not changed by me), Screen features "Always on". Nothing was changed; the search box still holds "Display" |
| 9 | shell: ip, wget, resolv.conf | eth0 UP 192.168.68.111/22; `wget http://example.com` returned the page (rc 0); resolv.conf lists two nameservers (nslookup of the busybox cannot parse the `# eth0` comment, a tool limit, not looked at further) |
| 10 | shell: lsusb, /proc/bus/input/devices | USB hub tree (Microchip USB5744/2744/2740, 05e3 hub), USB keyboard and optical mouse seen as event2..4 and event1; gpio-keys event0. Key events themselves not typed on a keyboard by me |
| 11 | shell: df | root tmpfs; mmcblk1p2 ext4 3.3 GB, 7% used; SD card is mmcblk1 |
| 12 | shell: fpga, /dev, /lib/firmware | fpga0 "Xilinx ZynqMP FPGA Manager", state `unknown`; no /dev/dpu*, no uio, no xlnx devices, /lib/firmware holds only regulatory.db: no DPU design is loaded, as designed (the download is by a person's click) |

## What the unmerged branch alpha.17/kv260-display left
One commit, bb4cd5184 (2026-12-11): a monitor without EDID is driven at a CEA-861 1920x1080@60 timing made in code when the only mode is 640x480, with a fall back to the driver's mode if the card refuses it, a saved size wins, Settings > Displays says the guess. Fake-card tests only, never run on the board. The board's real failure (step 7) happens before any of that: the shell's SETCRTC is refused with EINVAL on this image. Running the branch needs an aarch64 build, not possible on the Macs (no musl cross compiler) and forbidden on the AMD PC while the gate runs (until ~14:50), so not done.

## Rows
No Test number raised. What ran is a repeat of checks already written in F-KV260-04 and F-BOOT-46 (boot, DisplayPort shell at the firmware size, Ethernet, USB keyboard and mouse present); nothing new was proven that moves a number honestly, and the one display check that matters (a live size change) FAILS. KI-9532 stays open; KI-9995 added with the SETCRTC line.

## Not run, and why
Live size change and Keep/revert card (SETCRTC refused, needs the branch build), DPU/PL vision (no design, F-KV260-16 planned, parked), k3s (KI-1048), Pi-like radio/camera (no camera plugged: CAMERAS shows none), serial console (no capture host attached in this pass), restart/shutdown (not needed, not done), touch (no touch device).
