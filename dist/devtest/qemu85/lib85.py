"""Helpers for the qemu85 scenarios (rows of the SDK and the apps, run in a QEMU guest of the gate image through dist/devtest/core/guest_repl.py).
Used from a cmd.py dropped in the guest repl: `import sys; sys.path.insert(0, 'dist/devtest/qemu85'); import lib85 as L; ctx = L.Ctx(s, P)`."""
import glob, gzip, os, re, shutil, subprocess, time

GROUP_OF = {}
for _g, _apps in {"Ask & Create": "CHAT RAG SKILLS CALENDAR TALES VOICE LAB LEARN", "Build": "MCP CLI EDIT RUNS FLOWS K8S GIT DEV_TOOLS SAMPLE MARKDOWN FILES",
                  "Media": "BROWSER RADIO MEDIA CAMERA CAMERAS PDF", "Data": "USAGE DATA DASH",
                  "Devices & System": "USERS NET_SCAN MESH SYSTEM STORE DISKS LINUX_WINDOW DOCTOR REMOTE_FILES AUTH FIREWALL HOST_FILES CHECK-UP"}.items():
    for _a in _apps.split():
        GROUP_OF[_a.replace("_", " ")] = _g


def need(cond, msg):
    if not cond:
        raise AssertionError(msg)


def default_btrfs_gz(roots=None, env=None):
    """The gzip of a 160 MB btrfs container for the btrfs check, found without it being set by hand: IYAKKI_QEMU_BTRFS_GZ, else the newest
    `*btrfs*.gz` in a pack folder (/mnt/iyakki-build/pack*-out, pack*-pack, or the folders in IYAKKI_PACK_DIRS), else one made now with mkfs.btrfs
    (the recipe of dist/buildroot/make-buildvol-template.sh) into the pack folder or the temp folder. Raises AssertionError saying what is missing."""
    env = os.environ if env is None else env
    given = env.get("IYAKKI_QEMU_BTRFS_GZ")
    if given:
        need(os.path.isfile(given), "IYAKKI_QEMU_BTRFS_GZ names no file: %s" % given)
        return given
    if roots is None:
        roots = [d for d in env.get("IYAKKI_PACK_DIRS", "").split(os.pathsep) if d] or \
            sorted(glob.glob("/mnt/iyakki-build/pack*-out") + glob.glob("/mnt/iyakki-build/pack*-pack"))
    found = [f for r in roots for f in glob.glob(os.path.join(r, "*btrfs*.gz"))]
    if found:
        return max(found, key=os.path.getmtime)
    need(shutil.which("mkfs.btrfs"), "no *btrfs*.gz in %s and no mkfs.btrfs to make one (set IYAKKI_QEMU_BTRFS_GZ)" % (roots or "any pack folder"))
    outdir = next((r for r in reversed(roots) if os.access(r, os.W_OK)), None) or os.environ.get("TMPDIR", "/var/tmp")
    raw, gz = os.path.join(outdir, "qemu85-bt.img"), os.path.join(outdir, "qemu85-bt.btrfs.gz")
    with open(raw, "wb") as f:
        f.truncate(160 * 1024 * 1024)
    r = subprocess.run(["mkfs.btrfs", "-q", "-f", "-L", "iyakki-build", "-m", "single", "-d", "single", "--nodiscard", raw], capture_output=True)
    need(r.returncode == 0, "mkfs.btrfs: %r" % r.stderr[-200:])
    with open(raw, "rb") as i, gzip.open(gz, "wb") as o:
        shutil.copyfileobj(i, o)
    os.remove(raw)
    return gz


class Ctx:
    def __init__(self, s, P):
        self.s, self.P = s, P
        self._btrfs_gz = None

    @property
    def btrfs_gz(self):
        """Set by hand, or found by default_btrfs_gz() at the first use."""
        if self._btrfs_gz is None:
            self._btrfs_gz = default_btrfs_gz()
        return self._btrfs_gz

    @btrfs_gz.setter
    def btrfs_gz(self, v):
        self._btrfs_gz = v

    def state(self):
        return self.s.dev("state")[1]

    def click(self, label, wait=1.0):
        rc, o = self.s.dev("input", "click", label)
        time.sleep(wait)
        return rc, o

    def key(self, name, wait=0.7):
        self.s.dev("input", "key", name); time.sleep(wait)

    def text(self, t, wait=0.5):
        self.s.dev("input", "text", t); time.sleep(wait)

    def home(self):
        for _ in range(6):
            if self.state().startswith("app: Home"):
                return
            self.s.dev("input", "click", "Back"); time.sleep(0.8)
            if not self.state().startswith("app: Home"):
                self.s.key("esc"); time.sleep(0.5)

    def open(self, app, wait=2.5):
        self.home()
        self.s.dev("input", "click", "group " + GROUP_OF[app]); time.sleep(0.8)
        rc, o = self.s.dev("input", "click", app)
        time.sleep(wait)
        return self.state()

    def shot(self, path):
        return self.s.dev("screenshot", "-o", path)


def settings_page(c, name, query=None):
    """Open Settings (from anywhere), search `query or name`, click the item `name`; returns the state."""
    st = c.state()
    if not st.startswith("app: Settings"):
        c.home(); c.key("s", 2.5)
    c.s.dev("input", "click", "Search"); time.sleep(0.4)
    c.s.guest.clear_search(); time.sleep(0.3)
    c.text(query or name, 1.2)
    c.click(name, 2.0)
    return c.state()


def items(st):
    return re.findall(r'item "([^"]+)"', st)


def button_pos(st, label):
    """Centre (x, y) of the button whose name is exactly `label` (from the 'buttons' list of dev state)."""
    m = re.search(r"^\s+(\d+),(\d+)\s+(\d+)x(\d+)\s+%s$" % re.escape(label), st, re.M)
    if not m:
        return None
    x, y, w, h = map(int, m.groups())
    return x + w // 2, y + h // 2


def tap_button(c, label, wait=1.2):
    st = c.state()
    p = button_pos(st, label)
    need(p is not None, "no button %r on the screen" % label)
    c.s.dev("input", "tap", str(p[0]), str(p[1])); time.sleep(wait)
    return c.state()


def open_header_rules(c):
    st = c.state()
    if st.startswith("app: Settings") and re.search(r"^\s+\d+,\d+\s+\d+x\d+\s+Add$", st, re.M) and "A header rule for chosen sites" in st:
        return st
    settings_page(c, "Browser", "Browser")
    for _ in range(10):
        c.s.dev("input", "key", "PageDown"); time.sleep(0.4)
    st = c.state()
    p = button_pos(st, "Custom headers")
    ys = [int(m.group(2)) for m in re.finditer(r"^\s+(\d+),(\d+)\s+\d+x29\s+Custom headers$", st, re.M)]
    need(ys, "the Custom headers row is not on the Browser page")
    c.s.dev("input", "tap", "1100", str(ys[-1] + 14)); time.sleep(2)
    return c.state()
