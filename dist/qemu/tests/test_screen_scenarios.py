import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
import screen_scenarios as ss  # noqa: E402
import scenarios_defs as sd  # noqa: E402


class Judges(unittest.TestCase):
    def test_norm_keeps_letters_and_digits_only(self):
        self.assertEqual(ss.norm("Output: 7 lines!\n  {\"b\":2}"), "output 7 lines b 2")

    def test_all_words_must_be_on_the_screen(self):
        ok, found, why = ss.judge_words("December 2026  Nothing planned", all_of=["december 2026", "nothing planned"])
        self.assertTrue(ok, why)
        self.assertEqual(found, ["december 2026", "nothing planned"])
        ok, _, why = ss.judge_words("December 2026", all_of=["december 2026", "nothing planned"])
        self.assertFalse(ok)
        self.assertIn("nothing planned", why)

    def test_a_word_must_stand_alone_not_inside_another_word(self):
        ok, _, _ = ss.judge_words("Calendars and more", all_of=["calendar"])
        self.assertFalse(ok)

    def test_any_of_needs_one_and_none_of_refuses(self):
        self.assertTrue(ss.judge_words("the firewall is on", any_of=["on", "off"])[0])
        self.assertFalse(ss.judge_words("nothing here", any_of=["on", "off"])[0])
        ok, _, why = ss.judge_words("Error: could not read", all_of=["could not read"], none_of=["error"])
        self.assertFalse(ok)
        self.assertIn("error", why)

    def test_has_matches_pieces_that_ocr_split(self):
        ok, found, _ = ss.judge_words("Output: 1 line eyJil joyLCJh1j", has=["eyjil"])
        self.assertTrue(ok)
        self.assertEqual(found, ["eyjil"])
        self.assertFalse(ss.judge_words("Output: 1 line", has=["eyjil"])[0])

    def test_only_the_tile_name_is_not_enough_when_words_are_asked_for(self):
        # a scenario whose words are only the tile's name would pass on the launcher: the registry test below refuses such scenarios
        ok, _, _ = ss.judge_words("CALENDAR Plans, alarms", all_of=["december 2026"])
        self.assertFalse(ok)


class Screens(unittest.TestCase):
    def test_screen_kinds(self):
        self.assertEqual(ss.screen_kind("Create the administrator account"), "welcome")
        self.assertEqual(ss.screen_kind("An OS for agents. Click a field or press Tab"), "signin")
        self.assertEqual(ss.screen_kind("CHAT Talk to the AI RAG Ask your files"), "home")
        self.assertEqual(ss.screen_kind("Calendar December 2026"), "other")


class Groups(unittest.TestCase):
    def test_the_group_is_read_from_its_tiles(self):
        self.assertEqual(ss.detect_group("CHAT RAG SKILLS CALENDAR LAB LEARN"), 0)
        self.assertEqual(ss.detect_group("MCP CLI EDIT RUNS AI IDE FLOWS K8S"), 1)
        self.assertEqual(ss.detect_group("BROWSER CAMERAS PDF"), 2)
        self.assertEqual(ss.detect_group("USAGE DATA DASH"), 3)
        self.assertEqual(ss.detect_group("USERS NET SCAN MESH SYSTEM STORE"), 4)
        self.assertIsNone(ss.detect_group("Calendar December 2026"))


class Keys(unittest.TestCase):
    def test_key_names_for_the_monitor(self):
        self.assertEqual(ss.key_for("a"), "a")
        self.assertEqual(ss.key_for("A"), "shift-a")
        self.assertEqual(ss.key_for(" "), "spc")
        self.assertEqual(ss.key_for("{"), "shift-bracket_left")
        self.assertEqual(ss.key_for('"'), "shift-apostrophe")

    def test_a_walk_is_split_into_keys_text_and_waits(self):
        self.assertEqual(ss.parse_keys("tab t:hello_world w:1.5 ctrl-s k:n"),
                         [("key", "tab"), ("type", "hello world"), ("wait", 1.5), ("key", "ctrl-s"), ("key", "n")])

    def test_a_single_character_key_is_named_for_the_monitor(self):
        self.assertEqual(ss.parse_keys("/ n ?"), [("key", "slash"), ("key", "n"), ("key", "shift-slash")])

    def test_opening_a_tile_tabs_to_its_group_and_walks_to_it(self):
        keys, group = ss.open_keys(0, "CALENDAR")
        self.assertEqual(keys, "home right right right ret")
        self.assertEqual(group, 0)
        keys, group = ss.open_keys(0, "DISKS")
        self.assertEqual(keys, "tab tab tab tab home right right right right right ret")
        self.assertEqual(group, 4)
        keys, group = ss.open_keys(4, "FILES")  # from the last group, two Tabs wrap past Ask & Create to Build
        self.assertEqual(keys, "tab tab home " + " ".join(["right"] * 11) + " ret")
        self.assertEqual(group, 1)
        with self.assertRaises(KeyError):
            ss.open_keys(0, "NO SUCH TILE")


class Registry(unittest.TestCase):
    def test_every_scenario_has_an_id_an_app_steps_and_distinctive_words(self):
        ids = set()
        for sc in sd.SCENARIOS:
            self.assertNotIn(sc["id"], ids, "duplicate id")
            ids.add(sc["id"])
            self.assertTrue(sc["app"] and sc["steps"], sc["id"])
            if sc.get("tile"):
                self.assertTrue(any(t == sc["tile"] for _, tiles in sd.HOME_GROUPS for t in tiles), sc["id"] + ": tile not on Home")
            judged = [st for st in sc["steps"] if st.get("all") or st.get("any") or st.get("has")]
            self.assertTrue(judged, sc["id"] + ": no step judges any word")
            last = sc["steps"][-1]
            self.assertTrue(last.get("all") or last.get("any") or last.get("has"), sc["id"] + ": the last step must judge words")
            for r in sc.get("rows", []):
                self.assertRegex(r, r"^F-SDK-\d+b?$")

    def test_words_are_not_only_the_tile_name_or_its_sub_line(self):
        for sc in sd.SCENARIOS:
            name = (sc.get("tile") or "").lower()
            for st in sc["steps"]:
                words = [w.lower() for w in list(st.get("all", [])) + list(st.get("any", []))]
                if words and not st.get("has"):
                    self.assertFalse(all(w == name for w in words), sc["id"] + ": only the tile name is judged")


class DateWords(unittest.TestCase):
    def test_the_date_words_follow_the_day_not_a_fixed_date(self):
        import time
        sat = time.strptime("2026-12-05 10:00", "%Y-%m-%d %H:%M")
        self.assertEqual(ss.expand_date_words(["{month_year}", "{next_month_year}", "{today_long}", "alarms"], sat),
                         ["december 2026", "january 2027", "saturday 5 december", "alarms"])
        mid = time.strptime("2027-03-17 10:00", "%Y-%m-%d %H:%M")
        self.assertEqual(ss.expand_date_words(["{month_year}", "{next_month_year}", "{today_long}"], mid), ["march 2027", "april 2027", "wednesday 17 march"])

    def test_no_scenario_names_a_calendar_date(self):
        for sc in sd.SCENARIOS:
            for st in sc["steps"]:
                for w in list(st.get("all", [])) + list(st.get("none", [])):
                    self.assertNotRegex(w.lower(), r"(january|february|march|april|june|july|august|september|october|november|december) \d{4}", sc["id"])

    def test_settings_scenario_uses_the_current_page_count(self):
        """The Settings side list showed 81 pages on the alpha.14 lean image (2026-12-06); the scenario said 78 (stale expectation, not a bug)."""
        self.assertEqual(sd.SETTINGS_PAGES, 81)
        words = [w for sc in sd.SCENARIOS if sc["id"] == "settings-tree-search" for st in sc["steps"] for w in st.get("all", []) if "pages" in w]
        self.assertTrue(words)
        for w in words:
            self.assertIn(str(sd.SETTINGS_PAGES), w)

    def test_the_first_run_time_zone_card_is_seen_in_the_screen_text(self):
        """On the alpha.14 lean image a card 'Set the time zone from the network?' (bottom right) covered SAMPLE's Deny and Full buttons (2026-12-07 run); the walks dismiss it first."""
        self.assertTrue(ss.tz_prompt_present("01 37 Set the time zone from the network? Detect automatically Use UTC Not now"))
        self.assertFalse(ss.tz_prompt_present("Sample expanded pane"))
        self.assertEqual(ss.TZ_NOT_NOW, (1116, 764))

    def test_the_settings_scenario_names_the_current_group_labels(self):
        words = [w for sc in sd.SCENARIOS if sc["id"] == "settings-tree-search" for st in sc["steps"] for w in st.get("all", [])]
        for stale in ("account and people", "this computer and storage", "look and screen"):
            self.assertNotIn(stale, words)


if __name__ == "__main__":
    unittest.main()
