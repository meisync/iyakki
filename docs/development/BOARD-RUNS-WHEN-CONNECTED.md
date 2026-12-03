# Board runs to do when the Raspberry Pi 5 and the KV260 answer

Written 2026-12-02 (lane P5, decision D-1202-10). Everything below has its code and unit tests; what is left is a run on the real board. Each run names the row, the exact command, what must show, and what to write back (the row's Test goes up only for what was actually run; Manual becomes `passed <date> <machine>`). Lab network only, no secrets in the logs.

Conventions: `PC_IP` is the PC's fixed address on the Pi's segment, `OUT` the folder of a `dist/rpi/make-pi-image.sh` build, `LOG` a new folder under `~/iyakki-work/rpi5/session-<date>`. A serial adapter on the Pi's 3-pin debug header (115200 8N1, 3.3 V) is assumed; keep every UART log.

## Raspberry Pi 5

### R1. EEPROM set-up for network boot (F-SDK-2422; the person writes the EEPROM)
1. Write the old setting down: on a Pi with an OS `rpi-eeprom-config > boot.conf.before`; without one the factory order is `0xf461` (the serial log of 2026-11-24).
2. Fetch the vendor files by click (not shipped): the rpi-eeprom repository at a tag you choose (`rpi-eeprom-config`, `rpi-eeprom-digest`) and `firmware-2712/default/pieeprom-<date>.bin` plus `recovery.bin`. Read their licence first.
3. `python3 dist/rpi/pi5_eeprom.py conf --tftp-ip PC_IP > boot.conf` then `python3 dist/rpi/pi5_eeprom.py check boot.conf`.
4. `python3 dist/rpi/pi5_eeprom.py build --conf boot.conf --tool-dir <rpi-eeprom checkout> --release <folder with pieeprom-*.bin and recovery.bin> --out <new folder>`.
5. Copy the out folder to the root of a spare FAT32 card, put it in the Pi, power on, wait for the green screen, remove the card.
6. Must show on the UART at the next start: the first boot mode of the order is NETWORK (`0xf12`: network, then SD, then restart).
7. The way back: `python3 dist/rpi/pi5_eeprom.py conf --order 0xf461 > back.conf`, build and write the same way. Record: the real EEPROM version line, and whether `0xf12` fell back to the card in about 10 s with no server (that proves the timeouts).

### R2. DHCP responder on a direct cable (F-SDK-2423)
`sudo python3 dist/rpi/dhcp_serve.py --bind PC_IP --lease-ip <free address in the same subnet> [--only-mac <the Pi's MAC>]` with the cable straight PC to Pi. Must show on stderr: `DISCOVER -> OFFER`, `REQUEST -> ACK` for the Pi's MAC, and the Pi's UART shows its DHCP progress. Record whether the Pi accepts an answer without option 43, whether `--boot-file` is needed, and the lease the Pi really used. If the Pi never sends DISCOVER: the order or the cable (see N2's table).

### R3. Card-less root in the full RAM disk (F-SDK-2426, plan step N0)
Two parts:
* QEMU first (no board, this one needs no Pi at all): boot the kernel and the FULL `initrd` of a `make-pi-image.sh` build in QEMU virt with `iyakki.root=ram` on the command line and no drive. `dist/rpi/qemu-pi-boot-test.sh OUT` does NOT cover this (it boots the card layout); a card-less variant of it does not exist yet, so by hand: `qemu-system-aarch64 -M virt -cpu cortex-a76 -m 2G -nographic -kernel OUT/boot/kernel8.img -initrd OUT/boot/initrd -append "console=ttyAMA0 iyakki.root=ram panic=10"` (the kernel must be the one built for virt; the Pi kernel needs the serial console named as `ttyAMA0` here). The first stage must print `root: the full RAM disk (no card)` and start `/sbin/init`. Record the exact lines, and add the card-less case to `qemu-pi-boot-test.sh` once it works.
* Then R4. Known risk: `/sbin/init` running inside the initramfs instead of a switched root; if the system refuses (it expects a mount to move), the fix is to `switch_root` into a tmpfs copy, a new stage 1 step.

### R4. First network boot to a login prompt (F-SDK-2424)
```
dist/rpi/pi5-netboot-session.sh --build OUT --bind PC_IP --log-dir ~/iyakki-work/rpi5/session-$(date +%F) --ssh \
    [--lease-ip <address>]      # only on a direct cable; a router gives the lease otherwise
    [--serial-dev /dev/ttyUSB0] # or capture the UART with your own program into LOG/uart.log
```
Dry run first: add `--dry-run`. Then power-cycle the Pi. Compare `LOG/uart.log`, `tftp.log`, `dhcp.log` with the stage table in `LOG/session.txt` (it is the table of PI5-NETWORK-BOOT-PLAN.md section 4). First session serves any Pi; read the serial from the first RRQ line and repeat with `--serial HEX8`. Record every real file name the firmware asked for (this decides the file set of R6) and the real strings of each stage in the row notes.

### R5. Pi 5 Bluetooth firmware (F-SDK-2461)
On the Pi (or on the PC for a card): `iyakki-usb rpi firmware fetch --pack rpi5-bluetooth --out DIR` (shows the licence and the files; add `--accept-licence` only after reading `LICENCE.cypress.copyright`). Copy `DIR/rpi5-bluetooth/brcm/BCM4345C0.hcd` to `/lib/firmware/brcm/` of the running system (the install tool is the Quick install firmware item; this run proves the file). Reboot. Must show: `dmesg | grep -i bluetooth` has no `Opcode 0x1003 failed: -38`, `hciconfig hci0` or the Bluetooth page lists the controller, a pairing works. Record the firmware version line the driver prints.

### R6. HTTP boot (F-SDK-2425; BOOT_ORDER digit 7)
After R4 gives the real names. `python3 dist/rpi/pi5_eeprom.py conf --tftp-ip PC_IP --order http --http-host PC_IP:8080 --http-path iyakki > http.conf`, write it as in R1. Make the folder: `mkdir -p root/iyakki`, put `boot.img` (the boot files as a FAT image, the vendor's documented format) and `boot.sig` (`python3 -c "import sys; sys.path.insert(0,'dist/rpi'); import http_serve as h; open('root/iyakki/boot.sig','wb').write(h.make_sig(open('root/iyakki/boot.img','rb').read()))"`) in it; `python3 dist/rpi/http_serve.py --root root --bind PC_IP --port 8080 --check-only` must exit 0; then without `--check-only`. Must show: the access log names the files the firmware really asks for (UNVERIFIED names: change the set to match) and the Pi starts. Record the names and whether the unsigned `boot.sig` is accepted.

### R7. Loader over the network (F-SDK-2427)
Needs the loader's UEFI transport (not written: the UEFI UDP4 binding of `boot_core::tftp::Transport`) and ARM plan step A3. The client and sha checks are tested over loopback; the board run is: the loader fetches `kernel8.img`, the dtb and `initrd` from the R4 server and refuses a changed byte (flip one byte in the served kernel, expect "does not match its checksum").

### R8. Full web engine on the Pi 5 (F-SDK-2463, F-SDK-5801 for the Pi)
Build on an aarch64 host (an Apple Silicon Mac or a k3s builder, hours): `ARCH=aarch64 dist/buildroot/build.sh rpi5web` then `dist/rpi/make-pi-image.sh --kernel <kernel dir> --userland target/buildroot-rpi5web-aarch64/images --stage1 <aarch64 first stage> --usb <iyakki-usb> --out OUT` (it prints `the userland has the full web engine` and writes `OUT/web-engine.txt` = `yes`). Check without a build: `bash dist/buildroot/test-rpi5web.sh`. On the board: Browser tile, `google.com` and `youtube.com`; must show the page, not the reader's flat layout. Record the page-load time and CPU use (software rendering).

### R9. Real-time core isolation (F-SDK-5800)
`iyakki-usb rpi rt on --dir <boot volume folder> --cores 4 --isolate 3` (turns on; the old line is kept in `cmdline.txt.before-rt`), reboot. Must show: `cat /proc/cmdline` has `isolcpus=domain,managed_irq,3 nohz_full=3 rcu_nocbs=3 irqaffinity=0-2`, `cat /sys/devices/system/cpu/isolated` prints `3`, `grep -c . /proc/interrupts` columns show no interrupt counts growing on CPU3. Then `iyakki-usb rpi rt off --dir ...` restores the line. Not covered: the supervised `SCHED_FIFO` task, a latency measurement, PREEMPT_RT (needs the owner's use case).

### R10. U-Boot button and the loader variant (F-BOOTARM-04, F-BOOTARM-06)
`iyakki-usb rpi uboot fetch --out DIR` (shows the licence, add `--accept-licence` after reading `LICENCE.u-boot.copyright`); must write `DIR/rpi5-uboot/u-boot.bin` of 681256 bytes (sha256 `ec5a73ac...`). Then the loader card steps of `docs/BOARD-RPI5-LOADER.md` (step 0 onward). With the generator wired in: `dist/rpi/make-pi-image.sh ... --board-cfg <path to board-cfg>` must print `boot texts checked against and taken from board-cfg` (no disagreement).

## KV260

### K1. DPU design check (F-KV260-05)
Fetch the vendor's DPU design and a compiled model by hand (nothing is pinned: `iyakki-usb kv260 dpu fetch` says why), read the licence, put them with the licence text in one folder, then `iyakki-usb kv260 dpu check --dir FOLDER` (must say `usable: yes`). The real run: load the bitstream in the board's own tools and run one model as an isolated k3s job; parked until F-BOOT-43 and F-CAM-22 exist.

## After each run
Edit only the row's notes, Test and Manual in FEATURES.md (never the Totals line), keep the UART logs under `~/iyakki-work/rpi5/` or `~/iyakki-work/board-test/kria-kv260/`, and add a KNOWN-ISSUES entry for every surprise.
