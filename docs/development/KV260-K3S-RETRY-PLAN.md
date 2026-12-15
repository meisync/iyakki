# KV260: k3s retry and the SD card disconnect

**For:** whoever runs the next KV260 test. **You will get:** what is already known, what is rebuilt, the order of the retry, and what each outcome means.

## Known (2026-11-26)

* k3s did not start (KI-1048): the kernel had no CPU control group (`CGROUP_SCHED` off, so `FAIR_GROUP_SCHED` and `CFS_BANDWIDTH` were dropped; `CPUSETS`, `CGROUP_PIDS`, `CGROUP_DEVICE`, `CGROUP_CPUACCT` off). The fragment `board/iyakki-aarch64/linux.fragment` now sets all five. The Pi 5 and the Apple Silicon VM kernels use the same fragment.
* The first Quick install was followed by a restart, and the owner saw "card or disk disconnected" while the card sat in the board (KI-1049). The audit log has `storage: drive errors ... the drive does not answer` at uptime 602 s. No panic text exists: the serial was not recording.

## Before the retry (this PC, done in the evening)

1. Targeted kernel rebuild (`~/.cache/kernel-kv260-1126.sh`, under a memory cap) and a new `iyakki-kv260.img`.
2. Check the built kernel: `grep -E 'CGROUP_SCHED|CPUSETS|CGROUP_PIDS|CGROUP_DEVICE|CGROUP_CPUACCT|CFS_BANDWIDTH' .config` must show `=y` for all.
3. `dist/buildroot/verify-kernel-config.sh` with `VARIANT=kv260` over the kernel tree (it would have caught this; add it to the build's end if it is not already).
4. Loader card from the new image (`board-cfg` rebuilt, `fdt` lines present), written whole and compared with `cmp`.
5. Boot it in QEMU (`qemu-test-kv260.sh`) before the card is used; QEMU cannot show the SD controller, only that the kernel and the cgroups come up (`mount -t cgroup2`, `cat /sys/fs/cgroup/cgroup.controllers` must list cpu, cpuset, pids, memory).

## The retry (the owner and the PC, in this order)

1. Serial recording first: `capture-serial.sh 900` before power on (kernel log, mmc lines, any panic).
2. Boot, sign in, pair (`dev pair`), then `dev info` (uptime, memory) and `dev dmesg --grep mmc`.
3. Controllers: `dev shell -- cat /sys/fs/cgroup/cgroup.controllers` (cpu cpuset pids memory expected).
4. Quick install of k3s. Watch with `dev logs --system` for `devcluster` lines, `dev dmesg --follow --grep -iE 'mmc|I/O error|ext4'` and the serial file.
5. If the dev cluster runs: `dev kube get nodes` shows Ready, and one pod (the smallest test pod) runs.

## What each outcome means

| Seen | Meaning | Next |
| --- | --- | --- |
| k3s runs, no mmc errors | KI-1048 fixed; KI-1049 was the missing cgroups plus load | close KI-1048, keep KI-1049 open as "not seen again" for a week |
| k3s runs, mmc timeouts or I/O errors during the install | the card or the SDHCI link, not k3s | repeat with a second card (the owner has one); try `mmc` speed cap (a device tree `no-1-8-v` or `max-frequency` change on the card) |
| restart with a panic text on serial | a kernel bug under load | file with the text; compare with `panic=20` and KI-1046 |
| restart with no panic text, no mmc lines | power: brownout from the supply or the cable | try the board's own supply (not a USB port), measure |
| k3s still stops at a different message | the next missing option | read the message, fix the fragment, rebuild (about 10 minutes) |

## Not part of this retry

A full web engine for the board (KI-1047), a screen menu for entry choice (a planned row), the Pi 5 kernel with the same options (needs its own rebuild and test).
