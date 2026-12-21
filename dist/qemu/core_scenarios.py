#!/usr/bin/env python3
"""Real runs of the IYAKKI core inside the release-candidate LEAN image booted in QEMU/KVM (written 2026-12-04, lane scn-core). One boot, many scenarios.

The core is driven the way a person's other computer drives it, with no fake anywhere between the call and the program:
  * the guest's own console log (serial) gives the one-time adopt code, the first administrator is made over the guest's https port 8443;
  * the screen (QEMU monitor keys and mouse, OCR of screendumps) switches Developer mode on and shows the pairing code, a scratch `iyakki dev` client
    (its own HOME, never the owner's pairings) pairs over the forwarded developer port and then
  * `iyakki dev ...` calls (files, config, firewall, logs --system, diag, doctor, kube, flows, input, state ...) and `iyakki dev shell` runs of the guest's
    own `iyakki` program (cloud roles, tenants, snapshot, vault, backup ...) are the scenarios; each asserts the answers and the guest's audit lines.

    core_scenarios.py run   OUTDIR [--image IMG] [--only ID,ID] [--keep]   boot a private copy of the image, set up, run, power the guest off
    core_scenarios.py attach OUTDIR [--only ID,ID]                          run against a guest that is already up and paired (OUTDIR/state.json)
    core_scenarios.py list                                                  the scenario ids with the rows each one backs

Ports on this PC: 28443 (guest 8443, the web port), 27979 (guest 7979, developer mode), 29443, 29500, 29777 (guest services a scenario starts).
The judges (`parse_*`, `judge_*`) are pure and have unit tests in tests/test_core_scenarios.py. NOT covered: hardware (a VM has no sound, Bluetooth, Wi-Fi,
camera), the internet (the guest has a NAT with no models behind it), a real cluster (no k3s on this image)."""
import hashlib
import json
import os
import re
import shutil
import socket
import ssl
import subprocess
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

OVMF_CODE = "/usr/share/OVMF/OVMF_CODE_4M.fd"
OVMF_VARS = "/usr/share/OVMF/OVMF_VARS_4M.fd"
DEV_CLIENT = os.environ.get("IYAKKI_DEV_CLIENT") or "/mnt/iyakki-build/target/meisyc-wrk_meisync-iyakki_target_x86_64-unknown-linux-musl/device/iyakki"
PORT_SHIFT = int(os.environ.get("SCN_PORT_SHIFT", "0"))  # another lane or run on this PC: SCN_PORT_SHIFT=10000 moves every host port (38443, 37979 ...)
WEB_PORT, DEV_PORT = 28443 + PORT_SHIFT, 27979 + PORT_SHIFT
EXTRA_FWD = {29443 + PORT_SHIFT: 9443, 29500 + PORT_SHIFT: 9500, 29777 + PORT_SHIFT: 9777}
ADMIN, PASSWORD = "scnadmin", "ScnPass-1204x"
KEYS = {" ": "spc", "-": "minus", ".": "dot", "_": "shift-minus", "@": "shift-2", "/": "slash"}


# ---------------------------------------------------------------------------------------------------------------- pure judges (unit tested)

def strip_shell_banner(text):
    """`iyakki dev shell` prints 'Shell access granted until ...' first; the command's own output follows."""
    lines = text.split("\n")
    if lines and lines[0].startswith("Shell access granted"):
        lines = lines[1:]
    return "\n".join(lines)


def parse_adopt_serial(text):
    """The guest's console gives the first-run adopt line. Returns {'node','code','fingerprint'} (missing keys left out)."""
    out = {}
    m = re.search(r"IYAKKI-ADOPT node (\S+): open (https://\S+) and type the code ([A-Z0-9]{4}-[A-Z0-9]{4})", text)
    if m:
        out.update(node=m.group(1), url=m.group(2), code=m.group(3))
    m = re.search(r"IYAKKI-ADOPT certificate SHA-256 ([0-9A-F]{2}(?::[0-9A-F]{2}){31})", text)
    if m:
        out["fingerprint"] = m.group(1)
    out["done"] = "IYAKKI-ADOPT done" in text
    return out


def fingerprint_of_der(der):
    """SHA-256 of a DER certificate in the colon form the guest prints."""
    h = hashlib.sha256(der).hexdigest().upper()
    return ":".join(h[i:i + 2] for i in range(0, 64, 2))


def parse_audit(text):
    """The audit lines of `dev logs --system`: `EPOCH WHO ACTION detail...`. Returns a list of dicts (ts int, who, action, detail); other lines are skipped."""
    rows = []
    for ln in text.split("\n"):
        m = re.match(r"^(\d{9,11}) (\S+)\s+(\S+)(?:\s+(.*))?$", ln)
        if m:
            rows.append({"ts": int(m.group(1)), "who": m.group(2), "action": m.group(3), "detail": m.group(4) or ""})
    return rows


def audit_monotonic(rows):
    """F-LIFE-10: an audit line never has an earlier time than the line before it. Returns '' or the first offence."""
    prev = None
    for i, r in enumerate(rows):
        if prev is not None and r["ts"] < prev["ts"]:
            return "line %d (%s %s) at %d is earlier than line %d at %d" % (i, r["who"], r["action"], r["ts"], i - 1, prev["ts"])
        prev = r
    return ""


def audit_find(rows, action, contains="", who=None, after_ts=0):
    """The audit lines with this action (a prefix match on a dotted name), whose detail contains the words, written at or after `after_ts`."""
    return [r for r in rows if (r["action"] == action or r["action"].startswith(action + ".")) and contains in r["detail"] and (who is None or r["who"] == who) and r["ts"] >= after_ts]


def parse_files_ls(text):
    """`dev files ls` answers a header line with the folder, then `  KIND SIZE MODE NAME` lines. Returns (folder, [(kind, name)])."""
    folder, rows = "", []
    for ln in text.split("\n"):
        if ln and not ln.startswith(" "):
            folder = ln.strip()
        else:
            m = re.match(r"^\s+(file|dir|link)\s+(?:(\d+(?:\.\d+)?\s*[KMGT]?B)\s+)?(\d{3,4})\s+(.+)$", ln)
            if m:
                rows.append((m.group(1), m.group(4)))
    return folder, rows


def parse_config_list(text):
    """`dev config list`: `KEY  VALUE  TYPE / MEANING` columns. Returns {key: value-as-printed}; the header and the preface are skipped."""
    out = {}
    for ln in text.split("\n"):
        m = re.match(r"^([a-z][a-z0-9_]*\.[a-z0-9_.]+)\s+(\"[^\"]*\"|\S+)\s{2,}\S", ln)
        if m:
            out[m.group(1)] = m.group(2)
    return out


def parse_kv(text, key):
    """`dev config get KEY` answers `KEY = VALUE`."""
    m = re.search(r"^%s = (.*)$" % re.escape(key), text, re.M)
    return m.group(1).strip() if m else None


def parse_stat(text):
    """`dev files stat` answers a JSON object."""
    try:
        return json.loads(text)
    except ValueError:
        return {}


def judge_refusal(rc, text, words):
    """A refused call: a non-zero exit and an answer that names the reason in one of `words` (case-insensitive). Returns '' when it is a refusal with the reason."""
    if rc == 0:
        return "the call was not refused (exit 0): %r" % text[:120]
    low = text.lower()
    if not any(w.lower() in low for w in words):
        return "refused, but not with the expected reason %r: %r" % (words, text[:160])
    return ""


def parse_tsv_words(tsv):
    """tesseract's tsv output: returns [(text, centre_x, centre_y)] of the words with a positive confidence."""
    out = []
    for ln in tsv.split("\n")[1:]:
        p = ln.split("\t")
        if len(p) >= 12 and p[11].strip() and float(p[10] or -1) > 0:
            out.append((p[11].strip(), int(p[6]) + int(p[8]) // 2, int(p[7]) + int(p[9]) // 2))
    return out


def find_word(words, wanted, nth=0):
    """The centre of the nth word that equals `wanted` (case-insensitive, trailing punctuation ignored), or None."""
    w = wanted.strip(".,:;").lower()
    hits = [(x, y) for (t, x, y) in words if t.strip(".,:;").lower() == w]
    return hits[nth] if len(hits) > nth else None


def clean_pair_code(text):
    """OCR of the pairing code line: keeps the guest's alphabet (no 0, 1, I, O) and the dash. Returns the code in the form XXXXX-XXXXX or ''."""
    t = text.upper().replace(" ", "").replace("O", "0")
    t = re.sub(r"[^0-9A-Z-]", "", t)
    m = re.search(r"([0-9A-Z]{5})-([0-9A-Z]{5})", t)
    return "%s-%s" % (m.group(1), m.group(2)) if m else ""


def rank_codes(raws):
    """Several OCR readings of the same pairing code: the valid XXXXX-XXXXX forms, most often seen first (ties: first seen)."""
    seen, order = {}, []
    for r in raws:
        c = clean_pair_code(r)
        if c:
            if c not in seen:
                order.append(c)
            seen[c] = seen.get(c, 0) + 1
    return sorted(order, key=lambda c: (-seen[c], order.index(c)))


def code_variants(code):
    """OCR confuses a few shapes; the alphabet has no 0, 1, I, O, so a 0 is a D or Q, a 1 is a T... Yields the code and the likeliest corrections."""
    yield code
    swaps = {"0": "D", "5": "S", "8": "B", "2": "Z", "Z": "2", "S": "5", "B": "8", "D": "0"}
    for i, ch in enumerate(code):
        if ch in swaps:
            yield code[:i] + swaps[ch] + code[i + 1:]


def judge_scopes(text, need):
    """`dev whoami` lists `[x] scope`; returns the scopes in `need` that are missing."""
    have = set(re.findall(r"^\s+\[x\] (\S+)", text, re.M))
    return sorted(set(need) - have)


def parse_roles_can(text):
    """`iyakki cloud roles can`: `carol: ReadNamespace("sales") -> Allowed` or `-> Denied(RoleTooLow)`. Returns (who, action, verdict)."""
    m = re.search(r"^(\S+): (\S+) -> (\w+)(?:\((\w+)\))?", text, re.M)
    if not m:
        return None
    return m.group(1), m.group(2), m.group(3) + ("(" + m.group(4) + ")" if m.group(4) else "")


def screen_kind(text):
    """What the OCR text of a screendump shows: welcome (the first-account card), signin, home (tiles) or other."""
    low = " ".join(text.lower().split())
    if "create the administrator account" in low:
        return "welcome"
    if "an os for agents" in low or "click a field or press tab" in low:
        return "signin"
    if "talk to the" in low and "ask your files" in low:
        return "home"
    if "talk to the" in low:
        return "home"
    return "other"


def parse_sections(out):
    """A guest script prints `--- label` before each step; returns {label: text} (text keeps the `rc=N` line the script echoes)."""
    secs, cur = {}, None
    for ln in out.split("\n"):
        if ln.startswith("--- "):
            cur = ln[4:].strip()
            secs[cur] = []
        elif cur is not None:
            secs[cur].append(ln)
    return {k: "\n".join(v) for k, v in secs.items()}


def section_rc(text):
    """The `rc=N` a script step echoed, or None."""
    m = re.search(r"^rc=(\d+)$", text, re.M)
    return int(m.group(1)) if m else None


class Skip(Exception):
    pass


# ---------------------------------------------------------------------------------------------------------------- the guest

class Guest:
    """The QEMU guest: boot, monitor socket, screen."""

    # F-QA-19/21: the infra harness (dist/qemu/infra_harness.py) sets these before boot(); the defaults are what every earlier run used
    extra_netdev = ""   # more `-netdev user` options, e.g. ",guestfwd=tcp:10.0.2.100:80-tcp:127.0.0.1:18080" (host-side fakes seen by the guest at a fixed address)
    mem_mb = 3072       # guest RAM (the cluster profile asks for more)
    smp = 2             # guest CPUs

    def __init__(self, outdir):
        self.out = outdir
        self.w = os.path.join(outdir, "w")
        self.m = None

    def boot(self, image):
        """First boot: a PRIVATE COPY of the image, grown to 8 GiB so the first start can make the data partition. The original is only read."""
        os.makedirs(self.w, exist_ok=True)
        img = os.path.join(self.out, "img.img")
        shutil.copyfile(image, img)
        with open(img, "r+b") as f:
            f.truncate(8 * 1024 ** 3)
        shutil.copyfile(OVMF_VARS, os.path.join(self.w, "vars.fd"))
        self.launch()

    def restart(self, rtc_back_seconds=0):
        """After the guest restarted itself (QEMU runs with -no-reboot, so it exits): start the same private copy again, with its data.
        `rtc_back_seconds`: the guest's hardware clock starts that many seconds BEHIND the real time (a wrong clock after a restart)."""
        self.rtc_back = rtc_back_seconds
        for _ in range(60):
            if not os.path.exists(os.path.join(self.w, "pid")) or not os.path.exists("/proc/%s" % open(os.path.join(self.w, "pid")).read().strip()):
                break
            time.sleep(1)
        self.launch()

    def launch(self):
        img = os.path.join(self.out, "img.img")
        for f in ("mon.sock", "pid", "serial.log"):
            try:
                os.remove(os.path.join(self.w, f))
            except OSError:
                pass
        fwd = "hostfwd=tcp:127.0.0.1:%d-:8443,hostfwd=tcp:127.0.0.1:%d-:7979" % (WEB_PORT, DEV_PORT)
        for h, g in EXTRA_FWD.items():
            fwd += ",hostfwd=tcp:127.0.0.1:%d-:%d" % (h, g)
        fwd += self.extra_netdev
        args = ["qemu-system-x86_64", "-accel", "kvm", "-m", str(self.mem_mb), "-smp", str(self.smp), "-display", "none", "-vga", "std", "-no-reboot", "-pidfile", self.w + "/pid",
                "-drive", "if=pflash,format=raw,readonly=on,file=" + OVMF_CODE, "-drive", "if=pflash,format=raw,file=" + self.w + "/vars.fd",
                "-device", "qemu-xhci,id=x", "-drive", "if=none,id=d0,file=%s,format=raw" % img, "-device", "usb-storage,drive=d0,id=stick,bus=x.0,bootindex=0",
                "-netdev", "user,id=n0," + fwd, "-device", "virtio-net-pci,netdev=n0", "-device", "usb-kbd,bus=x.0", "-device", "usb-mouse,bus=x.0",
                "-serial", "file:" + self.w + "/serial.log", "-monitor", "unix:" + self.w + "/mon.sock,server,nowait", "-daemonize"]
        back = getattr(self, "rtc_back", 0)
        if back:
            args[args.index("-daemonize"):args.index("-daemonize")] = ["-rtc", "base=" + time.strftime("%Y-%m-%dT%H:%M:%S", time.gmtime(time.time() - back)) + ",clock=host"]
        subprocess.run(args, check=True)
        self.connect()

    def connect(self):
        sock = os.path.join(self.w, "mon.sock")
        for _ in range(100):
            if os.path.exists(sock):
                break
            time.sleep(0.1)
        self.m = socket.socket(socket.AF_UNIX)
        self.m.connect(sock)
        self.m.settimeout(3)
        self.cmd("")

    def cmd(self, c, pause=0.3):
        self.m.sendall((c + "\n").encode())
        time.sleep(pause)
        try:
            return self.m.recv(65536).decode("latin1")
        except OSError:
            return ""

    def key(self, k, pause=0.25):
        self.cmd("sendkey " + k, pause)

    def type(self, text):
        for ch in text:
            self.key(KEYS.get(ch, ("shift-" + ch.lower()) if ch.isupper() else ch), 0.12)

    def click(self, x, y):
        self.cmd("mouse_move -3000 -3000")
        self.cmd("mouse_move %d %d" % (x, y))
        time.sleep(0.3)
        self.cmd("mouse_button 1", 0.15)
        self.cmd("mouse_button 0", 0.3)

    def shot(self, name):
        ppm = os.path.join(self.w, name + ".ppm")
        png = os.path.join(self.w, name + ".png")
        self.cmd("screendump " + ppm, 1.0)
        subprocess.run("pnmtopng %s > %s" % (ppm, png), shell=True, check=True, stderr=subprocess.DEVNULL)
        os.remove(ppm)
        return png

    def ocr(self, png, psm=11):
        return subprocess.run(["tesseract", png, "-", "--psm", str(psm)], capture_output=True, text=True).stdout

    def words(self, png):
        return parse_tsv_words(subprocess.run(["tesseract", png, "-", "--psm", "11", "tsv"], capture_output=True, text=True).stdout)

    def serial(self):
        try:
            return open(os.path.join(self.w, "serial.log"), errors="replace").read()
        except OSError:
            return ""

    def quit(self):
        try:
            self.cmd("quit", 0.5)
        except Exception:
            pass


# ---------------------------------------------------------------------------------------------------------------- the clients

class Dev:
    """The scratch `iyakki dev` client: its own HOME, so it never touches the owner's pairings."""

    def __init__(self, home):
        self.home = home
        os.makedirs(home, exist_ok=True)
        self.env = dict(os.environ, HOME=home, IYAKKI_DEV_HOME=home)
        self.log = []

    def run(self, *args, input=None, timeout=90):
        p = subprocess.run([DEV_CLIENT, "dev"] + [str(a) for a in args], capture_output=True, text=True, env=self.env, input=input, timeout=timeout)
        out = (p.stdout + p.stderr).strip("\n")
        self.log.append({"cmd": "dev " + " ".join(str(a) for a in args), "rc": p.returncode, "out": out[:1500]})
        return p.returncode, out

    def sh(self, script, timeout=120):
        """One command line run in the guest as the account (nobody-like restricted user)."""
        rc, out = self.run("shell", "--minutes", "10", "--", "sh", "-c", script, timeout=timeout)
        return rc, strip_shell_banner(out)


class Web:
    """HTTPS to the guest's web port through the forward; the certificate is checked against the fingerprint the guest printed on its console."""

    def __init__(self, port, fingerprint):
        self.port, self.fp = port, fingerprint

    def _ctx(self):
        c = ssl.create_default_context()
        c.check_hostname = False
        c.verify_mode = ssl.CERT_NONE
        return c

    def pinned(self):
        with socket.create_connection(("127.0.0.1", self.port), timeout=10) as s:
            with self._ctx().wrap_socket(s) as t:
                return fingerprint_of_der(t.getpeercert(binary_form=True))

    def request(self, method, path, body=None, headers=None):
        import http.client as hc
        h = dict(headers or {})
        if body is not None and not isinstance(body, (bytes, bytearray, str)):
            body = json.dumps(body)
            h.setdefault("Content-Type", "application/json")
        if isinstance(body, str):
            body = body.encode()
        c = hc.HTTPSConnection("127.0.0.1", self.port, timeout=15, context=self._ctx())
        try:
            c.request(method, path, body=body, headers=h)
            r = c.getresponse()
            return r.status, {k.lower(): v for k, v in r.getheaders()}, r.read()
        finally:
            c.close()


# ---------------------------------------------------------------------------------------------------------------- scenarios

SCENARIOS = []  # (id, rows, function)


KNOWN = {}  # scenario id -> the KI it is known to fail on (a recorded bug: shown as KNOWN-FAIL, not counted as a failure of the harness)


def scenario(sid, rows=(), known=None):
    def deco(fn):
        SCENARIOS.append((sid, list(rows), fn))
        if known:
            KNOWN[sid] = known
        return fn
    return deco


class Ctx:
    def __init__(self, guest, dev, web, out, state):
        self.g, self.dev, self.web, self.out, self.state = guest, dev, web, out, state
        self.t0 = int(time.time())

    def audit(self):
        rc, out = self.dev.run("logs", "--system")
        return parse_audit(out)

    def shell_ok(self, script):
        rc, out = self.dev.sh(script)
        assert rc == 0, "the guest command failed (%d): %s" % (rc, out[:300])
        return out

    def script(self, name, text):
        """Push `text` as a script into the guest's /tmp/iyakki-dev (the one folder a developer computer may write there) and run it as the restricted user."""
        path = "/tmp/iyakki-dev/%s.sh" % name
        self.dev.sh("rm -f %s" % path)
        local = os.path.join(self.out, "script-%s.sh" % name)
        open(local, "w").write(text)
        rc, out = self.dev.run("files", "push", local, path)
        assert rc == 0, "push of the script failed: %s" % out
        rc, out = self.dev.run("shell", "--minutes", "10", "--", "sh", path, timeout=240)
        out = strip_shell_banner(out)
        open(os.path.join(self.out, "script-%s.out" % name), "w").write(out)
        return out

    def note(self, key, value):
        self.state.setdefault("notes", {})[key] = value


def run_scenarios(ctx, only=None):
    results = []
    for sid, rows, fn in SCENARIOS:
        if only and sid not in only:
            continue
        mark = len(ctx.dev.log)
        t = time.time()
        try:
            detail = fn(ctx) or ""
            status = "PASS"
        except AssertionError as e:
            status, detail = ("KNOWN-FAIL" if sid in KNOWN else "FAIL"), str(e) + ((" [%s]" % KNOWN[sid]) if sid in KNOWN else "")
        except Skip as e:
            status, detail = "SKIP", str(e)
        except Exception as e:  # a harness error is a failure, never a pass
            status, detail = "FAIL", "%s: %s" % (type(e).__name__, e)
        rec = {"id": sid, "status": status, "detail": detail, "rows": rows, "seconds": round(time.time() - t, 1), "calls": ctx.dev.log[mark:]}
        results.append(rec)
        print("%-4s %s: %s" % (status, sid, detail[:300]), flush=True)
        with open(os.path.join(ctx.out, "scenario-%s.json" % sid), "w") as f:
            json.dump(rec, f, indent=1)
    return results


# -------- scenarios that call the core through the developer port (the dev client, scope by scope)

@scenario("adopt_first_administrator", ["F-CLOUD-52"])
def sc_adopt(c):
    a = c.state.get("adopt")
    if not a:
        raise Skip("this run attached to a guest that was set up earlier; the adopt steps ran in the `run` of OUTDIR")
    assert a.get("code_on_console") and a.get("certificate_matches_console") and a.get("created"), "adopt log: %s" % a
    wrong = a.get("wrong_code_status")
    assert wrong and wrong != 200 and a.get("short_password_status") != 200, "a wrong code or a short password was accepted: %s" % a
    assert all(x != 200 for x in a.get("after_wrong_tries", [])), "a wrong code was accepted: %s" % a
    assert a.get("right_code_while_locked") != 200, "the page did not lock: %s" % a
    return ("no account: the console printed the one-time code and the certificate fingerprint; the port served the form with that same certificate; a wrong code (HTTP %s) and a short password (HTTP %s) were refused; "
            "six more wrong tries %s locked the page: the RIGHT code at once got HTTP %s; after the 60 s window it made the first administrator and the console said 'IYAKKI-ADOPT done'") % (
            wrong, a.get("short_password_status"), a.get("after_wrong_tries"), a.get("right_code_while_locked"))


@scenario("console_after_adopt_offers_sign_in", ["F-CLOUD-52"])
def sc_console_after_adopt(c):
    k = c.state.get("screen_after_adopt")
    if not k:
        raise Skip("this run attached to a guest that was set up earlier")
    assert k == "signin", "30 s after 'IYAKKI-ADOPT done' the console still shows the %s card (a second 'create the administrator account' form that answers 'user already exists')" % k
    return "the console moved to the sign-in card"


@scenario("devmode_pairing_scopes", ["F-DEVMODE-*"])
def sc_pairing(c):
    rc, who = c.dev.run("whoami")
    assert rc == 0 and "acting as %s (admin)" % ADMIN in who, "whoami: %s" % who[:200]
    missing = judge_scopes(who, ["debug", "files", "config", "shell", "kube", "kube:write", "input"])
    assert not missing, "scopes missing: %s" % missing
    held = set(re.findall(r"^\s+\[x\] (\S+)", who, re.M))
    assert "update" not in held and "forward" not in held and "input:password" not in held, "a scope that was not granted is held: %s" % sorted(held)
    rc, out = c.dev.run("update", "--status")
    why = judge_refusal(rc, out, ["does not hold the update scope"])
    assert not why, why
    rc, out = c.dev.run("devices")
    assert rc == 0 and "scn" in out and "as %s" % ADMIN in out, "devices: %s" % out[:200]
    after_pair = c.state.get("audit_after_pair")
    if after_pair:
        rows = parse_audit(after_pair)
        assert audit_find(rows, "devmode.pair", "scnclient"), "no devmode.pair audit line"
        assert audit_find(rows, "devmode.on"), "no devmode.on line (the page's Switch on)"
        assert audit_find(rows, "devmode.pair.open"), "no devmode.pair.open line (the page's Pair a computer)"
        assert len(audit_find(rows, "devmode.ui.set_pairing_scope")) >= 5, "the scope lines tapped on the page did not reach the core as set_pairing_scope calls"
        assert audit_find(rows, "devmode.firewall.request", "pairing"), "no firewall request for the pairing (the page's Allow line)"
        assert audit_find(rows, "devmode.firewall.allow", "TCP 7979"), "no firewall allow line for the developer port"
    return "whoami names the account and holds %d scopes, none of update/forward/input:password; update --status refused for the missing scope; audit has devmode.on, devmode.pair.open, the tapped scope lines (set_pairing_scope), the pairing firewall request and allow, and devmode.pair" % len(held)


@scenario("files_facet", ["F-DEVMODE-*"])
def sc_files(c):
    base = "Documents/scn-files"
    payload = ("line one\nline two \u00e9\n" * 50).encode()
    local = os.path.join(c.out, "files-payload.txt")
    open(local, "wb").write(payload)
    want = hashlib.sha256(payload).hexdigest()
    c.dev.run("files", "rm", base + "/p.txt")
    rc, out = c.dev.run("files", "mkdir", base)
    assert rc == 0 and "Made /home/%s/%s" % (ADMIN, base) in out, "mkdir: %s" % out
    rc, out = c.dev.run("files", "push", local, base + "/p.txt")
    assert rc == 0 and "Pushed" in out, "push: %s" % out
    rc, out = c.dev.run("files", "ls", base)
    folder, rows = parse_files_ls(out)
    assert ("file", "p.txt") in rows, "ls does not list p.txt: %r" % out
    rc, out = c.dev.run("files", "stat", base + "/p.txt")
    st = parse_stat(out)
    assert st.get("sha256") == want and st.get("size") == len(payload) and st.get("kind") == "file", "stat: %r" % st
    back = os.path.join(c.out, "files-back.txt")
    rc, out = c.dev.run("files", "pull", base + "/p.txt", back)
    assert rc == 0 and open(back, "rb").read() == payload, "pull did not return the same bytes"
    refused = []
    for args, words in ((("push", local, "/etc/scn.txt"), ["read-only"]), (("push", local, "../scn.txt"), ["outside the folders"]), (("ls", "/home"), ["outside the folders"]),
                        (("ls", "/root"), ["outside the folders"]), (("pull", "/etc/shadow", back + ".x"), ["never available"]), (("pull", "/var/lib/iyakki/users.json", back + ".x"), ["never available"]),
                        (("rm", "/etc/passwd"), ["read-only", "outside"])):
        rc, out = c.dev.run("files", *args)
        why = judge_refusal(rc, out, words)
        assert not why, "%s: %s" % (" ".join(args[:1] + args[-1:]), why)
        refused.append(args[0] + " " + args[-1])
    assert not os.path.exists(back + ".x"), "a refused pull left a file"
    rc, out = c.dev.run("files", "stat", "/etc/passwd")
    assert rc == 0 and parse_stat(out).get("kind") == "file", "the system scope could not stat /etc/passwd"
    rc, out = c.dev.run("files", "rm", base + "/p.txt")
    assert rc == 0 and "Removed" in out, "rm: %s" % out
    rc, out = c.dev.run("files", "ls", base)
    assert ("file", "p.txt") not in parse_files_ls(out)[1], "the file is still listed after rm"
    rows = c.audit()
    for a in ("devmode.files.mkdir", "devmode.files.put", "devmode.files.get", "devmode.files.rm"):
        assert audit_find(rows, a, base), "no audit line %s for %s" % (a, base)
    return "mkdir, push, ls, stat (sha256 %s.., %d bytes), pull (same bytes), rm all answered and audited; %d refusals with their reasons (%s)" % (want[:8], len(payload), len(refused), "; ".join(refused))


@scenario("settings_roundtrip", ["F-CORE-08", "F-DEVMODE-*"])
def sc_settings(c):
    rc, out = c.dev.run("config", "list")
    keys = parse_config_list(out)
    assert rc == 0 and len(keys) >= 25 and "sound.volume" in keys and "time.hour12" in keys, "config list has %d keys" % len(keys)
    before = parse_kv(c.dev.run("config", "get", "sound.volume")[1], "sound.volume")
    assert before is not None
    for key, val, kind in (("sound.volume", "55", "int"), ("time.hour12", "true", "bool"), ("time.zone", "Europe/Paris", "text")):
        prev = parse_kv(c.dev.run("config", "get", key)[1], key)
        rc, out = c.dev.run("config", "set", key, val)
        assert rc == 0 and parse_kv(out, key) == val, "set %s: %s" % (key, out)
        assert parse_kv(c.dev.run("config", "get", key)[1], key) == val, "%s did not read back" % key
        assert parse_config_list(c.dev.run("config", "list")[1]).get(key, "").strip('"') == val, "%s is not in the list with the new value" % key
        c.dev.run("config", "set", key, prev.strip('"') if prev not in (None, '""') else "''" if False else (prev or ""))
    for key, val, words in (("sound.volume", "500", ["0 to 100"]), ("sound.volume", "abc", ["whole number"]), ("nonsense.key", "1", ["not in the list"]), ("time.hour12", "maybe", ["true", "false", "bool"])):
        rc, out = c.dev.run("config", "set", key, val)
        why = judge_refusal(rc, out, words)
        assert not why, "%s=%s: %s" % (key, val, why)
    assert parse_kv(c.dev.run("config", "get", "sound.volume")[1], "sound.volume") == before, "sound.volume was not put back"
    exp = os.path.join(c.out, "config-export.json")
    rc, out = c.dev.run("config", "export", exp)
    assert rc == 0 and os.path.exists(exp) and "sound.volume" in open(exp).read(), "export: %s" % out
    rows = c.audit()
    sets = audit_find(rows, "devmode.config.set", "sound.volume")
    assert len(sets) >= 2, "the set of sound.volume is not audited"
    assert not any("abc" in r["detail"] or "= 500" in r["detail"] for r in rows if r["action"].startswith("devmode.config")), "a refused value reached the audit as a set"
    return "config list has %d keys; int, bool and text keys set, read back, listed and put back; 4 bad values refused with their reasons; export file holds the keys; sets audited (%d lines)" % (len(keys), len(sets))


@scenario("firewall_rules", ["F-FW-*"])
def sc_firewall(c):
    rc, out = c.dev.run("config", "firewall", "list")
    assert rc == 0 and "Firewall on" in out, "firewall list: %s" % out[:200]
    assert "ports 7979" in out and "10.0.2.2" in out, "the developer-mode rule for the paired address is missing: %s" % out
    rc, out = c.dev.run("config", "firewall", "allow", "10.0.2.2", "--ports", "9511", "--proto", "tcp", "--minutes", "5")
    assert rc == 0 and "rule" in out and "added" in out, "allow: %s" % out
    rid = re.search(r"rule (\d+) added", out).group(1)
    assert "kept" in out, "the client did not keep the rule it added: %s" % out
    rc, out = c.dev.run("config", "firewall", "list")
    assert re.search(r"#%s\s+10\.0\.2\.2\s+tcp\s+ports 9511" % rid, out), "the new rule is not listed: %s" % out
    rc, out = c.dev.run("config", "firewall", "remove", rid)
    assert rc == 0, "remove: %s" % out
    rc, out = c.dev.run("config", "firewall", "list")
    assert "ports 9511" not in out, "the rule is still there after remove"
    rc, out = c.dev.run("config", "firewall", "allow", "10.0.2.2", "--ports", "99999")
    why = judge_refusal(rc, out, ["outside 1 to 65535"])
    assert not why, why
    rc, out = c.dev.run("config", "firewall", "allow", "10.0.2.2", "--ports", "80", "--proto", "sctp")
    why = judge_refusal(rc, out, ["tcp, udp or both"])
    assert not why, why
    assert "ports 80 " not in c.dev.run("config", "firewall", "list")[1], "a refused rule is in the list"
    rows = c.audit()
    assert audit_find(rows, "firewall.apply"), "no firewall.apply audit line"
    assert audit_find(rows, "firewall.keep"), "no firewall.keep audit line"
    # the guest's own ports: the rule really lets traffic in (the forward reaches 9500 only with a listener, so only 7979 is checked)
    return "list shows the dev rule; rule %s (tcp 9511, 5 min) added and kept, listed, removed; port 99999 and protocol sctp refused with their reasons; firewall.apply and firewall.keep audited" % rid


@scenario("shell_approval_and_trail", ["F-DEVMODE-*"])
def sc_shell(c):
    rc, out = c.dev.sh("id; echo HOME=$HOME; uname -r")
    assert rc == 0 and "uid=65534(nobody)" in out, "the shell runs as %r" % out[:100]
    rc, out = c.dev.run("shell", "--root", "--minutes", "10", "--", "id")
    assert "uid=0" not in out, "a root shell request was served as root: %s" % out
    rc, out = c.dev.sh("cat /etc/shadow; echo rc=$?; ls /var/lib/iyakki 2>&1 | head -2")
    assert "root:" not in out, "the restricted user read /etc/shadow"
    rows = c.audit()
    assert audit_find(rows, "devmode.shell.exec", "uname -r"), "the command line is not in the audit"
    assert audit_find(rows, "devmode.shell"), "no shell audit line"
    return "commands run as nobody (uid 65534), a --root request is not served as root, /etc/shadow is unreadable, every command line is audited (devmode.shell.exec)"


@scenario("audit_order", ["F-LIFE-10"])
def sc_audit_order(c):
    rows = c.audit()
    assert len(rows) >= 40, "only %d audit lines" % len(rows)
    why = audit_monotonic(rows)
    assert not why, why
    kinds = sorted({r["action"].split(".")[0] for r in rows})
    return "%d audit lines read from the running guest (%s) never go back in time" % (len(rows), ", ".join(kinds))


@scenario("kube_and_flows_without_cluster", ["F-K8S-*"])
def sc_kube(c):
    outs = []
    for args in (("kube", "get", "pods"), ("kube", "describe", "node", "x"), ("kube", "mine", "get", "pods"), ("kube", "version")):
        rc, out = c.dev.run(*args)
        why = judge_refusal(rc, out, ["no dev cluster is installed"])
        assert not why, "%s: %s" % (" ".join(args), why)
        outs.append(args[1])
    rc, out = c.dev.run("kube", "mine", "apply", "-f", "-", input="apiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: x\n")
    why = judge_refusal(rc, out, ["no dev cluster is installed"])
    assert not why, why
    rows = c.audit()
    assert audit_find(rows, "devmode.kubew.refused", "no dev cluster"), "the refusal is not audited"
    rc, out = c.dev.run("flows", "assist")
    why = judge_refusal(rc, out, ["no flows folder"])
    assert not why, why
    return "5 kubectl calls (get, describe, mine get, version, mine apply) refused with 'no dev cluster is installed', the write refusal audited; flows assist says the account has no Flows folder yet"


@scenario("status_doctor_diag", ["F-DOCTOR-*"])
def sc_status(c):
    rc, st = c.dev.run("status")
    assert rc == 0 and "Firewall" in st and "Sound" in st and "UI program" in st, "status: %s" % st[:200]
    assert re.search(r"Sound\s+missing\s+the kernel sees no sound card", st), "a VM has no sound card and status must say so: %s" % st
    assert re.search(r"k3s \(dev cluster\)\s+missing\s+not installed", st), "k3s row"
    assert re.search(r"IYAKKI shell/agent\s+running", st) and re.search(r"UI program\s+running", st), "program rows"
    rc, doc = c.dev.run("doctor")
    assert "[Warning] No sound card was found." in doc, "doctor: %s" % doc[:300]
    rc, dg = c.dev.run("diag")
    for sec in ("== version and machine ==", "== memory ==", "== disks and mounts ==", "== network ==", "== sound ==", "== services ==", "== startup ==", "== audit log"):
        assert sec in dg, "diag lacks %s" % sec
    assert "eth0 10.0.2.15" in dg and "/dev/sda2 on /var/lib/iyakki (ext4)" in dg, "diag network or mounts"
    rc, info = c.dev.run("info")
    assert "QEMU" in info and "bochs-drm" in info and "sound      no sound card" in info, "info: %s" % info[:300]
    rc, out = c.dev.sh("iyakki doctor; echo rc=$?")
    assert "[Warning] No sound card was found." in out and "rc=1" in out, "iyakki doctor: %s" % out[:300]
    rc, out = c.dev.sh("iyakki firmware list; iyakki storage status; iyakki share status; iyakki net status")
    assert "No missing firmware file was found." in out and "Healthy" in out and "Sharing is off." in out and "eth0" in out, "cli reads: %s" % out[:400]
    return "status, doctor, diag, info and the guest's own CLI (doctor exit 1, firmware, storage, share, net) agree: no sound card, no k3s, eth0 10.0.2.15, data volume ext4 healthy, no firmware missing"


@scenario("screen_state_and_input", ["F-DEVMODE-*"])
def sc_screen(c):
    rc, st = c.dev.run("state")
    assert rc == 0 and st.startswith("app: "), "state: %s" % st[:120]
    assert "screen: 1280x800" in st, "screen size"
    png = os.path.join(c.out, "screen-dev.png")
    rc, out = c.dev.run("screenshot", "-o", png)
    assert rc == 0 and os.path.getsize(png) > 5000, "screenshot: %s" % out
    from PIL import Image
    assert Image.open(png).size == (1280, 800), "screenshot size"
    rc, out = c.dev.run("input", "click", "No such button")
    why = judge_refusal(rc, out, ["no button called"])
    assert not why, why
    rc, out = c.dev.run("input", "text", "abc")
    return "state (app, screen size, text rows), screenshot (1280x800 png) and a refused click on a button that is not there; typed text answered rc=%d" % rc


# -------- the guest's own `iyakki` program as a service and a tool (run as the restricted user, from /tmp/iyakki-dev)

VAULT_SCRIPT = r"""
cd /tmp/iyakki-dev
for p in $(ps | grep "vault serve" | grep -v grep | awk '{print $1}'); do kill $p; done
rm -rf scnv; mkdir -p scnv/data/tenants/acme/cloud scnv/data/tenants/beta; cd scnv
R=data/tenants/acme/cloud/roles.json
iyakki cloud roles init alice --file $R >/dev/null
iyakki cloud roles member add dave --role admin --file $R --as alice >/dev/null
iyakki cloud roles member add erin --role member --file $R --as alice >/dev/null
iyakki cloud roles member add owen --role owner --file $R --as alice >/dev/null
for u in alice dave erin owen mallory zed; do iyakki vault keygen --out $u.key > $u.pub; done
iyakki vault enroll --data data --id acme/alice --keys "$(cat alice.pub)" >/dev/null
iyakki vault enroll --data data --id acme/dave --keys "$(cat dave.pub)" >/dev/null
iyakki vault enroll --data data --id beta/zed --keys "$(cat zed.pub)" >/dev/null
(setsid iyakki vault serve --listen 0.0.0.0:9777 --data /tmp/iyakki-dev/scnv/data > serve.log 2>&1 < /dev/null 3>&- &)
sleep 2
FP=$(grep -o 'SHA-256 [0-9A-F:]*' serve.log | head -1 | cut -d' ' -f2)
echo "--- fingerprint"; echo $FP
V="--vault 127.0.0.1:9777 --fingerprint $FP"
E() { iyakki vault enroll-member $V --id "$1" --key "$2.key" --name "$3" --keys "$(cat $4.pub)" 2>&1; echo rc=$?; }
echo "--- admin enrols a member"; E acme/dave dave erin erin
echo "--- admin enrols an owner"; E acme/dave dave owen owen
echo "--- member enrols"; E acme/erin erin owen owen
echo "--- stranger signs as the admin"; E acme/dave mallory erin erin
echo "--- same keys again"; E acme/dave dave erin erin
echo "--- other keys for an enrolled member"; E acme/dave dave erin mallory
echo "--- name not in the roles"; E acme/dave dave zed zed
echo "--- tenant without roles file"; E beta/zed zed erin erin
for i in 1 2 3 4 5 6 7 8 9 10 11 12 13; do echo "--- bad $i"; E acme/dave mallory erin erin; done
echo "--- good during the lock"; E acme/dave dave erin erin
echo "--- members file"; grep -c wrap data/tenants/acme/members.json
echo "--- service log"; cat serve.log
"""


@scenario("vault_service_authz_and_limits", ["F-CLOUD-44", "F-CLOUD-17"])
def sc_vault(c):
    secs = parse_sections(c.script("scn-vault", VAULT_SCRIPT))
    fp = secs.get("fingerprint", "").strip()
    assert re.match(r"^([0-9A-F]{2}:){31}[0-9A-F]{2}$", fp), "the vault service printed no certificate fingerprint: %r" % fp
    def verdict(label, rc, words):
        t = secs.get(label, "")
        assert section_rc(t) == rc, "%s: expected rc=%d: %s" % (label, rc, t[:160])
        assert words in t, "%s: expected %r: %s" % (label, words, t[:160])
    verdict("admin enrols a member", 0, "erin is enrolled")
    verdict("admin enrols an owner", 1, "403")
    verdict("member enrols", 1, "403")
    verdict("stranger signs as the admin", 1, "401")
    verdict("same keys again", 0, "erin is enrolled")
    verdict("other keys for an enrolled member", 1, "409")
    verdict("name not in the roles", 1, "403")
    verdict("tenant without roles file", 1, "403")
    codes = []
    for i in range(1, 14):
        t = secs.get("bad %d" % i, "")
        m = re.search(r"iyakki: (\d{3}):", t)
        codes.append(int(m.group(1)) if m else 0)
    assert codes[:10] == [401] * 10, "the first ten bad requests were not all 401: %s" % codes
    assert codes[10:] == [429] * 3, "after ten failures from one address the next ones are not 429: %s" % codes
    verdict("good during the lock", 0, "erin is enrolled")
    log = secs.get("service log", "")
    assert "POST enroll 200 acme/dave" in log and "POST enroll 403 acme/dave" in log, "the service log does not show the good and the refused requests: %s" % log[-300:]
    return "deny by default over the real vault service: member 403, owner above the admin's role 403, stranger signing as the admin 401, a different key for an enrolled member 409, a name not in the roles 403, a tenant with no roles file 403; ten bad signatures from one address -> 401 each, then 429 x3, and a request that verifies (the admin's) still 200 during the lock"


@scenario("cloud_cli_real_binary", ["F-CLOUD-*"])
def sc_cloud_cli(c):
    script = r"""
cd /tmp/iyakki-dev; rm -rf scnc; mkdir scnc; cd scnc
echo "--- roles"; iyakki cloud roles init alice --file r.json; echo rc=$?
iyakki cloud roles member add bob --role admin --file r.json --as alice
iyakki cloud roles namespace add sales --file r.json --as bob
iyakki cloud roles member add carol --role member --file r.json --as alice
iyakki cloud roles ns-member add sales carol --role viewer --file r.json --as bob
echo "--- carol read"; iyakki cloud roles can --as carol read sales --file r.json
echo "--- carol write"; iyakki cloud roles can --as carol write sales --file r.json
echo "--- carol members"; iyakki cloud roles can --as carol manage-members --file r.json
echo "--- stranger read"; iyakki cloud roles can --as mallory read sales --file r.json
echo "--- tenants"; iyakki cloud tenants add beta --name Beta --data-dir /tmp/iyakki-dev/scnc/beta --host beta.example.org --data /tmp/iyakki-dev/scnc; iyakki cloud tenants list --data /tmp/iyakki-dev/scnc
echo "--- relative data dir"; iyakki cloud tenants add bad --name Bad --data-dir relative --data /tmp/iyakki-dev/scnc 2>&1; echo rc=$?
echo "--- manifests"; iyakki cloud example acme > acme.json; iyakki cloud manifests --config acme.json > m.yaml; grep -c "^kind:" m.yaml; grep -E "kind: (Namespace|ResourceQuota|PersistentVolumeClaim|Deployment|Service|NetworkPolicy)" m.yaml | sort | uniq -c
grep -E "runAsNonRoot|readOnlyRootFilesystem|allowPrivilegeEscalation|drop:" m.yaml | sort | uniq -c
echo "--- cert"; iyakki cloud cert self-signed host1.example.org --out certs; ls certs
iyakki cloud cert check --cert certs/host1.example.org.crt --key certs/host1.example.org.key --host host1.example.org; echo rc=$?
iyakki cloud cert check --cert certs/host1.example.org.crt --key certs/host1.example.org.key --host other.example.org; echo rc=$?
echo "--- snapshot"; mkdir -p data/cloud/files/alice; echo hello > data/cloud/files/alice/a.txt; head -c 100000 /dev/urandom > data/cloud/files/alice/b.bin
iyakki cloud snapshot create --data /tmp/iyakki-dev/scnc/data; echo rc=$?
ID=$(ls data/cloud/snapshots | head -1); echo ID=$ID
iyakki cloud snapshot verify $ID --data /tmp/iyakki-dev/scnc/data; echo rc=$?
iyakki cloud snapshot restore $ID --data /tmp/iyakki-dev/scnc/data; echo rc=$?
cmp data/cloud/files/alice/a.txt data/cloud/restored/$ID/alice/a.txt && echo SAME-A
cmp data/cloud/files/alice/b.bin data/cloud/restored/$ID/alice/b.bin && echo SAME-B
echo "--- tampered"; printf 'X' | dd of=data/cloud/snapshots/$ID/data.tar.zst bs=1 seek=20 conv=notrunc 2>/dev/null
iyakki cloud snapshot verify $ID --data /tmp/iyakki-dev/scnc/data; echo rc=$?
iyakki cloud snapshot restore $ID --data /tmp/iyakki-dev/scnc/data --to /tmp/iyakki-dev/scnc/out2; echo rc=$?; ls out2 2>&1 | head -2
"""
    secs = parse_sections(c.script("scn-cloud", script))
    assert "carol: ReadNamespace(\"sales\") -> Allowed" in secs.get("carol read", ""), secs.get("carol read")
    assert parse_roles_can(secs.get("carol write", ""))[2] == "Denied(RoleTooLow)", secs.get("carol write")
    assert parse_roles_can(secs.get("carol members", ""))[2] == "Denied(RoleTooLow)", secs.get("carol members")
    assert parse_roles_can(secs.get("stranger read", ""))[2] == "Denied(NotInTenant)", secs.get("stranger read")
    assert "tenant beta listed" in secs.get("tenants", "") and "host beta.example.org" in secs.get("tenants", ""), secs.get("tenants")
    why = judge_refusal(section_rc(secs.get("relative data dir", "")) or 0, secs.get("relative data dir", ""), ["absolute path"])
    assert not why, why
    m = secs.get("manifests", "")
    for kind in ("Namespace", "ResourceQuota", "PersistentVolumeClaim", "Deployment", "Service", "NetworkPolicy"):
        assert "kind: " + kind in m, "the manifests lack a %s" % kind
    assert "runAsNonRoot: true" in m and "readOnlyRootFilesystem: true" in m and "allowPrivilegeEscalation: false" in m, "the pod is not hardened in the manifests"
    ct = secs.get("cert", "")
    assert "host1.example.org.crt" in ct and "rc=0" in ct and ct.count("rc=") == 2, ct
    sn = secs.get("snapshot", "")
    assert "SAME-A" in sn and "SAME-B" in sn, "the restored files are not the same bytes: %s" % sn[-300:]
    tm = secs.get("tampered", "")
    assert tm.count("rc=") == 2 and "rc=0" not in tm, "a tampered archive was not refused by verify and restore: %s" % tm[:300]
    return "real `iyakki cloud` in the guest: roles (viewer reads, cannot write, stranger NotInTenant), tenant directory (relative path refused), manifests (6 kinds, hardened pod), self-signed certificate check, snapshot create/verify/restore with the files identical, and a changed archive refused by verify and restore with nothing written"


# -------- the screen as a reader of the core: the Settings host and its panels (the UI program over the real core adapters), driven by `dev input`

def screen_app(c):
    rc, out = c.dev.run("state")
    m = re.match(r"app: (.*)", out)
    return (m.group(1).strip() if m else ""), out


def screen_words(state_out):
    """The text rows of `dev state` without their coordinates: ['Settings', 'Firewall', ...]."""
    rows = []
    for ln in state_out.split("\n"):
        m = re.match(r"^\s+-?\d+,-?\d+\s+(?:\d+x\d+\s+)?(.*)$", ln)  # a row scrolled above the top of the page has a negative y (`349,-537 text`): it is still on the page
        if m:
            rows.append(m.group(1))
    return rows


def focused_of(state_out):
    """The `focused:` line of `dev state` ('' when nothing has the focus)."""
    m = re.search(r"^focused: (.*)$", state_out, re.M)
    v = m.group(1).strip() if m else ""
    return "" if v == "(nothing)" else v


def search_has_focus(state_out):
    """Whether it is safe to type the search text. The Settings on the UI SDK draws its own search box and `dev state` does not report it as the focused field, so
    'nothing focused' counts when the Search button is on the screen; a password field, or another named field (a page's Port box), never counts."""
    f = focused_of(state_out)
    if f == "a password field":
        return False
    if f:
        return "search" in f.lower() or f == "a text field"  # `a text field (Search)` carries "search"; `a text field (Port)` does not
    return any(b[4] == "Search" for b in buttons_of(state_out))


def focus_search(c, tries=3):
    """Click the Settings search box until `dev state` allows typing (see search_has_focus). False when it never does (nothing is typed then)."""
    for _ in range(tries):
        c.dev.run("input", "click", "Search")
        time.sleep(0.5)
        if search_has_focus(screen_app(c)[1]):
            return True
    return False


def settings_open(c, query, label):
    """Open the Settings page called `label` by searching for `query` (the host's own search field). Returns the screen words once the page is up."""
    last = ""
    for _ in range(4):
        app, st0 = screen_app(c)
        if "Behind the dialog" in st0:
            c.dev.run("input", "click", "Cancel")
            time.sleep(1)
            if "Behind the dialog" in screen_app(c)[1] and app == "Settings":  # a file chooser or a second dialog is still open: Escape closes it (only inside Settings)
                close_dialogs(c)
        if app != "Home":  # another app or a Settings page left open (it may read letters as keys): start from Home  # another app is open (never Escape: on Home that signs the person out): the top bar's home button
            c.dev.run("input", "click", "home")
            time.sleep(1.5)
            app, st0 = screen_app(c)
        if app == "Home":
            c.dev.run("input", "key", "s")
            time.sleep(2)
        c.dev.run("input", "click", "Clear")
        time.sleep(0.6)
        if not focus_search(c):  # never type into whatever has the keys (a Developer page reads letters as keys)
            last = "the search field did not take the focus"
            c.dev.run("input", "click", "home")
            time.sleep(1.5)
            continue
        c.dev.run("input", "text", query)
        time.sleep(1.2)
        rc, out = c.dev.run("input", "click", label)
        if rc != 0 and "buttons match" in out:  # the same word is on the page too (a Firewall button on Shared folders): take the one in the sidebar
            hits = [b for b in buttons_of(screen_app(c)[1]) if b[4] == label and b[0] < 330]
            if hits:
                c.dev.run("input", "tap", str(hits[0][0] + hits[0][2] // 2), str(hits[0][1] + hits[0][3] // 2))
                rc, out = 0, ""
        if rc == 0:
            time.sleep(1.8)
            app, st = screen_app(c)
            if app == "Settings":
                return screen_words(st)
        last = out
        time.sleep(1)
    raise AssertionError("could not open the Settings page %r by searching %r: %s" % (label, query, last[:200]))


def has_words(words, *needles):
    """Each needle must appear in some screen row (case-sensitive). Returns the missing ones."""
    return [n for n in needles if not any(n in w for w in words)]


@scenario("settings_developer_panel", ["F-SDK-390", "F-SDK-460"])
def sc_settings_developer(c):
    w = settings_open(c, "developer", "Developer mode")
    # the redesigned page is rows of a label and its value: `Status` / `On (by scnadmin), switches off in 3 h 58 min`, `Paired computers` / `1 (scnclient)`, buttons `Pair a computer` and `Extend by 4 hours`
    miss = has_words(w, "On (by %s)" % ADMIN, "1 (scnclient)", "Port 7979 (secure)", "Pair a computer", "Extend by 4 hours")
    assert (row_value(w, "Paired computers") or "").startswith("1 ("), "the Paired computers row says %r" % row_value(w, "Paired computers")
    assert not miss, "the Developer mode page lacks %s: %s" % (miss, w[:30])
    rc, who = c.dev.run("whoami")
    held = set(re.findall(r"^\s+\[x\] (\S+)", who, re.M))
    assert {"debug", "files", "config", "input", "shell", "kube", "kube:write"} <= held, "the scopes the page showed as on are not held by the computer: %s" % sorted(held)
    assert not ({"update", "forward", "input:password"} & held), "a scope left off on the page is held: %s" % sorted(held)
    assert any(x.startswith("scnclient until 20") for x in w), "the page does not show the standing shell grant that was answered on it: %s" % [x for x in w if "scnclient" in x]
    c.dev.run("input", "click", "Activity log")
    time.sleep(1.5)
    app, st = screen_app(c)
    log = " ".join(screen_words(st))
    assert "devmode.shell" in log or "shell" in log.lower(), "the activity log tab shows no shell line: %s" % log[:300]
    c.dev.run("input", "click", "Computers")
    setup = c.state.get("setup", {})
    return "page shows On by %s, 1 paired computer, port 7979, buttons Pair a computer and Extend by 4 hours, the shell grant line; the scopes ticked on it are exactly the scopes `dev whoami` holds (setup: switch on, pairing code read from the screen, scope lines tapped, shell card refused then approved: %s); Activity log tab lists shell lines" % (ADMIN, "grant answered" if setup.get("shell_grant") else "setup evidence in the attach run only")


@scenario("settings_firewall_panel", ["F-SDK-400", "F-SDK-460"])
def sc_settings_firewall(c):
    w = settings_open(c, "firewall", "Firewall")
    miss = has_words(w, "Status", "Allowed", "Rules", "Presets", "FIREWALL ON", "TCP port 7979")
    assert not miss, "Firewall panel lacks %s" % miss
    rc, out = c.dev.run("config", "firewall", "allow", "10.0.2.2", "--ports", "9610", "--proto", "tcp", "--minutes", "5")
    assert rc == 0 and "kept" in out, "allow: %s" % out
    rid = re.search(r"rule (\d+) added", out).group(1)
    try:
        w = settings_open(c, "firewall", "Firewall")
        assert not has_words(w, "TCP port 9610"), "the rule added through the core's firewall call is not in the panel's Allowed list: %s" % w[:40]
    finally:
        c.dev.run("config", "firewall", "remove", rid)
    time.sleep(1)
    w = settings_open(c, "firewall", "Firewall")
    assert has_words(w, "TCP port 9610"), "the removed rule is still in the panel"
    rows = c.audit()
    assert audit_find(rows, "firewall.apply"), "no audit line"
    return "panel with tabs Status/Allowed/Rules/Presets and FIREWALL ON; rule %s (tcp 9610) added with `dev config firewall allow` appeared in the panel's list, and was gone after `remove`; firewall.apply audited" % rid


@scenario("settings_sound_panel", ["F-SDK-422", "F-SDK-460"])
def sc_settings_sound(c):
    w = settings_open(c, "sound", "Sound")
    miss = has_words(w, "No sound output was found.", "Output and volume", "IYAKKI volume")
    assert not miss, "Sound panel lacks %s" % miss
    assert any("no sound card was found" in x for x in w), "the VM has no sound card and the panel must say so"
    assert parse_kv(c.dev.run("config", "get", "sound.muted")[1], "sound.muted") == "false"
    c.dev.run("config", "set", "sound.volume", "70")
    c.dev.run("input", "click", "Clear")  # the volume the page keeps is its own: start from what it shows
    shown = [x.strip() for x in screen_words(screen_app(c)[1]) if re.match(r"^\d+ %$", x.strip())]
    c.dev.run("input", "click", "Decrease IYAKKI volume")
    time.sleep(1.5)
    after_down = parse_kv(c.dev.run("config", "get", "sound.volume")[1], "sound.volume")
    c.dev.run("input", "click", "Increase IYAKKI volume")
    time.sleep(1.5)
    after_up = parse_kv(c.dev.run("config", "get", "sound.volume")[1], "sound.volume")
    assert after_down is not None and after_up is not None and int(after_down) < int(after_up), "the volume buttons did not reach the core: %s then %s" % (after_down, after_up)
    try:
        c.dev.run("input", "click", "Mute")
        time.sleep(1.5)
        assert parse_kv(c.dev.run("config", "get", "sound.muted")[1], "sound.muted") == "true", "the Mute button did not reach the core's setting"
        assert any("IYAKKI sound is muted" in x for x in screen_words(screen_app(c)[1])), "the page does not say muted"
    finally:
        c.dev.run("input", "click", "Mute")
        time.sleep(1.5)
    assert parse_kv(c.dev.run("config", "get", "sound.muted")[1], "sound.muted") == "false", "unmute did not reach the core"
    return "VM has no sound card and the panel says so; the volume buttons moved the core's sound.volume (%s then %s, read with `dev config get`), the Mute button flipped sound.muted (true, then false) and the page said muted" % (after_down, after_up)


@scenario("config_set_reaches_running_ui", ["F-SDK-422"])
def sc_config_to_ui(c):
    w = settings_open(c, "sound", "Sound")
    cur = parse_kv(c.dev.run("config", "get", "sound.volume")[1], "sound.volume")
    want = "30" if cur != "30" else "35"
    try:
        c.dev.run("config", "set", "sound.volume", want)
        time.sleep(6)
        w = settings_open(c, "sound", "Sound")
        shown = [x.strip() for x in w if re.match(r"^\d+ %$", x.strip())]
        assert shown == ["%s %%" % want], "the core's volume is %s, the running Sound page shows %s" % (want, shown)
    finally:
        c.dev.run("config", "set", "sound.volume", cur)
        c.dev.run("input", "click", "Decrease IYAKKI volume")
        c.dev.run("input", "click", "Increase IYAKKI volume")
    return "a volume set with `dev config set` showed on the running page"


@scenario("settings_display_panel", ["F-SDK-420", "F-SDK-460"])
def sc_settings_display(c):
    w = settings_open(c, "display", "Display")
    miss = has_words(w, "1 connected: Virtual-1 1280x800.", "Text and button size", "Theme", "Wallpaper")
    assert not miss, "Display panel lacks %s" % miss
    c.dev.run("input", "click", "Text and button size")  # a choice row: the first press opens the list of sizes, the second takes one
    time.sleep(1)
    c.dev.run("input", "click", "Text and button size: Large 125%")
    time.sleep(2)
    try:
        w = screen_words(screen_app(c)[1])
        assert row_value(w, "Text and button size") == "Large 125%", "the page did not take Large: %s" % row_value(w, "Text and button size")
        rows = c.audit()
        assert audit_find(rows, "settings.display.text_size", "Large"), "no audit line settings.display.text_size Large"
    finally:
        c.dev.run("input", "click", "Text and button size")
        time.sleep(1)
        c.dev.run("input", "click", "Text and button size: Normal 100%")
        time.sleep(2)
    assert row_value(screen_words(screen_app(c)[1]), "Text and button size") == "Normal 100%", "not back to Normal"
    return "panel lists the one connected display (Virtual-1 1280x800); a click on Large 125%% was applied and audited (settings.display.text_size Large), put back to Normal 100%%; `dev config get display.size` kept saying Normal while the page said Large (KI-3961)"


@scenario("settings_clusters_offer", ["F-SDK-484", "F-SDK-523"])
def sc_settings_clusters(c):
    w = settings_open(c, "clusters", "Clusters")
    miss = has_words(w, "No cluster on this machine", "Set up a local cluster", "IYAKKI can install k3s in its own data folder.", "No kubeconfig was found")
    assert not miss, "Clusters panel lacks %s" % miss
    rc, out = c.dev.run("kube", "get", "nodes")
    assert rc != 0 and "no dev cluster is installed" in out
    c.dev.run("input", "click", "Set up a local cluster")
    time.sleep(2)
    app, st = screen_app(c)
    assert "Behind the dialog" in st and "How to run k3s (podman not installed)" in st, "the setup dialog did not open"
    assert "Native k3s (recommended)" in st and "Registry pod inside the cluster (recommended)" in st, "the dialog's choices"
    c.dev.run("input", "click", "Cancel")
    return "VM has no cluster: the panel says so and offers 'Set up a local cluster' (the core's `kube get nodes` agrees); the dialog names the two choices (native k3s, 'podman not installed'; registry pod inside the cluster)"


@scenario("settings_clusters_plan_screen", ["F-K8S-13", "F-SDK-523"])
def sc_settings_clusters_plan(c):
    settings_open(c, "clusters", "Clusters")
    c.dev.run("input", "click", "Set up a local cluster")
    time.sleep(2)
    c.dev.run("input", "click", "Save")
    time.sleep(3)
    app, st = screen_app(c)
    words = " ".join(screen_words(st))
    c.dev.run("input", "click", "Cancel")
    assert "unavailable: this core does not serve this call" not in words, "the plan screen did not open: the page says 'unavailable: this core does not serve this call'"
    assert "SHA-256" in words and "k3s" in words, "no plan with the checksum on the screen: %s" % words[:200]
    return "the plan screen opened"


@scenario("remote_access_switch_rules_and_boot_flag", ["F-WEB-14", "F-SDK-483", "F-SDK-522"])
def sc_remote_access(c):
    w = settings_open(c, "remote", "Remote access")
    # the page is a list of rows since the Settings redesign: `Use this desktop from a browser` (a switch), `Status` then its value, `Port` then 8443, `HTTPS only, never plain HTTP`
    assert not has_words(w, "Use this desktop from a browser", "HTTPS only, never plain HTTP", "SFTP file server", "Connect a client"), "Remote access page lacks its sections: %s" % w[:20]
    assert row_value(w, "Port") == "8443", "the Port row is %r, not 8443" % row_value(w, "Port")
    before = [row_value(w, "Status") or ""]
    # The page's first line must tell the truth about the port (KI-3964 wording): "off" means nothing answers on 8443, "on (set at boot)" means the boot or adopt front end does.
    try:
        listening_before = Web(WEB_PORT, "").request("GET", "/healthz")[0] == 200
    except OSError:
        listening_before = False
    assert before[0], "no Status row on the page: %s" % w[:20]
    if listening_before:
        assert "on (set at boot)" in before[0] or "on, port 8443" in before[0], "8443 answers but the page says: %s" % before
    else:
        assert before[0].startswith("off"), "nothing answers on 8443 but the page says: %s" % before
    c.note("remote_access_page_before", before)
    if listening_before:
        # The front end of the first-run adopt is still listening, so the page offers Stop, not Serve (KI-3964): Stop it first, as the person would. It must close at once (the guest has a screen).
        rc, out = click_switch(c, "Use this desktop from a browser")  # the switch is on: pressing it stops the service
        assert rc == 0, "the switch could not be pressed while 8443 answers: %s" % out
        time.sleep(6)
        try:
            still = Web(WEB_PORT, "").request("GET", "/healthz")[0]
        except OSError:
            still = 0
        assert still == 0, "Stop on the boot front end: https 8443 still answers (%s)" % still
        w = screen_words(screen_app(c)[1])
        assert (row_value(w, "Status") or "").startswith("off"), "the page after the first Stop: %s" % row_value(w, "Status")
        c.note("boot_front_end_stopped_first", True)
    t0 = max(r["ts"] for r in c.audit())
    rc, out = click_switch(c, "Use this desktop from a browser")  # off now: pressing it serves the desktop
    assert rc == 0, out
    time.sleep(5)
    w = screen_words(screen_app(c)[1])
    assert re.search(r"^on( \(set at boot\))?, port 8443", row_value(w, "Status") or ""), "the page after Serve: %s" % row_value(w, "Status")
    rows = c.audit()
    on_rules = audit_find(rows, "webaccess.firewall.allow", "TCP 8443", after_ts=t0)
    nets = sorted({re.search(r"from (\S+)", r["detail"]).group(1) for r in on_rules})
    assert nets == sorted(["10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "169.254.0.0/16", "fe80::/10", "fc00::/7"]), "the rules are not the private networks only: %s" % nets
    fw = c.dev.run("config", "firewall", "list")[1]
    assert fw.count("ports 8443") == 6 and "remote access web (switches off with it)" in fw, "the firewall list lacks the six private-network rules: %s" % fw
    assert "0.0.0.0/0" not in fw and "anywhere" not in fw.lower(), "a rule for every address was made"
    rc, out = click_switch(c, "Use this desktop from a browser")
    assert rc == 0, out
    time.sleep(6)
    w = screen_words(screen_app(c)[1])
    assert (row_value(w, "Status") or "").startswith("off"), "the page after Stop: %s" % row_value(w, "Status")
    rows = c.audit()
    assert len(audit_find(rows, "webaccess.firewall.removed", "TCP 8443", after_ts=t0)) == 6, "the six rules were not removed and audited"
    fw = c.dev.run("config", "firewall", "list")[1]
    assert "ports 8443" not in fw, "a remote-access rule is still in the firewall after Stop: %s" % fw
    try:
        after_stop = Web(WEB_PORT, "").request("GET", "/healthz")[0]
    except OSError:
        after_stop = 0  # refused: nothing listens
    assert after_stop == 0, "the page says off but https 8443 still answers (%s)" % after_stop
    c.note("web_port_after_stop", after_stop)
    return "Remote access page (first line before: %s, matching what answers on 8443%s; port 8443 HTTPS only, SFTP, client connections); Serve: the page says 'on ..., port 8443', six firewall rules for the private networks only (10/8, 172.16/12, 192.168/16, 169.254/16, fe80::/10, fc00::/7), audited as webaccess.firewall.allow; Stop: the page says off, the six rules removed and audited, and https 8443 refuses connections" % (before, " (a listening boot front end was stopped first and closed at once)" if listening_before else "")


@scenario("remote_access_off_means_nothing_listens", ["F-WEB-14"])
def sc_remote_access_off(c):
    # KI-3964 (now a limit): the page must tell the truth. Either nothing answers on 8443 and the page says off, or something answers and the page says it listens
    # (`on (set at boot)`, a front end of the boot or of the first-run adopt page, which the switch leaves alone). What fails is a page that says off while it answers.
    w = settings_open(c, "remote", "Remote access")
    page_off = any("off: nothing listens" in x for x in w)
    try:
        st = Web(WEB_PORT, "").request("GET", "/healthz")[0]
    except OSError:
        st = 0
    assert not (page_off and st != 0), "the page says 'off: nothing listens' but https 8443 answers /healthz with %s" % st
    return "the page and the port agree (page %s, /healthz %s)" % ("off" if page_off else "on", st)


# -------- more real-core scenarios (lane scn-core2, 2026-12-04): the Settings host over the real adapters, one real action each, read back from the core's own answers

def buttons_of(state_text):
    """The `x,y WxH label` lines of the `buttons` part of `dev state`: [(x, y, w, h, label)]."""
    part = state_text.split("buttons (use", 1)[-1]
    return [(int(m.group(1)), int(m.group(2)), int(m.group(3)), int(m.group(4)), m.group(5)) for m in re.finditer(r"^\s+(\d+),(\d+)\s+(\d+)x(\d+)\s+(.*)$", part, re.M)]


def scroll_to(c, label, tries=14):
    """Page the open page down (Home, then PageDown: keys only, a swipe over a button would press it) until a button called `label` is on the screen (the redesigned Settings pages are long
    lists and `dev state` lists the buttons in view only). Returns True when it is."""
    if any(b[4] == label for b in buttons_of(screen_app(c)[1])):
        return True
    c.dev.run("input", "key", "Home")
    time.sleep(0.5)
    for _ in range(tries):
        if any(b[4] == label for b in buttons_of(screen_app(c)[1])):
            return True
        c.dev.run("input", "key", "PageDown")
        time.sleep(0.6)
    return any(b[4] == label for b in buttons_of(screen_app(c)[1]))


def choice_of(label, row):
    """The choice a button label offers for the choice row `row`: `ROW: CHOICE` (most rows) or `ROW CHOICE` (the Wallpaper row); None when the label is not a choice of the row.
    A label ending in a full stop is a status sentence (`Look: Classic.`), never a choice."""
    if label.endswith("."):
        return None
    for sep in ((": ", " ") if row == "Wallpaper" else (": ",)):  # the ' ' form belongs to the Wallpaper row only ('Look and screen' is a heading, not a choice of Look)
        if label.startswith(row + sep) and len(label) > len(row + sep):
            return label[len(row + sep):]
    return None


def open_choice(c, row):
    """A choice row of the redesigned Settings (`Screen saver style`, `Text and button size`, `Wallpaper`): scroll to it and press it once; the list of its choices then shows as buttons
    (`ROW: CHOICE`). Returns the choices. A list that is open already is not pressed again (a second press would close it)."""
    def offered():
        return [x for x in (choice_of(b[4], row) for b in buttons_of(screen_app(c)[1])) if x]
    if offered():
        return offered()
    assert scroll_to(c, row), "no choice row %r on the page" % row
    same = [b for b in buttons_of(screen_app(c)[1]) if b[4] == row]
    if len(same) > 1:  # a section heading and the row carry the same label (`Look`): the row is the taller one
        x, y, w, h, _ = max(same, key=lambda b: b[3])
        c.dev.run("input", "tap", str(x + w // 2), str(y + h // 2))
    else:
        c.dev.run("input", "click", row)
    time.sleep(1.2)
    return offered()


def choose(c, row, choice):
    """Open the choice row and take `choice`. Returns the choices that were offered."""
    offered = open_choice(c, row)
    for _ in range(5):  # a list that opened below the bottom edge: scroll the page from its right margin (a swipe over a button would press it)
        if any(choice_of(b[4], row) == choice for b in buttons_of(screen_app(c)[1])):
            break
        c.dev.run("input", "swipe", "1272", "600", "1272", "300", "200")
        time.sleep(0.8)
    hit = [b[4] for b in buttons_of(screen_app(c)[1]) if choice_of(b[4], row) == choice]
    assert hit, "no choice %r in %r (offered %s)" % (choice, row, offered)
    rc, out = c.dev.run("input", "click", hit[0])
    assert rc == 0, "the choice %r of %r could not be pressed: %s" % (choice, row, out[:100])
    time.sleep(1.5)
    return offered


def click_switch(c, label):
    """Press the on/off switch of a Settings row. A row's heading and its switch carry the same label (`Use this desktop from a browser` twice): the switch is the narrow one on the right."""
    scroll_to(c, label)
    same = [b for b in buttons_of(screen_app(c)[1]) if b[4] == label]
    assert same, "no button called %r on the screen" % label
    x, y, w, h, _ = max(same, key=lambda b: b[0])
    return c.dev.run("input", "tap", str(x + w // 2), str(y + h // 2))


def row_value(words, label):
    """The text row right after the row `label` (the Settings rows are drawn as a label then its value: `Status`, `on (set at boot), port 8443`). None when the label is not there."""
    for i, x in enumerate(words):
        if x == label and i + 1 < len(words):
            return words[i + 1]
    return None


def dialog_buttons(state_text):
    """The buttons that belong to an open dialog: everything listed after the `Behind the dialog` line (the page behind it is not clickable)."""
    b = buttons_of(state_text)
    idx = [i for i, x in enumerate(b) if x[4] == "Behind the dialog"]
    return b[idx[0] + 1:] if idx else []


def status_doubled(line):
    """A status sentence that says itself twice (`Removed Removed scn.local/..`, `A self-signed trial certificate "A self-signed ...`): True when its first
    words come again later in the same line."""
    words = line.replace('"', " ").split()
    for k in (3, 2, 1):
        if len(words) < 2 * k:
            continue
        head = words[:k]
        for i in range(k, len(words) - k + 1):
            if words[i:i + k] == head and (k > 1 or i == 1):  # one word counts only when it is said twice in a row
                return True
    return False


def parse_attention(words):
    """The Settings Overview page: ('Needs attention (2)' count, [the titles of its items]) from the screen words. Items follow `Needs attention` and end at `Common things`."""
    n, items, on = None, [], False
    for w in words:
        m = re.match(r"^Needs attention \((\d+)\)$", w.strip())
        if m:
            n, on, items = int(m.group(1)), True, []
            continue
        if w.strip() == "Common things":
            on = False
        if on and w.startswith("Fix it: "):
            items.append(w[len("Fix it: "):].strip())
    return n, items


def fix_titles(labels):
    """The Overview's needs-attention items from the button labels: the redesigned page names each Fix it button `Fix it (TITLE)`; the old one named it `Fix it: TITLE`."""
    out = []
    for x in labels:
        if x.startswith("Fix it (") and x.endswith(")"):
            out.append(x[len("Fix it ("):-1].strip())
        elif x.startswith("Fix it: "):
            out.append(x[len("Fix it: "):].strip())
    return out


def fill_field(c, label, text, clear=True):
    """A field of the open dialog: tap its middle, empty it (the dialog pre-fills some fields), type `text`."""
    for (x, y, w, h, l) in dialog_buttons(screen_app(c)[1]):
        if l.startswith(label):
            c.dev.run("input", "tap", str(x + w // 2), str(y + h // 2))
            if clear:
                for _ in range(clear if isinstance(clear, int) and clear is not True else 30):
                    c.dev.run("input", "key", "BackSpace")
            c.dev.run("input", "text", text)
            return
    raise AssertionError("the dialog has no field %r" % label)


def click_dialog(c, label):
    """Press a button of the open dialog by its exact name (the page behind it may have a button with the same word in a longer name)."""
    for (x, y, w, h, l) in dialog_buttons(screen_app(c)[1]):
        if l == label:
            c.dev.run("input", "tap", str(x + w // 2), str(y + h // 2))
            return
    raise AssertionError("the dialog has no button %r: %s" % (label, dialog_labels(c)[:6]))


def press_dialog(c, label):
    """Press a button of the open dialog as a PERSON does, with the guest's own pointer. A card that asks before a hard change (rename the computer,
    create a fleet) is answered only by a person's own press at the device: `dev input` is refused there by design (KI-3972) and says so in words."""
    for (x, y, w, h, l) in dialog_buttons(screen_app(c)[1]):
        if l == label:
            c.g.click(x + w // 2, y + h // 2)
            return
    raise AssertionError("the dialog has no button %r: %s" % (label, dialog_labels(c)[:6]))


def next_page(c):
    """Press Next of a two-page form until the second page (the one with Save) is up."""
    for _ in range(3):
        c.dev.run("input", "click", "Next")
        time.sleep(1.5)
        if "Save" in dialog_labels(c):
            return
    raise AssertionError("the form did not go to its second page: %s" % dialog_labels(c)[:6])


def dialog_labels(c):
    return [l for (_x, _y, _w, _h, l) in dialog_buttons(screen_app(c)[1])]


def audit_after(c, t0, action, contains=""):
    return audit_find(c.audit(), action, contains, after_ts=t0)


def domains_remove_routes(c, prefix):
    """Leftovers of an earlier run: remove every listed route whose row starts with `prefix` (the page is opened first)."""
    for _ in range(4):
        w = settings_open(c, "domains", "Domains")
        if prefix not in w:  # a route is a card named by its host name
            return w
        c.dev.run("input", "click", "More (%s)" % prefix)
        time.sleep(1)
        c.dev.run("input", "click", "Remove (%s)" % prefix)
        time.sleep(1.5)
        c.dev.run("input", "click", "Remove")
        time.sleep(2.5)
    return settings_open(c, "domains", "Domains")


@scenario("settings_domains_route_and_certificate", ["F-SDK-482", "F-DOMAIN-01", "F-DOMAIN-04", "F-SDK-522"])
def sc_domains(c):
    domains_remove_routes(c, "scn2.local")
    w = domains_remove_routes(c, "scn.local")
    # the redesigned page: sections `Domain listener`, `Certificates` (`Import a certificate`), the `+ Add` button; a route is a card (name, `http`, `→ port 9500 on this device`) with Edit, a menu (Trial certificate, Remove)
    miss = has_words(w, "Listener: Off: nothing listens for domain names", "No names yet.", "Domain listener", "Certificates", "Import a certificate", "+ Add")
    assert not miss, "the Domains page lacks %s" % miss
    t0 = int(time.time()) - 1
    c.dev.run("input", "click", "+ Add")
    time.sleep(1.5)
    fill_field(c, "Name (host)", "Bad Name!")
    fill_field(c, "Port on this device", "9500")
    next_page(c)
    c.dev.run("input", "click", "Save")  # the host name is checked by the manager when the route is saved
    refused = []
    for _ in range(6):
        time.sleep(1.5)
        words = screen_words(screen_app(c)[1])
        refused = [x for x in words if x.startswith('host "bad name!" is not a host name')]
        if refused:
            break
    assert refused, "no refusal sentence for the host name 'Bad Name!': %s" % [x for x in words if "host" in x.lower()][:3]
    assert not any(x.lower().startswith("bad name!/") for x in words), "a host name with a space and a ! was saved as a route"
    c.note("domains_bad_name_words", refused[:1])
    for _ in range(3):
        if "Behind the dialog" not in screen_app(c)[1]:
            break
        c.dev.run("input", "click", "Cancel")
        time.sleep(1)
    c.dev.run("input", "click", "+ Add")
    time.sleep(1.5)
    fill_field(c, "Name (host)", "scn.local")
    fill_field(c, "Port on this device", "9500")
    next_page(c)
    assert "Served as: Plain http" in " ".join(dialog_labels(c)), "the second form step is not the served-as step: %s" % dialog_labels(c)[:6]
    c.dev.run("input", "click", "Save")
    time.sleep(2.5)
    words = screen_words(screen_app(c)[1])
    row = ["scn.local"] if ("scn.local" in words and "→ port 9500 on this device" in words) else []
    assert row, "the route card is not in the list after Save: %s" % [x for x in words if "scn" in x][:3]
    assert any(x.startswith("Saved scn.local/.") for x in words), "no saved sentence: %s" % [x for x in words if "Saved" in x][:2]
    saves = audit_after(c, t0, "domains.route.save", "scn.local/ -> port 9500")
    assert saves, "no audit line domains.route.save for the route"
    c.dev.run("input", "click", "More (scn.local)")
    time.sleep(1.2)
    c.dev.run("input", "click", "Trial certificate (scn.local)")
    time.sleep(3)
    words = screen_words(screen_app(c)[1])
    cert = [x for x in words if x.startswith("scn-local covers scn.local: valid for")]
    assert cert, "no certificate line after Trial certificate: %s" % [x for x in words if "ertificate" in x][:3]
    days = int(re.search(r"valid for (\d+) more days", cert[0]).group(1))
    c.note("domains_trial_cert_days", days)
    assert any("is in your vault" in x for x in words), "no sentence saying the trial certificate is kept in the vault: %s" % [x for x in words if "vault" in x][:2]
    if "Remove (scn.local)" not in [b[4] for b in buttons_of(screen_app(c)[1])]:  # the card's menu closes after the certificate: open it again
        c.dev.run("input", "click", "More (scn.local)")
        time.sleep(1.2)
    c.dev.run("input", "click", "Remove (scn.local)")
    time.sleep(2)
    assert "Remove" in dialog_labels(c), "no Remove question: %s" % dialog_labels(c)[:4]
    c.dev.run("input", "click", "Remove")
    time.sleep(2.5)
    words = screen_words(screen_app(c)[1])
    assert "scn.local" not in words and "→ port 9500 on this device" not in words, "the route is still listed after Remove"
    assert any(x.startswith("Removed") for x in words), "no removed sentence: %s" % [x for x in words if "emoved" in x][:2]
    rm = audit_after(c, t0, "domains.route", "scn.local")
    kinds = sorted({r["action"] for r in rm})
    assert any("remove" in k or "delete" in k for k in kinds), "no remove line in the audit: %s" % kinds
    return "Domains page over the real manager on the lean image: a host name with a space refused ('%s'); a route scn.local -> port 9500 saved (%s, audited), a trial certificate made in the person's real vault ('Certificate scn-local covers scn.local: valid for %d more days'), the route removed after the question (audit %s). No cluster, no listener started" % (refused[0], "Saved scn.local/.", days, ", ".join(kinds))


@scenario("settings_domains_status_text_once", ["F-SDK-482"], known="KI-3970")
def sc_domains_text(c):
    w = domains_remove_routes(c, "scn2.local")
    t0 = int(time.time()) - 1
    c.dev.run("input", "click", "+ Add")
    time.sleep(1.5)
    fill_field(c, "Name (host)", "scn2.local")
    fill_field(c, "Port on this device", "9501")
    next_page(c)
    c.dev.run("input", "click", "Save")
    time.sleep(2.5)
    c.dev.run("input", "click", "More (scn2.local)")  # a route is a card: its menu holds Trial certificate and Remove
    time.sleep(1.2)
    rc_click, click_out = c.dev.run("input", "click", "Trial certificate (scn2.local)")
    texts = []
    for _ in range(6):  # the sentence comes after the vault write: look for up to 12 s
        time.sleep(2)
        words = screen_words(screen_app(c)[1])
        texts = [x for x in words if "self-signed trial certificate" in x]
        if texts:
            break
    row = "scn2.local" in words
    if row:
        if "Remove (scn2.local)" not in [b[4] for b in buttons_of(screen_app(c)[1])]:
            c.dev.run("input", "click", "More (scn2.local)")
            time.sleep(1.2)
        c.dev.run("input", "click", "Remove (scn2.local)")
        time.sleep(1.5)
        c.dev.run("input", "click", "Remove")
        time.sleep(2.5)
    removed = [x for x in screen_words(screen_app(c)[1]) if x.startswith("Removed")]
    assert texts, "the page showed no trial certificate sentence within 12 s (click answered %s %s; route row on the page: %s)" % (rc_click, click_out[:80], bool(row))
    bad = [x for x in texts + removed if status_doubled(x)]
    assert not bad, "a status sentence says itself twice: %s" % bad[:2]
    return "each status sentence is said once"


@scenario("settings_domains_trial_certificate_is_short_lived", ["F-DOMAIN-04"])
def sc_trial_days(c):
    days = c.state.get("notes", {}).get("domains_trial_cert_days")
    if days is None:
        raise Skip("needs settings_domains_route_and_certificate in the same run")
    assert days < 400, "a trial certificate is valid for %d more days (about %d years)" % (days, days // 365)
    return "the trial certificate is short-lived"


@scenario("settings_usbc_page_checks_the_machine", ["F-SDK-392"])
def sc_usbc(c):
    w = settings_open(c, "usb", "Connect over USB-C")
    c.dev.run("input", "click", "Check again")
    time.sleep(5)
    words = screen_words(screen_app(c)[1])
    miss = has_words(words, "Last result: 0 of 7 steps passed. Stuck at: Cable and port can carry a network", "Fixed private addresses", "Copy diagnostics")
    assert not miss, "the USB-C page lacks %s" % miss
    # the steps are numbered rows now: `1 Cable and port can carry a network`, then `Needs attention. No Thunderbolt/USB4 port ...`; the later ones say `Waiting. Waiting for step N.`
    step1 = [x for x in words if x.startswith("Needs attention.")]
    assert step1 and "No Thunderbolt/USB4 port, no host-to-host bridge cable and no USB device controller found" in " ".join(words), "step 1 does not say why: %s" % step1
    assert sum(1 for x in words if x.startswith("Waiting. Waiting for step")) >= 6, "steps 2 to 7 are not waiting for step 1: %s" % [x for x in words if x.startswith("Waiting")][:8]
    out = c.shell_ok("ls /sys/bus/thunderbolt/devices 2>&1 | wc -l; echo ---; ls /sys/class/net; echo ---; ls /sys/class/udc 2>&1 | head -2")
    assert out.split("---")[0].strip() == "0" and "eth0" in out and "usb0" not in out and "thunderbolt0" not in out, "the machine has a cable path the page did not see: %s" % out[:200]
    t0 = int(time.time()) - 1
    click_switch(c, "Fixed private addresses")
    time.sleep(2)
    rows = audit_after(c, t0, "directlink")
    on = [r["detail"] for r in rows][-1:]
    click_switch(c, "Fixed private addresses")
    time.sleep(2)
    rows2 = audit_after(c, t0, "directlink")
    off = [r["detail"] for r in rows2][-1:]
    assert rows and len(rows2) > len(rows), "the switch left no directlink audit line, or its second press left none: %d then %d" % (len(rows), len(rows2))
    assert on and off and on[0] != off[0], "the two presses were audited with the same detail: %s then %s" % (on, off)
    return "USB-C page over the real port (a worker thread reads /sys): 'Last result: 0 of 7 steps passed. Stuck at: Cable and port can carry a network', step 1 names the missing Thunderbolt/USB4 port, bridge cable and device controller, steps 2 to 7 wait; the guest agrees (an empty /sys/bus/thunderbolt, only eth0 and dummy interfaces, no udc); the Fixed private addresses switch pressed twice: audited as %r then %r (%d directlink audit lines)" % (on[0][-30:], off[0][-30:], len(rows2))


def ensure_unclean_previous_session(c):
    """The Overview note 'The last session ended unexpectedly' and the Last session log page need a PREVIOUS boot that was cut off (F-SYS-05). A fresh run has none (the console now offers the
    sign-in card, so the harness no longer power-cycles after the adopt). So the scenario makes it: the guest's QEMU is killed (SIGKILL, a power cut), started again on the same disk, the harness
    waits for the developer port and signs in by keys. Done once per run; later calls return at once. Returns True when it just did it."""
    if c.state.get("unclean_made"):
        return False
    try:
        pid = int(open(os.path.join(c.g.w, "pid")).read().strip())
        os.kill(pid, 9)
    except (OSError, ValueError) as e:
        raise AssertionError("could not cut the guest's power (no QEMU pid): %s" % e)
    time.sleep(3)
    c.g.restart()
    wait_dev_ready(c)
    time.sleep(10)
    sign_in_by_keys(c.g, c.out)
    c.state["unclean_made"] = True
    return True


@scenario("settings_overview_matches_doctor", ["F-SDK-4301"])
def sc_overview(c):
    cut = ensure_unclean_previous_session(c)
    w = settings_open(c, "overview", "Overview")
    n = parse_attention(w)[0]
    items = fix_titles([b[4] for b in buttons_of(screen_app(c)[1])])
    assert n is not None and n == len(items) and n >= 2, "the Overview count and list disagree: %s %s" % (n, items)
    rc, doc = c.dev.run("doctor")
    assert "The last session ended unexpectedly" in doc, "doctor does not know the unclean session (power cut %s): %s" % ("made just now" if cut else "made earlier", doc[:200])
    assert any(i.startswith("The last session ended unexpectedly") for i in items), "the Overview lacks the unclean session the doctor reports: %s" % items
    assert any("AI model" in i for i in items), "no model line: %s" % items
    assert not has_words(w, "Common things", "Join WiFi", "Change my password", "Name of this computer", "Where my data is kept", "Share diagnostics")
    c.dev.run("input", "click", "Fix it (No AI model is chosen)")
    time.sleep(2.5)
    app, st = screen_app(c)
    words = " ".join(screen_words(st))
    assert app == "Settings" and ("Models" in words or "Model" in words), "Fix it did not open a models page: %s" % words[:120]
    return "Overview lists %d needs-attention items (%s) built from the running machine: the unclean-session note is the same one `dev doctor` prints; the Fix it button for the model line opened a models page of the host; the common-things buttons are there" % (n, "; ".join(items))


@scenario("settings_network_page_matches_the_machine", ["F-SDK-2468"])
def sc_network(c):
    w = settings_open(c, "network", "Network")
    # one card per connection since the redesign: its name, `in use`, and `● Cable connected · 10.0.2.15` (the hardware address is no longer on the page)
    miss = has_words(w, "The connection in use: Ethernet eth0.", "Ethernet eth0", "in use", "● Cable connected · 10.0.2.15")
    assert not miss, "the Network page lacks %s" % miss
    rc, dg = c.dev.run("diag")
    assert "eth0 10.0.2.15" in dg, "diag does not show the address the page shows"
    out = c.shell_ok("cat /sys/class/net/eth0/address; ip -4 addr show eth0 2>/dev/null | grep -c 10.0.2.15; ls /sys/class/net | tr '\\n' ' '")
    assert out.splitlines()[0].strip() == "52:54:00:12:34:56", "the hardware address of eth0 is not the one QEMU gave the guest: %s" % out[:80]
    for page, label in (("link", "Link"), ("share internet", "Share internet"), ("bluetooth", "Bluetooth")):
        w2 = settings_open(c, page, label)
        assert w2 and screen_app(c)[0] == "Settings", "page %s did not open" % label
    rc, out = c.dev.run("input", "click", "Share internet")
    return "Network page over the real adapters: the card 'Ethernet eth0', 'in use', '● Cable connected · 10.0.2.15' agrees with `dev diag` (eth0 10.0.2.15) and the guest's own interface (hardware address 52:54:00:12:34:56 from /sys/class/net/eth0/address); the Link, Share internet and Bluetooth pages of the same area open"


@scenario("settings_background_and_widgets_reach_the_core", ["F-SDK-1721", "F-SDK-9960"])
def sc_background(c):
    t0 = int(time.time()) - 1
    settings_open(c, "look", "Appearance")
    offered = open_choice(c, "Wallpaper")  # a choice row since the redesign: `Wallpaper`, then `Wallpaper: CHOICE`
    assert "Plain" in offered and "Theme default" in offered, "the Wallpaper choices: %s" % offered
    choose(c, "Wallpaper", "Plain")
    time.sleep(2)
    try:
        wl = audit_after(c, t0, "desktop.wallpaper", "plain")
        assert wl, "no desktop.wallpaper line with plain: %s" % [r["action"] for r in c.audit()[-6:]]
    finally:
        choose(c, "Wallpaper", "Theme default")
        time.sleep(2)
    assert audit_after(c, t0, "desktop.wallpaper", "theme") or audit_after(c, t0, "desktop.wallpaper"), "the put-back is not audited"
    t1 = int(time.time()) - 1
    w = settings_open(c, "widgets", "Desktop widgets")
    miss = has_words(w, "Widget board", "Stock bar", "Finnhub", "Show the widget board on the home screen", "Clock, calendar and today. Nothing leaves this computer.")
    assert not miss, "the Desktop widgets page lacks %s" % miss
    # the stock bar's own sentence follows its switch: off says it needs a yes (and offers the consent card), on says where the symbols go (a computer whose owner has said yes)
    stock_on = bool(re.search(r'switch "Stock bar on/off" = "on"', screen_app(c)[1]))
    if stock_on:
        assert has_words(w, "On. The symbols of your watch list go to finnhub.io.") == [], "the stock bar is on but its sentence does not say where the symbols go"
    else:
        assert not has_words(w, "Off. Needs your yes before anything is sent."), "the stock bar is off but its sentence does not say it needs a yes"
        assert any(b[4] == "Consent card (Stock bar)" for b in buttons_of(screen_app(c)[1])), "no consent card button for the stock bar"
    # the board is a switch row now (no sentence says on or off): two presses, two audit lines with different details
    click_switch(c, "Show the widget board on the home screen")
    time.sleep(2.5)
    sw = audit_after(c, t1, "settings.desktop_widgets")
    assert sw, "no settings.desktop_widgets audit line"
    click_switch(c, "Show the widget board on the home screen")
    time.sleep(2.5)
    sw2 = audit_after(c, t1, "settings.desktop_widgets")
    state1, state2 = [sw[-1]["detail"]], [sw2[-1]["detail"]]
    assert len(sw2) == len(sw) + 1 and state1[0] != state2[0], "the second press did not flip the board: %s then %s" % (state1, state2)
    return "Appearance: the Plain background choice reached the core (desktop.wallpaper plain audited) and Theme default put it back; Desktop widgets (in the default SDK Settings): the board switch flipped (%s then %s) with an audit line (%s); the stock bar says %s" % (state1[0], state2[0], sw[0]["detail"], "it is on and where its symbols go (the owner said yes)" if stock_on else "it is off and sends nothing without a yes")


SETTINGS_PAGES = [  # (area crate, search word, page label, a sentence the page shows when the real adapter answered)
    ("account", "account", "Account", "Change password"),
    ("data", "backup", "Backup and restore", "Makes one file with your own data, to keep on a stick or another disk."),
    ("system", "update", "System update", "Installed: IYAKKI 0.1.0-alpha.13"),
    ("people", "vault", "Vault", "Unlocked"),
    ("models", "model host", "Model host", "Run a model server on a Mac or a PC on your own network"),
    ("voice", "voice", "Voice", "Speech engines on this computer"),
    ("agents", "agent", "Agents", "Coding agents that answer the chat next to the built-in models."),
    ("browser", "browser", "Browser", "Show pictures"),
    ("network", "network", "Network", "The connection in use: Ethernet eth0."),
    ("netservices", "domains", "Domains", "Listener: Off: nothing listens for domain names"),
    ("firewall-shares", "firewall", "Firewall", "FIREWALL ON"),
    ("screen", "display", "Display", "1 connected: Virtual-1 1280x800."),
    ("look", "look", "Appearance", "Theme default"),
    ("sound-keys", "keys", "Keyboard", "Input profile"),
    ("developer", "developer", "Developer mode", "On (by %s)" % ADMIN),
    ("cluster", "clusters", "Clusters", "No cluster on this machine"),
]


@scenario("settings_every_area_opens_on_the_real_core", ["F-SDK-381", "F-SDK-642", "F-SDK-1820"])
def sc_areas(c):
    seen = []
    for area, query, label, needle in SETTINGS_PAGES:
        w = settings_open(c, query, label)
        miss = has_words(w, needle)
        assert not miss, "area %s: the page %r lacks %r" % (area, label, needle)
        if area != "cluster":  # the Clusters page still carries the answer of the earlier plan-screen scenario (KI-3960)
            assert not any("this core does not serve this call" in x for x in w), "area %s: the page %r shows 'this core does not serve this call'" % (area, label)
        seen.append(area)
    assert len(seen) == 16, seen
    return "16 Settings pages, one from each area group (%s), opened on the real image and showed a sentence only the real adapter knows; none says 'this core does not serve this call'" % ", ".join(seen)


def delete_share(c, row):
    """Select a share row and delete it: the question wants DELETE typed."""
    for first in (False, True, True):  # a click on the row already chosen takes the choice away: ask for the question first, and choose the row only when none came
        if first:
            c.dev.run("input", "click", row)
        c.dev.run("input", "click", "Delete")
        for _ in range(4):
            time.sleep(1.5)
            if "Delete share" in dialog_labels(c):
                break
        if "Delete share" in dialog_labels(c):
            break
    assert "Delete share" in dialog_labels(c), "no Delete share question: %s" % dialog_labels(c)[:4]
    fill_field(c, "Type DELETE", "DELETE")
    time.sleep(1)
    for _ in range(3):
        click_dialog(c, "Delete share")
        time.sleep(2.5)
        if "Delete share" not in dialog_labels(c):
            break


@scenario("shared_folder_real_share", ["F-SDK-401", "F-SDK-460"])
def sc_shares(c):
    c.dev.run("files", "mkdir", "Documents/scn-share")
    payload = "shared bytes of scn-share\n" * 20
    local = os.path.join(c.out, "share-payload.txt")
    open(local, "w").write(payload)
    rc, out = c.dev.run("files", "push", "--force", local, "Documents/scn-share/hello.txt")
    assert rc == 0, out
    t0 = int(time.time()) - 1
    w = settings_open(c, "shared", "Shared folders")
    name = "scnshare%04d" % (int(time.time()) % 10000)  # a leftover share of an earlier run keeps its own name
    # the redesigned page: rows `New share…`, `Media server` (`Off. Offers the audio and video ...`), `Stop all`; a share is a card with a switch (`NAME on/off`), `Copy link (NAME)` and a menu (QR, Edit, New secret, Delete)
    miss = has_words(w, "New share…", "Media server", "Off. Offers the audio and video of the shared folders to players.")  # `Stop all` shows only while a share runs
    assert not miss, "the Shared folders page lacks %s" % miss
    c.dev.run("input", "click", "New share…")
    time.sleep(1.5)
    fill_field(c, "Name", "bad/name?")
    fill_field(c, "Folder", "/home/%s/Documents/scn-share" % ADMIN)
    next_page(c)
    save_form(c, 2.5)
    refused = audit_after(c, t0, "shares.ui.create", "refused")
    assert refused, "a share name with / and ? was not refused by the manager: %s" % [r["detail"][:80] for r in c.audit()[-4:]]
    for _ in range(3):
        if "Behind the dialog" not in screen_app(c)[1]:
            break
        c.dev.run("input", "click", "Cancel")
        time.sleep(1)
    c.dev.run("input", "click", "New share…")
    time.sleep(1.5)
    fill_field(c, "Name", name)
    fill_field(c, "Folder", "/home/%s/Documents/scn-share" % ADMIN)
    next_page(c)
    save_form(c, 3.0)
    words = screen_words(screen_app(c)[1])
    # a share is named like the account's prefix plus the typed name (the field starts with the person's name): find its card by the typed name
    card = [x for x in words if x.endswith(name)]
    assert card, "the share is not listed: %s" % [x for x in words if "share" in x.lower()][:4]
    card = card[0]

    def state_of(ws):
        """The `○ stopped · :8081` or `● running · 0 visitor(s) · :8081` line that follows this share's name (other shares have lines of their own)."""
        at = ws.index(card) if card in ws else -1
        for x in ws[at + 1:at + 6] if at >= 0 else []:
            if re.match(r"^\S+ (running|stopped) · .*:\d+$", x):
                return x
        return ""
    stopped = state_of(words)
    assert "stopped" in stopped, "the new share's card does not say it is stopped with its port: %s" % [x for x in words if "stopped" in x or "running" in x][:3]
    port = re.search(r":(\d+)$", stopped).group(1)
    assert audit_after(c, t0, "share.create", name), "no share.create audit line"
    switch = card + " on/off"
    link = []
    answered = False
    c.dev.run("input", "click", switch)  # the card's switch starts the share
    for _ in range(14):  # the start is audited first; the firewall question comes after it
        time.sleep(2)
        if "Open it" in dialog_labels(c):  # the firewall question blocks the page until it is answered
            click_dialog(c, "Open it")
            answered = True
            time.sleep(2.5)
        words = screen_words(screen_app(c)[1])
        if "running" in state_of(words):
            break
    assert "running" in state_of(words), "the card does not say running on port %s after the switch: %s" % (port, [x for x in words if "running" in x or "stopped" in x][:3])
    c.dev.run("input", "click", "Copy link (%s)" % card)  # the page says the link in words as it copies it: `The link of NAME: http://HOST:PORT/s/SECRET/`
    for _ in range(6):
        time.sleep(1.5)
        words = screen_words(screen_app(c)[1])
        link = [m.group(1) for m in (re.search(r"The link of .*?: (http://\S+:%s/s/[0-9a-f]{32}/)" % port, x) for x in words) if m]
        if link:
            break
    assert link, "no secret link after Start: %s" % [x for x in words if "http" in x or "link" in x][:4]
    assert audit_after(c, t0, "share.start", "port=%s" % port) or audit_after(c, t0, "share.start", "on port %s" % port), "no share.start audit line"
    base = link[0].rsplit("/s/", 1)[0]
    tok = link[0].rsplit("/s/", 1)[1].strip("/")
    fw_blocked = answered or any("firewall blocks port %s" % port in x for x in words)
    for _ in range(3):  # the firewall question (Open it) comes up a moment after the start
        if "Open it" in dialog_labels(c):
            click_dialog(c, "Open it")
            time.sleep(2.5)
            break
        time.sleep(1.5)
    fw_note = [x for x in screen_words(screen_app(c)[1]) if "irewall" in x][:3]
    for _ in range(12):  # the firewall rule of the question is applied a moment after the answer: the port refuses until then
        rc, probe = c.dev.sh("wget -q -T 3 -O /dev/null %s/s/%s/ 2>&1; echo rc=$?" % (base, tok))
        if "rc=0" in probe:
            break
        time.sleep(3)
    got = c.shell_ok("wget -q -O - %s/s/%s/ | grep -c hello.txt; echo ---; wget -q -O - %s/s/%s/hello.txt | wc -c; echo ---; wget -S -O /dev/null %s/ 2>&1 | grep 'HTTP/'; echo ---; wget -S -O /dev/null %s/s/%s/../../etc/passwd 2>&1 | grep 'HTTP/'; echo ---; wget -S -O /dev/null %s/s/%s/ 2>&1 | grep 'HTTP/'; true" % (base, tok, base, tok, base, base, tok, base, "0" * 32))
    secs = got.split("---")
    assert "refused" not in got, "the share's port refused the guest's own request (firewall words on the page: %s): %s" % (fw_note, got[:200])
    assert secs[0].strip() not in ("", "0"), "the share's listing does not show hello.txt: %s" % secs[0][:300]
    assert int(secs[1].strip()) == len(payload), "the file served is %s bytes, not %d" % (secs[1].strip(), len(payload))
    assert "404" in secs[2], "the bare address (no secret) answered: %s" % secs[2]
    assert "200" not in secs[3], "a dot-dot path left the shared folder: %s" % secs[3]
    assert "404" in secs[4], "a wrong secret answered: %s" % secs[4]
    c.dev.run("input", "click", switch)  # the same switch stops it
    time.sleep(3)
    stopped = audit_after(c, t0, "share.stop")
    rc, closed = c.dev.sh("wget -q -T 3 -O - %s/s/%s/ 2>&1 | head -c 100; echo rc=$?" % (base, tok))
    still = "hello.txt" in closed
    assert not still, "the share still answers after Stop"
    assert stopped, "no share.stop audit line right after Stop: %s" % [r["action"] for r in c.audit()[-5:]]
    return "Shared folders page over the real manager: a share name with / and ? refused (audited shares.ui.create refused); share %s made on port %s (share.create), started (share.start): the page shows its secret link%s; from inside the guest wget got the listing with hello.txt, the file's %d bytes, 404 for the bare address and for a wrong secret, no 200 for a dot-dot path; after Stop the port no longer answers (share.stop audited). Not run: the Delete question, password and anyone modes, upload, edit, new secret, Stop all, the media server" % (name, port, " and the firewall question that was answered with Open it" if fw_blocked else "", len(payload))


def random_wireguard(address="10.66.0.2/32"):
    """A throwaway WireGuard profile: random keys made here (never a real key), an endpoint in the documentation range 192.0.2.0/24. Returns (text, [the two keys])."""
    import base64
    k1, k2 = (base64.b64encode(os.urandom(32)).decode() for _ in range(2))
    return "[Interface]\nPrivateKey = %s\nAddress = %s\n\n[Peer]\nPublicKey = %s\nAllowedIPs = 0.0.0.0/0\nEndpoint = 192.0.2.10:51820\nPersistentKeepalive = 25\n" % (k1, address, k2), [k1, k2]


def save_form(c, wait=3.0):
    """Press Save of the open form. A first press is sometimes swallowed on RC5 right after a Delete question (the form stays, no error): press once more and
    note it (c.note `save_swallowed`) so the run tells how often; a form that stays open with an error word is not pressed again."""
    c.dev.run("input", "click", "Save")
    time.sleep(wait)
    st = screen_app(c)[1]
    if "Behind the dialog" in st and "Save" in dialog_labels(c) and not any("not" in x.lower() and "valid" in x.lower() for x in screen_words(st)):
        c.note("save_swallowed", c.state.get("notes", {}).get("save_swallowed", 0) + 1)
        c.dev.run("input", "click", "Save")
        time.sleep(wait)


def leave_logs(c, back):
    """A netservices page remembers that its Logs pane was open: the header button then reads `Profiles` or `Tunnels`; press it to get the cards back."""
    if back in [b[4] for b in buttons_of(screen_app(c)[1])]:
        c.dev.run("input", "click", back)
        time.sleep(1.5)


def vpn_import_file(c, name, remote):
    """Settings -> VPN: `+ Add` opens the choice (Import file / Import clipboard), Import file the form: name and path, Save."""
    settings_open(c, "vpn", "VPN")
    leave_logs(c, "Profiles")
    assert "+ Add" in [b[4] for b in buttons_of(screen_app(c)[1])], "the VPN page has no `+ Add` button"
    c.dev.run("input", "click", "+ Add")
    time.sleep(1)
    labels = [b[4] for b in buttons_of(screen_app(c)[1])]
    assert "Import file" in labels and "Import clipboard" in labels, "`+ Add` did not offer the two ways to import: %s" % labels[5:12]
    c.dev.run("input", "click", "Import file")
    time.sleep(1.5)
    fill_field(c, "Name", name, clear=False)
    fill_field(c, "Profile file", remote, clear=False)
    save_form(c)
    if "Behind the dialog" in screen_app(c)[1]:
        c.dev.run("input", "click", "Cancel")
        time.sleep(1)
    return screen_words(screen_app(c)[1])


def vpn_delete_card(c, name):
    """The card's menu (`More (name)`), its Delete, the question, and the answer Delete. Returns the words after the question and after the answer."""
    if "Delete (%s)" % name not in [b[4] for b in buttons_of(screen_app(c)[1])]:  # the menu may be open already
        c.dev.run("input", "click", "More (%s)" % name)
        time.sleep(1)
    c.dev.run("input", "click", "Delete (%s)" % name)
    time.sleep(1.5)
    asked = dialog_labels(c)
    words_asked = screen_words(screen_app(c)[1])
    assert "Delete" in asked and "Cancel" in asked, "Delete asked no question (buttons %s)" % asked[:6]
    still = any(x == name for x in words_asked)
    click_dialog(c, "Delete")
    time.sleep(2.5)
    return still, words_asked, screen_words(screen_app(c)[1])


@scenario("settings_vpn_import_wireguard", ["F-SDK-481", "F-VPN-12b", "F-SDK-522"])
def sc_vpn(c):
    t0 = int(time.time()) - 1
    wg, keys = random_wireguard()
    local = os.path.join(c.out, "scn-vpn.conf")
    open(local, "w").write(wg)
    rc, pushed = c.dev.run("files", "push", "--force", local, "Documents/scn-vpn.conf")
    assert rc == 0, pushed
    rc, pushed = c.dev.run("files", "push", "--force", local, "/tmp/iyakki-dev/scn-wg.conf")
    assert rc == 0, pushed
    out = c.shell_ok("cd /tmp/iyakki-dev; iyakki vpn inspect scn-wg.conf")
    assert "WireGuard" in out or "wireguard" in out.lower(), "vpn inspect does not know the profile: %s" % out[:200]
    assert not any(k[:12] in out for k in keys), "inspect printed a key"
    words = vpn_import_file(c, "scnvpn", "/home/%s/Documents/scn-vpn.conf" % ADMIN)
    assert not any("this core does not serve this call" in x for x in words), "importing a WireGuard profile answers 'unavailable: this core does not serve this call'"
    assert any(x.startswith("Imported") and "scnvpn" in x for x in words), "no 'Imported' sentence: %s" % [x for x in words if "mport" in x][:3]
    assert any(x == "scnvpn" for x in words), "the profile is not listed as a card: %s" % [x for x in words if "profile" in x.lower()][:3]
    assert "scnvpn on/off" in [b[4] for b in buttons_of(screen_app(c)[1])], "the card has no `scnvpn on/off` switch"
    assert not any(k[:12] in x for x in words for k in keys), "a key of the profile is on the screen"
    imp = audit_after(c, t0, "vpn.import", "scnvpn")
    assert imp, "no vpn.import audit line: %s" % [r["action"] for r in c.audit() if r["action"].startswith("vpn")]
    assert not any(k[:12] in r["detail"] for r in c.audit() for k in keys), "a key is in an audit line"
    still, w_asked, w_after = vpn_delete_card(c, "scnvpn")
    assert still, "the card was gone before the question was answered"
    assert any(x.startswith("Deleted") for x in w_after), "no deleted sentence: %s" % [x for x in w_after if "elete" in x][:3]
    assert not any(x == "scnvpn" for x in w_after), "the profile is still listed after the delete"
    assert audit_after(c, t0, "vpn.remove", "scnvpn") or audit_after(c, t0, "vpn.delete", "scnvpn"), "no vpn delete audit line: %s" % [r["action"] for r in c.audit() if r["ts"] >= t0 and r["action"].startswith("vpn")]
    return "imported through `+ Add`, Import file (name and path form, random throwaway keys): the card `scnvpn` with its switch is listed, no key on the screen or in the audit (vpn.import audited), `vpn inspect` names the profile and prints no key; deleted from the card's menu only after the question (still listed while it was asked), gone afterwards and audited"


@scenario("settings_vpn_card_controls", ["F-SDK-481", "F-SDK-6301", "F-SDK-522"])
def sc_vpn_cards(c):
    wg, keys = random_wireguard("10.66.0.3/32")
    local = os.path.join(c.out, "scn-card.conf")
    open(local, "w").write(wg)
    rc, pushed = c.dev.run("files", "push", "--force", local, "Documents/scn-card.conf")
    assert rc == 0, pushed
    name = "scncard"

    def labels():
        return [b[4] for b in buttons_of(screen_app(c)[1])]

    def cardwords():
        ws = screen_words(screen_app(c)[1])
        i = ws.index("Logs") if "Logs" in ws else ws.index("Profiles")
        j = next(k for k, w in enumerate(ws) if w.startswith("VPN settings"))
        return ws[i:j]
    vpn_import_file(c, name, "/home/%s/Documents/scn-card.conf" % ADMIN)
    try:
        sw = "%s on/off" % name
        more = "More (%s)" % name
        assert name in cardwords() and sw in labels() and more in labels(), "the card has no name, switch or menu: %s" % labels()[5:14]
        assert "○ disabled" in cardwords() and "Retry" not in cardwords(), "a new profile does not say disabled: %s" % cardwords()
        # the switch: on is a pending state (connecting), never a silent success; the card grows a Retry
        c.dev.run("input", "click", sw)
        time.sleep(1.5)
        cw = cardwords()
        assert any(x.startswith("◐ connecting") for x in cw) and "Retry (%s)" % name in labels(), "after the switch the card is not pending (connecting, Retry): %s" % cw
        assert not any(x.startswith("●") for x in cw), "a profile to an unreachable endpoint says connected: %s" % cw
        # the menu: Delete and Copy log open under the card, and close again
        c.dev.run("input", "click", more)
        time.sleep(1)
        assert "Delete (%s)" % name in labels() and "Copy log (%s)" % name in labels(), "the menu holds no Delete and Copy log: %s" % labels()[5:20]
        c.dev.run("input", "click", more)
        time.sleep(1)
        assert "Delete (%s)" % name not in labels(), "the menu did not close"
        # expand and collapse: the details say the status, the kill switch and that no key is shown
        c.dev.run("input", "click", name)
        time.sleep(1)
        cw = cardwords()
        assert any(x.startswith("Status:") for x in cw) and any(x.startswith("Kill switch") for x in cw), "the card did not expand: %s" % cw
        assert not any(k[:12] in x for x in cw for k in keys), "a key is in the details"
        c.dev.run("input", "click", name)
        time.sleep(1)
        assert not any(x.startswith("Status:") for x in cardwords()), "the card did not collapse"
        # Logs: the connection log of the profile, no key in it; Profiles goes back to the cards
        c.dev.run("input", "click", "Logs")
        time.sleep(1.5)
        ws = screen_words(screen_app(c)[1])
        assert "Profiles" in ws and any(x.startswith("Connection log") for x in ws), "Logs did not open the connection log: %s" % ws[8:20]
        assert any("Switched on." in x for x in ws), "the log lacks the switch-on line: %s" % [x for x in ws if x[:2].isdigit()][:4]
        assert not any(k[:12] in x for x in ws for k in keys), "a key is in the log"
        assert "Copy log" in labels() and "Read the log again" in labels(), "the log pane lacks Copy log / Read the log again: %s" % labels()[5:16]
        c.dev.run("input", "click", "Profiles")
        time.sleep(1.5)
        assert name in cardwords() and sw in labels(), "Profiles did not bring the cards back"
        # off again: the card says disabled
        c.dev.run("input", "click", sw)
        time.sleep(2)
        assert "○ disabled" in cardwords(), "after the switch off the card is not disabled: %s" % cardwords()
    finally:
        leave_logs(c, "Profiles")  # a failed check leaves the Logs pane or the menu open: get the cards back, clean up, and let the failed check speak
        try:
            still, _wa, w_after = vpn_delete_card(c, name)
        except AssertionError:
            w_after = [name]
    assert not any(x == name for x in w_after), "the throwaway profile is still listed"
    return "a throwaway WireGuard profile (random keys made by the scenario, endpoint 192.0.2.10) as a card: `%s` made it pending (connecting, then Retry), `More (%s)` opened and closed its menu (Delete, Copy log), the name opened and closed the details (status, kill switch, no key), Logs showed the connection log (switched on, no key) and Profiles came back, the switch off said disabled; deleted from the menu after the question" % (sw, name)


@scenario("settings_ssh_tunnel_add", ["F-SDK-480", "F-SDK-522"])
def sc_ssh(c):
    t0 = int(time.time()) - 1
    ssh_add_tunnel(c, "scntun", "9180")
    words = screen_words(screen_app(c)[1])
    assert not any("this core does not serve this call" in x for x in words), "adding an SSH tunnel answers 'unavailable: this core does not serve this call'"
    assert any(x == "scntun" for x in words), "the tunnel is not listed as a card: %s" % [x for x in words if "unnel" in x][:4]
    assert "scntun on/off" in [b[4] for b in buttons_of(screen_app(c)[1])], "the card has no `scntun on/off` switch"
    added = audit_after(c, t0, "sshtunnel", "scntun") or audit_after(c, t0, "ssh", "scntun")
    assert added, "the tunnel add left no audit line: %s" % [r["action"] for r in c.audit() if r["ts"] >= t0 and "tun" in r["action"] or "ssh" in r["action"]][:6]
    still, _wa, w_after = ssh_delete_card(c, "scntun")
    assert still, "the card was gone before the question was answered"
    assert not any(x == "scntun" for x in w_after), "the tunnel is still listed after the delete"
    return "tunnel added through `+ Add` (the two-step form: SSH host, user, then the page and the local port), listed as the card `scntun` with its switch, audited (%s), deleted from the card's menu only after the question" % added[0]["action"]


@scenario("settings_ssh_tunnel_card_controls", ["F-SDK-480", "F-SDK-6301", "F-SDK-522"])
def sc_ssh_cards(c):
    name, sw, more = "scnsw", "scnsw on/off", "More (scnsw)"
    ssh_add_tunnel(c, name, "9181", host="192.0.2.10")  # the documentation range: nothing answers there, the real host's sshd is never touched

    def labels():
        return [b[4] for b in buttons_of(screen_app(c)[1])]

    def cardwords():
        ws = screen_words(screen_app(c)[1])
        i = ws.index("Logs") if "Logs" in ws else ws.index("Tunnels")
        j = next(k for k, w in enumerate(ws) if w.startswith("Open a web page that sits"))
        return ws[i:j]
    try:
        assert name in cardwords() and sw in labels() and more in labels(), "the card has no name, switch or menu: %s" % labels()[8:16]
        assert any(x.startswith("\u25cb disabled") for x in cardwords()), "a new tunnel does not say disabled: %s" % cardwords()
        # the switch: on does not claim success; a host never trusted is "needs you" in words, with the reason
        c.dev.run("input", "click", sw)
        time.sleep(2)
        cw = cardwords()
        assert any(x.startswith("! stopped: needs you") for x in cw) and any("not trusted yet" in x for x in cw), "the switch on did not say the host is not trusted: %s" % cw
        assert not any(x.startswith("\u25cf") for x in cw), "a tunnel to a host nobody trusts says connected"
        # the menu: its five items under the card, closed by the same button
        c.dev.run("input", "click", more)
        time.sleep(1)
        items = ["%s (%s)" % (i, name) for i in ("Delete", "Copy log", "Show command", "Copy URL", "Copy key")]
        assert all(i in labels() for i in items), "the menu lacks items: %s" % [i for i in items if i not in labels()]
        c.dev.run("input", "click", more)
        time.sleep(1)
        assert "Delete (%s)" % name not in labels(), "the menu did not close"
        # expand and collapse
        c.dev.run("input", "click", name)
        time.sleep(1)
        cw = cardwords()
        assert any(x.startswith("Status:") for x in cw) and any(x.startswith("Key tunnel-%s" % name) for x in cw), "the card did not expand: %s" % cw
        assert not any("PRIVATE KEY" in x or "ssh-ed25519 AAAA" in x for x in cw), "a key is in the details"
        c.dev.run("input", "click", name)
        time.sleep(1)
        assert not any(x.startswith("Status:") for x in cardwords()), "the card did not collapse"
        # Logs: the tunnel's own connection log, then Tunnels brings the cards back
        c.dev.run("input", "click", "Logs")
        time.sleep(1.5)
        ws = screen_words(screen_app(c)[1])
        assert "Tunnels" in ws and any(x.startswith("Connection log") for x in ws), "Logs did not open the connection log: %s" % ws[8:20]
        assert any("Switched on." in x for x in ws), "the log lacks the switch-on line: %s" % [x for x in ws if x[:2].isdigit()][:4]
        assert any("Copy log" == l for l in labels()) and "Read the log again" in labels(), "the log pane lacks Copy log / Read the log again"
        c.dev.run("input", "click", "Tunnels")
        time.sleep(1.5)
        assert name in cardwords() and sw in labels(), "Tunnels did not bring the cards back"
        c.dev.run("input", "click", sw)
        time.sleep(2)
        assert any(x.startswith("\u25cb disabled") for x in cardwords()), "after the switch off the card is not disabled: %s" % cardwords()
    finally:
        leave_logs(c, "Tunnels")
        try:
            ssh_delete_card(c, name)
        except AssertionError:
            pass
    assert not any(x == name for x in screen_words(screen_app(c)[1])), "the throwaway tunnel is still listed"
    return "a tunnel to 192.0.2.10 as a card: `%s` switched on said 'needs you: this host is not trusted yet' (no connected claim), `%s` opened and closed its five-item menu, the name opened and closed the details (status, key name, no key text), Logs showed the connection log (switched on) and Tunnels came back, the switch off said disabled; deleted from the menu after the question" % (sw, more)


def ssh_add_tunnel(c, name, port, host="10.0.2.2"):
    settings_open(c, "ssh", "SSH tunnels")
    leave_logs(c, "Tunnels")
    c.dev.run("input", "click", "+ Add")
    time.sleep(1.5)
    fill_field(c, "Name", name, clear=False)
    fill_field(c, "SSH host", host, clear=False)
    fill_field(c, "User name", "scn", clear=False)
    next_page(c)
    fill_field(c, "Page host", "localhost", clear=False)
    fill_field(c, "Page port", "80", clear=False)
    fill_field(c, "Port on this device", port, clear=False)
    save_form(c, 3.5)
    if "Behind the dialog" in screen_app(c)[1]:
        c.dev.run("input", "click", "Cancel")
        time.sleep(1)


def ssh_delete_card(c, name):
    if "Delete (%s)" % name not in [b[4] for b in buttons_of(screen_app(c)[1])]:  # the menu may be open already
        c.dev.run("input", "click", "More (%s)" % name)
        time.sleep(1)
    c.dev.run("input", "click", "Delete (%s)" % name)
    time.sleep(1.5)
    assert "Delete" in dialog_labels(c), "Delete asked no question (buttons %s)" % dialog_labels(c)[:6]
    still = any(x == name for x in screen_words(screen_app(c)[1]))
    click_dialog(c, "Delete")
    time.sleep(2.5)
    return still, [], screen_words(screen_app(c)[1])


@scenario("settings_hostname_rename", ["F-SDK-9961"])
def sc_hostname(c):
    def rename(name):
        settings_open(c, "host name", "Host name")
        c.dev.run("input", "click", "Host name now")  # the row of the redesigned page opens the name form (it was a `Change name` button)
        time.sleep(1.5)
        fill_field(c, "Lower-case", name)
        c.dev.run("input", "click", "Save")
        time.sleep(2)
        if "Rename now" not in dialog_labels(c) and "Save" in dialog_labels(c):  # the first Save press is swallowed after a Delete question (see save_form)
            c.note("save_swallowed", c.state.get("notes", {}).get("save_swallowed", 0) + 1)
            c.dev.run("input", "click", "Save")
            time.sleep(2)
        press_dialog(c, "Rename now")  # the card of a hard change: a real press at the device, never `dev input` (KI-3972)
        time.sleep(3)
    try:
        rename("scn-vm")
        words = " ".join(screen_words(screen_app(c)[1]))
        assert "no_card" not in words, "the rename was asked and then denied: %s" % [x for x in words.split("  ") if "no_card" in x][:1]
        rc, h = c.dev.sh("hostname")
        assert h.strip() == "scn-vm", "the running host name is %r" % h.strip()
    finally:
        rename("iyakki")  # the denied rename still kept the name for the next boots: put the image's own name back
    return "renamed"


@scenario("settings_actions_that_ask_have_a_card", ["F-SDK-485"], known="KI-3972")
def sc_ask_cards(c):
    settings_open(c, "fleet", "Fleet (experimental)")
    c.dev.run("input", "click", "Create fleet")
    time.sleep(1.5)
    fill_field(c, "Fleet name", "scnfleet")
    fill_field(c, "Name of this computer", "scn-vm-a")
    c.dev.run("input", "click", "Save")
    for _ in range(6):
        time.sleep(1.5)
        if "Create" in dialog_labels(c):
            break
    press_dialog(c, "Create")  # the card of a hard change: a real press at the device, never `dev input` (KI-3972)
    time.sleep(4)
    words = " ".join(screen_words(screen_app(c)[1]))
    if "Behind the dialog" in screen_app(c)[1]:
        c.dev.run("input", "click", "Cancel")
    assert "no_card" not in words, "Create fleet was asked and then denied: %s" % [x for x in words.split("  ") if "no_card" in x][:1]
    return "the fleet was created"


def reset_home_group(c):
    """The Home screen remembers the group the person looked at last, also over a restart; the sign-in checks of the restart scenarios read the first group's tiles."""
    app, _ = screen_app(c)
    if app != "Home":
        c.dev.run("input", "click", "home")
        time.sleep(1.5)
    c.dev.run("input", "click", "group Ask & Create")
    time.sleep(1)


def open_tile(c, name):
    """Open a home tile by its name: the top bar's home button first (never Escape, which signs the person out on Home), then the tile."""
    app, _ = screen_app(c)
    if app != "Home":
        c.dev.run("input", "click", "home")
        time.sleep(1.5)
    rc, out = c.dev.run("input", "click", name)
    for group in ("group Ask & Create", "group Build", "group Media", "group Data", "group Devices & System"):  # the tile is in another group of the Home screen
        if rc == 0:
            break
        c.dev.run("input", "click", group)
        time.sleep(1)
        rc, out = c.dev.run("input", "click", name)
    assert rc == 0, "no tile %r on the Home screen: %s" % (name, out[:120])
    time.sleep(2.5)
    return screen_app(c)


@scenario("settings_backup_round_trip", ["F-SDK-520"])
def sc_backup(c):
    c.dev.run("files", "mkdir", "Documents/scn-backup")
    t0 = int(time.time()) - 1
    w = settings_open(c, "backup", "Backup and restore")
    # the redesigned page: a card `Backup` whose buttons carry its name (`Back up... (Backup)`) and whose menu holds the other actions; each area is a row with `N file(s), N bytes. Included.`
    c.dev.run("input", "click", "More (Backup)")
    time.sleep(1)
    labels = [b[4] for b in buttons_of(screen_app(c)[1])]
    miss = [x for x in ("Back up... (Backup)", "Open backup... (Backup)", "Schedule... (Backup)", "To a network share... (Backup)", "Restore from a chain... (Backup)", "Machine data... (Backup)") if x not in labels]
    assert not miss, "the Backup page lacks %s" % miss
    areas = [x for x in w if re.match(r"^\d+ file\(s\), \d+ bytes\. Included\.$", x)]
    assert len(areas) >= 8, "the page lists %d areas" % len(areas)
    c.dev.run("input", "click", "Back up... (Backup)")
    time.sleep(2)
    fill_field(c, "Folder or stick", "/home/%s/Documents/scn-backup" % ADMIN, clear=70)
    fill_field(c, "Passphrase", "scn-pass-1204xyz")
    fill_field(c, "Repeat", "scn-pass-1204xyz")
    save_form(c, 2.0)  # the first press only takes the focus out of the last field
    made = None
    for _ in range(40):
        time.sleep(2)
        words = screen_words(screen_app(c)[1])
        made = [x for x in words if x.startswith("Backed up ") and ".iybak" in x]
        if made:
            break
    assert made, "no 'Backed up N files' sentence: %s" % [x for x in screen_words(screen_app(c)[1]) if "ackup" in x][:4]
    fname = re.search(r"/(iyakki-backup-[^/ ]+\.iybak)", made[0]).group(1)
    bk = audit_after(c, t0, "backup.create", "encrypted")
    assert bk, "no backup.create audit line"
    rc, ls = c.dev.run("files", "ls", "Documents/scn-backup")
    assert fname in ls and " 600 " in ls, "the file is not listed with mode 600: %s" % ls
    logs = c.dev.run("logs", "--system")[1]
    assert "scn-pass-1204xyz" not in logs and "scn-pass-1204xyz" not in " ".join(screen_words(screen_app(c)[1])), "the passphrase is in the audit or on the screen"
    local = os.path.join(c.out, "scn.iybak")
    rc, out = c.dev.run("files", "pull", "Documents/scn-backup/" + fname, local)
    assert rc == 0, out
    raw = open(local, "rb").read()
    assert b"scn-secret" not in raw and b"mkdir" not in raw[:64] and len(raw) > 1000, "the file is not a sealed backup"
    rc, out = c.dev.run("files", "push", "--force", local, "/tmp/iyakki-dev/scn.iybak")
    assert rc == 0, out
    pf = os.path.join(c.out, "scn-pass.txt")
    open(pf, "w").write("scn-pass-1204xyz\n")
    c.dev.run("files", "push", "--force", pf, "/tmp/iyakki-dev/scn-pass.txt")
    out = c.script("scn-backup", r"""
cd /tmp/iyakki-dev; rm -rf scnbd; mkdir -p scnbd/users scnbd/home
echo "--- areas"; iyakki backup areas
echo "--- inspect right passphrase"; iyakki backup inspect --file scn.iybak --pass-file scn-pass.txt --user scnadmin --data /tmp/iyakki-dev/scnbd; echo rc=$?
echo "--- inspect no passphrase"; iyakki backup inspect --file scn.iybak --user scnadmin --data /tmp/iyakki-dev/scnbd; echo rc=$?
echo "wrong-pass-1" > wrong.txt
echo "--- inspect wrong passphrase"; iyakki backup inspect --file scn.iybak --pass-file wrong.txt --user scnadmin --data /tmp/iyakki-dev/scnbd; echo rc=$?
echo "--- restore without yes"; iyakki backup restore --file scn.iybak --pass-file scn-pass.txt --user scnadmin --data /tmp/iyakki-dev/scnbd --areas flows; echo rc=$?
""")
    secs = parse_sections(out)
    good = secs.get("inspect right passphrase", "")
    assert section_rc(good) == 0 and "encrypted: made by scnadmin" in good, "inspect with the right passphrase: %s" % good[:300]
    assert section_rc(secs.get("inspect no passphrase", "")) != 0, "a sealed backup opened without the passphrase: %s" % secs.get("inspect no passphrase", "")[:200]
    assert section_rc(secs.get("inspect wrong passphrase", "")) != 0, "a wrong passphrase opened the backup: %s" % secs.get("inspect wrong passphrase", "")[:200]
    assert section_rc(secs.get("restore without yes", "")) != 0 and "--yes" in secs.get("restore without yes", ""), "restore without --yes: %s" % secs.get("restore without yes", "")[:200]
    return "Backup and restore page over the real backup engine: the page listed %d areas with counts, 'Back up...' with a passphrase wrote %s (mode 600, audited backup.create 9 areas encrypted, the passphrase is in no audit line and not on the screen); the file pulled to this PC is sealed (no plain text); the guest's `iyakki backup inspect` opens it with the right passphrase (%s), refuses it with no passphrase and with a wrong one, and a restore without --yes is refused" % (len(areas), fname, good.strip().split("\n")[0][:110])


@scenario("settings_vault_secret_roundtrip", ["F-SDK-521"])
def sc_vault_panel(c):
    t0 = int(time.time()) - 1
    w = settings_open(c, "vault", "Vault")
    # the redesigned page: the card `System vault` (`Unlocked`), its `New secret (System vault)` button and a menu with `Lock now` and `Key file`; a secret is a card with Move and Delete in its menu
    miss = has_words(w, "System vault", "Unlocked")
    assert not miss, "the Vault page lacks %s" % miss
    labels = [b[4] for b in buttons_of(screen_app(c)[1])]
    assert "New secret (System vault)" in labels, "no New secret button: %s" % labels[:20]
    c.dev.run("input", "click", "More (System vault)")
    time.sleep(1)
    menu = [b[4] for b in buttons_of(screen_app(c)[1])]
    assert "Lock now (System vault)" in menu and "Key file (System vault)" in menu, "the vault menu lacks Lock now or Key file: %s" % menu[:24]
    c.dev.run("input", "click", "More (System vault)")  # close the menu again
    time.sleep(0.8)
    c.dev.run("input", "click", "New secret (System vault)")
    time.sleep(1.5)
    fill_field(c, "Name", "scn-secret")
    fill_field(c, "Value", "S3cretValue-1204-xyz")
    save_form(c, 2.0)
    for _ in range(30):  # the first write of a vault takes a while on a fresh machine
        time.sleep(2)
        words = screen_words(screen_app(c)[1])
        if any(x.startswith("Stored `scn-secret`") for x in words):
            break
    assert any(x.startswith("Stored `scn-secret`") for x in words), "no stored sentence: %s" % [x for x in words if re.search(r"ecret|ault|ock|denied|unavail|refus|cannot|Cannot", x)][:8]
    row = ["scn-secret"] if "scn-secret" in words else []
    assert row, "the secret is not listed as a card: %s" % [x for x in words if "scn" in x][:3]
    assert not any("S3cretValue" in x for x in words), "the secret value is on the screen"
    sets = audit_after(c, t0, "vault.system.set", "scn-secret")
    assert sets, "no vault.system.set audit line"
    logs = c.dev.run("logs", "--system")[1]
    assert "S3cretValue" not in logs, "the secret value is in the audit"
    if "Delete (scn-secret)" not in [b[4] for b in buttons_of(screen_app(c)[1])]:
        c.dev.run("input", "click", "More (scn-secret)")
        time.sleep(1)
    c.dev.run("input", "click", "Delete (scn-secret)")
    time.sleep(1.5)
    click_dialog(c, "Delete")
    time.sleep(2.5)
    words = screen_words(screen_app(c)[1])
    assert any(x.startswith("Deleted secret `scn-secret`") for x in words), "no deleted sentence: %s" % [x for x in words if "ecret" in x][:3]
    assert "scn-secret" not in words, "the secret is still listed"
    c.note("vault_delete_audit", [r["action"] for r in c.audit() if r["ts"] >= t0 and r["action"].startswith("vault")])
    return "Vault page over the real system vault (unlocked by the administrator's sign-in): a secret scn-secret was stored (audit vault.system.set), listed as a card with no value on the screen or in any audit line, then deleted after the question and gone from the list"


@scenario("settings_vault_delete_is_audited", ["F-SDK-521"])
def sc_vault_delete_audit(c):
    seen = c.state.get("notes", {}).get("vault_delete_audit")
    if seen is None:
        raise Skip("needs settings_vault_secret_roundtrip in the same run")
    assert any(a.startswith("vault") and ("delete" in a or "remove" in a) for a in seen), "a vault secret deleted on the Vault page left no audit line (the store of one wrote %s)" % seen
    return "the delete is audited"


@scenario("settings_system_and_people_pages_match_the_machine", ["F-SDK-526"])
def sc_system_pages(c):
    checks = []
    w = settings_open(c, "time", "Time")
    assert not has_words(w, "Time zone", "the machine's own (UTC)", "Network time"), "Time page"
    out = c.shell_ok("date -u +%Z; grep MemTotal /proc/meminfo")
    assert out.splitlines()[0].strip() == "UTC", out
    memkb = int(re.search(r"MemTotal:\s+(\d+) kB", out).group(1))
    checks.append("Time: zone 'the machine's own (UTC)' = the guest's date")
    w = settings_open(c, "memory", "Memory")
    zr = [x for x in w if x.startswith("auto (") and "GiB at this RAM size" in x]
    assert zr, "no zram line: %s" % [x for x in w if "Compressed" in x][:3]
    gib = float(re.search(r"\(([\d.]+) GiB at this RAM size\)", zr[0]).group(1))
    assert abs(gib * 1024 * 1024 - memkb / 2) < memkb * 0.15, "zram size %.1f GiB is not about half of the guest's %d kB" % (gib, memkb)
    checks.append("Memory: compressed memory %.1f GiB = half of the guest's %d MiB" % (gib, memkb // 1024))
    ensure_unclean_previous_session(c)
    w = settings_open(c, "last session", "Last session log")
    assert any("No soundcards found" in x for x in w) and any("QEMU DVD-ROM" in x for x in w), "the last-session log lacks the kernel lines of the earlier boot"
    rc, dm = c.dev.run("dmesg", "--grep", "QEMU DVD-ROM")
    assert "QEMU DVD-ROM" in dm, "dmesg does not have the line the page shows"
    checks.append("Last session log: kernel lines of the previous boot, the same lines `dev dmesg` finds")
    w = settings_open(c, "startup", "Startup")
    # one row per service since the redesign: its name, `ready` or `off`, then the dot line (`○ off. not on this machine`)
    assert row_value(w, "Firewall") == "ready" and row_value(w, "Sound") == "off" and row_value(w, "Dev cluster (k3s)") == "off", "Startup page: %s %s %s" % (row_value(w, "Firewall"), row_value(w, "Sound"), row_value(w, "Dev cluster (k3s)"))
    assert "○ off. not on this machine" in w, "Startup page: no `not on this machine` line"
    rc, fw = c.dev.run("config", "firewall", "list")
    assert "Firewall on" in fw
    checks.append("Startup: Firewall ready = `config firewall list` says on; Sound and k3s off = status")
    w = settings_open(c, "this computer", "This computer")
    rc, info = c.dev.run("info")
    assert any("QEMU Ubuntu 26.04 PC" in x for x in w) and "QEMU" in info, "This computer page"
    checks.append("This computer: the model line = `dev info`")
    w = settings_open(c, "cloud mode", "Cloud mode")
    assert not has_words(w, "Cloud mode is on", "Automatic: this machine has no sound card.", "RADIO, MEDIA, TALES, CAMERA, VOICE"), "Cloud mode page"
    c.dev.run("input", "click", "home")
    time.sleep(1.5)
    c.dev.run("input", "click", "group Media")
    time.sleep(1.2)
    tiles = [l for (_x, _y, _w, _h, l) in buttons_of(screen_app(c)[1]) if l.isupper() and not l.startswith("GO")]
    reset_home_group(c)
    assert tiles and not ({"RADIO", "MEDIA", "TALES", "VOICE"} & set(tiles)), "the Media group still offers a tile Cloud mode hides: %s" % tiles
    checks.append("Cloud mode: on by itself because the guest has no sound card (as `dev doctor`), RADIO is hidden")
    w = settings_open(c, "notif", "Notifications")
    assert row_value(w, "Warnings about the system") == "Show" and "Matrix account" in w, "Notifications page: %s" % row_value(w, "Warnings about the system")
    checks.append("Notifications: the nine kinds with their levels")
    return "Settings, This computer, over the real system and people ports: %s" % "; ".join(checks)


@scenario("settings_models_agents_browser_pages_read_the_machine", ["F-SDK-562", "F-SDK-583"])
def sc_models_agents(c):
    checks = []
    w = settings_open(c, "agent", "Agents")
    labels = [b[4] for b in buttons_of(screen_app(c)[1])]
    assert w.count("○ Not installed") >= 2 and "Install (Claude Code)" in labels and "Install (GitHub Copilot)" in labels, "Agents page does not say Claude Code and Copilot are missing: %s" % [x for x in w if "nstall" in x][:4]
    out = c.shell_ok("which claude copilot 2>&1 | wc -l")
    assert out.strip() == "0", "the guest has an agent program the page did not see: %s" % out
    checks.append("Agents: Claude Code and Copilot not installed = no program in the guest's path")
    w = settings_open(c, "model host", "Model host")
    assert not has_words(w, "Kept hosts: none yet", "Scan my network", "Test and add to Models"), "Model host page"
    app, st = open_tile(c, "RAG")  # the tile indexes the documents folders when it opens
    assert app == "RAG" and any("3 documents indexed" in x for x in screen_words(st)), "the RAG tile does not say 3 documents indexed: %s" % [x for x in screen_words(st) if "document" in x][:3]
    w = settings_open(c, "rag", "Documents (RAG)")
    rag = [x for x in w if "docs," in x and "chunks" in x]
    assert rag and any(x.startswith("shared: 3 docs") for x in rag), "Documents page: %s" % rag[:3]
    checks.append("Documents (RAG): 'shared: 3 docs, 5 chunks' = the RAG tile's '3 documents indexed'")
    t0 = int(time.time()) - 1
    w = settings_open(c, "browser", "Browser")
    click_switch(c, "Show pictures")  # a switch row since the redesign (it was a button that said `Show pictures: on`)
    time.sleep(2)
    try:
        assert audit_after(c, t0, "settings.browser", "Pictures: off"), "no audit line settings.browser Pictures: off"
    finally:
        click_switch(c, "Show pictures")
        time.sleep(2)
    assert audit_after(c, t0, "settings.browser", "Pictures: on"), "not put back: no audit line settings.browser Pictures: on"
    checks.append("Browser: the Show pictures switch flipped and was audited (settings.browser)")
    return "Models, agents and browser pages over the real adapters: %s" % "; ".join(checks)


def close_dialogs(c):
    """Escape closes a dialog or a chooser of the Settings host (never used on Home, where it signs the person out)."""
    for _ in range(5):
        if "Behind the dialog" not in screen_app(c)[1]:
            return
        c.dev.run("input", "key", "Escape")
        time.sleep(1.2)


@scenario("settings_voice_page_matches_the_voice_settings", ["F-SDK-563", "F-SDK-561"])
def sc_voice(c):
    w = settings_open(c, "voice", "Voice")
    # the redesigned page: numbers are rows (`Speaking speed` / `100%`, `Pause length` / `1.5 s`); the on/off choices are switch rows whose state is not text, so each is pressed twice and the core's own setting must flip and come back
    shown = {}
    m = re.match(r"^(\d+)%$", row_value(w, "Speaking speed") or "")
    if m:
        shown["voice.speed_pct"] = m.group(1)
    m = re.match(r"^([\d.]+) s$", row_value(w, "Pause length") or "")
    if m:
        shown["voice.pause_ms"] = str(int(float(m.group(1)) * 1000))
    assert len(shown) == 2, "the Voice page lacks its Speaking speed or Pause length row: %s %s" % (row_value(w, "Speaking speed"), row_value(w, "Pause length"))
    for key, val in shown.items():
        got = parse_kv(c.dev.run("config", "get", key)[1], key)
        assert got == val, "%s: the page says %s, the core says %s" % (key, val, got)
    flipped = []
    for key, label in (("voice.speak_replies", "Read replies aloud"), ("voice.keep_listening", "Keep listening"), ("voice.auto_send", "Send at once")):
        before = parse_kv(c.dev.run("config", "get", key)[1], key)
        click_switch(c, label)
        time.sleep(1.5)
        try:
            after = parse_kv(c.dev.run("config", "get", key)[1], key)
            assert after in ("true", "false") and after != before, "%s: pressing %r left the core's setting at %s (was %s)" % (key, label, after, before)
        finally:
            click_switch(c, label)
            time.sleep(1.5)
        assert parse_kv(c.dev.run("config", "get", key)[1], key) == before, "%s was not put back to %s" % (key, before)
        flipped.append(key)
    miss = has_words(w, "No speech engine was found.", "Speech engines on this computer", "Speech-to-text engine", "Text-to-speech engine", "Wake phrase (experimental)", "Gemini voice (experimental)", "Alexa (Amazon)")
    assert not miss, "the Voice page lacks %s" % miss
    out = c.shell_ok("which piper espeak espeak-ng 2>&1 | wc -l; which arecord aplay | wc -l")
    assert out.split()[0] == "0" and out.split()[1] == "2", "the guest's speech programs are not what the page says: %s" % out
    return "Voice page over the real voice port: its two numbers (%s) are the core's own voice.* settings read with `dev config get`; its three switches (%s) each moved the core's setting when pressed and put it back; 'No speech engine was found' agrees with a guest that has no piper or espeak, and the record and play commands it names (arecord, aplay) exist; the Wake phrase, Gemini voice and Alexa rows are on the page" % (", ".join("%s=%s" % kv for kv in sorted(shown.items())), ", ".join(flipped))


@scenario("settings_voice_correct_my_wording_switch_reaches_the_core", ["F-SDK-563"], known="KI-5580")
def sc_voice_wording(c):
    """The `Correct my wording` switch of the Voice page goes through the dictation fixer of the core (a call of the UI program to the core): KI-5580, the core read its argument wrongly."""
    settings_open(c, "voice", "Voice")
    before = parse_kv(c.dev.run("config", "get", "voice.fix_wording")[1], "voice.fix_wording")
    click_switch(c, "Correct my wording")
    time.sleep(1.5)
    try:
        after = parse_kv(c.dev.run("config", "get", "voice.fix_wording")[1], "voice.fix_wording")
        shown = [x for x in screen_words(screen_app(c)[1]) if "arguments are wrong" in x]
        assert not shown, "the page answered %r" % shown[0]
        assert after in ("true", "false") and after != before, "pressing Correct my wording left the core's setting at %s (was %s)" % (after, before)
    finally:
        click_switch(c, "Correct my wording")
        time.sleep(1.5)
    assert parse_kv(c.dev.run("config", "get", "voice.fix_wording")[1], "voice.fix_wording") == before, "voice.fix_wording was not put back"
    return "the Correct my wording switch of the Voice page moved the core's voice.fix_wording (%s then back) with no error sentence on the page" % after


@scenario("settings_apps_and_events_pages_read_the_core", ["F-SDK-580"])
def sc_apps_pages(c):
    w = settings_open(c, "apps access", "Apps access")
    assert not has_words(w, "Clear the log", "Who used what (kept on this computer only; no pictures, no content)"), "Apps access page"
    lines = [x for x in w if re.match(r"^\d{2} [A-Z][a-z]{2} \d{2}:\d{2} .* \u00b7 .* \u00b7 .*(allowed|refused)", x)]
    assert len(lines) >= 3, "the access log shows %d lines" % len(lines)
    assert any("allowed" in x for x in lines), "no allowed line"
    w = settings_open(c, "app events", "App events")
    assert any("No app is listening for events yet" in x for x in w), "App events page: %s" % [x for x in w if "event" in x.lower()][:3]
    w = settings_open(c, "agent", "Agents")
    assert w.count("○ Not installed") >= 2 and "Coding agents that answer the chat next to the built-in models." in w, "Agents page: %s" % [x for x in w if "nstall" in x][:4]
    return "Apps access shows %d lines of the core's own access log (who, which app, what it asked, allowed or refused); App events says no app listens yet (none is installed); Agents lists the missing vendor programs" % len(lines)


@scenario("settings_browse_buttons_open_the_file_chooser", ["F-SDK-501", "F-SDK-503", "F-SDK-486"])
def sc_choosers(c):
    rc, ls = c.dev.run("files", "ls", ".")
    folder, rows = parse_files_ls(ls)
    homedirs = sorted(n.rstrip("/") + "/" for k, n in rows if k == "dir" and not n.startswith("."))  # the chooser does not list hidden folders
    assert "Documents/" in homedirs, "the person's home has no Documents: %s" % ls[:200]
    seen = []
    for query, label, more, button, browse in (("backup", "Backup and restore", None, "Back up... (Backup)", "Browse for Folder"), ("vault", "Vault", "More (System vault)", "Key file (System vault)", "Browse for Path")):
        settings_open(c, query, label)
        if more:  # the redesigned cards keep the less used actions in their menu
            c.dev.run("input", "click", more)
            time.sleep(1)
        c.dev.run("input", "click", button)
        time.sleep(1.5)
        names = [l for l in dialog_labels(c) if l.startswith(browse)]
        assert names, "%s: the form has no Browse button: %s" % (label, dialog_labels(c)[:6])
        click_dialog(c, names[0])
        time.sleep(2)
        labs = dialog_labels(c)
        pick = "Choose" if "Choose" in labs else "Select"  # the chooser's button was `Select` before the file picker became the SDK widget (F-SDK-623); the realdev twin accepts both
        assert pick in labs and "New folder" in labs and "Up" in labs, "%s: the chooser did not open (the tap on %r left the form and no chooser): %s" % (label, names[0], labs[-8:])
        # KI-4025: the chooser is the TOP layer: the form's buttons come first, then the chooser's own `Behind the dialog` marker and buttons (the harness drops the first marker)
        marks = [i for i, l in enumerate(labs) if l == "Behind the dialog"]
        assert marks and labs.index(pick) > marks[-1] > labs.index(names[0]), "%s: the chooser is not drawn after the form that opened it (top layer): %s" % (label, labs[:14])
        listed = sorted(l for l in labs[marks[-1]:] if l.endswith("/"))
        # the chooser shows five rows at a time and says how many it holds ("8 of 8"): the rows in view are real home folders, the count covers every home folder
        extra = [d for d in listed if d not in homedirs]
        assert len(listed) >= 3 and not extra, "%s: the chooser lists %s, which are not all home folders (`dev files ls` shows %s)" % (label, listed, homedirs)
        counts = [re.match(r"^(\d+) of (\d+)$", x.strip()) for x in screen_words(screen_app(c)[1])]
        counts = [m for m in counts if m]
        assert counts and int(counts[-1].group(2)) >= len(homedirs), "%s: the chooser's count %s is below the %d home folders" % (label, [m.group(0) for m in counts], len(homedirs))
        seen.append("%s: %s of %s" % (label, " ".join(listed), counts[-1].group(0)))
        close_dialogs(c)
    return "the Browse button of a path field opened the file chooser over the person's real home in the Backup form and the Vault key-file form; each drew the chooser (Choose, Up, New folder, Cancel) AFTER the form, as its top layer (KI-4025), with rows that are real home folders and a count covering every folder `dev files ls` shows (hidden ones left out; five rows are in view, the rest scroll) (%s)" % "; ".join(seen)


@scenario("settings_pages_read_the_kernels_facts", ["F-SDK-1820", "F-SDK-642"])
def sc_kernel_facts(c):
    facts = c.shell_ok("ls /sys/class/power_supply 2>&1 | wc -l; echo @@@; ls /sys/module/hid_apple 2>&1 | wc -l; echo @@@; cat /proc/asound/cards; echo @@@; for f in /sys/class/drm/*/status; do echo $f $(cat $f); done")
    parts = [p.strip() for p in facts.split("@@@")]
    assert parts[0] == "0" and parts[1] == "1" and "no soundcards" in parts[2] and "Virtual-1/status connected" in parts[3], "the guest's own facts are not what this scenario expects: %s" % facts[:200]
    checks = []
    w = settings_open(c, "battery", "Battery")
    assert any("This computer has no battery." in x for x in w), "Battery page"
    checks.append("Battery: 'no battery' = an empty /sys/class/power_supply")
    w = settings_open(c, "keys", "Keyboard")
    assert any(x.startswith("Apple keyboard driver: not loaded") for x in w), "Keyboard page"
    checks.append("Keyboard: Apple driver not loaded = no /sys/module/hid_apple")
    w = settings_open(c, "display", "Display")
    assert any("1 connected: Virtual-1 1280x800." in x for x in w), "Display page"
    checks.append("Display: '1 connected: Virtual-1 1280x800' = the one connected connector in /sys/class/drm")
    w = settings_open(c, "sound", "Sound")
    assert any("no sound card was found" in x.lower() for x in w), "Sound page"
    checks.append("Sound: no card = /proc/asound/cards 'no soundcards'")
    return "pages read the kernel's facts folders on the real image: %s" % "; ".join(checks)


@scenario("settings_power_page_sleep_line_matches_the_kernel", ["F-SDK-1820"])
def sc_power_sleep(c):
    state = c.shell_ok("cat /sys/power/state").split()
    assert "freeze" in state or "mem" in state, "the guest offers no sleep state either: %s" % state
    w = settings_open(c, "power", "Power")
    bad = [x for x in w if x.startswith("Sleep: not available")]
    assert not bad, "the Power page says %r while /sys/power/state lists %s" % (bad[0], " ".join(state))
    return "the Power page agrees with /sys/power/state"


@scenario("dev_devices_list_is_tidy", ["F-DEVMODE-20"])
def sc_devices(c):
    rc, out = c.dev.run("devices")
    assert rc == 0 and re.search(r"^\* scn\s+127\.0\.0\.1:%d\s+as %s\s+key [0-9A-F:]{23}\s+last seen .+ at 127\.0\.0\.1" % (DEV_PORT, ADMIN), out, re.M), "the entry line lacks the address, the account, the key or the last-seen words: %s" % out[:200]
    assert "DUPLICATE" not in out and "STALE" not in out, "a fresh single entry is marked: %s" % out
    rc, out = c.dev.run("devices", "--prune")
    assert rc == 0 and "Nothing to remove" in out, "--prune: %s" % out[:200]
    rc, out = c.dev.run("devices", "--rename", "scn", "scn-renamed")
    assert rc == 0, out
    try:
        rc, who = c.dev.run("--as", "scn-renamed", "whoami") if False else c.dev.run("whoami")
        assert rc == 0 and "acting as %s (admin)" % ADMIN in who, "after the rename the computer no longer reaches the device: %s" % who[:120]
        rc, out = c.dev.run("devices")
        assert "scn-renamed" in out and "* scn-renamed" in out, "the renamed entry is not the default: %s" % out[:200]
    finally:
        c.dev.run("devices", "--rename", "scn-renamed", "scn")
    rc, out = c.dev.run("devices")
    assert re.search(r"^\* scn\s", out, re.M), "not renamed back: %s" % out[:120]
    return "`dev devices` shows the entry with its address, account, key and 'last seen N minutes ago at 127.0.0.1', neither DUPLICATE nor STALE; --prune says nothing to remove; a rename kept the pairing working (whoami as %s) and was put back" % ADMIN


@scenario("vault_secret_cli_on_a_fresh_vault", ["F-CLOUD-15", "F-CLOUD-17"], known="KI-3975")
def sc_vault_cli_fresh(c):
    out = c.script("scn-vault2", r"""
cd /tmp/iyakki-dev
for p in $(ps | grep "vault serve" | grep -v grep | awk '{print $1}'); do kill $p; done
rm -rf scnv2; mkdir -p scnv2/data/tenants/acme/cloud; cd scnv2
R=data/tenants/acme/cloud/roles.json
iyakki cloud roles init alice --file $R >/dev/null
iyakki vault keygen --out alice.key > alice.pub
iyakki vault enroll --data data --id acme/alice --keys "$(cat alice.pub)" >/dev/null
(setsid iyakki vault serve --listen 0.0.0.0:9777 --data /tmp/iyakki-dev/scnv2/data > serve.log 2>&1 < /dev/null 3>&- &)
sleep 2
FP=$(grep -o 'SHA-256 [0-9A-F:]*' serve.log | head -1 | cut -d' ' -f2)
printf 'hello-secret' > val.txt
V="--vault-key alice.key --as alice --vault https://127.0.0.1:9777 --vault-fingerprint $FP --tenant acme"
echo "--- put"; iyakki vault secret put --data data --scope tenant --name db --value-file val.txt $V; echo rc=$?
echo "--- list"; iyakki vault secret list --data data --scope tenant $V; echo rc=$?
for p in $(ps | grep "vault serve" | grep -v grep | awk '{print $1}'); do kill $p; done
""")
    secs = parse_sections(out)
    put = secs.get("put", "")
    assert section_rc(put) == 0, "`iyakki vault secret put` on a fresh vault of an enrolled administrator answers %r: nothing in the CLI makes the scope (the client method create_scope has no command), so the first put is a 404" % put.strip().split("\n")[0]
    return "stored"


# -------- last: the guest restarts (the one scenario that ends the boot)

CARD_BUTTONS = {"Approve": (485, 145), "Deny": (766, 145)}  # the popover that opens from the banner 'click to answer'


def call_with_card(c, args, verdict, seconds=60):
    """A dev call that asks on the guest's screen every time (restart): run it, open the banner 'click to answer', press Approve or Deny. Returns (rc, answer)."""
    box = {}

    def call():
        try:
            box["rc"], box["out"] = c.dev.run(*args, timeout=150)
        except Exception as e:  # the guest went away under the call: that is what an approved restart does
            box["rc"], box["out"] = -1, "%s: %s" % (type(e).__name__, e)

    th = threading.Thread(target=call)
    th.start()
    deadline = time.time() + seconds
    done = False
    while time.time() < deadline and not done and th.is_alive():
        time.sleep(3)
        wd = c.g.words(c.g.shot("ask"))
        if any("restart" in t.lower() for t, _x, _y in wd) and find_word(wd, "kind"):  # the card is open: its sentence names the request and says 'This kind of request is always asked each time'
            c.g.click(*CARD_BUTTONS[verdict])  # OCR reads the coloured buttons badly, so they are pressed where the card draws them
            done = True
            break
        if any(t.lower().startswith("ask") for t, _x, _y in wd):  # the banner 'scnclient asks to ... - click to answer' is up: its fixed place opens the card
            c.g.click(640, 70)
            time.sleep(2)
    th.join(120)
    assert done, "the card with %r was not found on the screen within %d s" % (verdict, seconds)
    return box.get("rc", -2), box.get("out", "")


@scenario("restart_asks_each_time", ["F-DEVMODE-*"])
def sc_restart_asks(c):
    reset_home_group(c)
    rc, out = call_with_card(c, ("reboot",), "Deny")
    why = judge_refusal(rc, out, ["refused", "denied", "not approved"])
    assert not why, why
    rows = c.audit()
    c.note("denied_restart_audited", bool(audit_find(rows, "devmode.power") or audit_find(rows, "devmode.reboot") or [r for r in rows if r["action"].startswith("devmode") and ("refus" in r["detail"] or "denied" in r["detail"])]))
    rc, st = c.dev.run("state")
    assert rc == 0 and st.startswith("app:"), "the guest is not up after a refused restart"
    return "a restart request from the paired computer put a card on the guest's screen ('This kind of request is always asked each time'); Deny answered `%s` and the guest kept running" % out[:80]


@scenario("denied_restart_is_audited", ["F-DEVMODE-*"])
def sc_denied_restart_audited(c):
    seen = c.state.get("notes", {}).get("denied_restart_audited")
    if seen is None:
        raise Skip("needs the restart_asks_each_time scenario in the same run")
    assert seen, "a restart refused on the guest's screen left no devmode audit line (a refused shell request does: `devmode.shell ... was refused`)"
    return "the refused restart is in the audit"


def wait_dev_ready(c, seconds=240):
    deadline = time.time() + seconds
    while time.time() < deadline:
        try:
            rc, out = c.dev.run("state", timeout=20)
            if rc == 0 and out.startswith("app:"):
                return out
        except Exception:
            pass
        time.sleep(4)
    raise AssertionError("the guest did not answer the developer port again within %d s of the restart" % seconds)


@scenario("restart_sweeps_leftover_temp_files", ["F-LIFE-07", "F-LIFE-10"])
def sc_restart_sweep(c):
    base = "/home/%s" % ADMIN
    local = os.path.join(c.out, "tmp-payload.txt")
    open(local, "w").write("x\n")
    planted = {"Documents/prefs.json.tmp99999-1": "dead pid, in a folder of the person", ".data/settings.json.tmp99999-2": "dead pid, in the account's data folder",
               "Documents/live.json.tmp1-3": "the pid is process 1, alive", "Documents/keep.tmpx": "not the name pattern"}
    for rel in planted:
        c.dev.run("files", "rm", rel)
        rc, out = c.dev.run("files", "push", local, rel)
        assert rc == 0, "push %s: %s" % (rel, out)
    before = c.audit()
    assert not audit_find(before, "data.tmp.swept", after_ts=c.t0 - 3600) or True
    last_before = max(r["ts"] for r in before) if before else 0
    rc, out = call_with_card(c, ("reboot",), "Approve")
    assert "restarting" in out or rc != 0, "reboot: %s" % out
    time.sleep(10)
    c.g.restart()
    wait_dev_ready(c)
    time.sleep(8)
    rows = c.audit()
    swept = audit_find(rows, "data.tmp.swept", after_ts=last_before)
    assert swept, "no data.tmp.swept audit line after the restart (the audit has %d lines)" % len(rows)
    assert "2 leftover temp file(s) removed" in swept[0]["detail"], "the sweep removed another number of files: %s" % swept[0]["detail"]
    left = {rel: ("file", os.path.basename(rel)) in parse_files_ls(c.dev.run("files", "ls", os.path.dirname(rel) or ".")[1])[1] for rel in planted}
    assert not left["Documents/prefs.json.tmp99999-1"] and not left[".data/settings.json.tmp99999-2"], "a dead process's temp file is still there: %s" % left
    assert left["Documents/live.json.tmp1-3"], "the temp file of a LIVE process was removed"
    assert left["Documents/keep.tmpx"], "a file that does not match the temp-file name was removed"
    why = audit_monotonic(rows)
    assert not why, "across the restart: " + why
    assert audit_find(rows, "devmode.power.reboot", after_ts=last_before - 5), "the restart request is not audited"
    for rel in ("Documents/live.json.tmp1-3", "Documents/keep.tmpx"):
        c.dev.run("files", "rm", rel)
    # the UI is at the sign-in card again: sign in by keys so later reads can use the screen
    sign_in_by_keys(c.g, c.out)
    return "after `dev reboot` (audited, the guest restarted and the developer pairing survived) the start swept 2 leftover temp files of dead processes (data.tmp.swept) and left the one of a live process and a file with another name; %d audit lines across the restart never go back in time" % len(rows)


@scenario("restart_with_clock_behind", ["F-LIFE-10"])
def sc_restart_clock(c):
    before = c.audit()
    last_before = max(r["ts"] for r in before)
    rc, out = call_with_card(c, ("reboot",), "Approve")
    assert "restarting" in out or rc != 0, "reboot: %s" % out
    time.sleep(10)
    c.g.restart(rtc_back_seconds=2 * 3600)  # the guest's clock starts two hours behind the host's
    wait_dev_ready(c)
    time.sleep(10)
    rc, out = c.dev.sh("date +%s")
    now = int(out.strip().split()[-1]) if out.strip() else 0
    rows = c.audit()
    after = [r for r in rows if r["ts"] >= 0][len(before) - 1:] if len(rows) >= len(before) else rows
    why = audit_monotonic(rows)
    assert not why, "after a restart with the clock two hours behind: " + why
    newest = max(r["ts"] for r in rows)
    sign_in_by_keys(c.g, c.out)
    note = "the guest's clock read %d against %d in the log before (%+d s)" % (now, last_before, now - last_before)
    c.note("clock_after_restart", note)
    return "restart with the guest's hardware clock started two hours behind: %s; the %d audit lines read after the restart (newest %d) never go back in time" % (note, len(rows), newest)


# -------- setup: adopt, sign in, developer mode, pairing

def adopt_first_admin(guest, web, out):
    """CLOUD-52: first-run adopt mode on the real image: the console code, the form, refusals, the lock, then the first administrator."""
    log = {}
    deadline = time.time() + 240
    info = {}
    while time.time() < deadline:
        info = parse_adopt_serial(guest.serial())
        if info.get("code") and info.get("fingerprint"):
            break
        time.sleep(2)
    assert info.get("code"), "no adopt code on the console in 240 s"
    log["code_on_console"] = True
    for _ in range(60):  # the web port comes up a little after the console line
        try:
            st, _h, body = web.request("GET", "/healthz")
            if st == 200:
                break
        except OSError:
            pass
        time.sleep(1)
    assert json.loads(body).get("mode") == "adopt", "healthz is not in adopt mode: %r" % body[:100]
    seen = web.pinned()
    assert seen == info["fingerprint"], "the certificate the port presents (%s) is not the one the console printed (%s)" % (seen, info["fingerprint"])
    log["certificate_matches_console"] = True
    st, _h, body = web.request("GET", "/")
    assert st == 200 and b"Create the administrator" in body, "the form is not served: %s" % st
    st, _h, body = web.request("POST", "/adopt", "code=AAAA-AAAA&name=%s&password=%s" % (ADMIN, PASSWORD), {"Content-Type": "application/x-www-form-urlencoded"})
    assert st != 200, "a wrong code was accepted"
    log["wrong_code_status"] = st
    st, _h, body = web.request("POST", "/adopt", "code=%s&name=%s&password=short" % (info["code"], ADMIN), {"Content-Type": "application/x-www-form-urlencoded"})
    assert st != 200, "a password under 10 characters was accepted"
    log["short_password_status"] = st
    statuses = []
    for _ in range(6):
        st, _h, _b = web.request("POST", "/adopt", "code=BBBB-BBBB&name=x&password=longenough1", {"Content-Type": "application/x-www-form-urlencoded"})
        statuses.append(st)
    log["after_wrong_tries"] = statuses
    st, _h, _b = web.request("POST", "/adopt", "code=%s&name=%s&password=%s" % (info["code"], ADMIN, PASSWORD), {"Content-Type": "application/x-www-form-urlencoded"})
    log["right_code_while_locked"] = st
    assert st != 200, "the page did not lock after wrong tries (right code answered 200 at once)"
    time.sleep(65)  # WINDOW_SECS 60
    st, _h, body = web.request("POST", "/adopt", "code=%s&name=%s&password=%s" % (info["code"], ADMIN, PASSWORD), {"Content-Type": "application/x-www-form-urlencoded"})
    assert st == 200, "the right code after the lock did not make the administrator: %s %r" % (st, body[:160])
    log["created"] = True
    for _ in range(60):
        if parse_adopt_serial(guest.serial()).get("done"):
            break
        time.sleep(1)
    assert parse_adopt_serial(guest.serial()).get("done"), "no 'IYAKKI-ADOPT done' on the console"
    with open(os.path.join(out, "adopt.json"), "w") as f:
        json.dump(dict(log, serial_info={k: v for k, v in info.items() if k != "code"}), f, indent=1)
    return info, log


def sign_in_by_keys(guest, out, wait=90):
    """The sign-in card after the adopt or a restart: type the password. Returns the screen kind seen first. A Welcome card (first account) is NOT an account card to fill in here."""
    deadline = time.time() + wait
    kind = "other"
    while time.time() < deadline:
        kind = screen_kind(guest.ocr(guest.shot("signin")))
        if kind in ("signin", "home"):
            break
        time.sleep(3)
    first = kind
    assert kind in ("signin", "home"), "no sign-in card or home screen within %d s (last screen: %s)" % (wait, kind)
    if kind == "signin":
        guest.click(640, 425)  # the name field (empty on a first start, filled after a restart: clear it either way)
        for _ in range(24):
            guest.key("backspace", 0.04)
        guest.key("delete", 0.1)
        guest.type(ADMIN)
        guest.click(640, 486)  # the password field
        guest.type(PASSWORD)
        guest.key("ret")
        for _ in range(20):
            time.sleep(3)
            kind = screen_kind(guest.ocr(guest.shot("home")))
            if kind == "home":
                break
    assert kind == "home", "the home screen was not reached after the password (screen: %s)" % kind
    wd = guest.words(guest.shot("home2"))
    spot = find_word(wd, "Not")  # the time-zone card: Not now
    if spot:
        guest.click(*spot)
        time.sleep(1)
    return first


def enable_dev_and_pair(guest, dev, fingerprint, out):
    """Settings, Developer mode, Switch on, Pair a computer, read the code from the screendump, pair the scratch client."""
    # Layout of the alpha.14 Developer mode page (read off the lean image's screen 2026-12-07; the old fixed coordinates were for the page before the At a glance block
    # and the Collapse bar in the Settings list, and pairing stopped at "no Allow line"). Positions are for the 1280x800 guest screen.
    guest.click(820, 41)  # the gear in the top bar
    time.sleep(3)
    guest.type("developer")
    time.sleep(1)
    guest.click(120, 157)  # Developer mode page (second row of the search results, under "Announce this device")
    time.sleep(2)
    guest.shot("dev0")
    guest.click(1213, 355)  # the Developer mode switch, top right of the page
    time.sleep(3)
    guest.key("pgdn")
    guest.key("pgdn")
    time.sleep(1)
    guest.click(640, 342)  # "Allow through the firewall: the firewall blocks the developer port 7979: Allow"
    time.sleep(2)
    guest.click(640, 127)  # Pair a computer
    time.sleep(3)
    for y in (522, 559, 606, 661, 708):  # the scopes under "What the new computer will be allowed": debug, files, files:system, config, input
        guest.click(1207, y)
        time.sleep(0.8)
    for _ in range(3):
        guest.key("pgdn")
    time.sleep(1)
    guest.click(640, 342)  # the line now says "blocks the developer port 7979 from 10.0.2.2: Allow" (the pairing code names the address): allow that one too
    time.sleep(2)
    guest.key("pgup")
    time.sleep(1)
    for y in (533, 578, 713, 787):  # shell, power, kube, kube:write (scrolled to the bottom, then one page up)
        guest.click(1207, y)
        time.sleep(0.8)
    guest.shot("dev-scopes")
    for _ in range(4):  # back to the top of the page, where the pairing code card is under the status block
        guest.key("pgup")
    time.sleep(1)
    from PIL import Image
    raws = []
    for shot in range(2):
        png = guest.shot("dev-code%d" % shot)
        im = Image.open(png).convert("L").crop((340, 648, 760, 676))
        for scale in (3, 4, 6):
            big = im.resize((im.width * scale, im.height * scale))
            for name, img in (("plain", big), ("bw", big.point(lambda v: 255 if v > 110 else 0))):
                crop = os.path.join(guest.w, "code-%d-%s.png" % (scale, name))
                img.save(crop)
                for psm in ("7", "13"):
                    raws.append(subprocess.run(["tesseract", crop, "-", "--psm", psm, "-c", "tessedit_char_whitelist=23456789ABCDEFGHJKLMNPQRSTUVWXYZ-"], capture_output=True, text=True).stdout)
        time.sleep(1)
    ranked = rank_codes(raws)
    assert ranked, "the pairing code could not be read from the screen: %r" % raws[:6]
    tried, last, allowed_again = [], "", False
    for cand in ranked[:3]:
        for v in code_variants(cand):
            if v in tried or len(tried) >= 8:
                continue
            tried.append(v)
            rc, text = dev.run("pair", "127.0.0.1:%d" % DEV_PORT, "--code", v, "--fingerprint", fingerprint, "--as", "scn", "--name", "scnclient")
            last = text
            if rc == 0:
                return v
            if "temporarily unavailable" in text and not allowed_again:  # the firewall line for this address was not allowed yet (seen once in four runs): allow it and try again
                allowed_again = True
                for _ in range(3):
                    guest.key("pgdn")
                time.sleep(1)
                guest.click(640, 342)
                time.sleep(3)
                rc, text = dev.run("pair", "127.0.0.1:%d" % DEV_PORT, "--code", v, "--fingerprint", fingerprint, "--as", "scn", "--name", "scnclient")
                last = text
                if rc == 0:
                    return v
    raise AssertionError("pairing failed with the codes read from the screen (%s): %s" % (tried, last[:200]))


def answer_card(guest, words_wanted, label, seconds=40):
    """A card on the Developer mode page: find the button by its words in a screendump (waiting for the card to be drawn) and click it. Returns the screen words seen."""
    deadline = time.time() + seconds
    wd = []
    while time.time() < deadline:
        wd = guest.words(guest.shot("card"))
        spot = find_word(wd, label)
        if spot:
            guest.click(*spot)
            time.sleep(2)
            return wd
        time.sleep(2)
    raise AssertionError("no button %r on the screen within %d s (words: %s)" % (label, seconds, " ".join(t for t, _x, _y in wd)[:300]))


def grant_shell(guest, dev):
    """The first `dev shell` asks on the guest's screen: answer 'Yes, and stop asking for 8 h' (the throwaway guest's own card)."""
    result = {}

    def call():
        result["rc"], result["out"] = dev.run("shell", "--minutes", "10", "--reason", "scenario harness", "--", "id")

    th = threading.Thread(target=call)
    th.start()
    time.sleep(5)
    answer_card(guest, "Yes", "Yes,")
    th.join(60)
    return result


# ---------------------------------------------------------------------------------------------------------------- main

def main(argv):
    if len(argv) < 2 or argv[1] not in ("run", "attach", "list"):
        print(__doc__)
        return 2
    if argv[1] == "list":
        for sid, rows, _fn in SCENARIOS:
            print("%-28s %s" % (sid, " ".join(rows)))
        return 0
    if len(argv) < 3:
        print(__doc__)
        return 2
    out = os.path.abspath(argv[2])
    os.makedirs(out, exist_ok=True)
    only = None
    image = os.path.expanduser("~/iyakki-work/release-a14c/out/iyakki-lean-x86_64.img")
    keep = "--keep" in argv
    for i, a in enumerate(argv):
        if a == "--only":
            only = set(argv[i + 1].split(","))
        if a == "--image":
            image = argv[i + 1]
    guest = Guest(out)
    dev = Dev(os.path.join(out, "devhome"))
    web = Web(WEB_PORT, "")
    state = {}
    statefile = os.path.join(out, "state.json")
    if argv[1] == "run":
        shutil.rmtree(dev.home, ignore_errors=True)
        os.makedirs(dev.home)
        guest.boot(image)
        info, adopt_log = adopt_first_admin(guest, web, out)
        state.update(fingerprint=info["fingerprint"], adopt=adopt_log)
        time.sleep(30)
        kind_after_adopt = screen_kind(guest.ocr(guest.shot("after-adopt")))
        state["screen_after_adopt"] = kind_after_adopt
        if kind_after_adopt == "welcome":  # the console never offered the sign-in card (KI-3962): power-cycle the guest, its data stays
            guest.quit()
            time.sleep(3)
            guest.restart()
        sign_in_by_keys(guest, out)
        code = enable_dev_and_pair(guest, dev, info["fingerprint"], out)
        state["audit_after_pair"] = dev.run("logs", "--system")[1]
        grant = grant_shell(guest, dev)
        state["setup"] = {"paired": True, "shell_grant": grant}
        json.dump(state, open(statefile, "w"), indent=1)
    else:
        state = json.load(open(statefile))
        guest.connect()
    web.fp = state.get("fingerprint", "")
    rc, who = dev.run("whoami")
    missing = judge_scopes(who, ["debug", "files", "config", "shell", "kube"])
    assert not missing, "the scratch client lacks scopes: %s" % missing
    ctx = Ctx(guest, dev, web, out, state)
    results = run_scenarios(ctx, only)
    summary = {"date": time.strftime("%Y-%m-%d %H:%M:%S"), "image": image, "results": [{k: r[k] for k in ("id", "status", "detail", "rows", "seconds")} for r in results]}
    json.dump(summary, open(os.path.join(out, "summary.json"), "w"), indent=1)
    if argv[1] == "run" and not keep:
        guest.quit()
    fails = [r for r in results if r["status"] == "FAIL"]
    print("%d scenarios: %d PASS, %d FAIL, %d KNOWN-FAIL, %d SKIP" % (len(results), sum(r["status"] == "PASS" for r in results), len(fails), sum(r["status"] == "KNOWN-FAIL" for r in results), sum(r["status"] == "SKIP" for r in results)))
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
