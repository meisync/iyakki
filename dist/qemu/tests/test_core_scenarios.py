"""The judges of core_scenarios.py decide PASS or FAIL for the real-core scenarios in the QEMU guest: each must refuse the wrong answer, not only accept the right one."""
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
import core_scenarios as S  # noqa: E402

SERIAL = """[    6.409] iyakki: [iyakki INFO ] IYAKKI-ADOPT node iyakki-5d52c5: open https://iyakki-5d52c5.local:8443/ and type the code UJ5J-GZGP (valid 15 min, until the first administrator exists)
IYAKKI-ADOPT certificate SHA-256 A1:5D:BB:FD:46:DA:C4:6C:44:09:47:60:36:3C:B6:23:68:FD:3D:BD:16:5F:36:1A:A2:E0:50:E5:FF:8A:B4:E1
"""

AUDIT = """--- engine (0 lines)
1796417939 scnadmin devmode.pair scnclient (79b3 82a3) from 10.0.2.2
1796417940 system   firewall.apply developer mode: 1 rules
1796417941 iyakki-ui tz.lookup-start scnadmin via the UI program: not started
1796417943 iyakki-ui apptools.publish scnadmin 16 tools via the UI program
not an audit line
1796417975 scnadmin devmode.files.put scnclient (developer computer): push /home/x/Documents/a (6 bytes)
"""


class Adopt(unittest.TestCase):
    def test_serial(self):
        i = S.parse_adopt_serial(SERIAL)
        self.assertEqual((i["node"], i["code"]), ("iyakki-5d52c5", "UJ5J-GZGP"))
        self.assertTrue(i["fingerprint"].startswith("A1:5D:BB") and len(i["fingerprint"]) == 95)
        self.assertFalse(i["done"])
        self.assertTrue(S.parse_adopt_serial(SERIAL + "IYAKKI-ADOPT done: the administrator exists")["done"])
        self.assertNotIn("code", S.parse_adopt_serial("nothing here"))

    def test_fingerprint_format(self):
        fp = S.fingerprint_of_der(b"abc")
        self.assertEqual(fp, "BA:78:16:BF:8F:01:CF:EA:41:41:40:DE:5D:AE:22:23:B0:03:61:A3:96:17:7A:9C:B4:10:FF:61:F2:00:15:AD")


class Audit(unittest.TestCase):
    def test_parse_and_find(self):
        rows = S.parse_audit(AUDIT)
        self.assertEqual(len(rows), 5)
        self.assertEqual(rows[0]["action"], "devmode.pair")
        self.assertEqual(len(S.audit_find(rows, "devmode.files", "Documents")), 1)
        self.assertEqual(len(S.audit_find(rows, "devmode")), 2)
        self.assertEqual(S.audit_find(rows, "devmode.fil"), [], "a prefix must end at a dot")
        self.assertEqual(len(S.audit_find(rows, "firewall.apply", who="system")), 1)
        self.assertEqual(S.audit_find(rows, "devmode.pair", after_ts=1796417940), [])

    def test_monotonic(self):
        rows = S.parse_audit(AUDIT)
        self.assertEqual(S.audit_monotonic(rows), "")
        rows[3]["ts"] = 5
        self.assertIn("earlier", S.audit_monotonic(rows))
        self.assertEqual(S.audit_monotonic([]), "")


class Answers(unittest.TestCase):
    def test_files_ls(self):
        folder, rows = S.parse_files_ls("/home/scnadmin/Documents/scn\n  file         6 B 664 h.txt\n  dir              755 sub/\n  link             777 l\n")
        self.assertEqual(folder, "/home/scnadmin/Documents/scn")
        self.assertEqual(rows, [("file", "h.txt"), ("dir", "sub/"), ("link", "l")])
        self.assertEqual(S.parse_files_ls("/x\n")[1], [])

    def test_config_list_and_get(self):
        text = 'Values are for this computer: QEMU (id x).\nKEY    VALUE   TYPE\ntime.zone                    ""                       text up to 64 — name\nsound.volume                 70                       int 0..100 — volume\nvoice.my_iyakki_wake_confirm false                    bool — second check\n'
        k = S.parse_config_list(text)
        self.assertEqual(k, {"time.zone": '""', "sound.volume": "70", "voice.my_iyakki_wake_confirm": "false"})
        self.assertEqual(S.parse_kv("sound.volume = 55\n", "sound.volume"), "55")
        self.assertIsNone(S.parse_kv("other = 1", "sound.volume"))
        self.assertEqual(S.parse_kv("display.size = Large (applies when a signs in again)", "display.size"), "Large (applies when a signs in again)")

    def test_refusal(self):
        self.assertEqual(S.judge_refusal(1, "iyakki: /etc is a read-only place", ["read-only"]), "")
        self.assertIn("not refused", S.judge_refusal(0, "Pushed", ["read-only"]))
        self.assertIn("not with the expected reason", S.judge_refusal(1, "iyakki: the network is down", ["read-only"]))
        self.assertEqual(S.judge_refusal(2, "NO DEV CLUSTER IS INSTALLED", ["no dev cluster"]), "")

    def test_scopes(self):
        who = "  [x] debug  read\n  [ ] update  replace\n  [x] files  copy\n"
        self.assertEqual(S.judge_scopes(who, ["debug", "files"]), [])
        self.assertEqual(S.judge_scopes(who, ["debug", "update", "shell"]), ["shell", "update"])

    def test_roles_can(self):
        self.assertEqual(S.parse_roles_can('carol: ReadNamespace("sales") -> Allowed'), ("carol", 'ReadNamespace("sales")', "Allowed"))
        self.assertEqual(S.parse_roles_can('carol: WriteNamespace("sales") -> Denied(RoleTooLow)')[2], "Denied(RoleTooLow)")
        self.assertIsNone(S.parse_roles_can("iyakki: --as USER says who is acting"))

    def test_banner_and_sections(self):
        self.assertEqual(S.strip_shell_banner("Shell access granted until 2026.\nuid=65534"), "uid=65534")
        self.assertEqual(S.strip_shell_banner("uid=0"), "uid=0")
        secs = S.parse_sections("noise\n--- a\nx\nrc=0\n--- b\niyakki: 403: no access\nrc=1\n")
        self.assertEqual(sorted(secs), ["a", "b"])
        self.assertEqual(S.section_rc(secs["a"]), 0)
        self.assertEqual(S.section_rc(secs["b"]), 1)
        self.assertIsNone(S.section_rc("no rc here"))


class Screen(unittest.TestCase):
    def test_tsv(self):
        tsv = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n" \
              "5\t1\t1\t1\t1\t1\t100\t200\t40\t20\t95.5\tRefuse\n5\t1\t1\t1\t1\t2\t300\t200\t60\t20\t-1\t\n5\t1\t1\t1\t1\t3\t400\t200\t40\t20\t90\tYes,\n"
        w = S.parse_tsv_words(tsv)
        self.assertEqual(w, [("Refuse", 120, 210), ("Yes,", 420, 210)])
        self.assertEqual(S.find_word(w, "refuse"), (120, 210))
        self.assertEqual(S.find_word(w, "yes"), (420, 210), "trailing punctuation is ignored")
        self.assertEqual(S.find_word(w, "Yes,"), (420, 210), "the wanted word may carry the comma too")
        self.assertIsNone(S.find_word(w, "Cancel"))
        self.assertIsNone(S.find_word(w, "Refuse", nth=1))

    def test_pair_code(self):
        self.assertEqual(S.clean_pair_code("937B5-E2RWW"), "937B5-E2RWW")
        self.assertEqual(S.clean_pair_code(" 937B5 - E2RWW \n"), "937B5-E2RWW")
        self.assertEqual(S.clean_pair_code("garbage"), "")
        self.assertEqual(S.clean_pair_code("937B5-E2RWW")[:1], "9")
        v = list(S.code_variants("937B5-E2RWW"))
        self.assertEqual(v[0], "937B5-E2RWW")
        self.assertIn("937BS-E2RWW", v)
        self.assertIn("937B5-EZRWW", v)

    def test_rank_codes(self):
        self.assertEqual(S.rank_codes(["937B5-E2RWW", "937B5-E2RWW\n", "937BS-E2RWW", "5B7G-7QE7A", ""]), ["937B5-E2RWW", "937BS-E2RWW"])
        self.assertEqual(S.rank_codes(["AAAAA-BBBBB", "CCCCC-DDDDD"]), ["AAAAA-BBBBB", "CCCCC-DDDDD"], "ties keep the first seen")
        self.assertEqual(S.rank_codes(["ABCD-EFGHI"]), [])

    def test_screen_words(self):
        out = "app: Settings\ntext:\n    54,8    Settings\n   349,96   Firewall\n   331,103  72x24  Status\nbuttons (use x):\n"
        self.assertEqual(S.screen_words(out), ["Settings", "Firewall", "Status"])
        self.assertEqual(S.has_words(["Developer mode: On (by x)", "Switch off"], "Developer mode: On", "Pair a computer"), ["Pair a computer"])


class Kinds(unittest.TestCase):
    def test_screen_kind(self):
        self.assertEqual(S.screen_kind("IYAKKI\nWelcome \u2014 create the administrator account\nClick a field or press Tab Ctrl+V pastes"), "welcome")
        self.assertEqual(S.screen_kind("An OS for Agents\nscnadmin\nClick a field or press Tab"), "signin")
        self.assertEqual(S.screen_kind("Talk to the AI\nAsk your files"), "home")
        self.assertEqual(S.screen_kind("Settings\nFirewall"), "other")
        self.assertEqual(S.screen_kind(""), "other")


STATE = """app: Settings
screen: 1280x800
text:
    54,8    Settings
buttons (use `iyakki dev input click "LABEL"`):
   249,55   67x21  Clear
   331,730  125x28  New share…
     0,41   1280x758  Behind the dialog
   398,226  482x24  Name
   713,674  81x24  Cancel
   800,674  81x24  Next
"""


class Dialogs(unittest.TestCase):
    def test_buttons_and_dialog_buttons(self):
        b = S.buttons_of(STATE)
        self.assertEqual(b[0], (249, 55, 67, 21, "Clear"))
        self.assertEqual([x[4] for x in b], ["Clear", "New share…", "Behind the dialog", "Name", "Cancel", "Next"])
        self.assertEqual([x[4] for x in S.dialog_buttons(STATE)], ["Name", "Cancel", "Next"])
        self.assertEqual(S.dialog_buttons("app: Home\nbuttons (use x):\n   1,2  3x4  CHAT\n"), [])

    def test_a_status_sentence_that_says_itself_twice(self):
        self.assertTrue(S.status_doubled("Removed Removed scn.local/.."))
        self.assertTrue(S.status_doubled('A self-signed trial certificate "A self-signed trial certificate "scn-local" for scn.local is in your vault.'))
        self.assertFalse(S.status_doubled('A self-signed trial certificate "scn-local" for scn.local is in your vault. Browsers do not trust it.'))
        self.assertFalse(S.status_doubled("Removed scn.local/."))
        self.assertFalse(S.status_doubled(""))

    def test_overview_attention(self):
        words = ["Overview", "Start", "Needs attention (2)", "› No AI model is chosen", "Fix it: No AI model is chosen", "Fix it: The last session ended unexpectedly (2026-12-04)", "Common things", "Fix it: not an item"]
        self.assertEqual(S.parse_attention(words), (2, ["No AI model is chosen", "The last session ended unexpectedly (2026-12-04)"]))
        self.assertEqual(S.parse_attention(["Overview", "Nothing needs attention"]), (None, []))

    def test_fix_titles_reads_both_button_namings(self):
        self.assertEqual(S.fix_titles(["Search", "Fix it (No AI model is chosen)", "Fix it (The last session ended unexpectedly (2026-12-04))", "Fix it: old naming", "Fix it"]),
                         ["No AI model is chosen", "The last session ended unexpectedly (2026-12-04)", "old naming"])

    def test_screen_words_keeps_the_rows_scrolled_above_the_top(self):
        state = "app: Settings\ntext:\n   349,-537 the UI socket is not switched from the program that uses it\n   356,75   Ask each time again.\n  -20,10   left of the screen\nbuttons (use `x`):\n     7,48   316x21  Collapse the list\n"
        words = S.screen_words(state)
        self.assertIn("the UI socket is not switched from the program that uses it", words)
        self.assertIn("Ask each time again.", words)
        self.assertIn("left of the screen", words)

    def test_choice_of_reads_both_label_shapes_and_skips_status_sentences(self):
        self.assertEqual(S.choice_of("Look: Classic", "Look"), "Classic")
        self.assertEqual(S.choice_of("Wallpaper Theme default", "Wallpaper"), "Theme default")
        self.assertIsNone(S.choice_of("Look: Classic.", "Look"))
        self.assertIsNone(S.choice_of("Look", "Look"))
        self.assertIsNone(S.choice_of("Lookup: x", "Look"))

    def test_row_value_is_the_row_after_its_label(self):
        words = ["Remote access", "Status", "on (set at boot), port 8443", "Port", "8443", "Status", "off"]
        self.assertEqual(S.row_value(words, "Status"), "on (set at boot), port 8443")
        self.assertEqual(S.row_value(words, "Port"), "8443")
        self.assertIsNone(S.row_value(words, "Nothing"))
        self.assertIsNone(S.row_value(["Port"], "Port"))


class Registry(unittest.TestCase):
    def test_every_scenario_names_rows_and_a_function(self):
        ids = [sid for sid, _r, _f in S.SCENARIOS]
        self.assertEqual(len(ids), len(set(ids)), "scenario ids are unique")
        self.assertGreaterEqual(len(ids), 40)
        for sid, rows, fn in S.SCENARIOS:
            self.assertTrue(callable(fn))
            self.assertTrue(isinstance(rows, list))
        for sid in S.KNOWN:
            self.assertIn(sid, ids)
            self.assertRegex(S.KNOWN[sid], r"^KI-\d+$")


if __name__ == "__main__":
    unittest.main()


BTN = "buttons (use `iyakki dev input click \"LABEL\"`):\n   165,65   200x30  Search\n"


class FakeDev:
    """A dev client that answers `state` from a script (the Search button appears after N clicks) and records what is typed."""
    def __init__(self, button_after_clicks, focus="(nothing)"):
        self.button_after = button_after_clicks
        self.focus = focus
        self.clicks = 0
        self.typed = []

    def run(self, *a):
        if a[:2] == ("input", "click") and a[2] == "Search":
            self.clicks += 1
        if a[:2] == ("input", "text"):
            self.typed.append(a[2])
        if a[0] == "state":
            return 0, "app: Settings\nscreen: 1280x800\nfocused: %s\ntext:\n%s" % (self.focus, BTN if self.clicks >= self.button_after else "buttons (use `x`):\n")
        return 0, ""


class FakeC:
    def __init__(self, dev):
        self.dev = dev


class SearchFocus(unittest.TestCase):
    def test_judge(self):
        self.assertTrue(S.search_has_focus("focused: Search\n"))
        self.assertTrue(S.search_has_focus("focused: a text field\n"))
        self.assertTrue(S.search_has_focus("focused: (nothing)\n" + BTN))
        self.assertFalse(S.search_has_focus("focused: (nothing)\nbuttons (use `x`):\n   1,1  2x2  Other\n"))
        self.assertFalse(S.search_has_focus("focused: a password field\n" + BTN))
        self.assertFalse(S.search_has_focus("focused: Port\n" + BTN))
        self.assertTrue(S.search_has_focus("focused: a text field (Search)\n"))
        self.assertFalse(S.search_has_focus("focused: a text field (Port)\n" + BTN))

    def test_allowed_after_second_click(self):
        d = FakeDev(2)
        self.assertTrue(S.focus_search(FakeC(d)))
        self.assertEqual(d.clicks, 2)

    def test_wrong_field_types_nothing(self):
        d = FakeDev(0, focus="Port")
        self.assertFalse(S.focus_search(FakeC(d), tries=2))
        self.assertEqual(d.typed, [])
