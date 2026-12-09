"""The harness of the `pair` profile (dist/autotest/pairlib.py): N guests of one pack, joined by a host-side link. Pure parts only: no QEMU is started here."""
import os
import sys
import unittest
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, ".."))
import pairlib as P  # noqa: E402


class PlanTests(unittest.TestCase):
    def test_three_guests_have_distinct_names_ports_macs_and_addresses(self):
        g = P.plan(3, "/w", ports=[(1000, 1001, 1002), (2000, 2001, 2002), (3000, 3001, 3002)])
        self.assertEqual([x.name for x in g], ["qemu-a", "qemu-b", "qemu-c"])
        self.assertEqual([x.role for x in g], ["master", "host", "host"])
        for key in ("dev_port", "web_port", "ssh_port", "link_mac", "link_ip", "name"):
            self.assertEqual(len({getattr(x, key) for x in g}), 3, key)
        self.assertEqual(g[1].link_ip, "192.168.77.12")

    def test_the_limits_are_two_to_four_guests(self):
        for n in (0, 1, 5):
            with self.assertRaises(ValueError):
                P.plan(n, "/w", ports=[(1, 2, 3)] * n)

    def test_each_guest_has_its_own_overlay_and_data_disk_inside_the_work_folder(self):
        g = P.plan(2, "/w", ports=[(1, 2, 3), (4, 5, 6)])
        self.assertNotEqual(g[0].overlay, g[1].overlay)
        self.assertNotEqual(g[0].data, g[1].data)
        for x in g:
            self.assertTrue(x.overlay.startswith("/w/") and x.data.startswith("/w/"))

    def test_the_work_folder_is_never_under_tmp(self):
        with self.assertRaises(ValueError):
            P.plan(2, "/tmp/x", ports=[(1, 2, 3), (4, 5, 6)])


class CommandTests(unittest.TestCase):
    def setUp(self):
        self.g = P.plan(2, "/w", ports=[(1000, 1001, 1002), (2000, 2001, 2002)])
        self.cmd = P.qemu_cmd(self.g[1], "/base", ram=2048)

    def test_memory_is_the_given_ram_and_never_more_than_2048(self):
        self.assertEqual(self.cmd[self.cmd.index("-m") + 1], "2048")
        with self.assertRaises(ValueError):
            P.qemu_cmd(self.g[0], "/base", ram=4096)

    def test_kernel_and_initrd_come_from_the_pack_copy_and_the_disks_are_the_overlays(self):
        self.assertIn("/base/bzImage", self.cmd)
        self.assertIn("/base/INITRD", self.cmd)
        joined = " ".join(self.cmd)
        self.assertIn("file=%s,format=qcow2,if=virtio" % self.g[1].overlay, joined)
        self.assertIn("file=%s,format=raw,if=virtio" % self.g[1].data, joined)
        self.assertNotIn("boot-base.raw", joined, "the shared base is only a backing file of the overlay, never opened for writing")

    def test_dev_port_is_forwarded_to_the_host_and_the_link_is_a_multicast_socket(self):
        joined = " ".join(self.cmd)
        self.assertIn("hostfwd=tcp:127.0.0.1:2000-:7979", joined)
        self.assertIn("hostfwd=tcp:127.0.0.1:2002-:22", joined)
        self.assertIn("socket,id=link0,mcast=%s" % P.MCAST, joined)
        self.assertIn("mac=%s" % self.g[1].link_mac, joined)

    def test_a_usb_mouse_is_present_for_the_cards_only_a_person_at_the_device_may_answer(self):
        self.assertIn("usb-mouse,bus=xh.0", " ".join(self.cmd))
        self.assertIn("qemu-xhci,id=xh", " ".join(self.cmd))

    def test_the_link_can_be_cut_by_its_id(self):
        self.assertEqual(P.cut_link_command(self.g[1]), "set_link link0 off")
        self.assertEqual(P.restore_link_command(self.g[1]), "set_link link0 on")

    def test_the_root_door_and_serial_log_are_per_guest(self):
        self.assertIn("iyakki.ssh=1", self.cmd[self.cmd.index("-append") + 1])
        self.assertIn("file:%s" % self.g[1].serial, self.cmd)

    def test_overlay_command_names_the_base_as_raw_backing_file(self):
        c = P.overlay_command("/base/boot-base.raw", "/w/a.qcow2")
        self.assertEqual(c[:2], ["qemu-img", "create"])
        self.assertIn("-b", c)
        self.assertIn("raw", c)


class DiskGuardTests(unittest.TestCase):
    def test_sixty_gb_free_is_needed_not_a_percentage(self):
        u = mock.Mock(total=1800 * 2**30, used=1570 * 2**30, free=230 * 2**30)
        with mock.patch("shutil.disk_usage", return_value=u):
            self.assertTrue(P.disk_ok("/"))
        u = mock.Mock(total=1800 * 2**30, used=1750 * 2**30, free=50 * 2**30)
        with mock.patch("shutil.disk_usage", return_value=u):
            self.assertFalse(P.disk_ok("/"))

    def test_the_need_is_a_parameter_and_a_missing_path_asks_its_parent(self):
        u = mock.Mock(total=100 * 2**30, used=10 * 2**30, free=90 * 2**30)
        with mock.patch("shutil.disk_usage", return_value=u):
            self.assertTrue(P.disk_ok("/does/not/exist/yet", need_gb=80))
            self.assertFalse(P.disk_ok("/does/not/exist/yet", need_gb=95))


class StepLogTests(unittest.TestCase):
    def test_a_row_passes_only_when_all_its_steps_pass(self):
        s = P.StepLog()
        s.add("pair", "PASS", "ok", rows=["F-FLEET-19"])
        s.add("approve", "PASS", "ok", rows=["F-FLEET-19"])
        s.add("switch", "FAIL", "no picture", rows=["F-FLEET-20", "F-FLEET-22"])
        self.assertEqual(s.row_status("F-FLEET-19")[0], "PASS")
        self.assertEqual(s.row_status("F-FLEET-20")[0], "FAIL")
        self.assertIn("no picture", s.row_status("F-FLEET-20")[1])

    def test_a_blocked_step_blocks_the_row_and_a_fail_beats_a_block(self):
        s = P.StepLog()
        s.add("a", "BLOCKED", "no pairing", rows=["F-X-1"])
        self.assertEqual(s.row_status("F-X-1")[0], "BLOCKED")
        s.add("b", "FAIL", "broke", rows=["F-X-1"])
        self.assertEqual(s.row_status("F-X-1")[0], "FAIL")

    def test_a_row_with_no_step_is_blocked_never_passed(self):
        self.assertEqual(P.StepLog().row_status("F-X-9")[0], "BLOCKED")

    def test_hardware_steps_never_pass_a_row_alone(self):
        s = P.StepLog()
        s.add("cable", "NEEDS-HW", "a real cable", rows=["F-FLEET-23"])
        self.assertEqual(s.row_status("F-FLEET-23")[0], "NEEDS-HUMAN")


if __name__ == "__main__":
    unittest.main()
