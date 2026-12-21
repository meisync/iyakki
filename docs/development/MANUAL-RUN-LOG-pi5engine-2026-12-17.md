# Manual run log: the aarch64 engine build on the Raspberry Pi 5 (lane pi5engine, 2026-12-17)

Machine: Raspberry Pi 5, 16 GB RAM + 17 GB swap, 4 cores, 1 TB NVMe data volume, IYAKKI 0.1.0-beta.1 from the NVMe, its own k3s
(node `iyakki-dev`, arm64). Namespace `dev-<computer>`: pod security level restricted (uid 10001, no root, no capabilities), quota
100 Gi of claims, 8 CPU requested / 12 limit, 8 Gi memory requested / 10 Gi limit, 20 pods. The node has 4 CPUs, so the Job requests 3.

## Set up
* Builder: public image `rust:1.99` (Debian 13, aarch64) pulled by the Pi's containerd (about 10 minutes). It has gcc, g++, make, python3,
  git, curl, perl, unzip, file, wget, ncurses headers and rustup. It lacks zstd, cpio, rsync, bc: they are unpacked into the claim by
  `dist/webview/pi5-engine-job.sh` (apt-get download + dpkg -x, with wrappers; nothing is installed in the image or the IYAKKI system).
* Claim `engine-build` (100Gi, local-path): `/w/src` source, `/w/target` build trees (symlinked as `src/target`, so a source reload keeps the
  build), `/w/home` (cargo, rustup, Buildroot downloads, ccache), `/w/out` the layer, `/w/logs/build.log`.
* Job `engine-build`: `dist/webview/pi5-engine-job.py job 3`, backoffLimit 6, JOBS=3.

## Findings
* A claim has no volume until a pod mounts it: run a holder pod, delete it, then `kube load`.
* `kube load ... --to src` REPLACES the folder: it removes everything in it. Hence `target/` is kept outside.
* The log of a Job is only readable while the pod exists; the script also writes to `/w/logs/build.log`.
* The device's client hides log lines that look like credentials; filter and read the rest.
* 2 CPUs of the node are used by k3s itself: a request of 4 CPUs is never scheduled; 3 is.

## Old SD card (mmcblk0, 63.9 GB: p1 IYAKKI-BOOT 400 MB, p2 IYAKKI-DATA ext4 63.5 GB)
Not mounted: the Disks app refuses both partitions by label (a product bug, lane disksold), and the developer shell runs as `nobody` and
refused `--root`. Nothing was read from or written to it. Nothing copied.
