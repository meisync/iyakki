#!/usr/bin/env python3
"""Lane grubpack (2026-12-16): a GRUB-bearing update pack against a QEMU guest whose boot volume carries GRUB.

    grubpack-update-test.py LEAN_DISK_IMG PACK_DIR WORKDIR [--baseline-version V]

The guest is the lean disk image of the pack itself (UEFI by OVMF, shim, loader, GRUB kept as grub-recovery.efi), with boot/iyakki-release set to an
OLDER version (the baseline), so that the pack is an upgrade. Phases, each logged with the host-side view of the boot volume (mtools on the image):
  1 boot the baseline (sign-in typed with the scratch password, developer mode, pairing by the screen's code) and read the boot volume
  2 `iyakki dev update PACK` (the check `volume_has_grub` must pass), then `dev reboot`, the guest exits (-no-reboot)
  3 boot again from the same disk: the system comes up on the new version
  4 a copy of the disk whose EFI/BOOT/grubx64.efi is GRUB (what a GRUB-default machine runs): boot, screendump of GRUB's menu (OCR must show the previous version)
Ports 29000-29999 only; only the scratch account's password is typed. Nothing touches a real machine."""
import os, re, shutil, subprocess, sys, time
R = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, R); sys.path.insert(0, os.path.join(R, "..", "devtest"))
import session_lib, devui  # noqa: E402

img, pack, W = [os.path.abspath(a) for a in sys.argv[1:4]]
base_ver = sys.argv[sys.argv.index("--baseline-version") + 1] if "--baseline-version" in sys.argv else "0.1.0-beta.1-pack1215"
client = os.path.expanduser(os.environ.get("IYAKKI_CLIENT", "~/iyakki-work/imgpack/progs/client-iyakki"))
os.makedirs(W, exist_ok=True)
logf = open(os.path.join(W, "driver.log"), "a")
def P(*a):
    t = time.strftime("%H:%M:%S ") + " ".join(str(x) for x in a); print(t, flush=True); logf.write(t + "\n"); logf.flush()
CODE = "/usr/share/OVMF/OVMF_CODE_4M.fd"; VARS = "/usr/share/OVMF/OVMF_VARS_4M.fd"
disk = os.path.join(W, "disk.img")
shutil.copyfile(img, disk)
# the lean image's data partition is a 1 MiB placeholder (iyakki-usb grows it when it writes a stick): make the disk 6 GiB and let partition 2 take the rest
subprocess.run(["truncate", "-s", "6G", disk], check=True)
_t = subprocess.run(["sfdisk", "-d", disk], capture_output=True, text=True).stdout
_t = re.sub(r"(?m)^(\S+2 : start=\s*\d+), size=\s*\d+,", r"\1,", _t)
_r = subprocess.run(["sfdisk", "--no-reread", "--force", disk], input=_t, capture_output=True, text=True); P("sfdisk grow:", _r.returncode, _r.stderr[-200:])
# partition 1 of the lean image starts at 1 MiB (FAT); the offset is read from the table
def fat_off(path):
    out = subprocess.run(["sfdisk", "-d", path], capture_output=True, text=True).stdout
    return int(re.search(r"start=\s*(\d+)", out).group(1)) * 512
OFF = fat_off(disk); MI = ["-i", "%s@@%d" % (disk, OFF)]
def m(tool, *a, check=True):
    r = subprocess.run([tool] + MI[:0] + list(a), capture_output=True, text=True)
    return r.stdout + r.stderr
def mt(tool, *a):
    cp = subprocess.run([tool, "-i", "%s@@%d" % (disk, OFF)] + list(a), capture_output=True, text=True)
    return cp.stdout + cp.stderr
def volume(label):
    P("--- boot volume (%s) ---" % label)
    for d in ("::", "::EFI/BOOT", "::EFI/iyakki-boot", "::boot", "::boot/grub", "::EFI/iyakki-boot/prev"):
        P(d, "=>", " ".join(l.split()[0] for l in mt("mdir", "-b", d).split("\n") if l.strip()).replace("::", "")[:600])
    P("boot/iyakki-release:", mt("mtype", "::boot/iyakki-release").strip().replace("\n", " | ")[:200])
# baseline: older boot/iyakki-release
tmp = os.path.join(W, "rel"); open(tmp, "w").write(re.sub(r"(?m)^VERSION=.*", "VERSION=" + base_ver, mt("mtype", "::boot/iyakki-release")) if mt("mtype", "::boot/iyakki-release").strip() else "VERSION=%s\n" % base_ver)
mt("mcopy", "-o", tmp, "::boot/iyakki-release")
if "--baseline-from" in sys.argv:
    # the baseline gets the kernel, RAM disk and root of ANOTHER build (same donor kernel, own signatures), so that the update has files to replace and keep
    other = os.path.abspath(sys.argv[sys.argv.index("--baseline-from") + 1]); ooff = fat_off(other)
    for n in ("bzImage", "initrd", "root.sfs"):
        f = os.path.join(W, "base-" + n)
        subprocess.run(["mcopy", "-n", "-i", "%s@@%d" % (other, ooff), "::boot/" + n, f], check=True)
        mt("mdel", "::boot/" + n); r = mt("mcopy", "-o", f, "::boot/" + n); P("baseline", n, "from", os.path.basename(os.path.dirname(os.path.dirname(other))), r.strip()[:100]); os.unlink(f)
volume("baseline, before boot")
P("grub.cfg entries:", re.findall(r'(?m)^\s*menuentry\s+"([^"]+)"', mt("mtype", "::boot/grub/grub.cfg")))

os.environ["TMPDIR"] = W; os.environ["IYAKKI_DEVTEST_KEEP"] = "1"
class DiskGuest(session_lib.SessionGuest):
    boots = 0
    def _start(self):
        self.boots += 1
        vars_fd = os.path.join(W, "vars.fd")
        if not os.path.exists(vars_fd): shutil.copyfile(VARS, vars_fd)
        mon = os.path.join(self.work, "mon.sock")
        cmd = ["qemu-system-x86_64", "-accel", "kvm", "-accel", "tcg", "-m", "4096", "-smp", "2", "-display", "none", "-vga", "std", "-no-reboot",
               "-smbios", "type=1,manufacturer=Acme,product=Example Laptop 7,version=1.0,serial=SECRET-SERIAL-1", "-device", "virtio-keyboard-pci",
               "-drive", "if=pflash,format=raw,readonly=on,file=" + CODE, "-drive", "if=pflash,format=raw,file=" + vars_fd,
               "-drive", "if=none,id=d0,file=%s,format=raw" % self.diskfile, "-device", "virtio-blk-pci,drive=d0,bootindex=0",
               "-netdev", "user,id=n0,hostfwd=tcp:127.0.0.1:%d-:7979,hostfwd=tcp:127.0.0.1:%d-:8443" % (self.port, self.web_port), "-device", "e1000e,netdev=n0",
               "-serial", "file:" + os.path.join(self.work, "ser%d.log" % self.boots), "-monitor", "unix:%s,server,nowait" % mon]
        import importlib
        if self.vm is None:
            self.pair_script = session_lib.qemu_guest.load_pair_script()
            self.vm = self.pair_script.Vm(self.out, "/nonexistent", sound=False, tag="grubpack", port=self.port, tmpdir=self.work)
            shutil.rmtree(self.vm.work, ignore_errors=True); self.vm.work = self.work
        self.vm.cmdline_fn = lambda: cmd
        self.vm.boot()
        if self.vm.mon is None: raise devui.DevError("QEMU monitor did not come up")
        self.disk = True
g = DiskGuest(W, client)
g.diskfile = disk; g.port = 29000; g.web_port = 29500; g.work = os.path.join(W, "g"); os.makedirs(g.work, exist_ok=True); g.home = os.path.join(W, "home"); os.makedirs(g.home, exist_ok=True)
g.out = W
def shot(label):
    png = g.shot(label); P("screenshot", png); return png
def ocr(png): return subprocess.run(["tesseract", png, "-", "--psm", "11"], capture_output=True, text=True).stdout
def dev(*a, timeout=900):
    r = subprocess.run([client, "dev", "--home", g.home, "--device", g.device_name] + list(a), capture_output=True, text=True, timeout=timeout)
    return r.returncode, (r.stdout + r.stderr)
try:
    P("PHASE 1: boot the baseline (loader first, GRUB kept as Recovery) and pair")
    g.boot_and_pair()
    P("paired:", g.paired)
    rc, o = dev("info"); P("dev info rc", rc, o[:500].replace("\n", " | "))
    rc, o = dev("update", "--status"); P("update --status:", o.strip().replace("\n", " | "))
    P("PHASE 2: dev update (GRUB volume) with", pack)
    rc, o = dev("update", pack, timeout=1800); P("dev update rc", rc); P(o[-1800:])
    rc, o = dev("update", "--status"); P("update --status after:", o.strip().replace("\n", " | "))
    rc, o = dev("reboot"); P("dev reboot rc", rc, o.strip()[:200])
    for _ in range(120):
        if g.vm.qemu.poll() is not None: break
        time.sleep(2)
    P("guest exited:", g.vm.qemu.poll() is not None)
    if g.vm.qemu.poll() is None:
        g.vm.qemu.kill(); g.vm.qemu.wait()
    volume("after update")
    cfg = mt("mtype", "::boot/grub/grub.cfg"); ents = re.findall(r'(?m)^\s*menuentry\s+"([^"]+)"', cfg); P("grub.cfg entries after:", len(ents), [e for e in ents if "previous" in e.lower()], "first:", ents[:3])
    open(os.path.join(W, "grub.cfg.after"), "w").write(cfg)
    P("loader boot.cfg rows:", re.findall(r'(?m)^\s*entry\s+(.+)$', mt("mtype", "::EFI/iyakki-boot/boot.cfg"))[:20])
    P("PHASE 3: boot again from the same disk")
    g.vm = None; g.paired = False
    g._start()
    time.sleep(100)
    png = shot("after-update-boot"); P("OCR:", " ".join(ocr(png).split())[:300])
    rc, o = dev("info", timeout=60); P("dev info after reboot rc", rc, o[:400].replace("\n", " | "))
    rc, o = dev("update", "--status"); P("update --status after reboot:", o.strip().replace("\n", " | "))
    rc, o = dev("poweroff"); P("poweroff rc", rc)
    for _ in range(60):
        if g.vm.qemu.poll() is not None: break
        time.sleep(2)
    if g.vm.qemu.poll() is None: g.vm.qemu.kill(); g.vm.qemu.wait()
    P("PHASE 4: GRUB as the first stage (a copy of the updated disk with GRUB as EFI/BOOT/grubx64.efi)")
    d2 = os.path.join(W, "disk-grubdefault.img"); shutil.copyfile(disk, d2)
    sub = lambda *a: subprocess.run(["mcopy", "-n", "-i", "%s@@%d" % (d2, OFF)] + list(a), capture_output=True, text=True)
    tmpg = os.path.join(W, "grub.efi")
    subprocess.run(["mcopy", "-n", "-i", "%s@@%d" % (d2, OFF), "::EFI/BOOT/grub-recovery.efi", tmpg], capture_output=True)
    subprocess.run(["mcopy", "-o", "-i", "%s@@%d" % (d2, OFF), tmpg, "::EFI/BOOT/grubx64.efi"], capture_output=True)
    g.diskfile = d2; g.vm = None
    g._start()
    for _ in range(12):            # any key stops GRUB's countdown; Up keeps the first entry selected
        time.sleep(0.8); g.vm.cmd("sendkey up", 0.1)
    png = shot("grub-menu"); txt = " ".join(ocr(png).split()); P("GRUB menu OCR:", txt[:700])
    for _ in range(6): g.vm.cmd("sendkey down", 0.3)
    png = shot("grub-menu-down6"); P("GRUB menu after 6 x Down, OCR:", " ".join(ocr(png).split())[:700])
    for _ in range(6): g.vm.cmd("sendkey up", 0.3)
    g.vm.cmd("sendkey ret", 0.5)
    time.sleep(100)
    png = shot("grub-boot"); P("after Enter on GRUB's first entry, OCR:", " ".join(ocr(png).split())[:300])
    ser = open(os.path.join(g.work, "ser%d.log" % g.boots), "rb").read().decode("latin1")
    P("serial lines of the GRUB boot:", [l for l in ser.splitlines() if re.search(r"stage1|root .* mounted|switching root|supervisor", l)][:8])
finally:
    try:
        if g.vm and g.vm.qemu and g.vm.qemu.poll() is None: g.vm.qemu.kill(); g.vm.qemu.wait()
    except Exception: pass
    P("done")
