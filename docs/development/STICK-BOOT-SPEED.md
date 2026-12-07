# Stick boot speed (KI-3977, lane boot-slow, 2026-12-04)

Question: why is a start from the RC3 stick very slow on the Lenovo Legion Pro 5, and what can be cut cheaply and safely?

## Answer in one paragraph

On the owner's real stick the SECOND and later starts spent about 37.6 s inside the mount of the data volume: the ext4 journal was replayed
(`EXT4-fs (sda2): recovery complete`), because restart and power-off only ran `sync` and never emptied the journal, and the replay is slow on a
stick with its write cache off and a 128 MiB journal (mke2fs's default for a 29 GB volume). The first start was fast (root in 4 s). Everything
else I measured in QEMU with a throttled stick (reading the programs cold, modules, zram, mke2fs) is small next to it. Fixes made: a 32 MiB
journal, an emptied journal at restart and power-off, a visible line while the replay runs, no 3 s wait on the first start. They need the
RC4 image (core, stage1 and the data-volume format are in it); a stick that already has a 128 MiB journal keeps it.

## How it was measured

Harness (outside the repository, `~/iyakki-work/bootslow-1204/`): `bench.py` boots a PRIVATE copy of the RC3 image (`truncate -s 8G`) through
OVMF and the real loader from a virtual USB disk with QEMU throttling (`throttling.bps-read`, `bps-write` = half, `iops-read`, `iops-write`),
polls the screen (screendump every 1.5 s; the sign-in screen is the first frame with a lit UI) and `info blockstats`, and the serial log.
`run3.sh` does first start then second start on the same copy. `mkjr.sh` builds a 29 GB data volume with a chosen journal size and a
deliberately full journal (`debugfs jo/jw/jc`) for the replay tests; `WCOFF=1` makes the disk report `Write cache: disabled` (`usb-bot` +
`scsi-hd,write-cache=off`), like the Lexar. Times are host seconds from QEMU start (the firmware takes about 2.3 s of it), 1 VM at a time, 3 GB, 2 CPUs.

Profiles: fast (no throttle), typical (30 MB/s read, 1500 IOPS), slow (15 MB/s, 400 IOPS), bad (5 MB/s, 100 IOPS).

## Milestones before the changes (RC3 image as built)

| profile | start | kernel starts | stage1 root mounted (stage1 ms) | supervisor up | sign-in screen | read from the stick until sign-in |
|---|---|---|---|---|---|---|
| fast | first | 4.3 s | 4.4 s (4434) | 10.3 s | 10.6 s | - |
| fast | second | 4.3 s | 1.4 s (1449) | 8.3 s | 8.6 s | - |
| typical | first | 4.3 s | 4.5 s | 10.3 s | 12.7 s | - |
| typical | second | 4.3 s | 1.6 s | 8.3 s | 8.6 s | - |
| slow | first | 6.3 s | 4.4 s | 14.4 s | 16.7 s | - |
| slow | second | 6.3 s | 2.6 s | 12.3 s | 12.7 s | - |
| bad | first | 7.5 s | 4.5 s | 32.3 s | 32.9 s | 78 MB in 1583 reads (28 MB before the root) |
| bad | second | 7.5 s | 6.6 s (journal replay after the harness killed the guest) | 26.0 s | 28.6 s | 74 MB in 1393 reads |

(Serial lines reach the host in bursts, so "supervisor up" is exact only to about 2 s; the sign-in screen column is exact.)

Reading the table: a clean stick even at 5 MB/s reaches the sign-in screen in about 30 s, at 15 MB/s in 13-17 s. The costs, biggest first:

1. **ext4 journal replay at the mount of the data volume.** 37.6 s on the real stick. Reproduced: 29 GB volume, full 128 MiB journal, write cache off,
   15 MB/s and 400 IOPS: 27 s inside the mount (the stage1 log between `volumes found` and `data volume mounted`), the sign-in at 38.9 s instead of 12 s.
   Replay time is linear in the journal size (table below). Why the journal is full: `sync` writes the data out but the journal is only
   emptied at an unmount, a remount read-only or a freeze, so every restart left needs_recovery set and everything since the last checkpoint to replay.
2. **Bytes read from the stick after the root is mounted:** about 45-50 MB between `switching root` and the sign-in (the touched pages of the
   120 MB core and the 96 MB UI program, libraries, modules). At 5 MB/s that is 10 s; with real sticks it is bandwidth first, IOPS second.
3. **The loader reading the 14 MB kernel and the 1 MB splash** (18 MB read before the kernel starts; 7 s at 5 MB/s). Not changed (the loader is another lane's).
4. **First start only: 3 s wait for a data label** that cannot appear (fixed), then format 0.3-0.8 s and mount 0.2-1.1 s (mke2fs already uses
   `nodiscard`, `lazy_itable_init=1`, `lazy_journal_init=1`, `-i 65536` from 256 GB; the format is not a problem).
5. Small: core modules 155 ms, drivers 116 ms, zram a few ms, the rest of "iyakki took" 0.6 s on a fast stick (1-2.5 s on a slow one). Network
   (DHCP), Bluetooth, sound start after the sign-in screen already (`late_boot`), and do not delay it.

### Journal size and the replay (29 GB volume, full journal, write cache off, 15 MB/s and 400 IOPS)

| journal | blocks to replay | time in the data mount | sign-in screen |
|---|---|---|---|
| 128 MiB (mke2fs default) | 32000 | 26.6 s | 38.9 s |
| 64 MiB | 15000 | 13.5 s | 24.9 s |
| 32 MiB | 7500 | 7.4 s | 18.9 s |
| 16 MiB | 3700 | 4.3 s | 14.8 s |

## What changed (all test first, committed on branch `alpha.14/lane-boot-slow`)

1. **Journal 32 MiB** on every data volume of 512 MiB or more (`crates/iyakki-storage/src/lib.rs`, `JOURNAL_MIB`, `mke2fs_args`). A volume under 512 MiB keeps
   mke2fs's default (a 32 MiB journal does not fit a 16 MiB test disk: the existing persist test failed red for that reason, so the rule has a lower bound).
   Test: `the_journal_is_small_so_a_replay_after_an_unclean_stop_is_short` (red: no `-J`; green). Worst case after power loss is now about 7 s on the QEMU stick instead of 27.
   Trade-off: a 32 MiB journal gives jbd2 transactions of at most 8 MiB; heavy metadata bursts (unpacking a big image) commit a little more often.
2. **Clean stop.** `reboot()` and `power_off()` now go through `halt_with` (`crates/iyakki-core/src/boot.rs`): sounds off, clock saved, crash log
   closed, `sync`, then `FIFREEZE` on every writable ext4 mount (each device once, never `/`, 10 s limit, a failure is logged and the stop goes on), then
   the reboot call. FIFREEZE empties the journal and clears `needs_recovery` and works with files still open for writing (a read-only remount
   would fail with EBUSY). Test: `a_restart_and_a_power_off_empty_the_journals_after_the_last_write_and_before_the_machine_stops` (red with the step removed, green) and
   `only_writable_ext4_volumes_on_real_devices_are_flushed_each_device_once_and_never_the_root`. Mechanism proved in QEMU with the image's own kernel and BusyBox (`fsfreeze --freeze`):
   after `sync` alone the killed guest's superblock still had `needs_recovery` and a journal that starts at block 1; after `sync` + freeze the journal was empty and the flag clear.
   The real core was NOT run with this change (needs the RC4 image). A hard power-off or a pulled stick still leaves a journal to replay; item 1 bounds that.
3. **Stage1 talks while it mounts the data volume** (`crates/iyakki-stage1`): it reads the superblock first (`ext4_needs_recovery`), writes `mounting the data volume ...
   (its journal needs to be replayed: the last shutdown was not clean)` to the log (flushed to the stick before the mount), puts `checking the data volume after an unclean
   shutdown; this can take up to a minute` on the screen, repeats `still checking the data volume (N s); please do not unplug the drive` every 5 s, and logs `data volume
   mounted in N ms (journal replayed)`. Seen in QEMU on the screen (text at the top left over the gradient). The same line is there on a clean mount without the replay words.
4. **No 3 s wait on the first start** (`blank_data_partition_follows`): when the partition after the boot volume is the image's blank one (4 MB or less, no file system), no data label will
   appear, so stage1 goes on at once. 4.4 s became 1.4 s to the root (QEMU); the real stick showed 4.0 s (`volumes found at 3997 ms`).
   Test `the_blank_second_partition_of_a_first_start_is_not_waited_for`. The wait for an unreadable or big sibling is unchanged.

## Tried and not adopted (numbers, bad profile, first start, sign-in screen)

| change | sign-in | read | verdict |
|---|---|---|---|
| root.sfs block 256K (current), zstd 19, 319 MB | 32.3-34.9 s | 78 MB, 1584 reads | keep |
| block 128K, 329 MB | 34.9 s | 77 MB, 1926 reads | worse: more reads, bigger image |
| block 64K, 341 MB | 36.9 s | 80 MB, 2167 reads | worse |
| read-ahead 1024 KiB on the stick and loop device | 34.9 s | 92 MB | worse (reads what is not used) |
| read-ahead 4096 KiB | 38.9 s | 108 MB | worse |

Boot is bandwidth-bound on a slow stick, not IOPS-bound: bigger reads cost more than they save; smaller squashfs blocks make more reads. The page-cache prefetch
(`iyakki.prefetch=on`, F-BOOT-30) is unchanged: it skips files over 128 MiB, and it needs a recorded list; with a bandwidth-bound stick it would read the 120 MB core
and 96 MB UI programs in full, more than the 45 MB they touch. No readahead of whole programs was added.

## What remains

* The journal of volumes formatted before RC4 stays 128 MiB (the owner's stick). Their second start still replays after a hard power-off; after the first CLEAN
  restart with RC4 (or `fsfreeze`/unmount from anywhere) the journal is empty. No in-place shrink was written.
* A background recovery (root mounted first, the data volume recovered later) is a bigger change in stage1 and the core and was not done: items 1-3 bring the worst case to seconds with a visible line.
* The sign-in on real hardware also loads graphics libraries QEMU never loads (libgallium 35 MB, libLLVM 100 MB are in the root): suspect for the 45 MB after the root on the Lenovo; send back the logs below to see it.
* The loader reading kernel and splash (18 MB) is first in line when a stick is slow; a smaller splash or a compressed kernel would help; not touched.
* The unclean-kill replay in my "second start" rows is partly the harness's own kill; real restarts will be clean from RC4.

## What the owner should measure on the real stick (RC4)

Stopwatch recipe (phone timer, start when you press the firmware boot-menu choice for the stick):

1. First start (stick never started before): seconds until the sign-in / account-creation screen appears.
2. Restart from the Power menu (clean), then seconds from the boot-menu choice to the sign-in screen: this is the second start.
3. Pull the power cord (or hold the power button) while the system runs, then start again: the replay case; the screen should say `checking the data volume` and repeat every 5 s.

Send back from the stick (readable on a Mac or Linux PC): `boot/stage1.log` (look at `volumes found`, `mounting the data volume`, `data volume mounted in N ms`, `root ... mounted at N ms`),
`EFI/iyakki-boot/last-boot.log`, and from the data volume `log/kmsg-*.log` (the newest two: the line `shutdown: journal of /var/lib/iyakki emptied in N ms` proves the clean stop,
and `boot (to login): kernel X s, then iyakki took N ms` gives the core's part).

## Target and status of KI-3977

Target: on a 15 MB/s, 400 IOPS, write-cache-off stick: sign-in within 20 s of power-on for first and second starts (clean), and within 25 s after a hard power loss; in QEMU with the
changes (journal 16-32 MiB, FIFREEZE) the replay case is 7 s of mount (sign-in 18.9 s) and the clean case has none. This is measured in QEMU with a patched stage1 and a pre-made volume, not
with the RC4 core, and not on the real stick, so KI-3977 stays OPEN until the owner's RC4 numbers.
