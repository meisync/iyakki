#!/usr/bin/env python3
"""QEMU session proof of Settings pages, first run, sign-out, sign-in, lock and the Devices popover on the LEAN image (written 2026-12-11, lane alpha.17/test-lane-f).
One boot, one guest, driven only through the QEMU monitor (sendkey, usb-mouse clicks, screendump) and read back by OCR (tesseract) and by pixel colour:

    lean-settings-session-proof.py LEAN_IMAGE.img WORKDIR

Steps, each one PASS/FAIL line: first-start account card and Home; the time-zone card (Not now); Settings, Time: Choose zone popup (search, regions, UTC offsets), a typed search and
a pick, the clock showing the new zone; Detect automatically + Detect now against the real internet of the guest (user-mode network); Firewall found by the search box (group heading),
Remote desktop card menu opened with its three dots and closed by Esc without leaving the page; the left list collapsed to the icon rail and shown again; Vault and Host name pages;
Appearance, Wallpaper = Dusk (chip in the row, Home turns orange, bars stay readable); the Devices popover (F8); the sign-out prompt (Esc stays, Enter signs out); the sign-in card
(wrong password refused, right one signs in and the wallpaper is kept); the lock screen (Super+L) with the wallpaper behind it and an unlock.
The image is COPIED and grown to 8 GB first (the shipped 607 MB file has a 1 MB data partition; see KI-7980). Needs qemu-system-x86_64 (KVM), OVMF, tesseract, pnmtopng, Pillow.
One QEMU at a time, 4 GB guest. The scratch account exists only in the guest. Evidence: WORKDIR/shots/*.png, serial-run.log, proof.json. Exit 0 only when every step passed.
NOT covered: real hardware, a Wi-Fi card, a touch screen, the narrow-pane rail start, a screen reader."""
import importlib.util, json, os, re, shutil, subprocess, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("laneb", os.path.join(HERE, "lean-install-second-disk-proof.py"))
laneb = importlib.util.module_from_spec(spec)
spec.loader.exec_module(laneb)
USER, PW = laneb.USER, laneb.PW


def pixel(png, x, y):
    from PIL import Image
    return Image.open(png).convert("RGB").getpixel((x, y))


def crop_ocr(png, box, scale=2):
    """OCR of one region of a screendump, enlarged (small text on a busy overlay reads badly in a whole-screen pass)."""
    from PIL import Image
    im = Image.open(png).convert("RGB").crop(box)
    im = im.resize((im.width * scale, im.height * scale))
    out = png[:-4] + "-crop.png"
    im.save(out)
    return " ".join(subprocess.run(["tesseract", out, "-", "--psm", "6"], capture_output=True, text=True).stdout.split())


def main(argv):
    if len(argv) != 3:
        print(__doc__); return 2
    img, w = os.path.abspath(argv[1]), os.path.abspath(argv[2])
    os.makedirs(w, exist_ok=True)
    stick = os.path.join(w, "stick.img")
    shutil.copyfile(img, stick)
    subprocess.run(["truncate", "-s", "8G", stick], check=True)
    res = {"date": time.strftime("%Y-%m-%d %H:%M:%S"), "image": img, "steps": []}
    shots = os.path.join(w, "shots")

    def step(name, ok, detail=""):
        res["steps"].append({"step": name, "ok": bool(ok), "detail": detail[:900]})
        print(("PASS " if ok else "FAIL ") + name + (": " + detail[:240] if detail else ""), flush=True)
        return ok

    g = laneb.Guest(w, "run", ["-drive", "if=none,id=d0,file=%s,format=raw" % stick, "-device", "usb-storage,drive=d0,bootindex=0"], "vars-run.fd")
    ok = True
    low = lambda t: " ".join(t.lower().split())
    try:
        t = g.wait_screen("01-welcome", "create the administrator account", 120)
        ok &= step("first start: the account card is shown", "create the administrator account" in low(t))
        g.cmd("mouse_set 3")
        g.type(USER); g.key("tab"); g.type(PW); g.key("tab"); g.type(PW); g.key("ret")
        t = g.wait_screen("02-home", "qaadmin", 90)
        ok &= step("first start: the account is made and Home is drawn", "qaadmin" in low(t) and "talk to the" in low(t))
        t = low(g.wait_screen("02b-home-card", "choose in settings", 45))
        ok &= step("Home asks 'Set the time zone from the network?' with its four buttons",
                   "set the time zone from the network" in t and "detect automatically" in t and "choose in settings" in t and "not now" in t, t[:300])
        home_default = pixel(os.path.join(shots, "02b-home-card.png"), 900, 600)
        g.click(1115, 177); time.sleep(2)
        t = low(g.shot("03-not-now"))
        ok &= step("Not now: the card says the zone stays as it is", "time zone stays as it is" in t, t[t.find("the time zone stays"):][:120])
        # Settings, Time
        g.key("s"); time.sleep(3)
        g.click(65, 492); time.sleep(3)
        t = low(g.shot("04-time-page"))
        ok &= step("Settings, Time: the page lists the zone, the network time and the Time zone rows",
                   all(s in t for s in ("date and time", "network time", "choose zone", "detect now")) and "machine's own" in t, t[:300])
        g.click(700, 617); time.sleep(3)
        t = g.shot("05-choose-zone")
        ok &= step("Choose zone opens a popup with a search box, region headings and UTC offsets",
                   "choose zone" in low(t) and "africa" in low(t) and "africa/cairo" in low(t) and "utc+02:00" in low(t), t[:300])
        g.type("kolkata"); time.sleep(2)
        t = g.shot("06-zone-search")
        ok &= step("typing in the popup's search narrows the list to Asia/Kolkata", "asia/kolkata" in low(t) and "africa/cairo" not in low(t), t[:300])
        g.click(760, 190); time.sleep(3)
        t = low(g.shot("07-zone-set"))
        ok &= step("picking it sets the zone: the line says so and the clock shows IST (UTC+0530)",
                   "time zone: asia/kolkata (fixed)" in t and bool(re.search(r"ist \(utc\W*0530\)", t)), t[:200])
        g.click(1207, 662); time.sleep(4)            # Detect automatically on
        g.click(700, 697); time.sleep(1)             # Detect now
        busy = low(g.shot("08-detect-busy"))
        t = ""
        for _ in range(12):
            t = low(g.shot("09-detect-result"))
            if "time zone set to" in t or "could not detect" in t:
                break
            time.sleep(2)
        m = re.search(r"time zone set to ([a-z_]+/[a-z_]+) \(from ([a-z.]+)\)", t)
        res["detect_busy_text"] = busy[:200]
        ok &= step("Detect now ends in ONE short line from a real lookup (guest has the internet)", bool(m), (m.group(0) if m else t[:300]))
        # Firewall through the search box
        g.click(165, 96); g.type("wall"); time.sleep(2)
        t = g.shot("10-filter-wall")
        ok &= step("the search box 'wall' shows group headings above the matches and hides the rest",
                   "look and screen" in low(t) and "network and sharing" in low(t) and "appearance" in low(t) and "firewall" in low(t) and "shared folders" in low(t)
                   and "of 82 pages" in low(t) and "host name" not in low(t), t[:300])
        g.click(75, 188); time.sleep(3)
        t = low(g.shot("11-firewall"))
        ok &= step("Firewall page: FIREWALL ON and the Remote desktop card", "firewall on" in t and "remote desktop" in t and "browsers on your local network" in t, t[:300])
        g.click(1254, 220); time.sleep(2)
        t = low(g.shot("12-firewall-menu"))
        ok &= step("the card's three dots open its menu (Remove)", "remove" in t)
        g.key("esc"); time.sleep(2)
        t = low(g.shot("13-firewall-esc"))
        ok &= step("Esc closes only the menu: Remove is gone and the Firewall page stays", "remove" not in t and "firewall on" in t and "remote desktop" in t)
        g.click(283, 96); time.sleep(1)               # Clear
        # icon rail
        g.click(165, 61); time.sleep(2)
        t = low(g.shot("14-rail"))
        ok &= step("the button above the list collapses it to an icon rail (no page names)", "check-ups" not in t and "host name" not in t and "firewall on" in t, t[:200])
        g.click(30, 61); time.sleep(2)
        t = low(g.shot("15-rail-back"))
        ok &= step("the same button shows the names again", "check-ups" in t and "collapse the list" in t)
        g.click(65, 257); time.sleep(3)
        t = low(g.shot("16-vault"))
        ok &= step("Vault page: System vault Unlocked, New secret, 'No secrets yet'", "system vault" in t and "unlocked" in t and "new secret" in t and "no secrets yet" in t, t[:200])
        g.click(85, 466); time.sleep(3)
        t = low(g.shot("17-hostname"))
        ok &= step("Host name page shows the name in use (iyakki), the rules and 'Kept for next boots'",
                   "host name now" in t and "iyakki" in t and "lower-case letters" in t and "kept for next boots" in t, t[:300])
        # Appearance, wallpaper
        g.click(89, 651); time.sleep(3)
        g.click(1190, 274); time.sleep(2)
        t = low(g.shot("18-wallpaper-options"))
        ok &= step("Appearance, Wallpaper opens its options under the row (Theme default, Daylight, Dusk, Meadow, Slate, Pick an image)",
                   all(s in t for s in ("theme default", "daylight", "dusk", "meadow", "slate", "pick an image")), t[:300])
        g.click(400, 395); time.sleep(3)
        t = low(g.shot("19-wallpaper-dusk"))
        ok &= step("choosing Dusk says 'Background: Dusk.' and the row shows Dusk", "background: dusk" in t and "dusk" in t, t[:200])
        # Devices popover
        g.key("f8"); time.sleep(2)
        t = g.shot("20-devices") + " " + crop_ocr(os.path.join(shots, "20-devices.png"), (820, 50, 1270, 400))
        ok &= step("the Devices popover (F8) lists Ethernet with the host name and address, a Wi-Fi row that says why it is red, Display, Keyboard and pointer, Storage and Driver help",
                   all(s in low(t) for s in ("devices", "ethernet", "host name iyakki", "10.0.2.15", "no wi-fi interface found", "display", "1280x800", "keyboard and pointer", "storage", "driver help")), t[:400])
        g.key("esc"); time.sleep(1)
        # Home with the wallpaper
        g.click(875, 20); time.sleep(3)
        t = g.shot("21-home-dusk")
        p = pixel(os.path.join(shots, "21-home-dusk.png"), 900, 600)
        ok &= step("Home shows the Dusk wallpaper (the pixel under the launcher turned warm) with the bars still readable",
                   p[0] > 150 and p[0] > home_default[0] + 100 and "qaadmin" in low(t) and "settings" in low(t), "pixel %s before %s; %s" % (p, home_default, t[:120]))
        # sign out prompt
        g.key("o"); time.sleep(3)
        t = low(g.shot("22-signout-prompt"))
        ok &= step("the sign-out prompt says what happens and offers Sign out and Stay", "sign out?" in t and "open apps close and the vault locks" in t and "stay" in t, t[:200])
        g.key("esc"); time.sleep(2)
        t = low(g.shot("23-stayed"))
        ok &= step("Esc keeps the person signed in on Home", "qaadmin" in low(t) and "sign out?" not in t)
        g.key("o"); time.sleep(2); g.key("ret"); time.sleep(5)
        t = low(g.shot("24-signin-card"))
        ok &= step("Enter signs out: the sign-in card shows with the user name kept", "an os for agents" in t and bool(re.search(r"[qg]aadmin", t)), t[:200])
        g.type("wrongpass99"); g.key("ret"); time.sleep(4)
        t = low(g.shot("25-wrong-password"))
        ok &= step("a wrong password is refused with 'invalid username or password'", "invalid username or password" in t)
        g.type(PW); g.key("ret"); time.sleep(15)
        t = g.shot("26-signed-in-again")
        p = pixel(os.path.join(shots, "26-signed-in-again.png"), 900, 600)
        ok &= step("the right password signs in again and the account's wallpaper is applied (Dusk)", "qaadmin" in low(t) and p[0] > 150, "pixel %s; %s" % (p, t[:100]))
        # lock screen
        g.key("meta_l-l"); time.sleep(3)
        t = g.shot("27-locked")
        p = pixel(os.path.join(shots, "27-locked.png"), 900, 600)
        ok &= step("Super+L locks: 'Locked qaadmin', 'Your apps and runs are still going' over the Dusk wallpaper",
                   "locked" in low(t) and "qaadmin" in low(t) and "still going" in low(t) and p[0] > 150, "pixel %s; %s" % (p, t[:160]))
        g.type(PW); g.key("ret"); time.sleep(6)
        t = low(g.shot("28-unlocked"))
        ok &= step("the right password unlocks back to Home", "talk to the" in t and "locked" not in t)
        lg = g.log()
        res["serial_has_panic"] = bool(re.search(r"kernel panic|thread '.*' panicked|panicked at", lg, re.I))
        ok &= step("the serial log has no panic", not res["serial_has_panic"])
    finally:
        g.kill()
    res["ok"] = bool(ok)
    json.dump(res, open(os.path.join(w, "proof.json"), "w"), indent=1)
    print("RESULT", "PASS" if ok else "FAIL")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
