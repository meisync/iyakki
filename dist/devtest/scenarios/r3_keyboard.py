"""Round 3 device scenario for Settings, Keyboard on a MacBook with the SPI keyboard (mbp-14-1 lane): the page reads what the kernel has, and the Function keys
choice changes the applespi `fnmode` the kernel reports. The setting is put back (finally). Loaded by builtin_scenarios.load_python_scenarios."""
import re
import time

import devui
from devui import Skip, scenario


def sysfs_fnmode(t):
    rc, out = t.dev.sh("cat /sys/module/applespi/parameters/fnmode")
    return out.strip().splitlines()[-1].strip() if rc == 0 and out.strip() else None


def choose_function_keys(t, wording):
    st = t.dev.state()
    row = [(x, y) for x, y, txt in st.lines if txt == "Function keys" and x > 300]
    if not row:
        raise devui.CheckFailed("no Function keys row on the page")
    t.dev.tap(2300, row[0][1] + 12, label="Function keys")
    time.sleep(1.2)
    b = [b for b in t.dev.state().buttons if b.label.startswith("Function keys: " + wording)]
    if not b:
        raise devui.CheckFailed("the Function keys list has no `%s` option" % wording)
    t.dev.tap(*b[0].centre, label="Function keys option")
    time.sleep(2.0)


@scenario("settings-keyboard-applespi-fnmode", devices=("real",), restore="keyboard.fn_mode is set back to its first value through the settings door (finally); the kernel's fnmode is read back",
          doc="F-KBD-06, F-KBD-07, F-KBD-10, F-KBD-19 on a MacBook with the SPI keyboard: the page names applespi and the kernel's fnmode, the input profile is Mac, the Apple SPI keyboard and touchpad are in the kernel's input list, and the Function keys choice moves the kernel's fnmode (F-keys first, Media keys first).")
def fnmode(t):
    t.dev.go_home()
    t.dev.key("s")
    t.dev.wait_for(app="Settings", timeout=15)
    time.sleep(1.5)
    if not t.dev.state().button("Keyboard"):
        raise Skip("no Keyboard page in this build")
    t.dev.click_sidebar("Keyboard")
    time.sleep(2.0)
    st = t.dev.state()
    k0 = sysfs_fnmode(t)
    if k0 is None:
        raise Skip("no applespi fnmode in the kernel (this is not a MacBook with the SPI keyboard)")
    cfg0 = t.dev.config_get("keyboard.fn_mode").split("=", 1)[-1].strip().strip('"')
    t.note("start: kernel fnmode %s, keyboard.fn_mode %r" % (k0, cfg0))
    t.on_restore(lambda: t.dev.config_set("keyboard.fn_mode", cfg0 or '""') if cfg0 else t.dev.run(["config", "set", "keyboard.fn_mode", ""], retries=0), "keyboard.fn_mode")
    t.shot("keyboard-page", st)
    m = re.search(r"applespi \(built-in MacBook keyboard\) loaded, fnmode (\S+)", st.text())
    t.check("the page names applespi and the kernel's fnmode (%s)" % k0, m is not None and m.group(1) == k0, m.group(0) if m else "no applespi line")
    t.check("the input profile line says Mac (an Apple keyboard was found)", st.has_text(r"Input profile: Automatic: Mac"), "no `Input profile: Automatic: Mac`")
    rc, devs = t.dev.sh("cat /proc/bus/input/devices")
    t.check("the kernel lists the Apple SPI keyboard and touchpad", "Apple SPI Keyboard" in devs and "Apple SPI Touchpad" in devs, "not in /proc/bus/input/devices")
    for key, label in (("fkeys", "F-keys first"), ("media", "Media keys first")):
        choose_function_keys(t, label)
        want = {"fkeys": "2", "media": "1"}[key]
        got = sysfs_fnmode(t)
        t.check("%s: the kernel's applespi fnmode is %s" % (label, want), got == want, "kernel says %s" % got)
        t.check("%s: keyboard.fn_mode is %s" % (label, key), t.dev.config_get("keyboard.fn_mode").endswith(key), t.dev.config_get("keyboard.fn_mode"))
        t.check("%s: the page says fnmode %s" % (label, want), t.dev.state().has_text(r"loaded, fnmode %s" % want), "page line unchanged")
        t.shot(key, t.dev.state())
