---
name: iyakki-container-build
description: Set up and run builds in containers (Docker on the PC, Jobs in a k3s developer namespace) with a compressed volume for the cargo cache and target folder. Use when asked to build or test on the Mac mini, Lenovo or a k3s node, to make a build pod, to set up a compressed PVC, or to run something in a reproducible container.
---

# Container builds on a compressed volume

Owner order 2026-11-30: use containers and a compressed PVC for setup and build. This skill says what works today, what is planned, and the rules.

## What exists (checked 2026-11-30)

| Where | How | Compression |
| --- | --- | --- |
| The PC | Docker (`docker run --rm ...`) for ad-hoc, reproducible environments | none |
| The AMD build host | `rcargo WORKTREE_DIR cargo ...` (`dist/buildhost/rcargo`): source synced, build in a folder per worktree under `/mnt/iyakki-build` | btrfs with zstd (`dist/buildhost/setup-compressed-disk.sh`), 3 to 5 times smaller |
| A paired IYAKKI computer (Mac mini, Lenovo) | `dist/buildhost/devbuild.py HOST WORKTREE -- cargo test -p CRATE`: the source goes in as a tar, a Job runs cargo in the developer namespace `dev-<computer>`, `target` and the cargo home stay in the claim (second run incremental) | none yet (storage class `local-path` on ext4) |

The toolchain needs no volume: the Job uses the official `rust:<version>` image, which the node pulls and caches (pin the version in `devbuild.py`). The claim holds `CARGO_HOME` and `CARGO_TARGET_DIR`.

## Run a build on a paired computer

1. `iyakki dev devices` names the computer; the developer namespace and the `kube:write` scope must be on (see `iyakki dev kube help`).
2. `IYAKKI_CLIENT=/path/to/iyakki python3 dist/buildhost/devbuild.py HOST WORKTREE -- cargo test -p iyakki-ui-sdk --lib` (tracked and untracked files go in; uncommitted edits are built).
3. The claim `build` is made on first use with a holder pod; a holder stuck in Pending means the claim cannot bind (check `iyakki dev kube mine get pods` and the events), not that the build failed.
4. Limits: requests and limits are set per host in `SIZES`; no hostPath, no exec into pods (kube exec is refused), only Jobs; read the result with `iyakki dev kube mine logs job/NAME`.

## Space rules until a compressed claim exists

The storage class `local-path` does not enforce the claim size: a build can fill the machine's whole disk, which also holds the person's data. `devbuild.py` therefore (1) refuses to start when the machine has less than `FREE_MIN_GB` free (read from `iyakki dev info`), (2) removes the `target` folder before a run when it is above `TARGET_CAP_GB`, (3) builds without debug information and without incremental folders, and (4) prints the size of `target` and of the claim after each run. Do not raise the numbers to get a build through: free space or clean the claim (`iyakki dev kube delete pvc build` drops it with its cache).

## A compressed PVC (to build; not available on the Mac mini today)

Compression is a property of the file system behind the claim, so it needs root on the node and is not something a Job can do:

1. On a Linux node where you have root: `dist/buildhost/setup-compressed-disk.sh IMAGE SIZE MOUNT` (sparse image, btrfs, `compress=zstd`, fstab line with `nofail`). Check with `findmnt -o TARGET,FSTYPE,OPTIONS MOUNT` and `compsize MOUNT`.
2. Point the storage at it: the local-path provisioner reads the ConfigMap `local-path-config` in `kube-system` (`nodePathMap`), or make a StorageClass with local PVs under the mount. New claims then land on the compressed folder; existing claims do not move.
3. On an IYAKKI image the root step must be a core action (audited, administrator only), because the developer shell is a normal account and the cluster tooling refuses exec. That action is queued in `docs/development/WORK-QUEUE.md` (Mac mini as a build host); until it exists, say so and use the uncompressed claim.

## Rules

* One build at a time on the AMD host, and none while the release gate runs there (`rcargo` and the gate share the 16 cores; a build during a gate spoiled a run on 2026-11-24).
* Disk guard: refuse above 85% use; a finished worktree is retired with `rcargo --retire`; builds must not leave scratch files behind.
* Third-party code only by pull from its vendor at the person's request: official images (`rust`, `busybox`) and the vendor's installer; never copy a third-party binary into the repository or an image we ship; permissive licences only.
* No signing keys, vault contents or tokens in an image, a claim, a manifest or a log. Secure Boot signing stays on the machine that owns the key.
* Nothing personal in files of the repository: no names, no home paths, no addresses; use placeholders and environment settings.
* Report what ran and what did not: a Job that never started is not a failed build, and a build that was not run is not a pass.
