# Plan: boot and iterate IYAKKI on a Raspberry Pi 5 over the network, with the serial console watching

Status 2026-11-29: plan plus a drafted server and script. Nothing here has been run against a real Pi 5. Rows F-SDK-2420..2427, known issues KI-2280..2283.
Related: `ARM-BOOT-AND-ROBOTICS-PLAN.md` (boards, loader on the Pi), `SELF-PREPARING-BOOT.md`, `dist/rpi/make-pi-image.sh` (the file set), `iyakki-boot/docs/PLAN.md` (the loader).

**Why.** Every Pi 5 test today needs a card written, moved and put back. The first boots (2026-11-24) cost most of their time in card swaps. With the files on the developer PC and the Pi fetching them at every power-up, a changed kernel, dtb, `config.txt`, `cmdline.txt` or initrd is one copy away from a new boot, and the debug UART shows the whole path (EEPROM, firmware, kernel, our first stage). **Lab network only** (see Security).

## 0. What the serial capture already tells us

`~/iyakki-work/rpi5/serial-boot-1.log` (EEPROM log of a Pi 5 with a card that had no valid `config.txt`): the bootloader walks the card (MBR, a FAT32 volume `IYAKKI-BOOT`, `autoboot.txt not found`, `config.txt not found`), then `Boot mode: NVME (06)` (`PCIe timeout`, `Failed to open device: 'nvme'`, retried), then `Boot mode: USB-MSD (04)` (xHCI ports start), then `Boot mode: RESTART (0f)` and again from the SD card ("Restart 20 max -1"). That is the factory order SD, NVMe, USB, restart (0xf461). No network step exists in the default order: that is why a netboot needs an EEPROM setting. The log is printed on the debug header with the factory configuration, so no change is needed to see the bootloader. The kernel console is `ttyAMA10` at 115200 (the debug UART; our `cmdline.txt` already says so, `config.txt` has `enable_uart=1`, `uart_2ndstage=1`).

## 1. The EEPROM side

### What the Raspberry Pi documentation says (read 2026-11-29)

Source: <https://www.raspberrypi.com/documentation/computers/raspberry-pi.html> (sections "Raspberry Pi bootloader configuration", "Network boot", "Raspberry Pi boot EEPROM") and the rpi-eeprom README <https://github.com/raspberrypi/rpi-eeprom/blob/master/README.md>. The pages are long and my fetch read parts of them through a summariser, so the items marked (verify) must be checked on the board.

* **Network boot is done by the EEPROM's second stage on Pi 4 and Pi 5** (the "Network booting" text about `bootcode.bin` and vendor option 43 `Raspberry Pi Boot` is for Pi 2/3). Pi 5 / 500 / CM5 need no `config.txt` change for EEPROM work (README, BCM2712 section).
* `BOOT_ORDER` is a hex number read **right to left**, one digit per mode: `1` SD, `2` NETWORK (TFTP), `4` USB-MSD, `6` NVMe, `7` HTTP, `f` restart the list. The docs' own example `0xf21` tries SD first, then NETWORK, then repeats. (Pi 5 factory value 0xf461 is from third-party guides and matches our capture.) `0x5` is not available on Pi 5.
* TFTP: `TFTP_PREFIX` 0 = the board serial number as directory (default), 1 = `TFTP_PREFIX_STR`, 2 = MAC address. `TFTP_IP` overrides the TFTP server address of the DHCP reply (documented as useful when a router does the DHCP). `TFTP_FILE_TIMEOUT` default 30000 ms, `DHCP_TIMEOUT` 45000 ms, `DHCP_REQ_TIMEOUT` 4000 ms. `NET_BOOT_MAX_RETRIES` default 0 (`-1` = forever).
* HTTP: `HTTP_HOST` (default is Raspberry Pi's download server over HTTPS; setting it switches to plain HTTP) and `HTTP_PATH` (default `net_install`). What file names HTTP boot fetches (`boot.img`/`boot.sig`) is **(verify)**: I did not read it.
* Edit with a running OS: `sudo rpi-eeprom-config` (show), `sudo -E rpi-eeprom-config --edit` (edit, applied on the next reboot), `sudo rpi-eeprom-config --apply boot.conf`. Release channels `default` (factory, conservative) and `latest` (`FIRMWARE_RELEASE_STATUS` in `/etc/default/rpi-eeprom-update`). Network boot on Pi 5 exists in the `default` channel of any 2024+ release **(verify the date on the real board: `rpi-eeprom-update` prints it, the serial log prints the version at start)**.
* Without a running OS: on BCM2711/BCM2712 the ROM looks in the root of the SD card's boot partition for `recovery.bin`; if valid, it runs that instead of the EEPROM contents. `pieeprom.upd` next to it makes it flash and reboot (it renames itself to `recovery.000`); `pieeprom.bin` makes it flash and stop (green HDMI screen and fast LED flashing = success, red screen = failure); `pieeprom.sig` holds the SHA-256. Raspberry Pi Imager can also write a ready "bootloader" utility image to a spare card ("Misc utility images > Bootloader"; a network-boot variant exists there **(verify)**): Imager is downloaded by the person, never shipped.

### The recipe without an OS (the Pi has our card or nothing)

Use a spare small FAT32 card (not the IYAKKI card), on the PC:

1. Get the Pi 5 EEPROM release files (`pieeprom-<date>.bin` and `recovery.bin` for BCM2712) from the rpi-eeprom repository tag the person downloads (`firmware-2712/default/`). Not stored in our repository (licence: Broadcom/Raspberry Pi blob terms), not shipped: **the person downloads them** (the `iyakki-usb rpi check` rule that no blob is on the IYAKKI volume stays).
2. `boot.conf`, for the lab (written once, committed nowhere with an address in it):
   ```
   [all]
   BOOT_UART=1
   BOOT_ORDER=0xf12
   TFTP_IP=<PC address on the Pi network>
   NET_BOOT_MAX_RETRIES=0
   DHCP_TIMEOUT=10000
   TFTP_FILE_TIMEOUT=10000
   ```
   `0xf12` = NETWORK first, SD second, restart: the Pi netboots, and when the PC's server is not there it falls back to the card after 10 s instead of 45 s. `0xf21` (SD first) is the safe choice when the Pi must keep booting its card by default and netboot only when the card has no `config.txt`.
3. `rpi-eeprom-config --config boot.conf --out pieeprom.upd pieeprom-<date>.bin`, then `rpi-eeprom-digest -i pieeprom.upd -o pieeprom.sig` (the two scripts are Python/shell from the rpi-eeprom repository, run on the PC).
4. Copy `recovery.bin`, `pieeprom.upd`, `pieeprom.sig` to the spare card, put it in the Pi 5, power on, wait for the green screen (or read the serial log), remove the card.

With a running OS (the Pi boots a card today): `sudo -E rpi-eeprom-config --edit`, paste the same lines, save, `sudo reboot`. That is the safer route because the OS can show the old value first (`rpi-eeprom-config > /root/boot.conf.before`).

### The risk of a wrong order, and the way back

A `BOOT_ORDER` that names no device the Pi can reach (for example `0xf2` with no server, or a digit the board lacks) makes the Pi loop in the restart digit. It does not brick it: the ROM checks the SD card for `recovery.bin` **before** it runs the EEPROM, so a spare card with `recovery.bin` plus a `pieeprom` image with the factory `boot.conf` (or Imager's bootloader utility image) always puts it right. Rules: keep SD as a later digit (`0xf12`, `0xf21`) so an IYAKKI card still boots; never remove the `f`; write the previous `boot.conf` to a file before the change; keep the spare recovery card labelled. If `PCIE_PROBE`-like settings are touched, change one value per power-up.

## 2. The PC side

### The file set the Pi 5 firmware asks for

From `dist/rpi/make-pi-image.sh` (folder `OUT/boot/`, also listed in `OUT/boot-files.txt`): `config.txt`, `config-user.txt`, `iyakki-boot.txt`, `cmdline*.txt`, `kernel8.img`, `bcm2712-rpi-5-b.dtb`, `bcm2712d0-rpi-5-b.dtb` (needed for the D0 stepping: 2026-11-24 the C0 file panicked a D0 board), `overlays/vc4-kms-v3d-pi5.dtbo`, `initrd-lean` (1.1 MB), `initrd` (the full root as a cpio, 47.5 MB), `boot/root.sfs` (50.8 MB, read by the first stage from the card's volume). A network boot has **no card**, so the root must come inside the RAM disk: the staged `config.txt` gets `initramfs initrd followkernel` (the full `initrd`) instead of the card's `include iyakki-boot.txt`. Whether the first stage runs from the full initrd with no card, and which `cmdline.txt` word says so, is **unproven** (step N0, KI-2282). The firmware asks for `config.txt` first, then what it names; the exact request list (and whether it also probes for `autoboot.txt`, `boot.sig`, `bootcode.bin`) is learned from the server log on the first run, which is why the server logs every file name.

### The in-house server: `dist/rpi/tftp_serve.py` (drafted, unit-tested)

Python 3 standard library only, no dependency, one file: read-only TFTP (RFC 1350 with the options blksize, tsize, timeout of RFC 2347-2349; block numbers wrap after 65535 so the 47 MB initrd works at any block size). Bound to **one interface address** (`0.0.0.0` is refused). Refuses: write requests, non-octet mode, empty/absolute/backslash/NUL names, any `..`, and anything whose real path (symlinks followed) leaves the root. A missing file or a folder gives "file not found" (the firmware probes). `--allow-serial` serves only requests whose first part is a listed Pi serial (`<serial>/config.txt`) and strips it; `--strip-serial` strips an 8-hex-digit part for any Pi; `--allow-client` answers only the listed addresses; `--max-transfers` limits parallel transfers. Every request is logged on stderr: client address, file name, result (bytes or refusal). UDP 69 needs root, so the script runs only the server under `sudo`. HTTP boot (digit 7) can be added later with `http.server`-like code in the same style; TFTP comes first because every request shows by name.

`dist/rpi/pi5-netboot-serve.sh --build OUT --bind <PC address> [--serial 8hex] [--client <Pi address>] [--ssh] [--check-only]` makes a **copy** of the needed files in `OUT/netboot-stage`, writes the network `config.txt` (D0 dtb name, full initrd), picks the cmdline (`--ssh` = the `iyakki.ssh=1` line that uses the test key), refuses a stage with a Pi firmware blob or an EEPROM image in it, prints what it will serve and serves. Only `--check-only` was run so far, on dummy files.

Iteration: rebuild only what changed (kernel8.img, initrd via `make-pi-image.sh`), run the script again (it stages again, a second), power-cycle the Pi (or `reboot` over SSH). No card is written.

### DHCP and DNS

The Pi asks DHCP for an address first. Two arrangements:

* **Home or lab router** gives the lease; `TFTP_IP` in the EEPROM (step 1) names the PC, so the router needs no option 66/67 and no change. The PC takes a fixed address (or a router reservation).
* **Direct cable PC to Pi**: no DHCP exists, so something must answer. The usual answer is `dnsmasq` in DHCP-only mode (GPL, third-party: if used, **the person installs it from the distribution**, we ship nothing and do not depend on it in the repository). The repository-rule answer is a tiny in-house DHCP responder (one lease, `siaddr` set to the PC, option 66): planned, row F-SDK-2423. Use the router arrangement until it exists.

Option 43 `Raspberry Pi Boot` is a Pi 2/3 boot-ROM need; the Pi 5 EEPROM does not need it (docs text above). With the default `TFTP_PREFIX=0` the Pi asks `<serial>/…` first and falls back to the root: start with `--strip-serial` (any Pi) for the first session to see the real order, then lock to `--serial`. No DNS name is needed; use addresses.

### Security: lab network only

TFTP has no login and no encryption, and a Pi that boots whatever the network gives it can be fed any kernel by anyone on that segment who answers first. So: a private lab segment only, never a shared office, home guest or public network; bind one interface; `--client` and `--serial` locks (they stop accidents, not an attacker on the wire); the served folder is a copy that holds the kernel, the initrd and `config.txt` only, **no secret**: no vault, no TLS key, no device id, no signing key (`make-pi-image.sh` puts none in the image; the check of KI-1032 about the used data partition does not apply because no data partition is served). The `--ssh` cmdline relies on the **test key** `~/iyakki-test-keys/test-machines` baked into the root: a test key, never for a Pi on a real network. The EEPROM can later be locked with signed boot (`boot.sig`, `rpi-eeprom-digest`) which would make a network boot trustworthy; not planned now. Nothing from Raspberry Pi's firmware set is stored in or served from our tree.

## 3. How this fits the universal loader (`iyakki-boot`)

The Pi firmware loads a Linux kernel image (or `u-boot.bin` as `kernel=`), not a UEFI program, so the loader reaches the Pi in two ways (ARM plan A3):

1. **Kernel as the target now**: the netboot above serves the Linux kernel, dtb and initrd directly. This is the iteration loop; the loader is not in it.
2. **Loader as the target later**: `kernel=u-boot.bin` is served over TFTP, U-Boot (GPL, the person's click, not shipped, D-ARM-01) starts the aarch64 UEFI loader from the network with its own TFTP command (`tftpboot`) or from the card. A loader network source (its own TFTP client over the UEFI simple network protocol, the same file names the server already serves) is the clean end state and removes U-Boot from the iteration loop: row F-SDK-2427. Until then, the loader's menu, rollback counters and boot-test logic are exercised from the card as in the ARM plan.

The same staged folder serves both, and the server needs no change: it serves names.

## 4. A first session, step by step

Needs: the Pi 5 on the lab segment, the PC on the same switch with a fixed address (call it `PC_IP`), the serial adapter on the Pi's 3-pin debug header (115200 8N1, 3.3 V; helper `~/iyakki-work/board-test/kria-kv260/capture-serial.sh` is the KV260's, the Pi's capture is `~/iyakki-work/rpi5/serial-boot-1.log`), the EEPROM set up as in step 1 (a person does this: it writes the Pi's flash).

```
# N0 (no Pi, QEMU lane, before anything): boot the staged kernel8.img + dtb + the FULL initrd with no card in QEMU virt and
#    see the first stage take the root from the RAM disk; fix cmdline/stage 1 until it does (KI-2282).
# 1. the PC: build once (build host), stage and look
dist/rpi/pi5-netboot-serve.sh --build ~/iyakki-work/rpi5/image-XXXX --bind PC_IP --check-only
# 2. watch the wire in a second terminal (before powering the Pi)
sudo tcpdump -n -i IFACE 'udp port 67 or udp port 68 or udp port 69 or arp'
# 3. serve (first session: any Pi, ssh test key on)
dist/rpi/pi5-netboot-serve.sh --build ~/iyakki-work/rpi5/image-XXXX --bind PC_IP --ssh
# 4. serial capture to a file, then power the Pi
#    (the PC's serial program of choice at 115200; save the log next to the others)
```

What each stage must show, and what a failure means:

| Stage | Serial shows | tcpdump / server log shows | If it does not |
| --- | --- | --- | --- |
| EEPROM starts | the bootloader banner and version; first mode of the order | nothing yet | Nothing on serial: wrong header pins, wrong adapter level, or BOOT_UART/`uart` setting: fix the cable first |
| Link and DHCP | the NETWORK mode line, DHCP progress | `DHCP Discover` from the Pi's MAC, `Offer`, `Request`, `Ack` | Discover without Offer: no DHCP server (use the router, or step 2 of "DHCP"); no Discover: no link light / wrong order (the log shows the mode it is in) |
| TFTP start | the file name it asks for | `RRQ '<serial>/config.txt' refused: file not found`, then `RRQ 'config.txt' -> N bytes` | No RRQ at all: `TFTP_IP` wrong or a firewall on the PC (UDP 69); error `access violation`: `--serial` mismatch, read the serial from the first RRQ line |
| config.txt read | firmware reads the file and the lines it names | RRQ for `kernel8.img`, the dtb, `initrd`, `cmdline.txt`, overlays | Missing-file lines name exactly what the stage lacks (the D0 dtb, `overlays/...`); add it to the stage and power-cycle |
| Large files | the transfer completes | `RRQ 'initrd' -> 49xxxxxx bytes sent` | Repeated RRQs of the same name with `failed: client stopped answering`: lost UDP (cable, duplex, cheap switch): retry on a direct link; timeouts: raise `TFTP_FILE_TIMEOUT` |
| Kernel | `Booting Linux` lines on `ttyAMA10` (earlycon needed if nothing: add `earlycon` to the test cmdline) | none | SError in `bcm2712_pull_config_set`: the C0 dtb was used (D0 stage missing, 2026-11-24); a hang after "Starting kernel": wrong `console=`, then compare with the card boot's log |
| Our first stage | stage 1 lines, the root unpacked or mounted | none | "cannot find the root volume" or a loop on `rootwait`: the card-less root path (KI-2282): this is the first expected failure |
| Running system | login prompt, then `iyakki.ssh=1`: SSH at the Pi's DHCP address | none | No SSH: read the address from the serial or the router's lease list |

Record the real strings of every stage in the log (the plan's own text above names modes by the capture, not by guess), keep the log in `~/iyakki-work/rpi5/`, and add it to the row notes. Afterwards the EEPROM can go back to the card order with the same recipe and the saved `boot.conf.before`.

## 5. Work list

| Step | Work | Needs | Row |
| --- | --- | --- | --- |
| N0 | Card-less root: first stage with the full initrd, in QEMU | QEMU lane | F-SDK-2426 |
| N1 | EEPROM `boot.conf` + recovery card recipe tried on the Pi, boot order proven | the Pi, spare card, serial (the person writes the EEPROM) | F-SDK-2422 |
| N2 | First netboot session to the login prompt | N0, N1 | F-SDK-2424 |
| N3 | DHCP responder for a direct cable | none | F-SDK-2423 |
| N4 | HTTP boot route (faster for the initrd) | N2 and the real file names | F-SDK-2425 |
| N5 | Loader over the network | A3 of the ARM plan | F-SDK-2427 |

Pi-side chat tools: none, this is a developer-PC lab script and a server on the PC, not an IYAKKI feature on a running system (the running Pi's own tools are unchanged).
