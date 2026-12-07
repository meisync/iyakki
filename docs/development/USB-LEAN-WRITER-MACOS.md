# The lean writer on a Mac (`iyakki-usbwrite`, row F-SDK-9981)

For team members who write the IYAKKI image to a USB stick from a Mac. It does the same as the Linux writer: it lists only external USB disks that may be erased, refuses everything dangerous, asks you to type the disk name, writes, and reads the stick back. It never asks for a password.

## Which Macs

One file runs on every Mac: Apple Silicon (M1 up to M6; the file has a native arm64 part, no Rosetta needed) and Intel. You do not need to know which Mac you have.

* Apple Silicon part: macOS 11 (Big Sur) or newer.
* Intel part: macOS 10.13 (High Sierra) or newer.

## Get it and check it

1. Download `iyakki-usbwrite-macos-universal` (or the `-VERSION-macos-universal` name on the release page) and `SHA256SUMS` into one folder.
2. Check it: `shasum -a 256 -c SHA256SUMS --ignore-missing` must say `OK` for the file.
3. Make it runnable: `chmod +x iyakki-usbwrite-macos-universal`

## Gatekeeper message

The program is signed only with an ad-hoc signature: we have no Apple developer account, so it is not notarised. The first start may say it "cannot be opened because the developer cannot be verified". Allow it once, either way:

* in Finder: right-click the file, choose Open, then Open again; or
* in Terminal: `xattr -d com.apple.quarantine iyakki-usbwrite-macos-universal`

## Use

```
./iyakki-usbwrite-macos-universal list
sudo ./iyakki-usbwrite-macos-universal write iyakki-VERSION-x86_64-lean.img.zst disk4
```

* `list` needs no sudo. It shows the external USB disks that may be written (for example `/dev/rdisk4  16.0 GiB  Cruzer Blade`), then every other disk it knows with the reason it is not offered. An empty answer means no stick was found: plug it in and run it again.
* `write IMAGE DISKN` takes the `.img.zst` directly (it writes it decompressed). Use the disk number from `list` (`disk4`); `/dev/disk4` and `/dev/rdisk4` also work. Partitions (`disk4s1`) are refused.
* Writing needs administrator rights. Start the command with `sudo` yourself. The tool says so plainly when you forget, and it never asks for, types or stores a password.
* It shows what will be erased (model, size, every partition, and the volumes it will unmount first) and waits for you to TYPE the disk name. There is no yes flag. Anything else writes nothing.
* It unmounts the stick's volumes with `diskutil unmountDisk`, then writes to the raw device `/dev/rdiskN` in 4 MiB blocks, prints a line at every ten percent, and makes the stick take the data every 32 MiB.
* Before the last flush it says that this can take minutes. Do not unplug the stick until it is done.
* It then reads the stick back. `verified:` on the last line means every byte read back matches the image and the SHA-256 matches. Without that line, the stick is not good: write it again.

## When it refuses

| It says | What to do |
| --- | --- |
| `the disk macOS is running from` | You named the disk your Mac runs from. Never use it. Run `list` and pick the stick. |
| `not a removable disk on the USB bus` | An internal disk, a card slot or a non-USB disk. Use a USB stick or a USB card reader. |
| `loop, device-mapper ... never a USB stick` | A disk image or virtual disk. Not accepted. |
| `the image is N bytes but the disk holds only M bytes` | The stick is too small. Use a bigger one. |
| `no whole disk named ...` | Wrong name or a partition. Run `list`. |
| `Writing a disk needs administrator rights` | Put `sudo` in front of the same command. |
| `could not unmount` or `Resource busy` | Close the programs using the stick, eject it in Finder, plug it in again. |
| `not confirmed; nothing was written` | You typed something other than the disk name. Nothing changed. |

## For the maintainers

* Tests: `cargo test -p iyakki-usbwrite` (48 tests, Linux or Mac; no real disk is touched). The macOS side is tested with scrubbed real `diskutil` output (`crates/iyakki-usbwrite/src/fixtures/`) and hand-written plists for a stick, an SD card in a reader and a disk image.
* The hidden test door `--test-only-allow-disk-image` lets the tool treat a disk image (made with `hdiutil`) as a stick. It never opens a real disk or the boot disk. Do not use it by hand.
* Build: build both targets with `MACOSX_DEPLOYMENT_TARGET=11.0` (aarch64-apple-darwin) and `10.13` (x86_64-apple-darwin), with `--remap-path-prefix` for the source, cargo and rustup folders, join with `lipo -create`, then `codesign -s -`.
* Not done: a real write to a real stick on a Mac is still to be run by a person; publishing in the release staging is open. `install.sh` runs on a Mac (menu, confirmation, bar; the 77 pty checks of `dist/release/test-install-tui.py` passed on an Apple M6 with `/bin/sh` = bash 3.2, BSD `stty`/`dd`/`awk`, and `list` of the real writer showed the real stick in the menu; see USB-LEAN-WRITER.md).
