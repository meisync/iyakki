# Real runs on the Lenovo (dev name `iyakki`), 2026-12-11

Build under test: alpha.17 hot-patched (patches a17n-iyakki-1210, a17n-iyakki-ui-1210, head 8c70ef363); device reports core 0.1.0-alpha.16, kernel 6.12.112, Lenovo 82WM Legion Pro 5, UEFI, AMD iGPU on the screen, NVIDIA card present.

Commands run (all read-only or reversible; shell commands ran as the unprivileged shell user):

- `dev info`, `dev status`, `dev state`, `dev doctor [--detail --all]`, `dev diag`, `dev inbox`, `dev touch probe --seconds 3`, `dev config list`, `dev config firewall list`, `dev whoami`, `dev update --status`, `dev patch list`.
- `dev shell`: `iyakki startup-disk status`, `iyakki net status`, `iyakki net mac show`, `iyakki storage`, `iyakki storage status`, `iyakki doctor --detail`, `iyakki top 5`, `iyakki firewall status`, lsmod, ls /dev/dri /dev/video*, /proc/asound/cards, /sys/class/power_supply.
- `dev kube`: get nodes, namespaces, pods -A, top nodes, version, auth can-i, quota/limitrange/networkpolicy/rbac of dev-muthu-amd-2; then apply/logs/delete/load/pull of a 100 Mi claim and two short busybox pods in dev-muthu-amd-2 (all removed afterwards; the pushed tars were removed from /tmp/iyakki-dev).

Findings:

- NVIDIA: `nvidia` and `nouveau` both loaded, no /dev/nvidia*, `NVRM: RmFetchGspRmImages: No firmware image found`, the device plugin pod in CrashLoopBackOff (262 restarts). Already known: KI-5604, KI-6471, KI-6472, KI-6473. Not refiled.
- KI-7700: command-line `iyakki doctor` says the clock was never set although it was.
- KI-7701: doctor VPN warning vs. diag "VPN disabled".
- KI-7702: `kube load` refuses `tar -C dir .`.
- Seen, not filed: `iyakki firewall status` and `iyakki storage` run through `dev shell` (user nobody) say "unreadable (Permission denied)" and "defaults are used", so they cannot be used to check the firewall or disks from the dev shell; the same facts are right through `dev config firewall list` and `dev status`. wlan0 is down (no network configured), so no Wi-Fi scan was possible without changing state. Touch panel gave no events in a 3 s probe with nobody touching it (expected). No thermal zones under /sys/class/thermal on this kernel.
- Not tried on purpose: a privileged-pod refusal probe (the session's safety classifier stopped it), register/first/revert of the startup disk, any firewall or VPN change, Wi-Fi association, GPU install.
