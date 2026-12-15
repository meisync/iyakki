"""Unit tests of the recipes that were brought to the split-UI layout (KI-5601). No device: scripted screens.

Each recipe gets the page of the redesigned shell (PASS), the same page without the feature (FAIL) and, where the older shell drew
the page differently, the older page (still PASS). Run: python3 -I -m unittest discover -s dist/hwtest -p test_layouts.py
"""
import contextlib, os, sys, unittest, unittest.mock
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
os.environ.setdefault("HWTEST_OUT", "/nonexistent-hwtest-out")
import hwcheck
from hwcheck import Verdict
from test_m14 import Fake, state
import recipes as R
import recipes2 as R2
import recipes6 as R6
import recipes_m14 as M1
import recipes_m14_hw as M2


def run(f, c):
    """(kind, reason) of recipe function f on the scripted Ctx c."""
    nodev = lambda *a, **k: (0, "2026-12-07" if "date" in a else "")   # key presses and taps reach no device; `date` answers a fixed day
    mods = (hwcheck, R, R2, R6, M1, M2)
    with unittest.mock.patch("time.sleep", lambda s: None), contextlib.ExitStack() as st:
        for m in mods:
            if hasattr(m, "dev") and not getattr(m, "_keep_dev", False): st.enter_context(unittest.mock.patch.object(m, "dev", nodev))
        try:
            f(c)
            return ("PASS", "")
        except Verdict as e:
            return (e.kind, e.reason)


def page(texts, buttons=(), name="X"):
    return Fake(state(page=name, texts=texts, buttons=buttons))


A11Y_NEW = ["High contrast", "Black and white with a yellow accent and thick borders; every text at least 7 to 1.", "Text size", "Normal 100%",
            "Bigger text and buttons, kept for you (also in Display).", "Large mouse pointer", "A bigger pointer on the screen.", "Big focus ring",
            "A thicker ring round the control that has the focus.", "Reduce motion", "No moving background, no blinking caret.",
            "Sticky keys", "Shift, Ctrl, Alt and Super stay on for the next key.", "Slow keys", "Off", "A key counts only after it was held a moment.",
            "Key repeat speed and delay are in Keyboard. Without a mouse: Super+Alt+Right and Left move through the controls of the screen, Super+Alt+Enter presses the one marked."]
A11Y_BTN = ("High contrast", "Large mouse pointer", "Big focus ring", "Reduce motion", "Sticky keys", "Slow keys")


class Settings(unittest.TestCase):
    def test_a11y03_split_ui_and_older_shell(self):
        self.assertEqual(run(R6.a11y03, page(A11Y_NEW, A11Y_BTN))[0], "PASS")
        old = [t for t in A11Y_NEW if t not in ("Text size", "Normal 100%", "Bigger text and buttons, kept for you (also in Display).")]
        old.append("Text size: Normal (100%). u makes text and buttons bigger, U smaller (also in Display).")
        self.assertEqual(run(R6.a11y03, page(old, ("High contrast", "Large pointer", "Focus ring", "Reduce motion")))[0], "PASS")

    def test_a11y03_still_fails_when_a_row_or_button_is_gone(self):
        self.assertEqual(run(R6.a11y03, page([t for t in A11Y_NEW if t != "Reduce motion"], A11Y_BTN))[0], "FAIL")
        self.assertEqual(run(R6.a11y03, page(A11Y_NEW, ("High contrast", "Reduce motion")))[0], "FAIL")   # the pointer and ring buttons are missing
        self.assertEqual(run(R6.a11y03, page([t for t in A11Y_NEW if "Text size" not in t and "Bigger text" not in t], A11Y_BTN))[0], "FAIL")

    def test_a11y04_slow_keys_row_needs_a_state(self):
        self.assertEqual(run(R6.a11y04, page(A11Y_NEW, A11Y_BTN))[0], "PASS")
        self.assertEqual(run(R6.a11y04, page([t for t in A11Y_NEW if t != "Off"], A11Y_BTN))[0], "FAIL")
        self.assertEqual(run(R6.a11y04, page([t for t in A11Y_NEW if t != "Slow keys"], A11Y_BTN))[0], "FAIL")
        old = [t for t in A11Y_NEW if t not in ("Slow keys", "Off")] + ["Slow keys: off", "A key counts only after it was held a moment. W cycles the delay."]
        self.assertEqual(run(R6.a11y04, page(old, ("Sticky keys", "Slow keys: off")))[0], "PASS")

    ADS = ["Block ads and trackers", "Requests your lists name are not sent. On, but no list yet: nothing is blocked.",
           "None downloaded yet. Download fetches EasyList and EasyPrivacy from easylist.to; both are free, and nothing is shipped with the system.",
           "Download lists", "uBlock filters", "Update", "Add address", "Add file", "Remove lists"]

    def test_brow54(self):
        self.assertEqual(run(R6.brow54, page(self.ADS))[0], "PASS")
        self.assertEqual(run(R6.brow54, page([t for t in self.ADS if t != "Remove lists"]))[0], "FAIL")
        self.assertEqual(run(R6.brow54, page([t for t in self.ADS if "None downloaded" not in t]))[0], "FAIL")

    def test_voice22_advanced_heading_and_row(self):
        st = ["Sound output", "Advanced", "Sound mixer", "Highlight timing offset", "0 ms"]
        self.assertEqual(run(R6.voice22, page(st, ("Advanced",)))[0], "PASS")
        self.assertEqual(run(R6.voice22, page(["Highlight timing offset", "Advanced", "0 ms"], ("Advanced",)))[0], "FAIL")   # the row is not under the heading
        self.assertEqual(run(R6.voice22, page(["Advanced", "Sound mixer", "Highlight timing offset", "5 ms"], ("Advanced",)))[0], "FAIL")   # not the default 0

    def test_websvc03_on_is_not_judged(self):
        on = ["Use this desktop from a browser", "Status", "on (set at boot), port 8443", "SFTP file server: off, nothing listens"]
        self.assertEqual(run(R6.websvc03, page(on))[0], "NEEDS-HUMAN")

    def test_devmode16_buttons_only_with_a_waiting_request(self):
        self.assertEqual(run(R6.devmode16, page(["Developer mode"], ("Pair a computer",)))[0], "NEEDS-HUMAN")
        card = ("10 minutes", "4 hours", "8 hours", "12 hours", "One session", "Refuse")
        self.assertEqual(run(R6.devmode16, page(["Request from lap"], card))[0], "PASS")
        self.assertEqual(run(R6.devmode16, page(["Request from lap"], card[:3]))[0], "FAIL")
        self.assertEqual(run(R6.devmode16, page([], ("Approve 4 h", "Approve 8 h", "Approve 12 h", "Shell once", "Deny shell")))[0], "PASS")

    def test_bell03_value_rows(self):
        kinds = ["New devices on the network", "Reminders and alarms", "Downloads", "Show counts on the bell. Quiet keeps it in the inbox only, with no number or sound. Off does not keep it."]
        c = page(kinds + ["Show", "Show", "Show", "Show", "Show", "Show", "Show", "Show", "Quiet"])
        c.run = lambda *a, name=None, timeout=60: (0, "")   # the inbox half is covered by the device run
        # the page half only: stop before the device calls by feeding the settings page the recipe expects
        c.run = lambda *a, name=None, timeout=60: (0, "1 notifications, 1 unread\nby kind: info 1\nby source: runs 1\n2026-12-07 10:00:00 * info    runs             hello\n")
        self.assertEqual(run(R6.bell03, c), ("PASS", ""))
        few = page(kinds + ["Show", "Quiet"]); few.run = c.run
        self.assertEqual(run(R6.bell03, few)[0], "FAIL")


class Elsewhere(unittest.TestCase):
    def test_k8s18_platform_services_page_or_button(self):
        c = Fake(state(page="Clusters", texts=["The clusters the AI IDE can deploy to, this machine's own k3s, and where images go."], buttons=("Platform services",)))
        self.assertEqual(run(M2.k8s18, c)[0], "PASS")

    def test_voice17_tab_names(self):
        for names in (("Read aloud", "Dictate", "Recorder"), ("READ ALOUD", "DICTATE", "RECORD")):
            c = Fake(tile_state=state(app="Voice", buttons=names), home_buttons=("VOICE",))
            self.assertEqual(run(M2.voice17, c)[0], "PASS", names)
        c = Fake(tile_state=state(app="Voice", buttons=("Read aloud", "Dictate")), home_buttons=("VOICE",))
        self.assertEqual(run(M2.voice17, c)[0], "FAIL")

    def test_pwr01_split_ui(self):
        PWR = "How fast the processor runs (performance, balanced, power saver) and whether the computer sleeps by itself when it is not used."
        rows = [PWR, "Power profile", "Performance", "Balanced", "Chosen", "Power saver", "Sleep when idle", "Never"]
        sh = lambda c, script, name: ""
        with unittest.mock.patch.object(M1, "shell_out", sh):
            self.assertEqual(run(M1.pwr01, Fake(state(page="Power", texts=rows))), ("PASS", ""))
            self.assertEqual(run(M1.pwr01, Fake(state(page="Power", texts=[t for t in rows if t != "Power saver"])))[0], "FAIL")
            self.assertEqual(run(M1.pwr01, Fake(state(page="Power", texts=[t for t in rows if t != "Chosen"])))[0], "FAIL")
            self.assertEqual(run(M1.pwr01, Fake(state(page="Power", texts=[t for t in rows if t != "Never"])))[0], "FAIL")


class SettingsPicker(unittest.TestCase):
    """settings_page must open the page the search found, also when the query equals the page name and on a 2560x1600 screen."""

    RESULTS = """app: Settings
screen: 2560x1600
focused: (nothing)
text:
    66,11   Settings
   115,64   «  Collapse the list
   429,81   Choose a page on the left.
    28,109  accessib
   324,109  Clear
    26,141  Look and screen
    58,164  Accessibility
    17,1566 1 of 81 pages
buttons (use `iyakki dev input click "LABEL"`):
     8,59   390x26  Collapse the list
   308,104  81x26  Clear
    17,104  283x26  Search
    17,137  372x22  Look and screen
    50,160  330x24  Accessibility
"""

    def _ctx(self, results):
        class C(hwcheck.Ctx):
            def __init__(s):
                s.rid, s.dir, s.n, s.touched, s.lines = "T", "/nonexistent", 0, [], []
                s.clicked = []
            def log(s, t): s.lines.append(t)
            def home(s): return "app: Home\n"
            def click(s, label, wait=1.2, must=True): s.clicked.append(label); return results
            def state(s, tag=None): return results
        return C()

    def test_picks_the_indented_page_not_the_typed_text(self):
        c = self._ctx(self.RESULTS)
        sent = []
        with unittest.mock.patch.object(hwcheck, "dev", lambda *a, **k: sent.append(a) or (0, "")), unittest.mock.patch("time.sleep", lambda s: None):
            c.settings_page("accessib")
        self.assertIn(("input", "click", "Accessibility"), sent)
        self.assertNotIn(("input", "click", "accessib"), sent)

    def test_query_equal_to_the_page_name_still_opens_it(self):
        r = self.RESULTS.replace("accessib", "ssh tunnels").replace("Accessibility", "SSH tunnels")
        c = self._ctx(r)
        sent = []
        with unittest.mock.patch.object(hwcheck, "dev", lambda *a, **k: sent.append(a) or (0, "")), unittest.mock.patch("time.sleep", lambda s: None):
            c.settings_page("ssh tunnels")
        self.assertIn(("input", "click", "SSH tunnels"), sent)


WHOAMI = """iyakki (10.0.0.5:7979): this computer is "dev-box", acting as admin (admin); developer mode On
Scopes this computer holds: %s
Scopes (an administrator grants more on the device: Settings, Developer mode):
%s"""
SCOPES = ["install", "debug", "files", "files:system", "config", "input", "input:password", "shell", "power", "update", "forward", "kube", "kube:write", "work"]


def whoami(holds, marked):
    rows = "\n".join("  [%s] %-15s %s" % ("x" if n in marked else " ", n, "what this scope allows on the device") for n in SCOPES)
    return WHOAMI % (", ".join(holds), rows)


class Whoami(unittest.TestCase):
    """KI-5602: the Scopes line and the [x] marks of `dev whoami` are compared over every scope listed, with power implied by shell."""

    def _run(self, text):
        c = page(["Developer mode: On (since 2026-12-02)"], ("Grant all diagnostic scopes", "Extend 4 h"), name="Developer mode")
        c.run = lambda *a, name=None, timeout=60: (0, text)
        return run(R6.devmode14, c)

    def test_kube_write_in_both_places_passes(self):
        holds = ["install", "debug", "files", "files:system", "config", "input", "input:password", "shell", "update", "forward", "kube", "kube:write"]
        self.assertEqual(self._run(whoami(holds, holds + ["power"]))[0], "PASS")   # shell implies the power mark

    def test_a_scope_in_the_line_without_a_mark_still_fails(self):
        holds = ["install", "debug", "files", "files:system", "config", "input", "input:password", "update", "forward", "kube", "kube:write"]
        self.assertEqual(self._run(whoami(holds, [h for h in holds if h != "kube:write"]))[0], "FAIL")
        self.assertEqual(self._run(whoami(holds, holds + ["power"]))[0], "FAIL")   # no shell: power must not be marked

    def test_split_ui_page_extend_by_4_hours_and_grant_in_the_computer_menu(self):
        holds = ["install", "debug", "files", "files:system", "config", "input", "input:password", "shell", "update", "forward", "kube", "kube:write"]
        txt = whoami(holds, holds + ["power"])
        c = page(["Developer mode", "Paired computers: 1 (dev-box)"], ("Extend by 4 hours", "Pair a computer"), name="Developer mode")
        c.run = lambda *a, name=None, timeout=60: (0, txt)
        self.assertEqual(run(R6.devmode14, c)[0], "PASS")
        c = page(["Developer mode"], ("Extend by 4 hours",), name="Developer mode")   # no paired computers list: Grant all cannot be anywhere
        c.run = lambda *a, name=None, timeout=60: (0, txt)
        self.assertEqual(run(R6.devmode14, c)[0], "FAIL")



class NoCluster(unittest.TestCase):
    def test_no_dev_cluster_message_is_recognised(self):
        import recipes
        self.assertTrue(recipes.no_cluster_here("iyakki: no dev cluster is installed on this device (Settings, Linux / dev cluster)"))
        self.assertFalse(recipes.no_cluster_here("NAME STATUS\niyakki-dev Ready"))


if __name__ == "__main__":
    unittest.main()
