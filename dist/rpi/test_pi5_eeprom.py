"""Unit tests of dist/rpi/pi5_eeprom.py (F-SDK-2422):  python3 -m unittest dist/rpi/test_pi5_eeprom.py  (no network, no root, no Pi).

Written BEFORE the module: the first run failed with ModuleNotFoundError (no pi5_eeprom yet), then the module was written until green."""
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pi5_eeprom as E  # noqa: E402


class Order(unittest.TestCase):
    def test_digits_are_read_right_to_left(self):
        self.assertEqual(E.order_digits("0xf12"), ["2", "1", "f"], "network first, then the card, then restart")
        self.assertEqual(E.order_digits("0xF461"), ["1", "6", "4", "f"], "the factory order of the serial log")

    def test_the_named_orders_pass_their_own_checks(self):
        for name, v in E.NAMED_ORDERS.items():
            self.assertEqual(E.check_order("0x%x" % v), [], name)
        self.assertEqual(E.check_order("0x%x" % E.FACTORY_ORDER), [])

    def test_bad_orders_are_refused_with_a_reason(self):
        self.assertTrue(any("0x" in p for p in E.check_order("f12")), "needs the 0x prefix")
        self.assertTrue(any("end with f" in p for p in E.check_order("0x12")), "no restart digit")
        self.assertTrue(any("0x5" in p for p in E.check_order("0xf15")), "BCM-USB-MSD does not exist on a Pi 5")
        self.assertTrue(any("later digit" in p for p in E.check_order("0xf2")), "network without the card")
        self.assertTrue(any("twice" in p for p in E.check_order("0xf11")))
        self.assertTrue(any("only once" in p for p in E.check_order("0xff1")))
        self.assertTrue(any("no boot mode" in p for p in E.check_order("0xf")))
        self.assertTrue(E.check_order("0xf1234567890"), "too long")


class Conf(unittest.TestCase):
    def test_the_lab_conf_is_the_plan_text(self):
        t = E.make_conf("192.168.50.2")
        self.assertEqual(t, "[all]\nBOOT_UART=1\nBOOT_ORDER=0xf12\nTFTP_IP=192.168.50.2\nNET_BOOT_MAX_RETRIES=0\nDHCP_TIMEOUT=10000\nTFTP_FILE_TIMEOUT=10000\n")
        cfg, problems = E.check_conf(t)
        self.assertEqual(problems, [])
        self.assertEqual(cfg["BOOT_ORDER"], "0xf12")

    def test_sd_first_and_the_way_back(self):
        self.assertIn("BOOT_ORDER=0xf21", E.make_conf("10.0.0.2", "sdfirst"))
        back = E.make_conf(None, "0xf461")
        self.assertIn("BOOT_ORDER=0xf461", back)
        self.assertNotIn("TFTP_IP", back, "the way back names no server")

    def test_http_needs_a_host(self):
        with self.assertRaises(ValueError) as cm:
            E.make_conf("10.0.0.2", "http")
        self.assertIn("HTTP_HOST", str(cm.exception))
        t = E.make_conf("10.0.0.2", "http", http_host="10.0.0.2", http_path="iyakki")
        self.assertIn("BOOT_ORDER=0xf127", t)
        self.assertIn("HTTP_HOST=10.0.0.2", t)

    def test_addresses_and_timeouts_are_checked(self):
        for bad in ("0.0.0.0", "127.0.0.1", "255.255.255.255", "224.0.0.1", "8.8.8.8", "not-an-ip", "10.0.0", ""):
            self.assertNotEqual(E.check_ip(bad), [], bad)
        self.assertEqual(E.check_ip("10.1.2.3"), [])
        self.assertEqual(E.check_ip("169.254.3.4"), [], "a direct cable uses link-local addresses")
        with self.assertRaises(ValueError):
            E.make_conf("10.0.0.2", dhcp_timeout=5)
        with self.assertRaises(ValueError):
            E.make_conf("10.0.0.2", file_timeout=10**9)

    def test_retries_uart_host_and_path_values_are_checked_one_by_one(self):
        base = "[all]\nBOOT_ORDER=0xf12\nTFTP_IP=10.0.0.2\n"
        for good in ("NET_BOOT_MAX_RETRIES=-1", "NET_BOOT_MAX_RETRIES=0", "NET_BOOT_MAX_RETRIES=999", "BOOT_UART=0", "BOOT_UART=1"):
            self.assertEqual(E.check_conf(base + good + "\n")[1], [], good)
        for bad, word in (("NET_BOOT_MAX_RETRIES=1000", "NET_BOOT_MAX_RETRIES"), ("NET_BOOT_MAX_RETRIES=-2", "NET_BOOT_MAX_RETRIES"),
                          ("NET_BOOT_MAX_RETRIES=x", "NET_BOOT_MAX_RETRIES"), ("BOOT_UART=2", "BOOT_UART"),
                          ("HTTP_HOST=bad host", "HTTP_HOST"), ("HTTP_HOST=-lead.example", "HTTP_HOST"), ("HTTP_PATH=a b", "HTTP_PATH"), ("HTTP_PATH=x?y", "HTTP_PATH")):
            problems = E.check_conf(base + bad + "\n")[1]
            self.assertTrue(any(word in p for p in problems), (bad, problems))
        self.assertEqual(E.check_conf(base + "HTTP_HOST=10.0.0.2\nHTTP_PATH=iyakki/boot\n")[1], [])

    def test_a_section_other_than_all_a_repeated_key_and_a_line_without_equals_are_named_with_their_line(self):
        _, problems = E.check_conf("[pi4]\nBOOT_ORDER=0xf12\nBOOT_ORDER=0xf21\njunk\nTFTP_IP=10.0.0.2\n")
        self.assertTrue(any(p.startswith("line 1:") and "[pi4]" in p for p in problems), problems)
        self.assertTrue(any(p.startswith("line 3:") and "appears twice" in p for p in problems), problems)
        self.assertTrue(any(p.startswith("line 4:") and "KEY=VALUE" in p for p in problems), problems)
        cfg, problems = E.check_conf("# a comment\n\n[all]\n  BOOT_ORDER = 0xF12  \nTFTP_IP=10.0.0.2\n")
        self.assertEqual(problems, [], "comments, blank lines and spaces round a value are fine; upper-case hex is read")
        self.assertEqual(cfg["BOOT_ORDER"], "0xF12")

    def test_the_uart_can_be_left_off_and_a_network_order_without_a_server_address_is_refused(self):
        t = E.make_conf("10.0.0.2", uart=False)
        self.assertNotIn("BOOT_UART", t)
        cfg, problems = E.check_conf("[all]\nBOOT_ORDER=0xf12\n")
        self.assertTrue(any("TFTP_IP is missing" in p for p in problems), problems)
        self.assertEqual(E.check_conf("[all]\nBOOT_ORDER=0xf1\n")[1], [], "an SD-only order needs no server")
        with self.assertRaises(ValueError) as cm:
            E.make_conf("10.0.0.2", "0xf2")
        self.assertIn("later digit", str(cm.exception))

    def test_check_conf_finds_every_kind_of_problem(self):
        _, p = E.check_conf("[all]\nBOOT_ORDER=0xf12\nBOOT_ORDER=0xf21\nFOO=1\nnonsense\n[pi4]\n")
        text = " | ".join(p)
        for want in ("twice", "FOO", "KEY=VALUE", "[pi4]", "TFTP_IP is missing"):
            self.assertIn(want, text)
        _, p = E.check_conf("[all]\n")
        self.assertEqual(p, ["BOOT_ORDER is missing"])
        _, p = E.check_conf("# a comment\n\n[all]\nBOOT_ORDER=0xf1\nBOOT_UART=2\nNET_BOOT_MAX_RETRIES=x\n")
        self.assertEqual(len(p), 2)

    def test_the_recipe_names_the_way_back_and_the_person_rule(self):
        r = E.recipe()
        for want in ("0xf461", "boot.conf.before", "spare FAT32 card", "not shipped", "BEFORE the EEPROM"):
            self.assertIn(want, r)


class Build(unittest.TestCase):
    def fake_tools(self, d):
        tool, rel = os.path.join(d, "tool"), os.path.join(d, "rel")
        os.makedirs(tool)
        os.makedirs(rel)
        for n in ("rpi-eeprom-config", "rpi-eeprom-digest"):
            open(os.path.join(tool, n), "w").write("# fake\n")
        open(os.path.join(rel, "pieeprom-2026-01-01.bin"), "wb").write(b"x")
        open(os.path.join(rel, "recovery.bin"), "wb").write(b"r")
        conf = os.path.join(d, "boot.conf")
        open(conf, "w").write(E.make_conf("10.0.0.2"))
        return conf, tool, rel

    def test_build_runs_the_two_vendor_tools_in_order_and_copies_recovery(self):
        calls = []

        def run(cmd, check):
            calls.append(cmd)
            flag = "--out" if "--out" in cmd else "-o"
            with open(cmd[cmd.index(flag) + 1], "wb") as f:
                f.write(b"made")

        with tempfile.TemporaryDirectory() as d:
            conf, tool, rel = self.fake_tools(d)
            out = os.path.join(d, "out")
            made = E.build(conf, tool, rel, out, run=run)
            self.assertEqual(made, ["recovery.bin", "pieeprom.upd", "pieeprom.sig"])
            self.assertEqual(len(calls), 2)
            self.assertTrue(calls[0][1].endswith("rpi-eeprom-config") and "--config" in calls[0])
            self.assertTrue(calls[1][1].endswith("rpi-eeprom-digest"))
            self.assertEqual(sorted(os.listdir(out)), ["pieeprom.sig", "pieeprom.upd", "recovery.bin"])
            with self.assertRaises(FileExistsError):
                E.build(conf, tool, rel, out, run=run)

    def test_build_refuses_a_missing_tool_a_missing_release_and_a_bad_conf(self):
        with tempfile.TemporaryDirectory() as d:
            conf, tool, rel = self.fake_tools(d)
            with self.assertRaises(FileNotFoundError):
                E.build(conf, os.path.join(d, "nope"), rel, os.path.join(d, "o1"), run=lambda *a, **k: None)
            os.remove(os.path.join(rel, "recovery.bin"))
            with self.assertRaises(FileNotFoundError):
                E.build(conf, tool, rel, os.path.join(d, "o2"), run=lambda *a, **k: None)
            open(conf, "w").write("[all]\nBOOT_ORDER=0x2\n")
            with self.assertRaises(ValueError):
                E.build(conf, tool, rel, os.path.join(d, "o3"), run=lambda *a, **k: None)

    def test_the_command_line(self):
        self.assertEqual(E.main(["conf", "--tftp-ip", "8.8.8.8"]), 1)
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, "b.conf")
            open(p, "w").write(E.make_conf("10.0.0.2"))
            self.assertEqual(E.main(["check", p]), 0)
            open(p, "w").write("[all]\nBOOT_ORDER=0x2\n")
            self.assertEqual(E.main(["check", p]), 1)


if __name__ == "__main__":
    unittest.main()
