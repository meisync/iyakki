#!/usr/bin/env python3
"""QEMU proof of F-INST-31 / F-BOOT-65 (written 2026-12-11, lane alpha.17/test-lane-b) on the LEAN image: the stick is booted with a blank second virtual disk, the first
administrator is made by keys, Settings, Install to disk writes the second disk (typed name and size), the self-check text is read from the screen, then the second disk is booted ALONE
(no stick) and must reach the real root with its own data volume, keep the account over a clean power off, and show the sign-in card on the second start.

    lean-install-second-disk-proof.py LEAN_IMAGE.img WORKDIR

Nothing is written to LEAN_IMAGE.img (a copy is booted). Needs qemu-system-x86_64 (KVM), OVMF, tesseract, pnmtopng; one QEMU at a time; 4 GB guests. The scratch account and its
password exist only in the guest. Mouse: a usb-mouse is the active pointer (clicks go through the QEMU monitor; the PS/2 mouse is not seen by the shell).
Evidence in WORKDIR: serial-stick.log, serial-alone-1.log, serial-alone-2.log, shots/*.png, proof.json. Exit 0 only when every step passed.
NOT covered: real hardware (UEFI firmware of a real PC, a real USB bridge, NVMe), BIOS boot of the installed disk, a source whose system sits on its data volume (the T7 case)."""
import json, os, re, shutil, socket, subprocess, sys, time

KEYS = {" ": "spc", "-": "minus", ".": "dot", "_": "shift-minus", "@": "shift-2"}
USER, PW = "qaadmin", "qa-scratch-1234"


class Guest:
    def __init__(self, w, name, drives, boot_vars):
        self.w, self.name = w, name
        self.sock = os.path.join(w, "mon.sock")
        if os.path.exists(self.sock):
            os.remove(self.sock)
        shutil.copy("/usr/share/OVMF/OVMF_VARS_4M.fd", os.path.join(w, boot_vars))
        self.serial = os.path.join(w, "serial-%s.log" % name)
        self.pid = os.path.join(w, "qemu-%s.pid" % name)
        args = ["qemu-system-x86_64", "-accel", "kvm", "-cpu", "host", "-m", "4096", "-smp", "2", "-display", "none", "-vga", "std", "-no-reboot",
                "-drive", "if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd", "-drive", "if=pflash,format=raw,file=" + os.path.join(w, boot_vars),
                "-device", "qemu-xhci", "-device", "usb-mouse", "-netdev", "user,id=n0", "-device", "virtio-net-pci,netdev=n0"] + drives + [
                "-serial", "file:" + self.serial, "-monitor", "unix:%s,server,nowait" % self.sock, "-pidfile", self.pid]
        self.p = subprocess.Popen(args, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        for _ in range(100):
            if os.path.exists(self.sock):
                break
            time.sleep(0.1)
        self.m = socket.socket(socket.AF_UNIX)
        self.m.connect(self.sock)
        self.m.settimeout(2)
        self.cmd("")

    def cmd(self, c, pause=0.25):
        try:
            self.m.sendall((c + "\n").encode())
        except OSError:
            return ""
        time.sleep(pause)
        try:
            return self.m.recv(65536).decode("latin1")
        except OSError:
            return ""

    def key(self, k):
        self.cmd("sendkey " + k, 0.25)

    def type(self, t):
        for ch in t:
            self.key(KEYS.get(ch, ("shift-" + ch.lower()) if ch.isupper() else ch))

    def click(self, x, y):
        self.cmd("mouse_move -3000 -3000"); self.cmd("mouse_move %d %d" % (x, y)); time.sleep(0.3)
        self.cmd("mouse_button 1", 0.15); self.cmd("mouse_button 0", 0.3)

    def shot(self, name):
        d = os.path.join(self.w, "shots"); os.makedirs(d, exist_ok=True)
        ppm, png = os.path.join(d, name + ".ppm"), os.path.join(d, name + ".png")
        self.cmd("screendump " + ppm, 1.0)
        subprocess.run("pnmtopng %s > %s" % (ppm, png), shell=True, stderr=subprocess.DEVNULL)
        os.remove(ppm)
        return " ".join(subprocess.run(["tesseract", png, "-", "--psm", "11"], capture_output=True, text=True).stdout.split())

    def log(self):
        try:
            return open(self.serial, "rb").read().decode("latin1")
        except OSError:
            return ""

    def wait_screen(self, name, want, secs):
        t0 = time.time()
        while time.time() - t0 < secs:
            txt = self.shot(name)
            if want.lower() in txt.lower():
                return txt
            time.sleep(3)
        return self.shot(name)

    def kill(self):
        try:
            os.kill(int(open(self.pid).read()), 15)   # exact PID, never a name match
        except (OSError, ValueError):
            pass
        time.sleep(2)


def main(argv):
    if len(argv) != 3:
        print(__doc__); return 2
    img, w = os.path.abspath(argv[1]), os.path.abspath(argv[2])
    os.makedirs(w, exist_ok=True)
    stick, disk2 = os.path.join(w, "stick.img"), os.path.join(w, "disk2.img")
    shutil.copyfile(img, stick)
    if os.path.exists(disk2):
        os.remove(disk2)
    subprocess.run(["truncate", "-s", "8G", disk2], check=True)
    res = {"date": time.strftime("%Y-%m-%d %H:%M:%S"), "image": img, "steps": []}

    def step(name, ok, detail=""):
        res["steps"].append({"step": name, "ok": bool(ok), "detail": detail[:900]})
        print(("PASS " if ok else "FAIL ") + name + (": " + detail[:200] if detail else ""))
        return ok

    g = Guest(w, "stick", ["-drive", "if=none,id=d0,file=%s,format=raw" % stick, "-device", "usb-storage,drive=d0,bootindex=0",
                            "-drive", "if=none,id=d1,file=%s,format=raw" % disk2, "-device", "virtio-blk-pci,drive=d1,serial=INSTTARGET1"], "vars-stick.fd")
    ok = True
    try:
        t = g.wait_screen("01-welcome", "create the administrator account", 120)
        ok &= step("the stick starts and shows the first-start account card", "create the administrator account" in t.lower())
        g.type(USER); g.key("tab"); g.type(PW); g.key("tab"); g.type(PW); g.key("ret")
        t = g.wait_screen("02-home", "qaadmin", 90)
        ok &= step("the first administrator is made and Home is drawn", "qaadmin" in t.lower())
        g.cmd("mouse_set 3")
        g.click(1115, 177); time.sleep(1)       # the time-zone card: Not now
        g.key("s"); time.sleep(3)
        g.click(165, 96); g.type("install"); time.sleep(1); g.click(94, 167); time.sleep(3)
        t = g.shot("03-install-page")
        ok &= step("Settings, Install to disk lists the blank second disk (vda) under Disks and names the stick (sda) only as the source", "disks" in t.lower() and "vda" in t.lower() and "copying from" in t.lower() and "/dev/sda" in t,   # OCR reads /dev/vda as "Idevivda"
                   t[t.lower().find("install to disk"):][:600])
        g.click(402, 204); time.sleep(4)
        t = g.shot("04-plan-dialog")
        ok &= step("the plan dialog names the disk, says ERASE and asks for the typed name and size",
                   "erase" in t.lower() and "type the drive name (vda)" in t.lower() and "type its size" in t.lower(), t[:700])
        m = re.search(r"Type its size \(([0-9.]+ ?[KMGT]?B)\)", t)
        size = m.group(1) if m else "8.6 GB"
        g.click(640, 496); g.type("vda"); g.click(640, 563); g.type(size); g.click(840, 619)
        t = g.wait_screen("05-installed", "self-check", 90)
        ok &= step("the install finishes and the self-check line is shown",
                   "installed on /dev/vda" in t and "self-check passed" in t.lower(), t[t.lower().find("iyakki is installed"):][:900])
        ok &= step("the self-check names the install record, the system on the boot volume and the data partition of the new disk",
                   all(s in t for s in ("boot/iyakki-disk.txt", "boot/root.sfs", "PARTUUID")) and "GPT, both copies valid" in t)
        g.kill()
        shutil.copy(os.path.join(w, "serial-stick.log"), os.path.join(w, "serial-stick.keep.log"))
        res["partition_table"] = subprocess.run(["sfdisk", "-d", disk2], capture_output=True, text=True).stdout
        ok &= step("the installed disk has GPT with IYAKKI-BIOS, IYAKKI-BOOT, IYAKKI-DATA", all(s in res["partition_table"] for s in ("IYAKKI-BIOS", "IYAKKI-BOOT", "IYAKKI-DATA")))
        # second disk ALONE (the stick is not attached)
        for n in (1, 2):
            g = Guest(w, "alone-%d" % n, ["-drive", "if=none,id=d1,file=%s,format=raw" % disk2, "-device", "virtio-blk-pci,drive=d1,bootindex=0"], "vars-alone.fd")
            want = "create the administrator account" if n == 1 else "an os for agents"
            t = g.wait_screen("06-alone-%d" % n, want, 120)
            lg = g.log()
            ok &= step("alone start %d: the loader and the first stage take the new disk's own volumes" % n,
                       "root boot/root.sfs mounted" in lg and "switching root" in lg and "persistent volume vda3 mounted" in lg,
                       "\n".join(l for l in lg.splitlines() if "stage1:" in l or "persistent volume" in l)[:900])
            ok &= step("alone start %d shows %s" % (n, "the first-start account card" if n == 1 else "the sign-in card (the account was kept)"), want in t.lower())
            if n == 1:
                ok &= step("alone start 1: the first start formatted the install record's data partition", "not a data volume yet" in lg)
                g.type(USER); g.key("tab"); g.type(PW); g.key("tab"); g.type(PW); g.key("ret")
                t = g.wait_screen("07-alone-home", "qaadmin", 90)
                ok &= step("alone start 1: the account is made on the new disk", "qaadmin" in t.lower())
                g.cmd("mouse_set 3")
                g.click(1115, 177); time.sleep(1); g.click(1173, 40); time.sleep(2)
                g.click(1122, 198)                  # Power off in the power card: a clean shutdown flushes the data volume
                for _ in range(40):
                    if g.p.poll() is not None:
                        break
                    time.sleep(1)
                ok &= step("alone start 1: Power off from the screen ends the guest", g.p.poll() is not None)
                if g.p.poll() is None:
                    g.kill()
            else:
                g.kill()
    finally:
        try:
            g.kill()
        except Exception:
            pass
    res["ok"] = bool(ok)
    json.dump(res, open(os.path.join(w, "proof.json"), "w"), indent=1)
    print("RESULT", "PASS" if ok else "FAIL")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
