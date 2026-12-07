"""The judging helpers of lean_screen_proof.py decide whether the SDK app is on the screen: the viewer's own heading AND sentence must be read, and the three cards of the
first start must be told apart."""
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
import lean_screen_proof as L  # noqa: E402


class Judge(unittest.TestCase):
    def test_pdf_screen(self):
        self.assertTrue(L.judge_pdf_screen("PDF viewer\nOpen a PDF from the list, from Downloads\nNo PDF files in Downloads yet.")[0])
        self.assertTrue(L.judge_pdf_screen("PDF  viewer  Open a PDF from the list")[0])
        self.assertFalse(L.judge_pdf_screen("Settings\nShare internet")[0])
        self.assertFalse(L.judge_pdf_screen("PDF viewer")[0])
        self.assertFalse(L.judge_pdf_screen("Open a PDF from the list")[0])

    def test_screen_kind(self):
        self.assertEqual(L.screen_kind("Welcome - create the administrator account"), "welcome")
        self.assertEqual(L.screen_kind("IYAKKI An OS for Agents admin"), "signin")
        self.assertEqual(L.screen_kind("CHAT Talk to the AI RAG Ask your files"), "home")
        self.assertEqual(L.screen_kind("Settings"), "other")

    def test_keys(self):
        self.assertEqual(L.key_for("a"), "a")
        self.assertEqual(L.key_for("A"), "shift-a")
        self.assertEqual(L.key_for("-"), "minus")


if __name__ == "__main__":
    unittest.main()
