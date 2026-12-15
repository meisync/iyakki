#!/usr/bin/env python3
"""Tests of the claim choice of devbuild.py (F-SDK-7413): python3 -m unittest dist/buildhost/test_devbuild.py (no device, no cluster)."""
import os, sys, unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import devbuild  # noqa: E402

INFO_PLAIN = "mount  /var/lib/iyakki  ext4  300.2 GB of 500.0 GB free\n"
INFO_Z = INFO_PLAIN + "mount  /var/lib/iyakki/buildvol  btrfs  70.0 GB of 80.0 GB free\n"


class PickClaim(unittest.TestCase):
    def test_plain_storage_when_the_volume_does_not_exist(self):
        self.assertEqual(devbuild.pick_claim({}, INFO_PLAIN), "build")
        self.assertEqual(devbuild.pick_claim({}, ""), "build")
        self.assertEqual(devbuild.pick_claim({}, None), "build")

    def test_the_compressed_claim_when_the_machine_lists_the_volume(self):
        self.assertEqual(devbuild.pick_claim({}, INFO_Z), "build-z")

    def test_a_longer_path_is_not_the_volume(self):
        self.assertEqual(devbuild.pick_claim({}, "mount  /var/lib/iyakki/buildvol-old  ext4  1 GB of 2 GB free\n"), "build")

    def test_a_named_claim_always_wins(self):
        self.assertEqual(devbuild.pick_claim({"DEVBUILD_CLAIM": "mine"}, INFO_Z), "mine")

    def test_the_switch_says_what_the_machine_has_without_asking(self):
        self.assertEqual(devbuild.pick_claim({"DEVBUILD_COMPRESSED": "1"}, INFO_PLAIN), "build-z")
        self.assertEqual(devbuild.pick_claim({"DEVBUILD_COMPRESSED": "0"}, INFO_Z), "build")
        self.assertEqual(devbuild.pick_claim({"DEVBUILD_COMPRESSED": "maybe"}, INFO_Z), "build-z", "anything but 0 or 1 is ignored")


class TargetCap(unittest.TestCase):
    def test_the_cap_of_the_mac_mini_fits_its_small_compressed_volume(self):
        # the Mac mini's build volume (/var/lib/iyakki/buildvol, btrfs) holds 8.6 GB of real data; a target folder trimmed only above 25 GB (apparent size)
        # let the third build fill it (ld Bus error, "No space left on device", 2026-12-05): the cap is 12 GB apparent, which compresses to about half
        self.assertLessEqual(devbuild.TARGET_CAP_GB["macmini-disk"], 12)

    def test_every_host_has_a_cap_below_its_free_minimum_rule(self):
        for host, cap in devbuild.TARGET_CAP_GB.items():
            self.assertLess(cap, devbuild.FREE_MIN_GB[host], host)


if __name__ == "__main__":
    unittest.main()
