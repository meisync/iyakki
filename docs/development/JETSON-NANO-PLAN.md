# NVIDIA Jetson Nano 4 GB: what a first boot needs (plan only)

**Written 2026-12-02 (lane I).** Nothing here was built, flashed or run. The repository has no Jetson code: no board-cfg row, no kernel fragment, no card writer. Rows: F-BOOT-49 (extlinux card, `planned` 0/0) and F-SDK-6600 (first boot with serial, `planned` 0/0); both already exist, so no new row is added (LANE-RULES.md: do not add rows). Earlier notes: `ARM-BOOT-AND-ROBOTICS-PLAN.md` part C, `RASPBERRY-PI-PLAN.md` section 4b.

**Every statement below is from memory and not checked against NVIDIA's pages or a board unless it says VERIFIED. All of it is UNVERIFIED until the owner's board answers.** The one thing we did verify is on our side: the KV260 card (SD, board's own U-Boot reads `extlinux/extlinux.conf`, kernel Image + dtb + RAM disk) booted on a real board on 2026-11-25; the Nano plan copies that shape.

## 1. The board (UNVERIFIED)

Jetson Nano Developer Kit: Tegra X1 (T210: 4 x Cortex-A57 plus 4 x A53 that L4T leaves unused), Maxwell GPU, 4 GB LPDDR4, microSD slot, HDMI and DisplayPort, Gigabit Ethernet (Realtek PCIe), 4 USB 3.0 ports (one hub), 40-pin header, MIPI CSI. Two revisions: A02 (older, one camera port, no QSPI-boot design for the SD card) and B01 (2 camera ports, boot firmware in on-module QSPI). The revision decides which firmware is in the board and whether it can boot an SD card made today. Label on the carrier board; ask the owner.

## 2. Boot chain (UNVERIFIED)

1. BootROM in the SoC loads NVIDIA's first-stage loaders (MB1/MB2, "TegraBoot") from the module's QSPI flash (B01) or from SD-card partitions (old A02 layout).
2. Next stage in L4T R32.x: `cboot` then U-Boot. In recent L4T 32.x releases U-Boot reads `/boot/extlinux/extlinux.conf` from the SD card's APP partition (an ext4 partition in NVIDIA's own GPT layout of about 14 small partitions, NVIDIA's `l4t` flashing tool writes them). A plain MBR + FAT card like the KV260's is NOT known to be found: U-Boot's distro boot may scan FAT too, but this is UNVERIFIED. Two possible card shapes: (a) NVIDIA's image written by the owner with NVIDIA's tooling (their SD card image of JetPack 4.6), then IYAKKI files replace `/boot/Image`, `/boot/dtb/`, `/boot/initrd` and `extlinux.conf` on the APP partition (a downloaded vendor image: never shipped by us, the person fetches it); (b) our own FAT card if the firmware's U-Boot accepts it.
3. Firmware age: the B01 module's QSPI must be at the JetPack 4.5 (L4T 32.5) firmware or newer to boot from an SD card without a flashing host (the "SD card image only" JetPack 4.5 note). If the board never ran a 4.5+ SD image, the owner has to boot NVIDIA's image once (or flash with SDK Manager from a PC) to update the QSPI. We never write the QSPI. JetPack 4.6.x is the last release for the Nano (end of life).
4. UEFI: the Nano (T210) has no UEFI in its L4T 32.x chain (UEFI arrives with Orin, L4T 35/36). The iyakki-boot loader (UEFI) is therefore not usable here unless U-Boot's EFI layer on the board loads it; UNVERIFIED and not the first step.

## 3. Kernel and device tree (UNVERIFIED)

* Mainline Linux has `arch/arm64/boot/dts/nvidia/tegra210-p3450-0000.dts` (Nano developer kit, SD card module variant; B01 is `p3448-0002`-based on the newer module trees). Check the exact file name in the tree we pin. Mainline's `tegra_defconfig` (arm64 `defconfig` also has Tegra210) is the base; the existing aarch64 shared fragment `dist/buildroot/board/iyakki-aarch64/linux.fragment` adds our settings, plus a small `iyakki-jetson` fragment (Tegra210 clocks/power domains, SDHCI-Tegra, XUSB (needs a firmware blob from NVIDIA for USB 3.0, from memory: `nvidia/tegra210/xusb.bin`; USB 2 devices might work without it, UNVERIFIED), PCIe Tegra, r8169, tegra-drm HDMI/DP, serial 8250 console).
* NVIDIA's own L4T kernel (4.9 based, out of tree drivers for display, GPU, camera) is the alternative: it drives HDMI and CUDA, but is old, GPL source from NVIDIA, and needs their device trees. We would not use it for the first boot.
* The GPU (Maxwell) is not used for the first boot: mainline nouveau needs signed firmware NVIDIA does not publish for this part (UNVERIFIED), and CUDA needs the proprietary L4T userland (glibc based; see section 5). The "GPU for local models" row stays a later row, licence read first (`FIRMWARE-LICENCES.md`, NVIDIA entry; downloaded by the person's click, never shipped).

## 4. Serial console and card (UNVERIFIED)

* Serial: 3.3 V TTL, 115200 8N1. On the B01 board the debug UART is on a header near the module (J44 in NVIDIA's pinout) and is `ttyS0` in L4T; the 40-pin header UART (pins 8 TX and 10 RX, ground pin 6) is `ttyTHS1` and is a second port; our FEATURES row F-SDK-6600 names pins 8 and 10. Confirm which one the board's U-Boot uses as its console before the first run, with both connected if there are two adapters.
* Card: 16 GB or more microSD, UHS-I. First run uses NVIDIA's partition layout (section 2 step 2a) unless the owner reads U-Boot's `mmc part` and the boot order from the serial console of the stock system first.

## 5. What of the aarch64 userland is reusable

* VERIFIED to exist and run on two aarch64 boards: `iyakki` (core), `iyakki-ui` (UI program), `iyakki-stage1`, from the Buildroot aarch64 musl toolchain (`target/buildroot-libre-aarch64`), and the Buildroot aarch64 root (`rootfs.cpio.gz`). They are plain aarch64 userspace (musl, static Rust, framebuffer/DRM through the kernel), so they should run on Cortex-A57 unchanged. Whether the Buildroot toolchain's default `-mcpu` suits A57 (it ran on A53 on the KV260 and A76 on the Pi 5, so the generic target is the likely answer) is UNVERIFIED for the Nano.
* The card recipe is the KV260's (`dist/kv260/repack-kv260-image.sh`, `dist/buildroot/board/iyakki-kv260/extlinux.conf`): a RAM-disk boot of Image + `rootfs.cpio.gz` + dtb through extlinux, serial console first, Ethernet second, display third.
* Not reusable: the kernel (Tegra), the device tree, the boot volume layout if NVIDIA's partition table is used, the Pi 5's `iyakki-usb rpi` boot-file writer, the Pi stage 1 `root.sfs` fast start (works on any kernel but its board check does not know this board).
* Needs writing: a `board-cfg` third board with golden files (F-BOOT-49), a Tegra kernel build script (pattern: `dist/buildroot/board/iyakki-kv260` + `verify-kernel-config.sh`), a writer or a recipe for patching NVIDIA's APP partition.

## 6. Order of work after the board is connected

1. Read the label (A02 or B01), power on with the stock card if there is one, capture the serial boot log (U-Boot banner year, `mmc part`, boot order). Nothing is written.
2. Decide the card shape (2a or 2b) from that log.
3. Build the kernel and dtb (background Buildroot/kernel build, hours), make the card with the KV260 recipe, first run with serial only.
4. HDMI, USB hub, Ethernet checks in that order; each failure is its own known-issue entry.

## 7. Open questions for the owner

Board revision; whether the board has ever run JetPack 4.5 or newer; a serial adapter and which header; whether the owner will fetch NVIDIA's SD card image (licence click) for step 2a.

## 8. Facts read from the owner's board on 2026-12-02 (VERIFIED: read over ssh with the test key, nothing written except the public key in the user's authorized_keys)

* Board: `NVIDIA Jetson Nano Developer Kit`, production module with **eMMC** (`TNSPEC 3448-401-0002-P.0-1-0-jetson-nano-devkit-emmc`, spec 3448-300-0002), 16 GB eMMC (`mmcblk0`, root on `mmcblk0p1` ext4, 14 GB, 6.1 GB used), 4 GB RAM, 4 CPUs. Carrier: a third-party base board marked `JETSON-IO-BASE-A Rev2` (photo).
* Software: JetPack 4.6.x, L4T R32.7.5 (`# R32 (release), REVISION: 7.5`, built 2024-06-11), Ubuntu 18.04.6, kernel `4.9.337-tegra`.
* Boot: the stock bootloader reads `/boot/extlinux/extlinux.conf` from the eMMC root (one entry `primary`: `LINUX /boot/Image`, `INITRD /boot/initrd`, `APPEND ${cbootargs} ... root=/dev/mmcblk0p1 ... console=ttyS0,115200n8 console=tty0 fbcon=map:0`, TIMEOUT 30, the file's own comment shows the `LABEL backup` pattern for a second kernel). A KV260 card in the board's SD slot was ignored (the eMMC is read first).
* Kernel config of the stock kernel: cgroups, namespaces (user, pid, net), initrd, epoll, signalfd, timerfd, eventfd, aio, fhandle, modules and seccomp are `=y`; OVERLAY_FS, SQUASHFS, DEVTMPFS, DRM and IO_URING did not show as `=y` (they may be modules or off: not checked).
* Network: eth0 on the LAN, and the USB device-mode gadget (RNDIS 192.168.55.1, ACM serial, a 16 MB `L4T-README` drive). Console serial is `ttyS0` at 115200 (the board's debug UART).
* Not checked: GPU use, the module's SPI flash version, the carrier's SD slot, Wi-Fi card.

## 9. Ways to start IYAKKI on it (plan; first boot is the owner's call)

A. Fast probe, no kernel build: add a second, NON-default entry to the eMMC `extlinux.conf` that uses the stock `Image` and DTB with our initramfs (the aarch64 base root with the new core and UI). Risk: the 4.9 kernel may lack features the core needs (see the config note). Fallback is built in: the default stays `primary`, and a power cycle returns to Ubuntu; the entry is chosen on the extlinux menu (keyboard on the screen or serial) or by a one-shot DEFAULT change that the initramfs flips back at start.
B. Proper: a mainline Linux 6.12 kernel with the Tegra210 Nano device tree (mainline has `tegra210-p3450-0000` for the SD module; the eMMC module needs its sdhci node) and our usual kernel fragment, built in the background, delivered as the same kind of extlinux entry. Hours to build; days to a sign-in screen.
C. Never: flashing the board's SPI flash or recovery mode (`flash.sh`): not needed, can brick.

## 10. PARKED 2026-12-02 evening (owner: "let us continue Jetson Nano some other day")

State left on the board (the owner's Jetson Nano Developer Kit, eMMC, Ubuntu 18.04 / L4T R32.7.5):
* `/boot/extlinux/extlinux.conf` on the eMMC now has `DEFAULT iyakki` and `TIMEOUT 150` (15 s menu) and the added entry `LABEL iyakki` (stock `/boot/Image` plus our initramfs `/boot/iyakki/rootfs.cpio.gz`, 127 MB, `iyakki.ssh=1 panic=20`). The first probe did NOT come up: no network, no USB gadget, and it restarted in a loop (the owner restarted it twice); no serial output (the adapter's wires were not on the console header), so the cause is unknown (hang, panic or no network).
* The original file is saved as `/boot/extlinux/extlinux.conf.before-iyakki` (and NVIDIA's own `extlinux.conf.nv-update-extlinux-backup`).
* Our public test key is in the user's `~/.ssh/authorized_keys` (user `akash`; the password file is in the owner's home, never in the repo).

To restore Ubuntu as the default: power-cycle, and in the 15 s boot menu choose `primary kernel` (needs a USB keyboard on the board and the screen), then in Ubuntu: `sudo sed -i 's/^DEFAULT iyakki/DEFAULT primary/' /boot/extlinux/extlinux.conf` (or `sudo cp /boot/extlinux/extlinux.conf.before-iyakki /boot/extlinux/extlinux.conf`). Remove the probe files with `sudo rm -r /boot/iyakki`.

When resumed: wire the serial adapter to the Nano's debug UART header first (console is `ttyS0` at 115200, 3.3 V, TX/RX crossed), capture the boot of the `iyakki` entry, then continue with route A (probe) or B (mainline kernel). Rows F-BOOT-49 and F-SDK-6600 stay planned (parked, not deprecated).
