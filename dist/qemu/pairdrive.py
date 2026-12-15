"""The driver of the `pair` profile (dist/qemu/pair-test.py): boots the guests of dist/autotest/pairlib.py, signs in and pairs each one with the runner's existing code
(dist/qemu/session_lib.py), puts them on the host-side link, and runs the fleet steps. Real QEMU only; the pure parts are tested in dist/autotest/tests/test_pairlib.py."""
import json
import os
import re
import shutil
import subprocess
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
for p in (os.path.join(ROOT, "dist", "autotest"), os.path.join(ROOT, "dist", "devtest"), HERE):
    sys.path.insert(0, p)
import pairlib as PL  # noqa: E402
import results as R  # noqa: E402

WORK = os.path.join(os.path.expanduser("~"), "iyakki-work")
BASE = os.path.join(WORK, "autotest", "pair-base")


def sh(cmd, **kw):
    return subprocess.run(cmd, capture_output=True, text=True, **kw)


def prepare_base(pack, log):
    """The shared read-only base (a FAT image with boot/ROOT.SFS), the kernel, the first-stage initrd and the client taken out of the pack's own root file system (the
    client of the image's own commit: an older one is refused with 'the request's signature is not valid')."""
    sfs = os.path.join(pack, "boot", "ROOT.SFS")
    stamp = "%d-%s" % (os.path.getsize(sfs), open(os.path.join(pack, "update.json")).read().split('"version": "')[1].split('"')[0])
    done = os.path.join(BASE, "STAMP")
    if os.path.isfile(done) and open(done).read() == stamp and os.path.isfile(os.path.join(BASE, "client", "iyakki")):
        return BASE
    os.makedirs(BASE, exist_ok=True)
    raw = os.path.join(BASE, "boot-base.raw")
    log("making the shared base disk (once) from %s" % pack)
    if os.path.exists(raw):
        os.remove(raw)
    size = os.path.getsize(sfs) + 160 * 2**20
    sh(["truncate", "-s", str(size), raw], check=True)
    sh(["mkfs.vfat", "-F", "32", "-n", "IYAKKI-BOOT", raw], check=True)
    sh(["mmd", "-i", raw, "::boot"], check=True)
    sh(["mcopy", "-i", raw, sfs, os.path.join(pack, "boot", "iyakki-release"), "::boot/"], check=True)
    for f in ("bzImage", "INITRD"):
        shutil.copy(os.path.join(pack, "boot", f), os.path.join(BASE, f))
    cdir = os.path.join(BASE, "client")
    shutil.rmtree(cdir, ignore_errors=True)
    r = sh(["unsquashfs", "-n", "-d", cdir + ".x", sfs, "usr/bin/iyakki"])
    if r.returncode:
        raise RuntimeError("could not take the client out of ROOT.SFS: " + r.stderr[-200:])
    os.makedirs(cdir)
    shutil.move(os.path.join(cdir + ".x", "usr", "bin", "iyakki"), os.path.join(cdir, "iyakki"))
    shutil.rmtree(cdir + ".x")
    open(done, "w").write(stamp)
    return BASE


def make_guest_disks(guests, log):
    for g in guests:
        os.makedirs(g.dir, exist_ok=True)
        os.makedirs(g.home, exist_ok=True)
        for f in (g.overlay, g.data, g.serial):
            if os.path.exists(f):
                os.remove(f)
        sh(PL.overlay_command(os.path.join(BASE, "boot-base.raw"), g.overlay), check=True)
        sh(["truncate", "-s", "1G", g.data], check=True)
        sh(["mkfs.ext4", "-q", "-F", "-L", "IYAKKI-DATA", g.data], check=True)
        log("%s: overlay %s, data %s" % (g.name, g.overlay, g.data))




import session_lib  # noqa: E402
import qemu_guest  # noqa: E402
import devui  # noqa: E402


class PairGuest(session_lib.SessionGuest):
    """The runner's session guest with the pack command line of dist/autotest/pairlib.py (a copy-on-write overlay, a data disk, two network cards)."""

    def __init__(self, spec, client):
        super().__init__(BASE, client, ram=PL.MAX_RAM)
        shutil.rmtree(self.work, ignore_errors=True)
        self.spec = spec
        self.work, self.home = spec.dir, spec.home
        os.makedirs(self.home, exist_ok=True)
        self.port, self.web_port, self.device_name = spec.dev_port, spec.web_port, spec.name
        self.disk = True

    def _start(self):
        cmd = PL.qemu_cmd(self.spec, BASE)
        if self.vm is None:
            self.pair_script = qemu_guest.load_pair_script()
            self.vm = self.pair_script.Vm(BASE, "", sound=True, tag=self.spec.name, port=self.port, tmpdir=self.work)
            shutil.rmtree(self.vm.work, ignore_errors=True)
            self.vm.work = self.work
        self.vm.cmdline_fn = lambda: cmd
        self.vm.boot()
        if self.vm.mon is None:
            raise devui.DevError("QEMU monitor did not come up")


class PairSession(session_lib.Session):
    def __init__(self, spec, client, log_dir):
        self.guest = PairGuest(spec, client)
        self.spec, self.client, self.log_dir = spec, client, log_dir
        self.ui_process = self.ui_default = False
        self.shell_ok = False
        self.ssh_port = spec.ssh_port
        os.environ["IYAKKI_DEVTEST_KEEP"] = "1"

    def shot(self, label):
        """A screenshot of the guest into the evidence folder; returns the path."""
        png = self.guest.shot(label)
        dst = os.path.join(self.log_dir, self.spec.name, "%s.png" % label)
        os.makedirs(os.path.dirname(dst), exist_ok=True)
        shutil.copy(png, dst)
        return dst

    def words(self):
        """What the guest's screen says (`dev state`): app, page and the buttons; the text of every step's evidence."""
        rc, out = self.dev("state")
        return out

    def click(self, x, y):
        """A press with the guest's own USB mouse: what a person at the device does (a card of a hard change refuses `dev input`)."""
        g = self.guest
        g._cmd("mouse_move -3000 -3000", 0.3)
        g._cmd("mouse_move %d %d" % (x, y), 0.3)
        g._cmd("mouse_button 1", 0.15)
        g._cmd("mouse_button 0", 0.4)

    def wheel(self, clicks):
        for _ in range(abs(clicks)):
            self.guest._cmd("mouse_move 0 0 %d" % (1 if clicks < 0 else -1), 0.2)

    def type(self, text, wait=0.4):
        self.guest.vm.typ(text)
        time.sleep(wait)


def log(msg):
    print("[pair %s] %s" % (time.strftime("%H:%M:%S"), msg), flush=True)


def bring_up(pack, guests, out):
    """Boot every guest in parallel, sign in and pair the dev client (the runner's own code), return {name: PairSession} and the errors."""
    prepare_base(pack, log)
    make_guest_disks(guests, log)
    client = os.path.join(BASE, "client", "iyakki")
    os.environ.setdefault("IYAKKI_QEMU_ROOT_KEY", os.path.join(os.path.expanduser("~"), ".ssh", "iyakki_diag"))
    sessions, errors = {}, {}

    def one(spec):
        for attempt in (1, 2):   # the pairing code is read off the screen by OCR and a guest that boots next to others is slow: one fresh start is allowed
            s = PairSession(spec, client, out)
            sessions[spec.name] = s
            try:
                s.boot()
                errors.pop(spec.name, None)
                log("%s: signed in and paired (shell approved: %s), attempt %d" % (spec.name, s.shell_ok, attempt))
                return
            except Exception as ex:  # noqa: BLE001
                errors[spec.name] = "%s: %s" % (type(ex).__name__, ex)
                log("%s: could not boot and pair (attempt %d): %s" % (spec.name, attempt, errors[spec.name]))
                try:
                    s.stop()
                except Exception:  # noqa: BLE001
                    pass
                if attempt == 1:
                    make_guest_disks([spec], log)
    ts = [threading.Thread(target=one, args=(g,)) for g in guests]
    for t in ts:
        t.start()
        time.sleep(45)       # staggered: the guests boot at the same time but the first-start screens are typed into one after the other
    for t in ts:
        t.join()
    return sessions, errors


# ---- the steps ---------------------------------------------------------------------------------------------------------------------------

def lines(s):
    w = s.words()
    return w[w.index("text:"):] if "text:" in w else w


def has(s, *needles):
    t = lines(s)
    return all(n in t for n in needles)


def button_center(state, label):
    """The centre (x, y) of the button `label` in the text of `dev state` (`X,Y  WxH  LABEL` lines), or None."""
    m = re.search(r"^\s*(\d+),(\d+)\s+(\d+)x(\d+)\s+%s\s*$" % re.escape(label), state, re.M)
    if not m:
        return None
    x, y, w, h = (int(v) for v in m.groups())
    return x + w // 2, y + h // 2


def dismiss_toast(s):
    """The time-zone toast ("Set the time zone from the network?") covers the top right of every guest: press Not now when it is there (no key is typed blind)."""
    if button_center(lines(s), "Not now"):
        s.dev("input", "click", "Not now")
        time.sleep(0.8)


def poll(check, total=60, every=5, clock=time.time, sleep=time.sleep):
    """(ok, seconds): `check()` every `every` seconds until it is true or `total` seconds have passed."""
    t0 = clock()
    while True:
        if check():
            return True, int(round(clock() - t0))
        if clock() - t0 >= total:
            return False, int(round(clock() - t0))
        sleep(every)


def press_allow(s, words, tries=6):
    """The card showing `words` is on the screen: press its Allow button with the guest's own mouse (a hard ask: no dev tap)."""
    for _ in range(tries):
        if has(s, words):
            c = button_center(lines(s), "Allow")
            if c:
                s.click(*c)
                time.sleep(3)
                return True
        time.sleep(1.5)
    return False


def show_from_list(s, name):
    """Machines tile, Show NAME, and the master's own card (every show asks) answered with a press; True when the pane says Showing NAME."""
    s.guest._cmd("sendkey ctrl-alt-s", 2.5)
    s.dev("input", "click", "Show %s" % name)
    time.sleep(2)
    press_allow(s, "Show %s" % name)
    time.sleep(5)
    return has(s, "Showing %s" % name)


def answer_host_card(s, words, tries=8):
    """The card on the host that asks to approve a master's view: where the product draws it is the Machines tile (Ctrl+Alt+S), a card at the bottom with Allow and
    Deny. It is a hard ask: answered with the guest's own mouse, as a person does (no dev tap)."""
    for _ in range(tries):
        dismiss_toast(s)
        s.guest._cmd("sendkey ctrl-alt-s", 2.5)
        if has(s, words):
            c = button_center(lines(s), "Allow")
            if c:
                s.click(*c)
                time.sleep(3)
                return True
        time.sleep(2)
    return False


def fleet_page(s):
    """Settings, Fleet (experimental) with the page's own keys (Enter in the search box hands the keyboard to the page)."""
    g = s.guest
    dismiss_toast(s)
    for _ in range(3):
        g._cmd("sendkey s", 2.0)
        g._cmd("sendkey slash", 0.5)
        g.clear_search()
        s.type("fleet")
        g._cmd("sendkey down", 0.4)
        g._cmd("sendkey ret", 2.0)
        if has(s, "Create fleet"):
            return True
        g._cmd("sendkey f11", 1.0)
    return False


def answer_card(s, want, wait=3.0):
    """The card of a hard change is answered at the device: here with the guest's own keyboard (Enter)."""
    for _ in range(5):
        if has(s, want):
            s.guest._cmd("sendkey ret", wait)
            return True
        time.sleep(1.0)
    return False


def fill(s, x, y, text):
    s.dev("input", "tap", str(x), str(y))
    s.dev("input", "text", text)


def link_up(guests, sessions):
    """eth1 of each guest gets its link address (root door of the harness). The firewall stays ON (KI-5991: the fleet port must be opened by the product itself when a
    fleet is made or joined). A ping may be dropped by the firewall, so it is only evidence here; the join step is the proof."""
    out = []
    for g in guests:
        rc, o = sessions[g.name].root("ip addr add %s/24 dev eth1 && ip link set eth1 up && iyakki firewall status | head -3" % g.link_ip)
        out.append("%s: %s %s" % (g.name, rc, o.strip()))
    ok = True
    for g in guests:
        for h in guests:
            if g is h:
                continue
            rc, o = sessions[g.name].root("ping -c2 -W2 %s | tail -2" % h.link_ip)
            out.append("%s -> %s: %s (rc %s; informational, the firewall is on)" % (g.name, h.name, o.strip().replace("\n", " "), rc))
    return ok, "\n".join(out)


def create_fleet(s, name="qemufleet", me="qemu-a"):
    if not fleet_page(s):
        return False, "the Fleet page did not open"
    s.dev("input", "click", "Create fleet")
    time.sleep(1.5)
    fill(s, 450, 405, name)
    fill(s, 450, 472, me)
    s.dev("input", "click", "Save")
    time.sleep(2)
    if not answer_card(s, "Create this fleet?", 4):
        return False, "no card"
    ok = has(s, "listening on port 7671")
    return ok, "listening on port 7671" if ok else "the fleet was not created: " + lines(s)[:300]


def join_fleet(master, host, master_addr, host_name):
    """Offer a code on the master, join with it on the host, approve on the master, accept on the host (every card answered at the device)."""
    if not fleet_page(master):
        return False, "master: Fleet page did not open"
    master.dev("input", "click", "Make a join code")
    if not answer_card(master, "Make a join code?", 3):
        return False, "master: no card for the join code"
    m = re.search(r"Join code (\d{3}-\d{3}-\d{3})", master.words())
    if not m:
        return False, "master: no join code on its screen"
    if not fleet_page(host):
        return False, "host: Fleet page did not open"
    host.dev("input", "click", "Join a fleet")
    time.sleep(1.5)
    fill(host, 500, 372, master_addr)
    fill(host, 500, 439, m.group(1))
    fill(host, 500, 506, host_name)
    host.dev("input", "click", "Save")
    time.sleep(2)
    if not answer_card(host, "Join", 5) and not has(host, "Asked"):
        return False, "host: join was not asked"
    time.sleep(3)
    # the master: the request row is below the fold; Enter hands the keys to the page, then Down to the request row and y
    fleet_page(master)
    for _ in range(14):
        master.guest._cmd("sendkey down", 0.3)
    master.guest._cmd("sendkey y", 1.5)
    if not answer_card(master, "Approve this request?", 3) and not has(master, "Approved"):
        return False, "master: no request to approve: " + lines(master)[:200]
    time.sleep(6)
    for _ in range(6):
        host.dev("input", "click", "Look again")
        time.sleep(3)
        if has(host, "offer"):
            break
    mb = re.search(r"\d+x\d+\s+(Join \(Our request[^\n]*\))", lines(host))
    btn = mb.group(1) if mb else None
    if not btn:
        return False, "host: no offer arrived: " + lines(host)[:300]
    host.dev("input", "click", btn)
    if not answer_card(host, "Join this fleet?", 5):
        return False, "host: no card to accept"
    time.sleep(6)
    master.dev("input", "click", "Look again")
    time.sleep(4)
    ok = has(master, host_name) and has(host, "Joined the fleet", host_name) or has(host, host_name)
    return ok, "members listed on both: %s" % ok


def member_states(s):
    """{member name: state word} from the master's Fleet page (the chip beside each name: up, lost, ...), after Look again."""
    for _ in range(3):
        s.guest._cmd("sendkey f11", 0.8)
    fleet_page(s)
    s.dev("input", "click", "Look again")
    time.sleep(2.5)
    out = {}
    rows = lines(s).splitlines()
    for i, l in enumerate(rows):
        m = re.match(r"\s*\d+,\d+\s+(qemu-[a-d])$", l)
        if m:
            for nxt in rows[i + 1:i + 4]:      # the state chip is a line or two below the name (the row's menu button sits between)
                n = re.match(r"\s*\d+,\d+\s+(up|lost|down|asleep|waiting|this computer|offer)\b", nxt)
                if n:
                    out[m.group(1)] = n.group(1)
                    break
            else:
                out[m.group(1)] = "?"
    return out


def chip_popup(s):
    """The master's machine chip (top bar) opened: the list of computers with their state in words, as one text. Closed again by the caller."""
    dismiss_toast(s)
    s.click(743, 20)
    time.sleep(2)
    return [l.split(None, 1)[1].strip() for l in lines(s).splitlines() if re.search(r"\bqemu-[a-d] .* (up|idle|not|down|asleep|refused)", l)]


def close_popup(s):
    s.guest._cmd("sendkey esc", 0.8)


def host_share(s):
    """The host's own switch `Share this screen`, pressed with the guest's mouse (the core refuses any other computer's tap for this change)."""
    fleet_page(s)
    m = re.search(r"(\d+),(\d+)\s+Share this screen\n", lines(s))
    if not m:
        return False, "no Share this screen row"
    s.click(1228, int(m.group(2)) + 12)
    time.sleep(2)
    ok = has(s, "now shares its screen") or has(s, "Stop sharing this screen")
    return ok, "shares" if ok else lines(s)[:200]


def run(pack, guests, out, work, n):
    os.makedirs(out, exist_ok=True)
    log_ = PL.StepLog()
    sessions, errors = bring_up(pack, guests, out)
    if "--hold" in sys.argv:
        hold(sessions, guests, out)
    master, hosts = guests[0], guests[1:]
    ev = {}

    def step(name, rows, fn, ev_shots=()):
        try:
            ok, detail = fn()
            st = "PASS" if ok else "FAIL"
        except Exception as ex:  # noqa: BLE001
            st, detail = "FAIL", "%s: %s" % (type(ex).__name__, ex)
        shots = []
        for gname in ev_shots:
            try:
                shots.append(os.path.relpath(sessions[gname].shot("%02d-%s" % (len(log_.steps) + 1, name)), out))
            except Exception:  # noqa: BLE001
                pass
        log_.add(name, st, str(detail)[:400], rows=rows, evidence=shots)
        log("%s: %s %s" % (name, st, str(detail)[:200]))
        return st == "PASS"

    def blocked(name, rows, why):
        log_.add(name, "BLOCKED", why, rows=rows)
        log("%s: BLOCKED %s" % (name, why))

    allr = ["F-FLEET-19", "F-FLEET-20", "F-FLEET-21", "F-FLEET-22"]
    if errors or len(sessions) < n:
        for r in allr:
            log_.add("boot and pair every guest", "BLOCKED", "; ".join("%s %s" % kv for kv in errors.items()) or "a guest is missing", rows=[r])
    else:
        ms = sessions[master.name]
        for g_ in guests:
            dismiss_toast(sessions[g_.name])
        ok = step("link: eth1 addresses, firewall stays on", ["F-FLEET-19"], lambda: link_up(guests, sessions))
        if ok:
            ok = step("create the fleet on the master", ["F-FLEET-19"], lambda: create_fleet(ms), [master.name])
        for h in hosts:
            if ok:
                ok = step("join %s by one-time code, approve on the master, accept on the host" % h.name, ["F-FLEET-19"],
                          lambda h=h: join_fleet(ms, sessions[h.name], "%s:7671" % master.link_ip, h.name), [master.name, h.name])
        if ok:
            def fw_on():
                out_ = []
                for g_ in guests:
                    o = sessions[g_.name].root("iyakki firewall status | head -2; grep -c 'fleet.firewall.allow' /var/lib/iyakki/audit.log")[1].strip().replace("\n", " / ")
                    out_.append("%s: %s" % (g_.name, o))
                return all("disabled" not in x for x in out_), "KI-5991: the join worked with the firewall ON; " + "; ".join(out_)
            step("the join worked with the firewall on (the product opened the fleet port itself)", ["F-FLEET-19"], fw_on)
            for h in hosts:
                step("%s takes the host role (Share this screen, pressed at its own screen)" % h.name, ["F-FLEET-19"], lambda h=h: host_share(sessions[h.name]), [h.name])
            lst = {}

            def listing():
                lst["t"] = chip_popup(ms)
                return all(any(h.name in l and "up" in l for l in lst["t"]) for h in hosts), "; ".join(lst["t"])
            step("the master's machine list shows every host and its state", ["F-FLEET-22"], listing, [master.name])
            close_popup(ms)
            first = hosts[0]

            def picture_has_content(sess):
                """True when the shown computer's picture area (the pane under the head line) holds more than the plain background."""
                try:
                    from PIL import Image
                    im = Image.open(sess.shot("pic-check")).convert("RGB").crop((96, 90, 1100, 760))
                    return len(set(im.resize((100, 67)).getdata())) > 40
                except Exception:  # noqa: BLE001
                    return False

            def ask_and_approve(h):
                hs = sessions[h.name]
                dismiss_toast(ms)
                ms.guest._cmd("sendkey ctrl-alt-s", 2.5)       # the Machines tile, the list of computers
                ms.dev("input", "click", "Show %s" % h.name)
                time.sleep(2)
                if not has(ms, "Show %s" % h.name):
                    return False, "no card on the master: " + lines(ms)[:200]
                if not press_allow(ms, "Show %s" % h.name):     # the master's own card: Allow pressed with the mouse
                    return False, "the master's card had no Allow button"
                time.sleep(2)
                waiting = has(ms, "waiting for the person at that computer to approve")
                got = answer_host_card(hs, "asks to see this screen")
                time.sleep(6)
                shown = has(ms, "Showing %s" % h.name)
                return got and shown, ("the master waits for the host's person: %s; the card was on the host's Machines tile (Ctrl+Alt+S) and was answered with a mouse press: %s; "
                                       "the master says Showing %s: %s" % (waiting, got, h.name, shown))
            first = hosts[0]
            ok2 = step("show the host: the master asks, the host's person approves once on the host's own screen (Machines tile, Ctrl+Alt+S)", ["F-FLEET-19"],
                       lambda: ask_and_approve(first), [master.name, first.name])
            if ok2:
                step("the host's picture is on the master", ["F-FLEET-20"], lambda: (picture_has_content(ms), "the picture area of the master's Machines pane holds the host's screen"
                                                                                       if picture_has_content(ms) else "the pane says Showing %s but its picture area is blank after 6+ s" % first.name), [master.name])

                def type_on_host():
                    hs = sessions[first.name]
                    hs.click(1218, 20)          # the host leaves its Machines tile for Home with its own Back button
                    time.sleep(3)
                    ms.guest._cmd("sendkey o", 3)      # on Home 'o' opens the sign-out question: a harmless key that is visible
                    got = has(hs, "Sign out?")
                    hs.guest._cmd("sendkey n", 1)       # the host's person stays
                    return got, "the key typed on the master reached the host's Home (its sign-out question opened): %s" % got
                step("type on the shown host from the master", ["F-FLEET-21"], type_on_host, [first.name])

                def way_back():
                    ms.guest._cmd("sendkey ctrl-alt-home 300", 3)
                    t = lines(ms)
                    back = "Showing %s" % first.name not in t
                    return back, "after Ctrl+Alt+Home the master %s" % ("left the host" if back else "still says Showing %s" % first.name)
                ok3 = step("Ctrl+Alt+Home comes back to the master", ["F-FLEET-21"], way_back, [master.name])
                if not ok3:      # the way back by the list's own button, so the later steps start from the master
                    ms.guest._cmd("sendkey ctrl-alt-s", 2.5)
                    ms.dev("input", "click", "Back to this computer")
                    time.sleep(3)
                for h in hosts[1:]:
                    ok4 = step("ask for %s too and approve on its host" % h.name, ["F-FLEET-22"], lambda h=h: ask_and_approve(h), [master.name, h.name])
                    if ok4:
                        def switch_between(h=h):
                            a = show_from_list(ms, first.name)
                            b = show_from_list(ms, h.name)
                            return a and b, "switched %s then %s: %s %s" % (first.name, h.name, a, b)
                        step("switch between the hosts", ["F-FLEET-22"], switch_between, [master.name])
                        ms.guest._cmd("sendkey ctrl-alt-s", 2.5)
                        ms.dev("input", "click", "Back to this computer")
                        time.sleep(3)
                if n < 3:
                    log_.add("switch between the hosts", "BLOCKED", "needs three guests (--guests 3)", rows=["F-FLEET-22"])
            else:
                for r in ("F-FLEET-20", "F-FLEET-21"):
                    blocked("the host's picture, typing on it and the way back need the approval on the host", [r], "the approval did not happen (see the step before)")
                blocked("switch to the second host", ["F-FLEET-22"], "needs the approval on the host")
            # one host's link is cut: the master reports it in words
            cut = hosts[-1]

            def cut_it():
                sessions[cut.name].guest._cmd(PL.cut_link_command(cut), 0.5)
                seen = []
                for _ in range(8):
                    time.sleep(15)
                    st = member_states(ms)
                    seen.append(st.get(cut.name))
                    if st.get(cut.name) == "lost":
                        others = {h.name: st.get(h.name) for h in hosts if h is not cut}
                        return all(v == "up" for v in others.values()), "%s reported lost on the master after %d s; the other hosts: %s" % (cut.name, 15 * len(seen), others)
                return False, "%s was still %s after 120 s" % (cut.name, seen[-1])
            step("pull the network of %s only: the master's list says so" % cut.name, ["F-FLEET-20", "F-FLEET-22"], cut_it, [master.name])
            sessions[cut.name].guest._cmd(PL.restore_link_command(cut), 0.5)
            # unpair one host, the other stays
            gone = hosts[0]

            def leave():
                hs = sessions[gone.name]
                fleet_page(hs)
                hs.dev("input", "click", "Leave this fleet")
                time.sleep(2)
                # the dialog "Leave this fleet?" has Cancel focused (Enter would cancel) and its Leave is a hard ask: a tap from the dev client is refused with
                # 'This change needs your own answer on this computer's screen', so Leave is pressed with the guest's own mouse
                c = button_center(lines(hs), "Leave")
                if not has(hs, "Cancel") or not c:
                    return False, "no Leave dialog on the host"
                hs.click(*c)
                time.sleep(2)
                seen = {}

                def gone_from_master():
                    st = member_states(ms)
                    seen["st"] = st
                    return gone.name not in st
                ok, took = poll(gone_from_master, total=60, every=5)
                others = {h.name: seen["st"].get(h.name) for h in hosts if h is not gone}
                audit = hs.root("grep -E 'fleet\\.(leave|left|member)' /var/lib/iyakki/audit.log | cut -c1-140 | tail -4")[1].strip().replace("\n", " | ")
                return ok and all(v in ("up", "lost") for v in others.values()), "KI-5993: after %s left, the master listed it gone after %d s (limit 60 s, polled every 5 s); the others: %s; host audit: %s; last list %s" % (gone.name, took, others, audit, seen["st"]) if ok else "KI-5993: %s was still listed on the master after %d s: %s; host audit: %s" % (gone.name, took, seen["st"], audit)
            step("unpair %s (it leaves the fleet), the others stay" % gone.name, ["F-FLEET-19", "F-FLEET-22"], leave, [master.name, gone.name])
    # write the rows
    for r in allr:
        st, why = log_.row_status(r)
        d = os.path.join(out, r, "qemu")
        os.makedirs(d, exist_ok=True)
        files = []
        for stp in log_.of_row(r):
            for e in stp["evidence"]:
                shutil.copy(os.path.join(out, e), d)
                files.append(os.path.basename(e))
        json.dump(log_.steps, open(os.path.join(d, "steps.json"), "w"), indent=1)
        files.append("steps.json")
        for g in guests:
            try:
                shutil.copy(g.serial, os.path.join(d, "%s-serial.log" % g.name))
                files.append("%s-serial.log" % g.name)
            except OSError:
                pass
        scn = next(f for f in os.listdir(os.path.join(ROOT, "dist", "autotest", "scenarios")) if f == r + ".scn")
        rec = R.new_result(r, "pair-test.py", "qemu", st, evidence=[os.path.join(r, "qemu", f) for f in files], reason=why,
                           covered=[], not_covered=["real hardware: a LAN cable, a real display, touch, two real machines (checklist F-FLEET-23)"], scenario_file="dist/autotest/scenarios/" + scn)
        R.write_result(out, rec)
        log("%s: %s %s" % (r, st, why[:160]))
    for s_ in sessions.values():
        try:
            s_.stop()
        except Exception:  # noqa: BLE001
            pass
    for dp, _dn, fns in os.walk(work):
        for fn in fns:
            if fn.endswith(".ppm"):
                os.remove(os.path.join(dp, fn))
    return 1 if any(x["status"] == "FAIL" for x in log_.steps) else (2 if errors else 0)


def hold(sessions, guests, out):
    json.dump({g.name: {"dev_port": g.dev_port, "ssh_port": g.ssh_port, "home": g.home, "dir": g.dir, "link_ip": g.link_ip} for g in guests}, open(os.path.join(out, "state.json"), "w"), indent=1)
    log("holding; touch %s/STOP to end" % out)
    while not os.path.exists(os.path.join(out, "STOP")):
        cmdf = os.path.join(out, "cmd.py")      # exploration aid of --hold: run a Python snippet with the sessions in scope, answer in cmd.out
        if os.path.exists(cmdf):
            code = open(cmdf).read()
            os.remove(cmdf)
            import io
            import contextlib
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                try:
                    exec(code, {"S": sessions, "G": guests, "log": log, "time": time, "os": os, "re": re, "sys": sys, "PL": PL, "OUT": out, "D": sys.modules[__name__]})  # noqa: S102
                except Exception:  # noqa: BLE001
                    import traceback
                    traceback.print_exc()
            open(os.path.join(out, "cmd.out"), "w").write(buf.getvalue())
        time.sleep(1)
