"""Tests for dist/scripts/tests-touching.py: which tests name a setting or a default (docs/development/GATE-STABILITY.md, "A changed default")."""
import importlib.util, os, subprocess, sys, tempfile, unittest

HERE = os.path.dirname(os.path.abspath(__file__))
TOOL = os.path.join(HERE, "tests-touching.py")
spec = importlib.util.spec_from_file_location("tests_touching", TOOL)
tt = importlib.util.module_from_spec(spec)
spec.loader.exec_module(tt)

VAULT_TESTS = '''\
use super::*;

fn names(cx: &Cx) -> Vec<String> {
    cx.vault().user_names("amy").unwrap()
}

#[test]
fn a_new_secret_is_listed() {
    let cx = cx();
    assert_eq!(names(&cx), vec!["github-token"]);
}

#[test]
fn the_vault_starts_empty() {
    assert!(cx().vault().user_names("amy").unwrap().is_empty());
}

#[test]
fn nothing_to_do_with_it() {
    assert_eq!(1 + 1, 2);
}

#[tokio::test]
async fn an_async_one_counts_the_names() {
    assert_eq!(names(&cx()).len(), 1);
}
'''

PRODUCT = '''\
pub fn user_names() -> Vec<String> { vec![] } // product code: never listed

#[cfg(test)]
mod tests {
    #[test]
    fn inline_test_reads_user_names() {
        assert!(super::user_names().is_empty());
    }
}
'''


def tree():
    d = tempfile.mkdtemp(prefix="tests-touching-")
    for rel, text in (("crates/demo-apps/src/vault_tests.rs", VAULT_TESTS), ("crates/demo-core/src/vault.rs", PRODUCT),
                      ("crates/demo-core/tests/door.rs", "#[test]\nfn the_door_lists_them() {\n    let _ = \"user_names\";\n}\n"),
                      ("crates/demo-core/target/debug/x_tests.rs", "#[test]\nfn built_copy() { user_names(); }\n")):
        p = os.path.join(d, rel)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        open(p, "w").write(text)
    return d


class Touching(unittest.TestCase):
    def test_tests_that_name_the_word_are_found_with_crate_file_and_line(self):
        hits = tt.find(tree(), ["user_names"])
        got = sorted((h.crate, h.test, h.rel, h.line) for h in hits if not h.via)
        self.assertEqual(got, [("demo-apps", "the_vault_starts_empty", "crates/demo-apps/src/vault_tests.rs", 15),
                               ("demo-core", "inline_test_reads_user_names", "crates/demo-core/src/vault.rs", 7),
                               ("demo-core", "the_door_lists_them", "crates/demo-core/tests/door.rs", 3)])

    def test_a_word_is_a_whole_word_so_user_namespace_is_not_user_names(self):
        d = tree()
        open(os.path.join(d, "crates/demo-core/tests/ns.rs"), "w").write("#[test]\nfn the_sandbox_tier() {\n    let user_namespace = 1;\n    let _ = user_namespace;\n}\n")
        self.assertNotIn("the_sandbox_tier", {h.test for h in tt.find(d, ["user_names"])})
        self.assertIn("the_sandbox_tier", {h.test for h in tt.find(d, ["user_name"], regex=True)}, "an expression is taken as written")

    def test_a_test_that_reaches_the_word_through_a_helper_of_its_file_is_found_and_says_so(self):
        hits = tt.find(tree(), ["user_names"])
        via = sorted((h.test, h.via) for h in hits if h.via)
        self.assertEqual(via, [("a_new_secret_is_listed", "names"), ("an_async_one_counts_the_names", "names")])

    def test_product_code_build_output_and_unrelated_tests_are_left_out(self):
        names = {h.test for h in tt.find(tree(), ["user_names"])}
        self.assertNotIn("nothing_to_do_with_it", names)
        self.assertNotIn("built_copy", names)
        self.assertNotIn("user_names", names, "the product function is not a test")

    def test_several_words_are_joined_and_a_test_is_listed_once(self):
        hits = tt.find(tree(), ["user_names", "github-token"])
        self.assertEqual(sum(1 for h in hits if h.test == "a_new_secret_is_listed"), 1)

    def test_the_commands_run_exactly_those_tests_per_crate(self):
        cmds = tt.commands(tt.find(tree(), ["user_names"]), "cargo")
        self.assertEqual(cmds, ["cargo test -p demo-apps -- a_new_secret_is_listed an_async_one_counts_the_names the_vault_starts_empty",
                                "cargo test -p demo-core -- inline_test_reads_user_names the_door_lists_them"])

    def test_the_command_line_lists_counts_and_prints_the_commands(self):
        r = subprocess.run([sys.executable, TOOL, "--root", tree(), "--runner", "dist/buildhost/mcargo WORKTREE_DIR", "user_names"], capture_output=True, text=True, timeout=60)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("5 test(s) in 2 crate(s) touch: user_names", r.stdout)
        self.assertIn("crates/demo-apps/src/vault_tests.rs:15  the_vault_starts_empty", r.stdout)
        self.assertIn("a_new_secret_is_listed  (through the helper `names`)", r.stdout)
        self.assertIn("dist/buildhost/mcargo WORKTREE_DIR test -p demo-core -- inline_test_reads_user_names the_door_lists_them", r.stdout)

    def test_a_word_no_test_names_is_exit_3_not_a_silent_pass(self):
        r = subprocess.run([sys.executable, TOOL, "--root", tree(), "no_such_setting"], capture_output=True, text=True, timeout=60)
        self.assertEqual(r.returncode, 3)
        self.assertIn("no test names", r.stdout + r.stderr)


if __name__ == "__main__":
    unittest.main()
