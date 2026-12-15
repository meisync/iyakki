# Compressed build volume on IYAKKI OS (plan, 2026-11-30)

Owner ask 2026-11-30: enable a compressed disk on IYAKKI OS and build there ("without compression we easily run out of space"). Row F-SDK-7413.

## What the image has today (checked on the Mac mini 2018)

* Kernel: zram and zswap with zstd (compression of memory), `CONFIG_CRYPTO_ZSTD`. No BTRFS, no F2FS (`/proc/filesystems` lists neither).
* Tools: `e2fsprogs` only (ext4). No `mkfs.btrfs`, no `mkfs.f2fs`.
* Storage of the dev cluster: `local-path` provisioner on the ext4 data volume; it does not enforce the claim size, so a build can fill the disk that holds the person's data (guarded in `dist/buildhost/devbuild.py` for now).

## Options

| Option | Compresses | Needs | Licence and size | Verdict |
| --- | --- | --- | --- | --- |
| BTRFS with `compress=zstd` on a loop image | files, as they are written (3 to 5 times on build output; what the AMD host does) | `btrfs.ko` as a loadable module (not in the kernel image) and zstd, a way to make and grow the file system | kernel is GPL like the rest of it; `btrfs-progs` is GPL-2.0 and is NOT put in the image | chosen |
| F2FS with `compress_extension` | files | kernel F2FS, `f2fs-tools` (GPL-2.0) | same objection, less proven for build trees | no |
| EROFS | read only | `erofs-utils` (Apache-2.0 or GPL) | good for the toolchain, cannot hold `target` | maybe later, for the toolchain layer |
| zram block device with ext4 | memory, not disk | nothing new | a 100 GB target would need about 30 GB of RAM | no |
| A compressing FUSE file system of our own | files | a Rust FUSE server and the FUSE kernel option | most work, slowest | no |

## The route (BTRFS without shipping btrfs-progs)

1. Kernel fragment, as a MODULE (owner 2026-11-30: keep it out of the kernel): `CONFIG_BTRFS_FS=m` with its helpers as modules (`xor`, `raid6_pq`, the checksum crypto), `CONFIG_BTRFS_FS_POSIX_ACL=y`; the loop driver is already built in. The kernel image does not carry the file system; `btrfs.ko` and its helpers ship as files of the kernel layer (modules are on, `CONFIG_MODULES=y`, unsigned ones load) and the core loads them only when the build volume is made. Targeted module build, about the time of a kernel rebuild (the recipe), delivered as a component update. A pure user-space file system (FUSE) is not an alternative that avoids the kernel: `CONFIG_FUSE_FS` is off too.
2. An empty BTRFS image is made on the build computer at image-build time with the build computer's own `mkfs.btrfs` (the tool stays on the build computer; only a small sparse template, a few hundred MB at most, goes into the image as a data file). No GPL user-space tool is shipped.
3. A core action `build_volume` (administrator only, audited by names, root because the core is process 1): copy the template to `/var/lib/iyakki/buildvol.img` (sparse, size chosen by the person within a cap of the free space), attach it with the loop device ioctls, mount it with `compress=zstd:3,noatime`, make `storage/` inside, and grow it later with the BTRFS resize ioctl (in Rust, no tool). Refuses when the data volume has less than a set amount free; never touches the person's data volume contents.
4. The dev cluster's local-path provisioner points at `/var/lib/iyakki/buildvol/storage` for the developer namespaces (ConfigMap `local-path-config`, `nodePathMap`); existing claims do not move. `devbuild.py` then needs no other change.
5. A chat tool `build_volume_status` (free) and `build_volume_set` (asks): size, used, compression ratio.
6. Tests: unit tests of the checks; a QEMU boot test that makes the volume, writes a compressible file and reads the ratio; the Mac mini and the Lenovo as device proof.

## Rules

* Administrator only; the volume is the machine's, not an account's.
* Nothing from outside is fetched at run time; the template is built with the image.
* The core refuses to make the volume when the free space is below the floor, and a full volume is never an excuse to delete the person's data.
* The mount is a `nofail` kind of mount: a missing image must never stop the machine from booting.

## Order

After the alpha.11 cut: (1) kernel fragment and image template, (2) the core action and its tests, (3) the provisioner setting and `devbuild.py` on the Mac mini, (4) the same on the Lenovo.

## File-system policy of the kernel (owner 2026-11-30: "all fs modules")

Rule: a file system is a loadable module unless the machine needs it to reach the core's first process or to read the stick it booted from.

* Stay built in (checked in `target/buildroot-mac/build/linux-6.12.112/.config`, 2026-11-30): `tmpfs`, `devtmpfs`, `proc`, `sysfs`, `ext4` (the data volume), `squashfs` with zstd and `overlayfs` (the layered root), `vfat` (the boot partition and sticks).
* Become modules (today built in): `iso9660`, `nfs` (client), `9p`, `autofs`.
* Added as modules (not in the kernel at all today): `btrfs` (the build volume above), `xfs`, `f2fs`, `exfat`, `ntfs3`, `udf`, `hfsplus` (Apple disks), `cifs`, `erofs`, `fuse`. Each only where the Disks page or a device needs it; nothing mounts them by default.
* The core loads the module of a file system before it mounts one (`fs-<type>`), so a stick with exfat or ntfs works without a user-space `modprobe`; the module files ship in the kernel layer and load unsigned (signing is not enforced). A mount of a type whose module is missing says so in words.
* Not done before the alpha.11 cut: the gate tests the current image; the fragment changes after the cut, with the kernel layer.

## Correction 2026-11-30 (found while building the module for the Mac mini 2018)

`btrfs.ko` cannot be built for the kernel that is running today. Enabling `CONFIG_BTRFS_FS` selects `CONFIG_BLK_CGROUP_PUNT_BIO`, a bool that adds `blkcg_punt_bio_submit` to the KERNEL IMAGE; the running kernels have it off, so `modpost` reports `"blkcg_punt_bio_submit" [fs/btrfs/btrfs.ko] undefined!` and an insmod would fail the same way. So the first step is one small kernel rebuild with `CONFIG_BLK_CGROUP_PUNT_BIO=y` built in (a few KB; everything else stays a module), then the btrfs modules built against THAT kernel, delivered together as the kernel layer (an update pack, `iyakki dev update`): a hot patch of the module files alone cannot work. Order: kernel fragment (already on `alpha.12/compressed-build-volume`) plus the one bool, targeted kernel build, repack, QEMU boot test, then the Mac mini. The "kernel image unchanged" statement above is withdrawn.

## Done 2026-12-01 (branch alpha.12/compressed-pvc): the trigger, the cluster setting, the build claim

* Where the code is: the Host trait, the checks, `make`, `status` and the cluster step are in the crate `iyakki-buildvol` (no system call, so the agent and the UI socket may use it); `iyakki-core/src/buildvol.rs` keeps only `Real` (loop device, mount through `boot::mount_raw`, the BTRFS resize ioctl, `modprobe -b btrfs`, `k3s kubectl` with the dev cluster's own kubeconfig) and `install()`, which the core calls at the start of `real_main`. BOUNDARY.md still lists `buildvol.rs`.
* Core actions: `build_volume_status` (any signed-in person) and `build_volume_make` (administrators only, checked from the core's accounts), served as `CoreBuildVolume` by `crates/iyakki-ui-rpc/src/served_buildvol.rs`, wired through `ServedParts.build_volume` and the root `core_build_volume`. The only argument is the size in GiB (4 to 1024, or none for a third of the free room above the 20 GB floor); the core checks it again. Audit `buildvol.make`: the account, the size and done or refused, never a path.
* Chat tools, the owner rule that everything is reachable by chat: `build_volume_status` (free) and `build_volume_make` (always asks, administrators only, never on a grant), in `crates/iyakki-agent/src/settingstools_buildvol.rs`, with the prompt rule, the `toolpolicy.rs` reason, the `toolblock.rs` group and a row of `CHAT-REACHABILITY.md`.
* The dev cluster: after a make, the ConfigMap `local-path-config` of `kube-system` gets every `nodePathMap` entry pointed at `<mount>/storage` (a merge patch of `config.json`; other keys kept), then `deployment/local-path-provisioner` is restarted. Already pointed: nothing is touched. Only new claims land on the volume; claims that exist stay where they are. A volume that is mounted already is not made again: the call only repeats the cluster step. If the cluster step fails, the volume stays and the answer says "NOT done: ..." in words.
* The build claim: `dist/buildhost/devbuild.py` builds in the claim `build-z` when `iyakki dev info` lists `/var/lib/iyakki/buildvol`, and in the old `build` (plain storage) when it does not. `DEVBUILD_CLAIM` names a claim and wins; `DEVBUILD_COMPRESSED=1` or `0` says what the machine has without asking. Because the first run after the setting makes a fresh claim, the first build there is a full build.
* Proven: unit tests with a fake host (all steps, every undo, the cluster step and its failures), the agent tool tests, a real-socket test with real accounts and audit (`crates/iyakki-compose/tests/remote_buildvol_real.rs`; the volume is a recorder), the claim choice in Python.
* NOT proven: `Real` has been compiled but never run (the loop device, the mount, the resize ioctl, `modprobe`, `k3s kubectl`); the real shape of `local-path-config` on the device; a QEMU boot test that makes the volume; the Mac mini and the Lenovo (owner step: after the kernel layer with the btrfs modules is on the device, run `build_volume_make` from chat, then `devbuild.py`); whether `dev info` lists the volume.
* Still to do: the status of the compression ratio from the BTRFS own counters instead of the image's blocks.

## Done 2026-12-01 (branch alpha.12/buildvol-boot-grow): mount again at start, and grow

* Mount again at start (the `nofail` rule): `remount` in the crate (the image exists, the data volume is mounted from a disk, the volume is not mounted: load `btrfs`, attach, mount with `compress=zstd:3,noatime`, make sure `<mount>/storage` exists). `remount_in_background` in `iyakki-core/src/buildvol.rs` runs it from `late_boot` (after the data volume is up, after the sign-in screen is possible, never on the critical path): a thread of its own, and a watcher that waits at most 90 seconds, then logs and lets go. Every failure is one line in words in the log (`build volume: NOT mounted again, boot goes on: ...`); a loop device attached for a failed mount is detached; the image is never removed. The dev cluster's setting is not touched (it points there already).
* Grow: `grow(host, new_size)` (administrator only). Refused in words, nothing changed: no image, not mounted, a size under 4 GB or over 1024 GB, no room (the 20 GB floor, counting what the image takes on the disk already), not larger than the image now. Then: extend the sparse image file, `LOOP_SET_CAPACITY` on the loop device found from the mount table, `BTRFS_IOC_RESIZE max`. If the loop step fails the file is put back to its old size. If the resize fails the device stays larger and the file system is grown to it at the next mount (the remount does the resize first). The person's data is never touched and the dev cluster's setting is not changed.
* Reach: core action `build_volume_grow` (`CoreBuildVolume.grow`, one required whole number of GiB, audit `buildvol.grow` by names), chat tool `build_volume_grow` (always asks, administrators only), in the prompt rule, `toolpolicy.rs`, the `CHAT-REACHABILITY.md` row and the BOUNDARY.md row (new: `LOOP_SET_CAPACITY`, `set_len`, the start-up thread).
* Proven: unit tests with the fake host (every remount case and every grow case above), the core's mount-table parse and the call-site tests, the agent tool tests, a real-socket test for grow. NOT proven: `Real` on a machine (the loop ioctl, the mount at start, the time limit), a boot of an image that holds a volume, the recovery of a stopped grow.
