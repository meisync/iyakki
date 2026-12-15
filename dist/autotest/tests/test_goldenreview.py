"""The golden review page (F-QA-16): the side-by-side diff pictures of a run on one offline page."""
import os
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, ".."))
import goldenreview  # noqa: E402

PNG = (b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x01\x00\x00\x00\x01\x08\x02\x00\x00\x00\x90wS\xde"
       b"\x00\x00\x00\x0cIDATx\x9cc\xf8\xcf\xc0\x00\x00\x03\x01\x01\x00\xc9\xfe\x92\xef\x00\x00\x00\x00IEND\xaeB`\x82")


def put(root, rel, data=PNG):
    p = os.path.join(root, rel)
    os.makedirs(os.path.dirname(p), exist_ok=True)
    with open(p, "wb") as f:
        f.write(data)
    return p


class Review(unittest.TestCase):
    def test_every_diff_picture_of_a_run_is_found_and_listed_with_its_row_and_step(self):
        with tempfile.TemporaryDirectory() as d:
            put(d, "qemu/F-A-1/home-golden-diff.png")
            put(d, "qemu/F-B-2/menu-golden-diff.png")
            put(d, "qemu/F-B-2/menu.png")  # a plain shot is not a diff
            items = goldenreview.scan(d)
            self.assertEqual([(i["row"], i["step"]) for i in items], [("F-A-1", "home"), ("F-B-2", "menu")])

    def test_the_page_is_offline_shows_the_pictures_inline_and_escapes_every_name(self):
        with tempfile.TemporaryDirectory() as d:
            put(d, "qemu/F-A-1/home-golden-diff.png")
            put(d, "qemu/F-<b>/x<script>-golden-diff.png")
            page = goldenreview.render(goldenreview.scan(d))
            self.assertIn("data:image/png;base64,", page)
            self.assertNotIn("http://", page.replace("http://www.w3.org", ""))
            self.assertNotIn("<script>", page)
            self.assertIn("&lt;script&gt;", page)
            self.assertIn("golden | actual | changed", page)

    def test_an_empty_run_says_so_and_an_unreadable_picture_is_named_not_skipped(self):
        with tempfile.TemporaryDirectory() as d:
            self.assertIn("No screen differs", goldenreview.render(goldenreview.scan(d)))
            p = put(d, "qemu/F-A-1/home-golden-diff.png")
            os.chmod(p, 0)
            if os.access(p, os.R_OK):  # running as root: cannot make it unreadable
                self.skipTest("root reads everything")
            page = goldenreview.render(goldenreview.scan(d))
            self.assertIn("could not be read", page)

    def test_write_page_puts_one_file_in_the_folder_and_returns_its_path(self):
        with tempfile.TemporaryDirectory() as d:
            put(d, "qemu/F-A-1/home-golden-diff.png")
            out = goldenreview.write_page(d, os.path.join(d, "review"))
            self.assertTrue(out.endswith("golden-review.html") and os.path.isfile(out))


if __name__ == "__main__":
    unittest.main()
