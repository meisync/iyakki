# Build and test pipeline on k3s (boot test working, build stage designed)

Written 2026-11-07. Usage and files: [`dist/pipeline/README.md`](../../dist/pipeline/README.md). This page says what the pipeline is for, what k3s adds,
what it does not speed up, and what stays manual. Companion of [`COMPILE-SPEED-PLAN.md`](COMPILE-SPEED-PLAN.md) (the table "End to end").

## The loop

    change -> [1 compile] -> [2 repack + sign] -> [3 lean image] -> [4 boot test] -> [5 pack] -> (push to a device: manual)

| Stage | Where | Status |
|---|---|---|
| 1 compile (cargo) | builder pod `dist/pipeline/build-job.yaml.tmpl` | **design only, never launched** |
| 2 repack (+ Secure Boot signing) | **the host**, by the owner's scripts | manual, on purpose (key never enters the cluster) |
| 3 lean image | the host (`lean-image.sh`) or the builder pod with the same script | design |
| 4 boot test | k3s Job `run-boot-test.sh IMAGE` | **built and validated** (see "What was run") |
| 5 pack | the host or the builder pod | design |

## The build stage design

* **A pod, not a rewrite.** The pod runs the same commands the owner runs (`BUILD_CMD`, for example `cargo build --release ...` or `dist/buildroot/repack.sh pc ... --cargo` without
  signing variables). The repository, `~/.cargo`, `~/.rustup`, `~/.cache/iyakki-tmp` and `~/iyakki-work` are `hostPath` mounts at their **host paths**, so the build is incremental
  (the same `target/` and registry as the dev PC) and scripts that `cd` into the checkout work unchanged. The builder image must have the host's libc (Ubuntu 26.04), because the
  mounted Rust toolchain and the Buildroot host tools were built against it.
* **Limits**: pod memory limit 9 GiB (request 6 GiB), 6 CPU limit, `CARGO_BUILD_JOBS=4`. The owner's `systemd-run -p MemoryMax=9G` cap becomes the pod limit; the kernel OOM-kills the pod, not the PC.
  Swap is not limited per pod (the host's zram/`MemorySwapMax=6G` policy does not carry over); with swap on the node a build can still page. Not tested.
* **One build at a time: a file lock on the shared hostPath.** The pod does `flock -w 7200` on `~/.cache/iyakki-build.lock`, **the file the owner's runner scripts already lock**
  (`flock ~/.cache/iyakki-build.lock ...`). So a pod build, a hand-started build and another coding agent's build queue behind one another with no new mechanism.
  A Kubernetes `Lease` would work only between pods: it cannot see builds started outside the cluster (the owner's, the agents'), and those are the common case. A file lock is also released by the
  kernel when the process dies, so a crashed pod cannot leave a stale lock; a Lease needs an expiry and renewal logic. The cost: the lock is per machine (fine: one dev PC) and an
  in-pod `flock` on a bind-mounted file is expected to share the host inode (standard, not yet tried here).
* **Secure Boot key stays on the host.** `~/.config/iyakki/secureboot` is never mounted into any pod; the template sets no `IYAKKI_SB_KEY` / `IYAKKI_SB_CERT`. `repack.sh` signs only when those are set,
  and `changed.sh` treats signed-to-unsigned as a FULL rebuild, so the pod must not repack into the signed output directory. Plan: the pod does the compile (stage 1, the slow, key-free part) and
  the host runs the signed repack (stage 2, about 2.5 min) from the shared `target/`. A pod-built unsigned image is good for QEMU boot tests (no Secure Boot there) but not for the Lenovo or Mac.
* **Not launched**: Buildroot (`FULL`) builds are hours and are left to the owner; the pod is meant for the cargo compile and repack.

## What k3s adds (honestly)

* **Isolation**: a hard memory ceiling and CPU limit per build and per test; a runaway build or QEMU cannot take the machine's 28 GB. The namespace quota caps the sum (8 CPU / 10 GiB requested, 12 GiB limits).
* **Queueing**: with the shared lock, Jobs wait their turn; a Job can be submitted and left.
* **A place for boot tests**: a fixed container (QEMU, OVMF, Python) that behaves the same for the owner and every agent, with results at a fixed path, instead of each person's `qemu` command line.
* **Unattended runs**: `run-boot-test.sh` returns an exit code, so a script, a Gitea Actions job or a loop can gate on it; Jobs clean up after themselves.
* **One removal**: `kubectl delete ns iyakki-build`.

## What it does NOT speed up

* **The compile itself.** It is limited by the crate size (`iyakki-agent` 350 000 lines, `iyakki-shell` 276 000) and by the release profile (fat LTO, one codegen unit: 8 m 50 s), plus the duplicate second
  cargo call (3 m 49 s). A pod runs the same rustc on the same cores; `CARGO_BUILD_JOBS=4` and a 9 GiB cap are slower than an idle PC, not faster. The wins are in `COMPILE-SPEED-PLAN.md`
  (the `device` profile, one cargo call, no re-pruning, the crate split, WASM apps, binary deltas). The pipeline only removes the human from the loop.
* **Pushing to a device** (420 MB upload) and the reboot.
* A boot test in QEMU takes 90 s of wall time by design (`SECONDS`).

## What remains manual

* Signing (host, key never in the cluster) and writing sticks.
* Pushing to the Mac or the Lenovo (`iyakki dev ...`), and everything that needs real hardware.
* Building the builder image, starting a build, and Buildroot `FULL` builds.
* Reading the screendumps when the tofu heuristic is in doubt; there is no OCR, so the words on the sign-in screen are not compared.
* Exporting `KUBECONFIG=/etc/rancher/k3s/k3s.yaml` (see the README).

## What was run on 2026-11-07, and what was not

* **Validated**: the boot-test container (image `iyakki-build/boot-test:1`, built from `boot-test-image/`) ran `~/iyakki-work/images/pc-lean-1107f/iyakki-lean-x86_64.img` with KVM under
  **plain Docker** (`--device /dev/kvm`, unprivileged): all 7 checks passed in 91 s, serial shows `stage1: switching root` and `IYAKKI-BOOT supervisor up`, the screendumps at 15, 30, 60 and 87 s show the
  sign-in/first-run screen ("Welcome - create the administrator account"), the 3 s screendump is black. A negative run (a blank 4 MB image) failed as it should (exit 1, both serial markers missing).
  Results: `~/iyakki-work/pipeline-results/{docker-validate-1107f,iyakki-lean-x86_64-1107-213638,neg-blank}/`.
* **Validated on this PC's k3s** (`KUBECONFIG=/etc/rancher/k3s/k3s.yaml`, one node, the same name as the hostname): namespace `iyakki-build` with quota and limit range created; the image was pulled by k3s from
  `localhost:5000/iyakki-build/boot-test:1` (the local Docker registry, mirrored as http; no `ctr import` and no sudo needed). `run-boot-test.sh` on the 1107f image, 90 s:
  **unprivileged**: refused, `/dev/kvm is not usable in this pod`, exit 2 (3 s); **privileged**: all 7 checks pass, accel kvm, the same sign-in screen. The wrapper deleted the Job after the run.
  Failing case: a blank image through the wrapper gave exit 1 with both serial markers false. Results under `~/iyakki-work/pipeline-results/` (`iyakki-lean-x86-64-1107-214123`, `k3s-neg-blank`).
* **Earlier mistake, cleaned up**: the default kubeconfig points to a different machine (192.168.50.68, node `node-main`). A first attempt created `iyakki-build` and one Job there; the pod never started
  (no such hostPaths), the namespace was deleted, and the pushed image's manifest was deleted through the registry API (HTTP 202; blobs stay until that registry runs garbage collection). The wrapper now refuses a node that is not this machine.
* **Still unverified**: the 9 GiB swap behaviour of the build pod, and the `flock` on the shared lock file from inside a pod.
* **Not run at all**: `build-job.yaml.tmpl` (design; the YAML parses and fits the quota: 4 + 2 CPU and 6 + 2 GiB requested, 9 + 3 GiB limits).

## Pilot: an idle IYAKKI machine as a second build host (planned 2026-11-25, nothing run)

**Why.** The Lenovo Legion Pro 5 (16 CPUs, 15.9 GB RAM, 1 TB NVMe plus a 1 TB T7 SSD) is idle most of the time, and it runs IYAKKI with its own k3s. A second build host would take load off the AMD host, and a compile in a pod on IYAKKI's own k3s is a real use of the product's Jobs. The design of the builder pod above is the starting point; the build stage has never been launched, and this pilot is its first launch.

**When.** When the machines and the lanes are idle: not on a gate day, not while a gate or an image build holds the AMD host. The pilot is small and can be stopped at any step.

**Steps.**
1. Update the Lenovo to the current gate image (the update path is the owner's; it runs `0.1.0-alpha.7-dev` of 2026-11-20 today).
2. Find how a build Job may be created on it. Developer mode's `kube` is read-only on purpose, so the Job goes in through an approval on the device (the Chat or Jobs surface) or through the SSH diagnostics entry (keys only); the owner picks which, and the choice is written down here.
3. A builder image with the Rust toolchain (pinned version, pulled by a person's click, never shipped), and a source copy that reaches the pod (rsync over ssh, as `rcargo` does, or a git fetch of the release branch), with `CARGO_BUILD_JOBS` set from the CPU limit.
4. One Job that runs `cargo test -p <a small crate> --lib`, results copied back as a log file, then the pod and its source copy removed (the same retire rule as `rcargo --retire`).
5. Compare wall-clock time and the test result with the AMD host on the same crate and commit. Only then try the 105-crate core layer.

**Limits to keep.** The Secure Boot key and the update key never go to the device (the unsigned pod build is for QEMU boot tests, not for a signed image). One build at a time per machine (the file lock of the design). The device's disk guard (85 percent) applies; nothing is written to the data volume's users' homes.

**Not part of the gate.** The gate scripts keep the AMD host (`rcargo`, `dist/buildhost/shim`). The Lenovo becomes a gate host only after the pilot has matched the AMD host's results on a full layer.

### Probe of the Lenovo, 2026-11-25 (read-only, through `iyakki dev`; image `0.1.0-alpha.7-dev` of 2026-11-20)

* Reachable on the developer port; this computer holds the scopes install, debug, files, files:system, config, input, input:password, shell, power, update, forward and kube. `dev shell` ran commands with a short grant (no approval prompt was needed because the computer is trusted).
* The shell runs as `nobody` (uid 65534), not root: `--root` was accepted and ignored. `dev kube` is read-only on purpose. The device's k3s binary and its folder (`/var/lib/iyakki/k3s-dev`) are root-only. So **a builder pod cannot be created from a developer computer with the current scopes**: step 2 of the pilot needs a different path (an approval on the device's own screen, or a new, narrow, audited "build job" capability decided by the owner).
* The device has 16 CPUs, 15 GB RAM (13 GB free) and 900 GB free on the data volume, a running k3s server and containerd (so a pod can pull an image), and `git`. It has no `cargo`, `rustc`, C compiler, `make`, `curl` or `rsync`, and no TLS client in the shell (`wget` does not do https), so a toolchain cannot be fetched from the shell. A toolchain pushed with `dev files push` would need the musl host toolchain and would meet C build scripts.
* **As a test machine it works today:** the machine scenarios (`autotest --profile machine`) need exactly the scopes it already has. It first needs the current image (it is a week old), which the owner's update path provides.
* Owner's remark, 2026-11-25: the K8S tile has no command line, so nothing there can run a build either; it should have one. Recorded as a planned row (the next F-K8S number): a `kubectl` prompt in the tile with approvals, and a write mode of `iyakki dev kube` behind an approval on the device. That is the proper answer to step 2.
* Conclusion for the pilot: build on the Lenovo waits for that command line (or the owner's other choice for step 2); testing on the Lenovo can start as soon as it runs the gate image.

### Developer mode in its own namespace (design, owner idea 2026-11-25; slice 1 built 2026-11-26 with fakes)

**Slice 1 (F-K8S-32, code and tests with an in-memory cluster; nothing run on a real cluster):** the scope `kube:write`, the namespace manager (`devmode/kubedev.rs`), the manifest check and rewrite (`kubecheck.rs`), the approvals and unpair deletion (`kubeappr.rs`), the route and the real `kubectl` adapter (`kubew.rs`, `kubereal.rs`), the command line (`cli_kubew.rs`: `iyakki dev kube apply|create|delete|run|wait|reveal`, and `kube mine get|logs`) and the chat tools `kube_dev_status`, `kube_dev_scope`, `kube_dev_decide`. Decisions of the slice: the wire form of a manifest is JSON (the command line converts block YAML; a YAML it cannot read is refused with the advice to give JSON); calls for a namespace run as that namespace's service account by impersonation, so the cluster enforces the Role even if a check were wrong; the namespace record ties a namespace to one pairing (a computer that pairs again under the same name never inherits it); a retiring namespace is unusable until its deletion is approved. Still to do, as rows: the tile prompt (F-K8S-33), the proof on a real k3s (F-K8S-34), the device-screen cards and the timer for approved deletions (F-K8S-35), the builder pod (F-K8S-36).

Today `iyakki dev kube` is read-only on the whole cluster and Secrets are blocked. The change that makes builder pods, test jobs and kept secrets possible without opening the cluster: **each paired developer computer works in a namespace of its own.**

* **The namespace.** `dev-<computer name>`, created the first time the scope is used, with one approval on the device's screen. It carries a `ResourceQuota` (CPU, memory, pods, storage), a `LimitRange`, a default-deny `NetworkPolicy` (egress to the internet and to the cluster DNS is allowed by one rule, ingress only from the namespace itself), and the pod security level `restricted` (no hostPath, no privileged pod, no host network, non-root).
* **The scope.** A new `kube:write`, granted by an administrator on the device (Settings, Developer mode) and separate from the read-only `kube`. The core keeps the credentials: the developer computer never holds a kubeconfig. The core turns each call into a request made with a service account whose Role is bound to that namespace only (verbs: get, list, watch, create, update, patch, delete on pods, jobs, cronjobs, deployments, statefulsets, services, configmaps, secrets, persistentvolumeclaims, and `pods/log`; no `pods/exec` at first, no cluster-scoped kind, no other namespace).
* **Secrets.** A secret the developer creates stays in its namespace. From the client it is write-only (create, update, delete; a get shows names and sizes, never values). Its values reach pods that mount it. Reading a value back from the developer computer needs an explicit reveal that asks on the device and is audited, as the K8S tile's reveal does. Secrets of other namespaces stay blocked as today.
* **Builder pods.** With the namespace in place the Lenovo build pilot's step 2 is solved: `iyakki dev kube apply -f job.yaml` creates the Job in `dev-<computer>`, the pod pulls a Rust image, the source arrives through a PersistentVolumeClaim (`dev files push` to the device, then a copy into the claim by a small Job) or a `git clone` from the Gitea of the cluster, results come back with `dev kube logs`. The Secure Boot and update keys never enter the namespace.
* **The K8S tile.** A `kubectl` prompt for the same namespace (row F-K8S-32): reads free, changes behind Allow changes and an approval card that names the command, Secrets in other namespaces blocked, every command audited.
* **End of life.** Unpairing the computer deletes the namespace and everything in it (an approval, listed in the audit log). A quota that is used up is a plain refusal, not a hang.
* **What stays out.** No cluster-wide access, no `exec` into pods of other namespaces, no node access, and nothing that lets a developer computer reach the update key or the vault.

### Parallel builds on layers, on several machines (owner idea 2026-11-27; first measurements the same day)

**Measured 2026-11-27 on the Lenovo** (16 CPUs, its own k3s, the developer namespace): the source goes in with `iyakki dev kube load` (F-K8S-37, 113 MiB, 6 319 files), a Job as uid 10001 builds in the rust image with the target folder in the volume claim. `iyakki-agent` as a debug library: 1 m 34 s from nothing, 9.3 s after touching one file. Not a release build and not the whole core (F-K8S-36 lists what is missing).

**The idea:** once apps are separate and isolated (each depends on the UI SDK and nothing else, the migration checklist in SDK-MIGRATION-TEMPLATE.md enforces it), the build is a graph: base, core and SDK build in order and are cached by commit; the apps build in parallel on top of the SDK layer, each in its own Job, on different machines, each machine with its own k3s and its own cache volume.

**What is true today and what is not.** The apps still compile into one program (`iyakki-apps` linked into the core), so splitting them across machines would speed up compiling but still end in one link on one machine. The isolation that makes the graph real is the WASM tile: an SDK app built for wasm32 (`--features tile`; USAGE and CALENDAR have it) depends on the SDK only, builds anywhere and ships as one small file. So the order of work is:

1. Move apps onto the SDK (F-SDK rows; RADIO and FIREWALL first, 2026-11-27).
2. Build each SDK app as a WASM tile in a Job on the Lenovo and time it against the same build here (F-K8S-39).
3. `kube pull`: results leave the namespace (F-K8S-38). A pod cannot push to this PC (the network policy refuses private ranges, on purpose); the core reads a result folder of the claim and hands it to the paired computer, the reverse of `kube load`, with the same rules (no pod mounts the claim, a plain folder under the cluster's storage, a size limit).
   *Built 2026-12-05 against fakes and a scripted kubectl (not yet on the Lenovo's k3s):* `iyakki dev kube pull PVC --from FOLDER --to FILE` packs the folder (`devmode/kubepull.rs`: the folder named from the volume's root, no link followed on the way or inside, links and special files skipped and counted, 400 000 members and 4 GiB at most, a 0600 temporary file moved in at the end) into the paired computer's sandbox on the device; `iyakki dev files pull FILE LOCAL` brings it here. A result folder can also be opened without a copy: F-SHARE-15 shares it read-only on a secret link while no pod can write the claim (`sharevol.rs`, chat tools `kube_share_status`, `kube_share_start`, `kube_share_stop`).
   The developer namespace has a prompt in the K8S tile too (key K, button `kubectl`, F-K8S-33; chat tools `k8s_read` free and `k8s_run` asks): reads at once, a change behind Allow changes and a card that names the command; only the namespaces of the core's record, no Secret values; every command audited. The cards of F-K8S-35 say what they ask (make a namespace, read a Secret, delete the namespace of an unpaired computer) on the DEV card and in Settings, Developer mode, and a deletion the person approved runs by itself from the developer-mode watcher within seconds.
4. The planner sends app Jobs to several machines (F-FLEET-18 chooses the machine from the heartbeats; the artifact store of docs/development/COMPONENT-UPDATES-PLAN.md shares caches between machines, since a local-path volume is bound to one machine).

**Not changed:** signing keys never enter a namespace; a layer is signed by the build host after its files are pulled. The gate is not replaced: parallel builds speed up the daily loop, the full gate still decides a release.
