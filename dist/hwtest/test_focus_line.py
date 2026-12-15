"""Unit tests of how the helpers read the `focused:` line of `dev state` (KI-5800): `focused: a text field` for any text input, with the
field's name after it as `focused: a text field (Title)`; an older build prints the bare label or `(nothing)`.

    python3 -I -m unittest discover -s dist/hwtest -p 'test_focus_line.py'
"""
import os, sys, unittest
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import hwcheck


def st(line):
    return "app: Calendar\nscreen: 1920x1080\nfocused: %s\ntext:\n" % line


class FocusLine(unittest.TestCase):
    def test_both_shapes_count_as_a_text_field(self):
        self.assertTrue(hwcheck.has_text_focus(st("a text field")))
        self.assertTrue(hwcheck.has_text_focus(st("a text field (Title)")))
        self.assertTrue(hwcheck.has_text_focus(st("a text field (Find in page)")))

    def test_other_lines_do_not(self):
        for line in ("(nothing)", "a password field", "Title", "a text fieldX", "nothing"):
            self.assertFalse(hwcheck.has_text_focus(st(line)), line)
        self.assertFalse(hwcheck.has_text_focus("app: Home\n"))

    def test_the_name_is_read(self):
        self.assertEqual(hwcheck.text_focus_name(st("a text field (Title)")), "Title")
        self.assertEqual(hwcheck.text_focus_name(st("a text field")), "")


if __name__ == "__main__":
    unittest.main()
