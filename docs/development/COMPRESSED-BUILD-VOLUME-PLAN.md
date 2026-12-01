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
