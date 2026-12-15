# IYAKKI builds IYAKKI: the core, the UI SDK, the apps and the OS built from an IYAKKI machine (plan, written 2026-11-25)

**For:** the owner and the lanes that work on the build, the cluster and developer mode. **You will get:** the goal, what already exists, the stages from "a test in a pod" to "an image from an IYAKKI machine", what stays outside on purpose, and what is not decided. Nothing here is built.

**Goal (owner, 2026-11-25).** The OS, the core, the UI SDK and the apps are built from IYAKKI itself: an IYAKKI machine with a cluster compiles and tests the release's crates and, last, makes the image. Today every gate and every image is built on a Linux build host reached by `rcargo` and the scripts in `dist/buildroot`.

## What exists

* A layer split of the workspace: `dist/buildroot/layers.txt` and `dist/scripts/testlayers.py` divide the 160 crates into a core layer (105 crates) and an apps layer (55) with green stamps; the smart gate (`release-green --smart`) already selects the crates a change can reach.
* The designs: the builder pod and the boot-test Job (`docs/development/BUILD-PIPELINE-K3S.md`), the shared build store (F-BSHARE-01 to 05: a signed list of builds, resumable blobs, per machine type), the on-device cluster (F-K8S rows) and Gitea as a platform service (F-K8S-17: a rootless Gitea in the cluster with a PVC).
* The pieces that are missing, planned in this series: a way to start a Job from a developer computer or the device (F-K8S-32: the developer's own namespace, `kube:write`, a `kubectl` prompt), a first pod build on an idle IYAKKI machine (F-BSHARE-06), and the builder image.

## Stages (each one useful on its own, each one checked against the AMD host)

1. **Tests in a pod.** One Job runs `cargo test -p <crate>` in the developer's namespace from a source copy; the same crate on the AMD host is the reference. Then a whole layer (core, then apps) with the flake rerun of `test-with-rerun.sh`, writing the same `RESULT.txt`. Needs: F-K8S-32, the builder image (Rust, pinned, fetched by a person's click), a PVC for the cargo and target caches.
2. **A build service in the cluster.** A small controller (a Job template plus a queue, one build at a time as in the pipeline design) takes a commit from the in-cluster Gitea, runs the smart or the full gate, and publishes `RESULT.txt`, the logs and the stamps to the shared build store. A tile (in the Build group, next to K8S and GIT) shows the queue, the last results and the logs. The gate scripts stay the same; only `rcargo` is replaced by the pod.
3. **Program builds.** The static `iyakki` program (the `device` profile, the apps program and the core program) built in a pod and stored as blobs in the build store; `iyakki dev push-apps` and `dev patch` already accept them. This is the fast loop: a change reaches a device without an image.
4. **The image.** The lean image (`lean-image.sh`, the layers of `layers.txt`) assembled in a pod from the stored programs and a base (kernel and root file system, built rarely). The Buildroot base itself (hours, tens of GB of caches) is a scheduled job on a machine with the disk for it, not a per-change job. Image layers are what makes this possible: a change to the apps rebuilds only the apps layer.
5. **Self-hosting check.** The IYAKKI image built on an IYAKKI machine boots in QEMU and passes the same gate as the one built on the AMD host, byte-compared where the build is meant to be reproducible, and any difference listed.

## What stays outside on purpose

* **Signing.** The Secure Boot key, the update key and the release key never enter the cluster or a namespace. Stage 4 produces an unsigned layer set; the owner's host (or a hardware key) signs it. This is the same rule as in the pipeline design and the shared build store.
* **The first compiler.** A toolchain comes from the vendor by a person's click (pinned size and hash, never shipped), as for the other vendor files.
* **The Buildroot base** until stage 4 has run twice with identical results.

## Risks and open questions (not decided)

* **Resources.** The AMD host builds the whole workspace in about 53 minutes; a 16-CPU IYAKKI machine should be comparable, and a small cluster of idle machines could be better, but that needs one measured crate first (F-BSHARE-06).
* **Reproducibility.** A build in a pod must produce the same program as on the host (same toolchain, same flags, same paths); the build store already records what a build was made from.
* **Who may build.** The developer's namespace and its quota are the guard; production-looking profiles and a cluster that holds other work refuse it, as the K8S tile does.
* **Order.** Stage 1 needs F-K8S-32, which is design only. Until it exists the AMD host stays the gate host.

## Fleet jobs: sharing work between IYAKKI nodes (owner decision 2026-11-25)

The fleet (F-FLEET-01 to 17: pairing, heartbeats, IDE task assignment, Git-bundle hand-back, TLS and relay reach) shares *tasks* between members today and has never run between two real machines. For builds and tests, resources are shared at the **Job level**, not by joining k3s nodes into one cluster:

* Each node keeps its own control plane and its own cluster; F-K8S-03 (no second `k3s server` or `agent` while a cluster is connected) stays. Joined nodes need a shared token, node-to-node networking and certificates, and one member's mistake could break everyone's cluster.
* The planner sends a Job (a builder pod, a test run: image, command, source reference, limits) to a member picked from the heartbeats (free CPU and memory, GPU, the images it already has). The worker creates it in its own developer namespace (F-K8S-32) after an approval on the worker, under that namespace's quota, and returns the log and the result the way a task bundle returns its branch (sealed chunks, hash, size, secret scan).
* Nothing is shared that the member did not offer: the accept-work switch of the fleet page and the namespace quota are the limit.
* Order: F-K8S-32 first, then a proof of the fleet itself on two real machines (the Lenovo and the Mac mini 2018 once they run the gate image), then the Job kind of `fleet_assign` (row F-FLEET-18 or the next number).

**Built 2026-12-05 (lane fleet-core, row F-FLEET-18, fake runner only).** `crates/iyakki-agent/src/fleet_job.rs`: the job spec (image, command as an array, limits, a commit reference; no environment, no mount, no secret), the planner's choice from the heartbeats and from `caps` (the member answers what it can take: free processors and memory, a GPU, the images it already has), the worker's quota and a card every time (a trusted member does not skip it), the pod manifest for the worker's own developer namespace, the sealed `job` message (offer, caps, report) and the result with the end of the log, its size and hash and the credential check. Each node keeps its own control plane. Not built (F-FLEET-31): the runner that really creates the Job through the kube scope, the source delivery, the resource view on the fleet page.

Rows: F-K8S-32 (the namespace and the command line), F-BSHARE-06 (the first pod build on an idle machine), F-BSHARE-07 (this plan as a whole), the new fleet jobs row.
