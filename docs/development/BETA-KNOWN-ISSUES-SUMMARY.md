# What a beta user will hit: the top 20, in plain words (2026-12-10)

For the release notes of the beta candidate (0.1.0-alpha.17 line). Source: [KNOWN-ISSUES.md](../../KNOWN-ISSUES.md) (671 open entries: 146 bugs, 309 "written but not proven on a real machine", 216 limits). Where a fix is on the integration branch it is said; "in code" means a test proves it but no real machine has been used since. This is a development and test image: do not put data on it that you cannot lose.

## Things that can hurt, or stop you

1. **The installer erases the whole drive you choose.** The data volume is not encrypted (vaults and the optional encrypted home folder are). Use a spare machine or stick (KI-001).
2. **Firewall, Outgoing: Delete removes a rule with no question** (KI-3999). Look at the highlighted row first. No fix yet.
3. **Two sticks written from one image look the same to the start** (KI-4044). Plug in one at a time or write each stick with the current writer.
4. **The NVIDIA driver install on a Lenovo Legion Pro 5 reset the machine and left a half install** that Remove cannot clean (KI-6471, KI-6473, KI-1051). Do not install the NVIDIA CUDA driver in the beta, and not with Secure Boot on.
5. **A command in the AI IDE terminal that waits for an answer can freeze the screen** until restart (KI-3913). Use commands that cannot ask, or the Git tab. No fix yet.

## Things that do not work yet, or not as they should

6. **Sound: Muted or Quieter may not change a YouTube page** on some laptops (KI-5977); the Sound page's Test button said the core cannot play sound (KI-5976). Both are fixed in code, not yet heard on the machines.
7. **Time zone: Detect now did not find a zone in the split image** (KI-3916). Choose the zone by hand or by chat. Fixed in code.
8. **AI IDE, Tasks tab: a new task stayed "queued"** (KI-3912), and the workspace terminal said "unavailable" (KI-1106). The core now runs both; not yet seen on a device. The assistant's Chat panel is the workaround.
9. **Claude Code in the AI IDE: the Bash tool says "No suitable shell found"** (KI-5942). Use GitHub Copilot or the IYAKKI assistant for shell work.
10. **The three-finger Home sweep on the HP trackpad may need a click first** (KI-4071).
11. **Fleet (experimental): the host sees a request to share its screen only inside the Machines tile, and the master's picture can stay blank** (KI-5997, KI-5994). Fixed in code, not seen again in a pair run.
12. **Linux apps in a Debian sandbox: the install failed at the apt step on the Mac** (KI-075), and the sandbox is a chroot, not a separate system.
13. **YouTube and big pages are slow in the full engine on Macs** (KI-020); video drops many frames.
14. **Wake phrase ("My IYAKKI"), cloud audio, VPN apps, the in-house browser engine on hard sites** are experimental: expect gaps. Each has a row in FEATURES.md saying how far it is built.

## Things that are real but unproven

15. **Secure Boot** works in QEMU and on three PCs with our key enrolled; no T2 Mac, no installed-disk layout, and driver packs with unsigned modules are refused (KI-003).
16. **Sleep on Apple T2 MacBooks** wakes badly: Wi-Fi and the keyboard may not come back (KI-073). Restart instead of sleeping.
17. **USB-C touch monitor on the Mac mini**: after a cold boot with the cable in, the panel may act as a mouse; gestures are limited (KI-077).
18. **A direct USB-C to USB-C link between two Macs** gives no Thunderbolt link (KI-992); a USB Ethernet adapter works.
19. **Nothing here has been checked against a managed cluster** (KI-002), and the private-store registry is closed to the network in code but not checked on a running image (KI-004). Do not put the machine on the open internet.
20. **ARM boards (Raspberry Pi 5, KV260) are out of scope for the beta**: 27 entries (KI-1030 to KI-1049, KI-3939 and others) are marked so; no ARM image is part of it.

## How the numbers should be read

Counted rows and rows with the parked ones are both published, and the Impl 100 of 2026-12-10 rests largely on splitting rows (see decision D-BETA-BAR-1210). Fixed in this cleanup: KI-4038 (Vault Delete offered the first secret), KI-4000 (Git keys Delete asked about the first key); KI-5250 (the time zone card covered the Deny button) is fixed in code and waits for an image check (KI-5582).
