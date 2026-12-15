"""The judging helpers of lean_modes_proof.py decide PASS or FAIL for the lean-image mode proofs: they must refuse a blank picture, a picture a key did not change,
a picker without the three modes and a fallback with the wrong banner."""
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
import lean_modes_proof as L  # noqa: E402


class Judge(unittest.TestCase):
    def test_picture(self):
        self.assertEqual(L.judge_picture((1024, 640), 500, 0.2), "")
        self.assertIn("smaller", L.judge_picture((300, 200), 500, 0.2))
        self.assertIn("blank", L.judge_picture((1024, 640), 3, 0.2))
        self.assertIn("key", L.judge_picture((1024, 640), 500, 0.0))

    def test_modes(self):
        ok = {"experimental": "x", "modes": [{"name": "frame", "ready": True}, {"name": "pixel", "ready": True}, {"name": "browser", "reason": "off"}]}
        self.assertEqual(L.judge_modes(ok), "")
        self.assertIn("listed", L.judge_modes({"experimental": "x", "modes": [{"name": "pixel", "ready": True}]}))
        bad = dict(ok, modes=[{"name": "frame", "ready": True}, {"name": "pixel", "ready": True}, {"name": "browser"}])
        self.assertIn("no reason", L.judge_modes(bad))
        self.assertIn("experimental", L.judge_modes(dict(ok, experimental="")))

    def test_fallback(self):
        self.assertTrue(L.judge_fallback({"banner": {"code": "mode_connect_missing"}, "served": "pixel"})[0])
        self.assertFalse(L.judge_fallback({"banner": {"code": "other"}, "served": "pixel"})[0])
        self.assertFalse(L.judge_fallback({"banner": {"code": "mode_connect_missing"}, "served": "browser"})[0])
        self.assertTrue(L.judge_fallback({"banner": None, "served": "browser"})[0])
        self.assertFalse(L.judge_fallback({"banner": None, "served": "pixel"})[0])


if __name__ == "__main__":
    unittest.main()
