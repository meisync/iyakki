"""F-SET-90: the scan for key-letter advice in the words of a Settings page."""
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "scenarios"))
import rowsp0_settings_words as w  # noqa: E402


class KeyAdviceTests(unittest.TestCase):
    def test_finds_letter_advice(self):
        for s in ("Press r to rescan", "press S to save", "Scan (s)", "Use Up and Down to choose", "(key j) blocks scripts", "Up/Down moves"):
            self.assertTrue(w.key_advice(s), s)

    def test_plain_words_pass(self):
        for s in ("Press Scan to look for networks", "Press the Join button", "Locked: the vault needs your password", "Text size (100%)", "Wi-Fi (wlan0)", "Press Enter", "Press F1 for help"):
            self.assertEqual(w.key_advice(s), [], s)


if __name__ == "__main__":
    unittest.main()
