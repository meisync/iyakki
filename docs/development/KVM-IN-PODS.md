# KVM in the pc image and QEMU in a pod (F-BOOT-66)

Owner 2026-12-16 ("let us try"): the HP (Intel Core Ultra 7 155U, vmx present, 31 GB) had no `/dev/kvm`, so no QEMU guest could run there for scenario tests.

## Cause
`linux.fragment` already carried `CONFIG_KVM=m`, `CONFIG_KVM_INTEL=m`, `CONFIG_KVM_AMD=m` (F-SDK-6601: "the Setup item loads them"). That item does not exist yet and
nothing else runs `modprobe kvm_intel`, so the modules sat in `/lib/modules` unloaded and there was no `/dev/kvm`. On the HP the unprivileged dev shell cannot load them
either (`modprobe: ... Operation not permitted`).

## Change
The three options are now `=y` (built in), plus `CONFIG_VIRTUALIZATION=y` and `CONFIG_VHOST_NET=y` (`CONFIG_VHOST`, `TUN`, `BRIDGE` were already on). The CPU that
does not match declines silently at boot (`kvm_intel: VMX not supported by CPU 0`), the matching one registers `/dev/kvm`, so one kernel serves the HP, the Lenovo and the AMD hosts.
Size: `bzImage` 13 906 944 -> 14 537 728 bytes (+0.6 MB); the KVM modules are no longer in `/lib/modules`.

## Build and boot test (2026-12-16)
Targeted Buildroot run (`linux-dirclean` + the three out-of-tree module packages, then `make`, never `--clean`): 11 minutes. Repack and lean image with `quick-push.sh --lean`,
signed (`secure boot  signed`, 367 modules signed). QEMU boot with `-cpu host` on the AMD host (nested): the guest kernel says `kvm_amd: Nested Virtualization enabled` and
`kvm_intel: VMX not supported by CPU 0`; evidence under `~/iyakki-work/hpkvm/`.

## A QEMU pod
`dist/k8s/qemu-scenarios/10-job.yaml` is a Job template: the node's `/dev/kvm` through a `hostPath` (CharDevice) and `privileged` for now (a device plugin is the planned
replacement), 4 GiB guest in a 5 GiB pod limit, an `emptyDir` for the guest disk, the test image staged from a volume of the person's. It is for the developer namespace
`dev-<computer>` only (`iyakki dev kube apply`, scope `kube:write`) and is applied by a person, never by a script. QEMU is GPL-2.0: the image `iyakki-qemu` is built
on the device from pinned sources at the person's click (the AV add-on pattern, `docs/development/` AV add-on notes), never shipped in the base. The image and its
`run-scenarios.sh` are not written yet.

## HP result (2026-12-16)
`iyakki dev update` of the signed lean pack (540 MB, about 18 minutes over Wi-Fi) and `iyakki dev reboot`: back in about 1 minute, sign-in screen, then Home after the
password. The dev shell shows `/dev/kvm` (10,232), `/dev/vhost-net` (10,238) and `/dev/net/tun` (10,200), all `root:root 660`: the unprivileged dev shell cannot open
them, a privileged pod can. The HP's k3s (`iyakki-dev`, v1.37.3) is Ready and the developer namespace may create Jobs. No guest has been run on the HP yet.
