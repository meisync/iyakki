#!/usr/bin/env python3
"""Tests of layer-record.py: the build side of the layer records (F-UPD-32, docs/development/LAYER-VERSIONS-PLAN.md).

Run: python3 -m unittest dist/buildroot/test_layer_record.py   (standard library only; each test makes its own temp folders)
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPT = os.path.join(HERE, "layer-record.py")
TARGET = "x86_64-unknown-linux-musl"
BUILT = "1764547200"

RULES = """\
layer base provides base_abi=1
layer core provides core_iface=1 requires base_abi=1..1
rule core usr/bin/iyakki
rule base **
"""


def git(repo, *args):
    subprocess.run(["git", "-C", repo, *args], check=True, capture_output=True, text=True)


class LayerRecordBuild(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="layer-record-test-")
        self.root = os.path.join(self.tmp, "root")
        self.repo = os.path.join(self.tmp, "repo")
        self.rules = os.path.join(self.tmp, "layers.txt")
        os.makedirs(self.repo)
        os.makedirs(os.path.join(self.root, "usr", "bin"))
        os.makedirs(os.path.join(self.root, "usr", "lib"))
        self._write(os.path.join(self.root, "usr", "bin", "iyakki"), "program v1\n")
        self._write(os.path.join(self.root, "usr", "lib", "libx.so"), "library v1\n")
        with open(self.rules, "w", encoding="utf-8") as f:
            f.write(RULES)
        git(self.repo, "init", "-q")
        self._write(os.path.join(self.repo, "README"), "source\n")
        git(self.repo, "add", "README")
        git(self.repo, "-c", "user.name=test", "-c", "user.email=test@example.invalid", "commit", "-q", "-m", "source")
        self.full = subprocess.run(["git", "-C", self.repo, "rev-parse", "HEAD"], check=True, capture_output=True, text=True).stdout.strip()

    def tearDown(self):
        shutil.rmtree(self.tmp, ignore_errors=True)

    @staticmethod
    def _write(path, text):
        with open(path, "w", encoding="utf-8") as f:
            f.write(text)

    def build(self, *extra, rules=None):
        args = [sys.executable, "-I", SCRIPT, self.root, "--profile", "device", "--target", TARGET,
                "--version", "0.1.0-alpha.13", "--repo", self.repo, "--built", BUILT, "--host-class", "build-amd"]
        if rules is not False:
            args += ["--rules", rules or self.rules]
        return subprocess.run(args + list(extra), capture_output=True, text=True)

    def record_file(self):
        with open(os.path.join(self.root, "etc", "iyakki", "layers.json"), encoding="utf-8") as f:
            return f.read()

    def test_writes_one_record_per_layer_with_the_build_facts(self):
        r = self.build()
        self.assertEqual(r.returncode, 0, r.stderr)
        doc = json.loads(self.record_file())
        self.assertEqual(doc["schema"], 1)
        self.assertEqual([x["layer"] for x in doc["layers"]], ["base", "core"])
        core = doc["layers"][1]
        self.assertEqual(core["commit_full"], self.full)
        self.assertEqual(core["commit"], self.full[:7])
        self.assertTrue(core["tree_clean"])
        self.assertEqual(core["profile"], "device")
        self.assertEqual(core["target"], TARGET)
        self.assertEqual(core["version"], "0.1.0-alpha.13")
        self.assertEqual(core["built"], int(BUILT))
        self.assertEqual(core["host_class"], "build-amd")
        self.assertEqual(core["via"], {"kind": "image"})
        self.assertEqual(core["provides"], {"core_iface": "1"})
        self.assertEqual(core["requires"], {"base_abi": "1..1"})
        self.assertEqual(len(core["sha256"]), 64)
        self.assertEqual(doc["layers"][0]["provides"], {"base_abi": "1"})
        self.assertEqual(doc["layers"][0]["requires"], {})

    def test_a_dirty_tree_is_recorded_as_not_clean(self):
        self._write(os.path.join(self.repo, "untracked.txt"), "not committed\n")
        r = self.build()
        self.assertEqual(r.returncode, 0, r.stderr)
        doc = json.loads(self.record_file())
        self.assertFalse(doc["layers"][1]["tree_clean"])

    def test_a_patch_is_recorded_by_name(self):
        r = self.build("--patch", "fix-tile")
        self.assertEqual(r.returncode, 0, r.stderr)
        doc = json.loads(self.record_file())
        self.assertEqual(doc["layers"][1]["via"], {"kind": "patch", "name": "fix-tile"})

    def test_the_same_inputs_give_the_same_bytes(self):
        self.assertEqual(self.build().returncode, 0)
        first = self.record_file()
        self.assertEqual(self.build().returncode, 0)
        self.assertEqual(self.record_file(), first)
        self.assertTrue(first.endswith("}\n"), "a trailing newline")

    def test_a_changed_layer_changes_its_hash_and_the_others_keep_theirs(self):
        self.assertEqual(self.build().returncode, 0)
        before = json.loads(self.record_file())["layers"]
        self._write(os.path.join(self.root, "usr", "lib", "libx.so"), "library v2\n")
        self.assertEqual(self.build().returncode, 0)
        after = json.loads(self.record_file())["layers"]
        self.assertNotEqual(before[0]["sha256"], after[0]["sha256"], "base changed with its library")
        self.assertEqual(before[1]["sha256"], after[1]["sha256"], "core did not change")

    def test_a_folder_that_is_not_a_git_repository_is_an_error_not_silence(self):
        not_git = os.path.join(self.tmp, "plain")
        os.makedirs(not_git)
        r = self.build("--repo", not_git)
        self.assertNotEqual(r.returncode, 0, "a failing git call must stop the build")
        self.assertIn("git", r.stderr)
        self.assertFalse(os.path.exists(os.path.join(self.root, "etc", "iyakki", "layers.json")))

    def test_the_real_layers_rules_name_the_three_layers(self):
        os.makedirs(os.path.join(self.root, "usr", "share", "fonts"))
        self._write(os.path.join(self.root, "usr", "share", "fonts", "f.ttf"), "font\n")
        os.makedirs(os.path.join(self.root, "etc", "iyakki"))
        self._write(os.path.join(self.root, "etc", "iyakki", "release"), "r\n")
        r = self.build(rules=False)
        self.assertEqual(r.returncode, 0, r.stderr)
        doc = json.loads(self.record_file())
        self.assertEqual([x["layer"] for x in doc["layers"]], ["base", "core", "ui"])
        self.assertEqual(doc["layers"][2]["requires"], {"core_iface": "1..1", "base_abi": "1..1"})

    def wire(self, *env_pairs, out=None):
        """The script lean-image.sh calls (F-UPD-32 wiring): layer-record-wire.sh ROOT OUTJSON, settings from the environment."""
        env = dict(os.environ)
        env.update({"IYAKKI_VERSION": "0.1.0-alpha.15", "IYAKKI_LAYER_RECORD_REPO": self.repo, "IYAKKI_LAYER_RECORD_BUILT": BUILT})
        env.pop("IYAKKI_IMAGE_PROFILE", None)
        env.update(dict(env_pairs))
        out = out or os.path.join(self.tmp, "layer-records.json")
        r = subprocess.run(["sh", os.path.join(HERE, "layer-record-wire.sh"), self.root, out, "--rules", self.rules],
                           capture_output=True, text=True, env=env)
        return r, out

    def test_the_image_build_writes_the_record_into_the_root_and_beside_the_image(self):
        r, out = self.wire()
        self.assertEqual(r.returncode, 0, r.stderr)
        inside = self.record_file()
        with open(out, encoding="utf-8") as f:
            self.assertEqual(f.read(), inside, "the copy for the store is the record inside the root")
        doc = json.loads(inside)
        self.assertEqual(doc["layers"][1]["version"], "0.1.0-alpha.15")
        self.assertEqual(doc["layers"][1]["profile"], "device")
        self.assertEqual(doc["layers"][1]["target"], TARGET)

    def test_the_release_profile_is_recorded_as_release(self):
        r, out = self.wire(("IYAKKI_IMAGE_PROFILE", "release"))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(json.loads(self.record_file())["layers"][0]["profile"], "release")

    def test_a_missing_version_stops_the_build_instead_of_writing_a_guess(self):
        r, out = self.wire(("IYAKKI_VERSION", ""))
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("version", r.stderr)
        self.assertFalse(os.path.exists(out))

    def test_lean_image_calls_the_wire_before_the_layers_are_split(self):
        with open(os.path.join(HERE, "lean-image.sh"), encoding="utf-8") as f:
            text = f.read()
        call = text.find("layer-record-wire.sh")
        split = text.find('layers.py" split')
        self.assertGreater(call, 0, "lean-image.sh must call layer-record-wire.sh")
        self.assertLess(call, split, "the record is part of the root before the layers are cut")


if __name__ == "__main__":
    unittest.main()
