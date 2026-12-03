"""Tests of dist/release/affected-crates.py on a synthetic workspace (no cargo, no git). Run: python3 -m unittest dist/release/test_affected_crates.py"""
import importlib.util
import os
import unittest

spec = importlib.util.spec_from_file_location("affected_crates", os.path.join(os.path.dirname(__file__), "affected-crates.py"))
ac = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ac)

# a (leaf) <- b <- c ; d is independent; iyakki-core depends on a; iyakki-core-api alone
DIRS = [("crates/a", "a"), ("crates/b", "b"), ("crates/c", "c"), ("crates/d", "d"), ("crates/iyakki-core", "iyakki-core"),
        ("crates/iyakki-core-api", "iyakki-core-api"), ("crates/a/sub", "a-sub")]
DEPS = {"a": {"b", "iyakki-core"}, "b": {"c"}}


class Classify(unittest.TestCase):
    def test_a_file_under_a_crate_belongs_to_the_longest_matching_folder(self):
        self.assertEqual(ac.classify("crates/a/src/lib.rs", DIRS), ("crate", "a"))
        self.assertEqual(ac.classify("crates/a/sub/src/lib.rs", DIRS), ("crate", "a-sub"))

    def test_a_folder_name_that_only_starts_the_same_is_not_that_crate(self):
        self.assertEqual(ac.classify("crates/ab/src/lib.rs", DIRS)[0], "unmapped")

    def test_root_manifests_the_lock_file_and_the_gate_scripts_touch_every_crate(self):
        for p in ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml", ".cargo/config.toml", "dist/release/known-flaky.txt", "dist/release/test-layer.sh"):
            self.assertEqual(ac.classify(p, DIRS)[0], "all", p)

    def test_documents_and_the_ratchet_data_are_contract_files(self):
        for p in ("FEATURES.md", "KNOWN-ISSUES.md", "docs/development/x.md", "legal/assets.txt", "crates/iyakki-core/tests/data/migrated_tiles.list"):
            self.assertEqual(ac.classify(p, DIRS)[0], "contract", p)

    def test_python_site_and_agent_worktree_files(self):
        self.assertEqual(ac.classify("dist/autotest/verbs.py", DIRS)[0], "python")
        self.assertEqual(ac.classify("site/index.html", DIRS)[0], "ignore")
        self.assertEqual(ac.classify(".claude/worktrees/x/y", DIRS)[0], "ignore")

    def test_an_unknown_path_is_unmapped(self):
        self.assertEqual(ac.classify("dist/buildroot/build.sh", DIRS)[0], "unmapped")


class Closure(unittest.TestCase):
    def test_dependents_are_pulled_in_transitively_and_unrelated_crates_are_not(self):
        r = ac.affected(["crates/a/src/lib.rs"], DIRS, DEPS)
        self.assertEqual(r["names"], ["a", "b", "c", "iyakki-core"])
        self.assertEqual(r["why"]["c"], "depends on b")
        self.assertFalse(r["all"])

    def test_a_leaf_change_touches_only_the_leaf(self):
        self.assertEqual(ac.affected(["crates/d/src/x.rs"], DIRS, DEPS)["names"], ["d"])

    def test_a_contract_file_adds_the_core_crates_and_their_dependents(self):
        r = ac.affected(["FEATURES.md"], DIRS, DEPS)
        self.assertEqual(r["names"], ["iyakki-core", "iyakki-core-api"])
        self.assertIn("contract", r["why"]["iyakki-core"])

    def test_a_change_to_every_crate_returns_the_whole_workspace(self):
        r = ac.affected(["Cargo.lock"], DIRS, DEPS)
        self.assertTrue(r["all"])
        self.assertEqual(len(r["names"]), len(DIRS))

    def test_unmapped_files_are_listed_and_only_strict_widens_the_run(self):
        lax = ac.affected(["dist/buildroot/build.sh", "crates/d/x.rs"], DIRS, DEPS)
        self.assertEqual((lax["names"], lax["unmapped"], lax["all"]), (["d"], ["dist/buildroot/build.sh"], False))
        self.assertTrue(ac.affected(["dist/buildroot/build.sh"], DIRS, DEPS, strict=True)["all"])

    def test_python_files_set_the_python_flag_and_no_crate(self):
        r = ac.affected(["dist/autotest/verbs.py"], DIRS, DEPS)
        self.assertEqual((r["names"], r["python"]), ([], True))

    def test_reverse_closure_survives_a_cycle_in_dev_dependencies(self):
        names, _ = ac.reverse_closure({"x"}, {"x": {"y"}, "y": {"x"}})
        self.assertEqual(names, {"x", "y"})


if __name__ == "__main__":
    unittest.main()
