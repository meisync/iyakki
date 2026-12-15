"""Round 3 device scenario for the SYSTEM tile on a real computer (mbp-14-1 lane): what Overview, Processes and Hardware say is compared with what the
kernel says at the same moment (read through the read-only dev shell). Nothing is changed. Loaded by builtin_scenarios.load_python_scenarios."""
import re
import time

import devui
from devui import Skip, scenario


def open_system(t):
    t.dev.go_home()
    if not t.dev.state().button("group Devices & System"):
        raise Skip("no Devices & System group on Home")
    t.dev.click("group Devices & System")
    time.sleep(1.0)
    if not t.dev.state().button("SYSTEM"):
        raise Skip("no SYSTEM tile in this build")
    t.dev.click("SYSTEM")
    t.dev.wait_for(app="System", timeout=20)
    time.sleep(2.0)


def facts(t):
    rc, out = t.dev.sh("grep -e MemTotal -e SwapTotal /proc/meminfo; echo ---; grep -c ^processor /proc/cpuinfo; echo ---; uname -r; echo ---; "
                       "cat /etc/hostname; echo ---; df -k /var/lib/iyakki; echo ---; cat /proc/uptime; echo ---; grep -m1 'model name' /proc/cpuinfo; echo ---; "
                       "ls /sys/block; echo ---; ls /sys/class/bluetooth; echo ---; grep -c . /proc/modules; echo ---; readlink /sys/class/drm/card0/device/driver")
    parts = [p.strip() for p in out.split("---")]
    if len(parts) < 11:
        raise devui.CheckFailed("the read-only shell answered too little: %r" % out[:200])
    f = {}
    f["mem_kb"] = int(re.search(r"MemTotal:\s+(\d+)", parts[0]).group(1))
    f["swap_kb"] = int(re.search(r"SwapTotal:\s+(\d+)", parts[0]).group(1))
    f["cores"] = int(parts[1])
    f["kernel"] = parts[2]
    f["host"] = parts[3].strip()
    last = parts[4].splitlines()[-1].split()
    f["disk_total_kb"], f["disk_avail_kb"] = int(last[1]), int(last[3])
    f["uptime"] = float(parts[5].split()[0])
    f["cpu"] = parts[6].split(":", 1)[1].strip()
    f["blocks"] = parts[7].split()
    f["bt"] = parts[8].split()
    f["modules"] = int(parts[9])
    f["gpu_driver"] = parts[10].rsplit("/", 1)[-1]
    return f


@scenario("app-system-figures-agree-with-kernel", devices=("real",), restore="none (read only)",
          doc="F-SYS-01, F-SYS-02: SYSTEM, Overview, Processes and Hardware on a real computer: cores, memory, swap, kernel, host name, graphics driver, disk, uptime, process ids, CPU model, block devices, Bluetooth controller and module count agree with the kernel's own files read at the same time.")
def system_agree(t):
    open_system(t)
    f = facts(t)
    st = t.dev.state()
    txt = st.text()
    t.shot("overview", st)
    m = re.search(r"(\d+) cores", txt)
    t.check("Overview: cores = nproc (%d)" % f["cores"], m is not None and int(m.group(1)) == f["cores"], m.group(0) if m else "no `N cores`")
    m = re.search(r"([\d.]+) GB of ([\d.]+) GB", txt)
    want = f["mem_kb"] * 1024 / 1e9
    t.check("Overview: memory total = MemTotal (%.1f GB)" % want, m is not None and abs(float(m.group(2)) - want) <= 0.06, m.group(0) if m else "no memory line")
    m = re.search(r"swap [\d.]+ \w+ of ([\d.]+) GB", txt)
    wants = f["swap_kb"] * 1024 / 1e9
    t.check("Overview: swap total = SwapTotal (%.1f GB)" % wants, m is not None and abs(float(m.group(1)) - wants) <= 0.06, m.group(0) if m else "no swap line")
    t.check("Overview: host name = /etc/hostname (%s)" % f["host"], re.search(r"Host name\n?\s*%s\b" % re.escape(f["host"]), txt) is not None or f["host"] in txt, "host name not shown")
    t.check("Overview: kernel %s in the About line" % f["kernel"], ("kernel " + f["kernel"]) in txt, "no `kernel %s`" % f["kernel"])
    t.check("Overview: graphics driver = %s" % f["gpu_driver"], ("driver " + f["gpu_driver"]) in txt, "no `driver %s`" % f["gpu_driver"])
    m = re.search(r"([\d.]+) GB free of ([\d.]+) GB\n?[\s\S]*?([\d.]+) GB free of ([\d.]+) GB", txt)
    if m:
        free, total = float(m.group(1)), float(m.group(2))
        t.check("Overview: data disk free and total = df (%.1f of %.1f GB)" % (f["disk_avail_kb"] * 1024 / 1e9, f["disk_total_kb"] * 1024 / 1e9),
                abs(free - f["disk_avail_kb"] * 1024 / 1e9) <= 1.5 and abs(total - f["disk_total_kb"] * 1024 / 1e9) <= 1.5, m.group(0).split("\n")[0])
    else:
        t.check("Overview: data disk line", False, "no `GB free of` lines")
    m = re.search(r"up (?:(\d+)d )?(?:(\d+)h)?", txt)
    if m:
        secs = int(m.group(1) or 0) * 86400 + int(m.group(2) or 0) * 3600
        t.check("Overview: uptime agrees with /proc/uptime (%.1f h)" % (f["uptime"] / 3600), abs(secs - f["uptime"]) <= 3700 + 86400 * 0, "page says %s" % m.group(0))
    else:
        t.check("Overview: uptime", False, "no `up ...` line")
    # Processes
    t.dev.click("Processes")
    time.sleep(2.5)
    st = t.dev.state()
    t.shot("processes", st)
    pids = [txt2 for x, y, txt2 in st.lines if x < 100 and re.match(r"^\d+$", txt2) and y > 140][:5]
    t.check("Processes: the list shows process ids", len(pids) >= 3, "pids %s" % pids)
    if pids:
        rc, out = t.dev.sh("for p in %s; do test -d /proc/$p && echo alive-$p; done" % " ".join(pids))
        alive = re.findall(r"alive-(\d+)", out)
        t.check("Processes: the first ids are live processes in /proc", len(alive) >= len(pids) - 1, "listed %s, alive %s" % (pids, alive))
        t.check("Processes: process 1 is listed (the core)", "1" in [x for x, _ in [(p, 0) for p in pids]] or st.line(r"^1$") is not None, "pid 1 not in the first rows")
    # Hardware
    t.dev.click("Hardware")
    time.sleep(2.5)
    st = t.dev.state()
    txt = st.text()
    t.shot("hardware", st)
    t.check("Hardware: cpu model and core count", ("cpu: " + f["cpu"]) in txt and ("(%d logical cores)" % f["cores"]) in txt, "cpu line missing")
    t.check("Hardware: memory in the same GB as Overview (KI-13202)", ("memory: %.1f GB" % want) in txt, "page says %s" % (re.search(r"memory: [\d.]+ \w+", txt) or ["none"])[0])
    for b in [b for b in f["blocks"] if b.startswith("nvme")]:
        t.check("Hardware: storage %s is listed" % b, (b + ":") in txt, "not listed")
    for b in f["bt"]:
        t.check("Hardware: Bluetooth controller %s is listed" % b, ("bluetooth: " + b) in txt, "not listed")
    m = re.search(r"kernel modules loaded: (\d+)", txt)
    t.check("Hardware: kernel modules loaded = /proc/modules (%d)" % f["modules"], m is not None and abs(int(m.group(1)) - f["modules"]) <= 2, m.group(0) if m else "no line")
