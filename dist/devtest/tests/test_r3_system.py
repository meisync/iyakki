"""The SYSTEM figures scenario reads the page the way the page is written today: TB as well as GB, `name (pid)` rows, the Hardware lines below the fold."""
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "scenarios"))
import r3_system  # noqa: E402


class ParseTests(unittest.TestCase):
    def test_disk_lines_in_tb_and_gb(self):
        txt = "Data disk\n3.9 TB free of 4.0 TB\n7.3 GB free of 8.0 GB\nSystem disk\n"
        self.assertEqual(r3_system.disk_lines(txt), [(3.9e12, 4.0e12), (7.3e9, 8.0e9)])

    def test_disk_lines_none(self):
        self.assertEqual(r3_system.disk_lines("nothing"), [])

    def test_process_ids_from_name_and_pid_rows(self):
        lines = [(38, 170, "iyakki-ui (623)"), (38, 230, "init (1)"), (38, 289, "k3s-server (3275)"), (38, 307, "root"), (900, 289, "2% . 661.8 MB")]
        self.assertEqual(r3_system.process_ids(lines), ["623", "1", "3275"])


if __name__ == "__main__":
    unittest.main()
