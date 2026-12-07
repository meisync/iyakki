# The lean writer on Windows (`iyakki-usbwrite.exe`, row F-SDK-9982)

For team members who write the IYAKKI image to a USB stick from a Windows PC. It does what the Linux and Mac writers do: it lists only USB sticks that may be erased, refuses everything dangerous, asks you to type the disk name, writes, and reads the stick back. It never asks for a password.

**Status, plainly: written and compile-checked, never run on Windows.** The first person who tries it on a real PC is the first test. If anything looks wrong, stop and tell the team; the safe rules below are meant to make a wrong disk impossible, but they have not yet been proven on a real machine.

## Get it and check it

1. Download `iyakki-usbwrite-VERSION-windows-x86_64.exe` and `SHA256SUMS` into one folder (for example `C:\Users\you\Downloads`). (The file is not in the release staging yet; the team will say when it is.)
2. Check it. In PowerShell: `Get-FileHash .\iyakki-usbwrite-VERSION-windows-x86_64.exe -Algorithm SHA256`, or in Command Prompt: `certutil -hashfile iyakki-usbwrite-VERSION-windows-x86_64.exe SHA256`. The long number must be the same as the line for that file in `SHA256SUMS`. If it differs, delete the file and download again.

## SmartScreen warning

The program is not signed with a purchased code-signing certificate, so Windows may say "Windows protected your PC". That is expected. Click "More info", then "Run anyway" (or, in the file's Properties, tick "Unblock"). Only do this after the hash check above matched.

## Use

1. Plug in the stick.
2. Open an **Administrator Command Prompt**: press the Windows key, type `cmd`, right-click "Command Prompt", choose "Run as administrator". Writing a disk needs this; the tool says so plainly when it is missing and never asks for or stores a password.
3. Go to the folder: `cd %USERPROFILE%\Downloads`
4. `.\iyakki-usbwrite-VERSION-windows-x86_64.exe list` shows the disks that may be written, for example `\\.\PhysicalDrive1  16.0 GiB  SanDisk Cruzer Blade  (partition 1)`, then every other disk it knows with the reason it is not offered. Check the size and name against your stick. An empty answer means no stick was found.
5. `.\iyakki-usbwrite-VERSION-windows-x86_64.exe write C:\path\iyakki-VERSION-x86_64-lean.img.zst 1`

   The disk can be written `1`, `PhysicalDrive1` or `\\.\PhysicalDrive1`. The number is the one `list` shows (it is also the disk number in Disk Management). Partitions and drive letters (`E:`) are not accepted, only the whole disk. The `.img.zst` is read directly; no unpacking needed.
6. It shows the disk, the partitions and the volumes with their drive letters that will be erased, and waits for you to TYPE the disk name (`PhysicalDrive1`). There is no yes flag. Anything else writes nothing.
7. It then locks and dismounts every volume of the stick (so Windows lets go of it), writes to `\\.\PhysicalDriveN` in 4 MiB blocks with a line at every ten percent, makes the stick take the data every 32 MiB, and flushes at the end. The last flush can take minutes on a slow stick: do not unplug it.
8. It reads the stick back. The last line `verified:` means every byte read back matches the image and the SHA-256 matches. Without that line the stick is not good: write it again.
9. Afterwards Windows may say the disk needs formatting or show a drive letter. Do NOT format it. Unplug the stick (Safely Remove) and boot the other computer from it. If Windows still shows the old partitions, unplug and plug the stick in again.

## When it refuses or fails

| It says | What to do |
| --- | --- |
| `Windows is installed on it` | You named the disk Windows runs from. Never use it. Run `list` and pick the stick. |
| `holds the page file or hibernation file` | A volume of that disk holds the page file; it is in use by Windows. Use another stick. |
| `a boot partition (EFI system or active) is on this disk` | An internal disk. Not accepted. |
| `not a removable disk on the USB bus` | An internal disk, an external hard disk that reports itself as fixed, or a non-USB card slot. Use a normal USB stick. If you are certain, `--allow-non-removable N N` with the disk number typed twice lifts only this rule, never the system, page file or virtual-disk rules. |
| `never a USB stick` | A virtual disk (VHD, Storage Spaces, network disk). Not accepted. |
| `the image is N bytes but the disk holds only M bytes` | The stick is too small. |
| `no whole disk named ...` | Wrong number, or a partition or drive letter. Run `list`. |
| `Writing a disk needs administrator rights` | Open the Command Prompt with "Run as administrator" and run the same command again. |
| `cannot lock the volume` or `cannot open ... for writing` | Another program is using the stick (Explorer window, antivirus, a backup tool). Close it, or unplug and re-plug the stick, and run again. |
| `not confirmed; nothing was written` | You typed something other than the disk name. Nothing changed. |
| `FAILED:` | The stick must not be used. Write it again, or try another stick or another USB port. |

## For the maintainers

* Build (F-SDK-9952a, decision D-TRIAGE-4 (9) of 2026-12-06: cross-build on Linux, list the file in the signed manifest, no antivirus scan, the release notes say so): `sh dist/release/build-usbwrite-windows.sh --out FILE.exe` does the build below, refuses a result that has no MZ header, runs `personal-scan.sh` on it and copies it only if both pass; then `stage-release.sh --usbwrite-windows FILE.exe --install-ps1 dist/release/install.ps1` stages it as `iyakki-usbwrite-VERSION-windows-x86_64.exe` in `SHA256SUMS` (signed with the existing downloads-manifest key, never a new one). The script was tested with a fake linker and a fake cargo only: on 2026-12-06 the AMD build host had the Rust target but no mingw-w64 linker, so no real `.exe` was made and `cargo check --target x86_64-pc-windows-gnu -p iyakki-usbwrite --all-targets` is the only real compile (clean). Manual: run it on a host with mingw-w64 and look at the `.exe`. The hand steps: `cargo build --release --target x86_64-pc-windows-gnu -p iyakki-usbwrite` needs mingw-w64 (`x86_64-w64-mingw32-gcc`) on the build host; add `--remap-path-prefix` flags for the source, cargo and rustup folders as for the Linux and macOS builds, then run `dist/release/personal-scan.sh` on the `.exe`. On 2026-12-04 the Rust target was installed on the AMD build host but mingw-w64 was missing there (no sudo install allowed to the lane), so only `cargo check --target x86_64-pc-windows-gnu --all-targets` ran (clean). aarch64 Windows is later.
* Design: `win.rs` is portable (bus type, judging of a `DiskFacts`, name handling, the parsers of the byte blocks Windows returns, the `Windows<Source>` platform), tested on Linux with fixture structs in `tests_win.rs` (`cargo test -p iyakki-usbwrite`, 68 tests). `winsys.rs` is the only part that calls Windows (hand-declared kernel32 and advapi32 functions, no crate); the shared code (refusals, typed confirmation, write loop, read-back) is the same as on Linux and macOS.
* Facts come from IOCTL_STORAGE_QUERY_PROPERTY (bus, removable flag), IOCTL_DISK_GET_DRIVE_GEOMETRY_EX (size), IOCTL_DISK_GET_DRIVE_LAYOUT_EX (partitions, boot partition), IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS (which volume sits on which disk), GetWindowsDirectoryW (the Windows volume) and the existence of pagefile.sys, swapfile.sys and hiberfil.sys on each volume. Missing facts mean refused. `list` queries with access 0 and so also works without elevation.
* Not proven: every struct offset against a real Windows machine; a write; the read-back (it may come from the system cache, the write handle is flushed and closed before); sticks that report as fixed disks (refused, override exists); an image whose size is not a multiple of 512 bytes (raw disk handles need whole sectors; the lean images are).
* Not done: a PowerShell installer (`install.ps1`, a separate row; `install.sh` stays POSIX), publishing in the release staging, signing.
