"""The virtual camera of the QEMU guest (F-SDK-4904) needs no guest for its pure parts: a frame has the size of its format, moves from frame to frame and is the same for the
same number; the command lists, the loopback set-up and the device list are read as they are said; a guest that answers is asked, never assumed."""
import os
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, ".."))
import virtualcam  # noqa: E402


class Frame(unittest.TestCase):
    def test_a_frame_has_two_bytes_a_pixel_and_the_same_number_is_the_same_bytes(self):
        f = virtualcam.frame_yuyv(3)
        self.assertEqual(len(f), virtualcam.WIDTH * virtualcam.HEIGHT * 2)
        self.assertEqual(f, virtualcam.frame_yuyv(3))

    def test_two_frames_of_a_run_differ_so_a_still_picture_is_not_a_live_camera(self):
        self.assertNotEqual(virtualcam.frame_yuyv(0), virtualcam.frame_yuyv(1))
        # the stripe wraps at the last row
        self.assertEqual(virtualcam.frame_yuyv(0), virtualcam.frame_yuyv(virtualcam.HEIGHT))

    def test_the_bars_are_there_left_to_right_and_a_bad_size_is_refused(self):
        f = virtualcam.frame_yuyv(5, width=16, height=4)
        row = f[: 16 * 2]
        lumas = [row[i] for i in range(0, len(row), 4)]
        self.assertEqual(lumas[0], virtualcam.BARS[0][0])
        self.assertEqual(lumas[-1], virtualcam.BARS[-1][0])
        with self.assertRaises(ValueError):
            virtualcam.frame_yuyv(0, width=15, height=4)
        with self.assertRaises(ValueError):
            virtualcam.frame_yuyv(0, width=16, height=0)


class Commands(unittest.TestCase):
    def test_the_device_list_is_read_as_said_and_noise_is_not_a_device(self):
        self.assertEqual(virtualcam.parse_devices("/dev/video0\n/dev/video9\n"), ["/dev/video0", "/dev/video9"])
        self.assertEqual(virtualcam.parse_devices("ls: cannot access\n/dev/video-x\n$ /dev/video1\n"), [])
        self.assertEqual(virtualcam.parse_devices(None), [])

    def test_the_setup_makes_the_loopback_device_names_a_missing_module_and_feeds_the_frame(self):
        a, b = virtualcam.setup_commands("/tmp/f.yuyv", "/dev/video9", 60)
        self.assertIn("modprobe v4l2loopback video_nr=9", a)
        self.assertIn("exclusive_caps=1", a)
        self.assertIn("no v4l2loopback module", a, "a guest without the module says so in words")
        self.assertIn("cat /tmp/f.yuyv > /dev/video9", b)
        self.assertTrue(b.endswith("&"), "the feeder runs in the background")
        with self.assertRaises(ValueError):
            virtualcam.setup_commands(seconds=0)


class InTree(unittest.TestCase):
    """F-SDK-4904 (lane K4): the kernel's own test camera `vivid` needs no feeder and no out-of-tree module; the loopback stays as the fall-back."""

    def test_the_first_try_is_the_in_tree_test_camera_with_one_capture_device_and_no_feeder(self):
        c = virtualcam.vivid_command()
        self.assertIn("modprobe vivid", c)
        self.assertIn("n_devs=1", c)
        self.assertIn("node_types=0x1", c, "one video capture node, no vbi, radio or output")
        self.assertNotIn("cat ", c, "vivid makes its own pictures")
        self.assertNotIn("&", c)

    def test_the_whole_plan_tries_vivid_first_and_the_loopback_only_when_vivid_made_no_device(self):
        plan = virtualcam.camera_plan("/tmp/f.yuyv", "/dev/video9", 60)
        self.assertEqual(plan[0], virtualcam.vivid_command())
        self.assertIn("/dev/video", plan[1])
        self.assertTrue(all("v4l2loopback" in c or "ls /dev/video" in c or "cat /tmp/f.yuyv" in c for c in plan[1:]), plan)
        self.assertTrue(plan[1].startswith("ls /dev/video* >/dev/null 2>&1 ||"), "the loopback is tried only when no video device exists yet")


    def test_the_stripe_wraps_round_the_picture_so_a_long_run_never_runs_out_of_rows(self):
        h = 4
        a, b = virtualcam.frame_yuyv(1, 8, h), virtualcam.frame_yuyv(1 + h, 8, h)
        self.assertEqual(a, b, "frame n and frame n + height have the stripe on the same row")
        self.assertNotEqual(a, virtualcam.frame_yuyv(2, 8, h))
        row = 8 * 2
        self.assertEqual(a[row:2 * row][0::2][:4], bytes([255] * 4), "the stripe is bright white on its row")
        self.assertNotEqual(a[:row][0::2][:4], bytes([255] * 4), "and not on the others")

    def test_the_plan_feeds_the_given_frame_file_for_the_given_time_into_the_given_device_and_a_bad_device_name_is_refused(self):
        plan = virtualcam.camera_plan("/tmp/g.yuyv", "/dev/video7", 45)
        feeder = plan[2]
        self.assertIn("cat /tmp/g.yuyv > /dev/video7", feeder)
        self.assertIn("+ 45 ))", feeder)
        self.assertIn("video_nr=7", plan[1])
        with self.assertRaises(ValueError):
            virtualcam.camera_plan("/tmp/g.yuyv", "/dev/videoX", 45)
        with self.assertRaises(ValueError):
            virtualcam.camera_plan("/tmp/g.yuyv", "/dev/video7", -1)


class Guest(unittest.TestCase):
    class Fake:
        def __init__(self, out):
            self.out, self.asked = out, []

        def root(self, cmd):
            self.asked.append(cmd)
            return 0, self.out

    def test_the_guest_is_asked_and_only_a_listed_device_counts(self):
        g = self.Fake("/dev/video9\n")
        self.assertTrue(virtualcam.camera_present(g))
        self.assertEqual(g.asked, [virtualcam.device_list_command()])
        self.assertFalse(virtualcam.camera_present(self.Fake("")))


if __name__ == "__main__":
    unittest.main()
