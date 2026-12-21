#!/usr/bin/env python3
"""The Pi 5 engine recipe can build the V3D (GPU) graphics path without a full rebuild (KI-16427, F-BROW-110).
Run: python3 -I dist/webview/test_pi5_gpu_recipe.py"""
import os
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))


def read(*p):
    with open(os.path.join(ROOT, *p), encoding="utf-8") as f:
        return f.read()


class Pi5GpuRecipe(unittest.TestCase):
    def test_a_changed_mesa_option_rebuilds_mesa_only_in_the_pi_web_tree(self):
        b = read("dist/buildroot/build.sh")
        self.assertIn('rebuild_if_changed mesa3d "$(grep \'^BR2_PACKAGE_MESA3D\' "$OUT/.config")"', b)
        line = [l for l in b.splitlines() if l.startswith("rebuild_if_changed mesa3d")]
        self.assertEqual(len(line), 1)
        # an existing tree without a record is rebuilt (new) only for rpi5web; other variants only record (no): no surprise Mesa rebuild
        self.assertTrue(line[0].rstrip().endswith('"$MESA_REBUILD"'), line[0])
        self.assertIn('MESA_REBUILD=no', b)
        self.assertIn('[ "$VARIANT" = rpi5web ] && MESA_REBUILD=new', b)

    def test_the_job_builds_with_v3d_unless_told_not_to(self):
        j = read("dist/webview/pi5-engine-job.sh")
        self.assertIn("ENGINE_V3D", j)
        self.assertIn("--v3d", j)
        self.assertNotIn("--key-file", j, "no key is ever put in the claim: the layer is signed on the developer computer")

    def test_the_manifest_passes_the_switch(self):
        p = read("dist/webview/pi5-engine-job.py")
        self.assertIn("ENGINE_V3D", p)


if __name__ == "__main__":
    unittest.main()
