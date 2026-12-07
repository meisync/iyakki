# SDK rows under Impl 100 and why (written 2026-12-02 afternoon, for the midnight report)

Generated from `progress-stats.py --gap`; the lanes keep working on everything not listed here.

## Old-tile deletions and default flips (owner-gated, D-1202-6)
* F-SDK-7901 (Impl 0): RUNS: replace the older runs tile's module in the browser tile host with the SDK tile under the id runs and de
* F-SDK-7909 (Impl 0): FIREWALL: delete the older iyakki-tile-firewall and its adapter firewall_tile.rs (PARKED: the owner kept the o
* F-SDK-7703 (Impl 0): LEARN and VOICE: delete the older tiles (iyakki-tile-learn, iyakki-tile-voice), their shell screens and the pa
* F-SDK-8702 (Impl 0): Radio leaves the old tile: flip the default of radio in sdkapps to the SDK version and delete crates/iyakki-ti
* F-SDK-285 (Impl 0): The full RUNS screen on the UI SDK (iyakki-tile-runlog + apps/runs.rs): written as the second app iyakki-app-r
* F-SDK-330 (Impl 0): The full RUNS screen leaves the old tile: flip the default of runlog in sdkapps, a Settings row for the SDK ve
* F-SDK-3506 (Impl 0): CHAT leaves the old tile for good: flip the default of chat in sdkapps to the SDK version and delete crates/iy
* F-SDK-227 (Impl 0): Calendar leaves the old tile: close the parity gaps listed in docs/development/SDK-MIGRATION-CALENDAR-NOTES.md
* F-SDK-2470 (Impl 0): The files of the classic Settings screen that were not split by area: the form dispatchers settings_forms_a to
* F-SDK-2475 (Impl 0): The classic network, hardware, share and Bluetooth pages (settings_hw.rs Network half, settings_network.rs, se
Row-equivalents left here: 10.0

## Needs a device, QEMU proof or the browser microphone (D-1202-7)
* F-SDK-6006 (Impl 0): VOICE Dictate as a WASM tile with a browser tile host arm: the dictation port over the tile door and the dicta
* F-SDK-3504 (Impl 0): CHAT as a browser tile (chat-sdk): My documents and Read aloud
* F-SDK-7903 (Impl 0): FIREWALL tile on tile ABI 3: the guest handles app events, the manifest asks for appevents:firewall.changed (T
* F-SDK-1751 (Impl 20): Forms, login pages and downloads in the frame (mode 1): a form is sent through the core with a one-use token a
* F-SDK-1754 (Impl 0): Mode 3 after it started: the connect program's window shows the fallback with a Retry when the relay drops or 
* F-SDK-6501 (Impl 0): The /client/ws hello reads the mode book: a client that asked for another mode in its hello gets the stable co
* F-SDK-4901 (Impl 0): The apps that were open come back after a live restart of the core for every person, not only when developer m
* F-SDK-4902 (Impl 0): Helpers the core started stay running through a live restart and the new supervisor takes them over (same proc
* F-SDK-1444 (Impl 0): Remove the cargo feature inprocess-shell of iyakki-remote (and web-inprocess of the core) once mode 2 passed t
* F-SDK-764 (Impl 0): A hot push on a real device (Lenovo, Mac mini): three pushes in a row with the screen, touch, sound and k3s ke
* F-SDK-447 (Impl 0): Touch on real screens: the Lenovo and the Mac mini 2018 touch runs of lists, tabs, forms, dialogs, the keyboar
* F-SDK-2804 (Impl 0): The seven SDK tiles run in a real browser against the real core: RAG, SYSTEM, INBOX, LEARN, HOST FILES, REMOTE
Row-equivalents left here: 11.8

## Raspberry Pi, KV260 and Jetson hardware time
* F-SDK-2421 (Impl 90): dist/rpi/pi5-netboot-serve.sh: stages a copy of a make-pi-image.sh build for a network boot (network config.tx
* F-SDK-2422 (Impl 0): Pi 5 EEPROM set-up for network boot: boot.conf (BOOT_ORDER, TFTP_IP, timeouts) applied with rpi-eeprom-config 
* F-SDK-2423 (Impl 0): A tiny in-house DHCP responder (one lease, next-server and option 66 set to the PC) for a direct cable between
* F-SDK-2424 (Impl 0): First network boot of a Raspberry Pi 5 from the developer PC to a login prompt, with the debug UART log of eac
* F-SDK-2425 (Impl 0): HTTP boot (BOOT_ORDER digit 7, HTTP_HOST) of the same file set for faster transfer of the initrd
* F-SDK-2426 (Impl 0): Card-less root: the aarch64 first stage takes the root from the full RAM disk when no boot volume exists (need
* F-SDK-2427 (Impl 0): The universal boot loader fetches its kernel, dtb and initrd over the network (own TFTP client) on the Pi 5, a
* F-SDK-2461 (Impl 0): Raspberry Pi 5 Bluetooth firmware as a person-click download pack beside rpi5-wifi: the CYW43455 Bluetooth pat
* F-SDK-2463 (Impl 0): Full web engine (WPE WebKit and iyakki-webview-helper) on the Raspberry Pi 5 image: a Buildroot web variant fo
* F-SDK-2464 (Impl 0): USB attach, end to end and proven on one machine per kind: a keyboard, a mouse, a USB drive (pendrive) and a U
* F-SDK-2465 (Impl 0): Files view for drives and the person's standard folders: a removable drive (pendrive, card, external disk) is 
* F-SDK-2466 (Impl 0): One Share switch per folder or drive in the Files view, turning on network access for it: SFTP (the in-house s
* F-SDK-5800 (Impl 0): Real-time options for the Raspberry Pi 5 and other boards: first CPU isolation (kernel command line isolcpus, 
* F-SDK-5801 (Impl 0): The full web engine on the machines the owner tests with: the Mac mini 2018 (Macmini8,1, image variant pc-x86_
* F-BOOT-51 (was F-SDK-6600) (Impl 0): First boot of IYAKKI on an NVIDIA Jetson Nano (aarch64, Tegra X1) from a microSD card with the serial console:
* F-SDK-6601 (Impl 0): Virtual machines on IYAKKI with QEMU and KVM: the host kernel gets KVM (Intel, AMD, arm64) and /dev/kvm, QEMU 
* F-SDK-962 (Impl 0): LINUX WINDOW as a WASM tile and in the browser: CoreLinuxWin in iyakki-sdk-tile, a core arm that carries the r
* F-SDK-4802 (Impl 0): LINUX WINDOW polish that needs the SDK: a picture sharp on a screen with scale above 1 (the device-pixel size 
Row-equivalents left here: 17.1

## In the lanes (everything else): 158 rows, 96.8 row-equivalents

Parked or gated total: 38.9 row-equivalents of 135.7 left in all.
