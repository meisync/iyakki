# Board images recipe (Raspberry Pi 5, KV260, Jetson Nano)

Written 2026-12-02 (lane I), from the real run. Placeholders: `WT` = a worktree at the commit to build, `WORK` = a scratch/output folder outside the repo, `TC` = the Buildroot aarch64 musl toolchain folder (`target/buildroot-libre-aarch64/host/bin` of the main checkout), `TESTKEY_PUB` = the public half of the test-machine key, `PREV_CORE` and `PREV_UI` = the programs the board runs now.
One build at a time, low priority (`nice -n 19`), `TMPDIR` on the data disk. ARM boards are unsigned (IYAKKI_SB_KEY is for x86 PC images only). No vendor firmware or third-party binary is in any output.

## 1. Raspberry Pi 5

Inputs: the commit (alpha.13 tip b266d9845); the 1129 kernel pieces (`kernel-out`: kernel 6.12.115-iyakki-rpi5 from the pinned Raspberry Pi tree, D0 and C0 device trees, modules); the 1129 userland (`userland-in/rootfs.cpio.gz`, the alpha.10 Buildroot aarch64 root); the test public key.

Commands (core about 3 min, UI about 3 min, stage 1 and the host writer under 1 min, on a warm target folder):
```
export TMPDIR=WORK/tmp CARGO_TARGET_DIR=WORK/target-aarch64
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=TC/aarch64-buildroot-linux-musl-gcc
export CC_aarch64_unknown_linux_musl=TC/aarch64-buildroot-linux-musl-gcc AR_aarch64_unknown_linux_musl=TC/aarch64-buildroot-linux-musl-ar
cd WT
nice -n 19 cargo build --locked --profile device --target aarch64-unknown-linux-musl -p iyakki-core --no-default-features --features iyakki-core/device -j8
nice -n 19 cargo build --locked --profile device --target aarch64-unknown-linux-musl -p iyakki-ui-bin --features socket-shell -j8
nice -n 19 cargo build --locked --profile device --target aarch64-unknown-linux-musl -p iyakki-stage1 -j8
nice -n 19 cargo build --locked --profile device -p iyakki-usb -j8          # host tool (x86_64)
dist/rpi/make-pi-image.sh --kernel KERNEL_OUT --userland USERLAND_IN --stage1 PROGRAMS/iyakki-stage1 --usb PROGRAMS/iyakki-usb \
   --iyakki PROGRAMS/iyakki --ui PROGRAMS/iyakki-ui --stamp-release --stepping d0 --mode ssh --ssh-keys TESTKEY_PUB --out WORK/board-images/pi5/image   # 24 s
dist/rpi/qemu-pi-boot-test.sh WORK/board-images/pi5/image      # about 1 min, must end with PASS
```

Outputs (2026-12-02): card image 390,070,272 bytes, sha256 c511b047...0a82; core 112,601,248 bytes, 084a6d1b...91e5; UI 97,256,368 bytes, bdd7c920...f04; stage 1 741,768 bytes, cc1ffae1...d197. Full values: `WORK/board-images/pi5/README.md` and `programs/SHA256`.

Deliver: route A (delta of the two programs: `dev push-apps --bin NEW --against PREV --shell --next-boot`, then a restart the owner agrees to) or route B (`iyakki-usb --install --table mbr --erase sdX iyakki-rpi5.img`). Exact commands are in the staged README. Roll back: push the previous program (A) or write the old card image (B).

Risks:
1. The root is the alpha.10 base (October 2026) under an alpha.12/13 core. The 1129 card ran an alpha.11-dev core on it; QEMU passes with the new one, but a helper the newer core expects may be missing. The base was NOT rebuilt (a fresh aarch64 Buildroot root takes hours; KI-2261). The delta route has the same risk with less to undo.
2. Unsigned, and the Pi has no "previous version" boot menu.
3. QEMU does not prove EEPROM, D0 tree, RP1, vc4, SD, UART.
4. Wi-Fi and Bluetooth firmware are not in the image; on a card rewrite fetch them again (`iyakki-usb rpi firmware fetch`, licence by click). A delta keeps the files already patched in.

Delivery checklist: `dev ps` shows the expected core sha; file shas match the README; `dev info` says Pi 5; after the restart `dev ps` shows the new core and UI; hwreport lists Ethernet and Bluetooth hci0; a Bluetooth speaker plays through the core; no missing-helper lines in the log; keep the UART log.

## 2. KV260

Inputs: the 2026-11-25 KV260 build (`ARCH=aarch64 dist/buildroot/build.sh kv260`: linux-xlnx tag in `dist/kv260/PINS`, Image, rev A/B trees, extlinux, `rootfs.cpio.gz` of alpha.11-dev); the same core and UI programs as the Pi 5.
```
dist/kv260/repack-kv260-image.sh --base KV260_BUILD_IMAGES --iyakki PROGRAMS/iyakki --ui PROGRAMS/iyakki-ui \
   --ssh-keys TESTKEY_PUB --default iyakki-ssh --out WORK/board-images/kv260        # 11 s
KV260_QEMU_MACHINE=virt dist/buildroot/qemu-test-kv260.sh DIR    # DIR/images/{Image,rootfs.cpio.gz}; must say PASS
```
The script unpacks the root with fakeroot, swaps the programs, stamps `etc/iyakki-release`, bakes the key, repacks it, and writes it into the FAT partition of a copy of the base image with mtools (no loop mount, no root).

Output: `iyakki-kv260.img` 270,532,608 bytes, sha256 9a7cae00...183a. Write: `sudo dist/buildroot/kv260-write-sd.sh iyakki-kv260.img /dev/sdX`. Roll back: remove the card (the board's own firmware boots).

No kernel or firmware build was needed or run: kernel, trees and extlinux are the ones that booted on the real board on 2026-11-25.
Risks: old root base (as above); the UI program was not on this root before; U-Boot is the board's own (firmware age unknown); unsigned.
Checklist: serial menu `IYAKKI (AMD Kria KV260)`, ssh entry default, `Starting kernel`, text on ttyPS1, IYAKKI start, Ethernet address, `ssh root@ADDRESS`, `dev ps`; DisplayPort tree choice as in docs/BOARD-KV260-FIRST-BOOT.md.

## 3. Jetson Nano

Nothing was built and no boot path was invented. Plan, needs and UNVERIFIED claims: `JETSON-NANO-PLAN.md`. Rows F-BOOT-49 and F-SDK-6600 already exist (planned 0/0), so no row was added. First step once the board is connected: read the label (A02 or B01) and capture the stock serial log, with no writes.
