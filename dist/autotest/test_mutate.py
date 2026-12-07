"""Unit tests for dist/autotest/mutate.py.

Pure tests (masking, candidates, classification) need no build host:
  python3 -m unittest discover -s dist/autotest -p 'test_mutate.py' -v
The end-to-end test runs the script on dist/autotest/fixtures/mutfix through a build wrapper, so it runs only
when MUTATE_CARGO_CMD names one (for example ~/iyakki-work/bin/mcargo):
  MUTATE_CARGO_CMD=~/iyakki-work/bin/mcargo python3 -m unittest discover -s dist/autotest -p 'test_mutate.py' -v
"""
import json
import os
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import mutate  # noqa: E402

FIXTURE = os.path.join(HERE, "fixtures", "mutfix")
# line ranges of the two functions in fixtures/mutfix/src/lib.rs
DOUBLED_LINES = range(3, 9)
UNTESTED_LINES = range(10, 16)


def ops_for(src, rel="src/x.rs"):
    return [(m.line, m.op, m.after) for m in mutate.candidates(src, rel)]


class TestMasking(unittest.TestCase):
    def test_comment_text_is_not_code(self):
        masked = mutate.mask_lines(["let a = 1; // x == y"])
        self.assertNotIn("==", masked[0][0])
        self.assertEqual(len(masked[0][0]), len("let a = 1; // x == y"))

    def test_string_contents_are_blanked_and_recorded(self):
        code, strings, _ = mutate.mask_lines(['let s = "a == b";'])[0]
        self.assertNotIn("==", code)
        self.assertEqual(strings, [(9, 15)])

    def test_char_literal_and_lifetime(self):
        code, _, _ = mutate.mask_lines(["fn f<'a>(c: char) -> bool { c == 'x' }"])[0]
        self.assertIn("'a", code)       # a lifetime stays code
        self.assertNotIn("'x'", code)   # a char literal is blanked

    def test_block_comment_spans_lines(self):
        masked = mutate.mask_lines(["/* start", "x == y */ let z = 2;"])
        self.assertNotIn("==", masked[1][0])
        self.assertIn("let z", masked[1][0])


class TestCandidates(unittest.TestCase):
    def test_each_operator_is_produced(self):
        src = "\n".join([
            "fn f(a: i32, b: i32) -> bool {",
            "    let ok = a == b;",
            "    let lt = a < b;",
            "    let t = true;",
            "    let n = 7;",
            '    let s = "hello";',
            "    ok && lt && t && n > 0 && s.len() > 0",
            "}",
        ])
        ops = {op for _, op, _ in ops_for(src)}
        for op in ("eq-to-ne", "lt-to-ge", "bool-flip", "num-plus1", "num-minus1", "str-first"):
            self.assertIn(op, ops)

    def test_one_mutation_changes_one_thing(self):
        out = ops_for("fn f(a: i32, b: i32) -> bool {\n    a == b\n}\n")
        self.assertIn((2, "eq-to-ne", "    a != b"), out)

    def test_test_code_is_never_mutated(self):
        src = "\n".join([
            "pub fn live() -> bool { true }",
            "#[cfg(test)]",
            "mod tests {",
            "    #[test]",
            "    fn t() { assert!(1 == 1); }",
            "}",
        ])
        lines = {line for line, _, _ in ops_for(src)}
        self.assertIn(1, lines)
        self.assertFalse(lines & {3, 4, 5, 6})

    def test_test_file_is_refused(self):
        with self.assertRaises(ValueError):
            mutate.candidates("fn f() {}", "crates/x/tests/a.rs")
        with self.assertRaises(ValueError):
            mutate.candidates("fn f() {}", "crates/x/src/a_tests.rs")

    def test_forbidden_lines_are_skipped(self):
        src = "fn f() -> bool {\n    unsafe { x == 1 }\n    a == b\n}\n"
        lines = {line for line, _, _ in ops_for(src)}
        self.assertNotIn(2, lines)
        self.assertIn(3, lines)

    def test_declarations_and_uses_are_not_deleted(self):
        src = "use std::fmt;\nfn f() {\n    let x = 3;\n    println!(\"a\");\n}\n"
        deletes = [(line, op) for line, op, _ in ops_for(src) if op.startswith("delete")]
        self.assertIn((4, "delete-stmt"), deletes)
        self.assertNotIn((3, "delete-stmt"), deletes)
        self.assertNotIn((1, "delete-stmt"), deletes)

    def test_continuation_line_is_not_a_statement(self):
        src = "fn f() -> i32 {\n    let v = compute(\n        3);\n    v\n}\n"
        deletes = {line for line, op, _ in ops_for(src) if op.startswith("delete")}
        self.assertNotIn(3, deletes)

    def test_string_first_char_not_format_brace(self):
        src = 'fn f() { println!("{}", 1); let q = "abc"; }\n'
        outs = [after for _, op, after in ops_for(src) if op == "str-first"]
        self.assertTrue(any('"Xbc"' in a for a in outs))
        self.assertFalse(any('"X}"' in a or '"X{"' in a for a in outs))

    def test_ids_are_stable_for_the_same_source(self):
        src = "fn f(a: i32) -> bool {\n    a == 3\n}\n"
        a = [m.id for m in mutate.candidates(src, "src/x.rs")]
        b = [m.id for m in mutate.candidates(src, "src/x.rs")]
        self.assertEqual(a, b)


class TestClassify(unittest.TestCase):
    def test_failed_test_is_caught(self):
        out = "running 1 test\ntest doubled_works ... FAILED\n\ntest result: FAILED. 0 passed; 1 failed\n"
        self.assertEqual(mutate.classify(101, out), ("caught", ["doubled_works"]))

    def test_all_passing_with_tests_is_survived(self):
        out = "running 2 tests\ntest a ... ok\ntest b ... ok\n\ntest result: ok. 2 passed; 0 failed\n"
        self.assertEqual(mutate.classify(0, out), ("survived", []))

    def test_no_test_matched_is_error_not_survived(self):
        out = "running 0 tests\n\ntest result: ok. 0 passed; 0 failed\n"
        self.assertEqual(mutate.classify(0, out)[0], "error")

    def test_compile_error_is_unbuildable(self):
        out = "error[E0425]: cannot find value `x` in this scope\nerror: could not compile `mutfix`\n"
        self.assertEqual(mutate.classify(101, out)[0], "unbuildable")

    def test_timeout(self):
        self.assertEqual(mutate.classify(124, "", timed_out=True), ("timeout", []))


class TestFixtureEndToEnd(unittest.TestCase):
    """The real script, through the build wrapper, on the fixture: a mutation of a function that has a test
    must be caught; a mutation of a function that has no test must survive."""

    @unittest.skipUnless(os.environ.get("MUTATE_CARGO_CMD"), "needs MUTATE_CARGO_CMD (a build wrapper)")
    def test_tested_function_caught_untested_survives(self):
        scratch = os.path.expanduser("~/iyakki-work/mutants-unittest")
        os.makedirs(scratch, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=scratch) as tmp:
            out_json = os.path.join(tmp, "out.json")
            cmd = [sys.executable, os.path.join(HERE, "mutate.py"), "--worktree", FIXTURE,
                   "--target", "src/lib.rs#doubled_works", "--n", "30",
                   "--cargo-cmd", os.environ["MUTATE_CARGO_CMD"], "--scratch", tmp,
                   "--json-out", out_json, "--md-out", os.path.join(tmp, "out.md")]
            subprocess.run(cmd, check=True, timeout=3600)
            with open(out_json, encoding="utf-8") as fh:
                doc = json.load(fh)
        self.assertTrue(doc["real_tree_unchanged"])
        mutants = doc["targets"][0]["mutants"]
        doubled = [m for m in mutants if m["line"] in DOUBLED_LINES]
        untested = [m for m in mutants if m["line"] in UNTESTED_LINES]
        self.assertTrue(any(m["status"] == "caught" for m in doubled))
        # the `x == 0` guard in doubled (line 4) flips to `x != 0`: doubled(2) then returns 0, a failure
        self.assertTrue(any(m["status"] == "caught" and m["op"] == "eq-to-ne" for m in doubled))
        self.assertTrue(untested)
        self.assertFalse(any(m["status"] == "caught" for m in untested))
        self.assertTrue(all(m["status"] == "survived" for m in untested))


if __name__ == "__main__":
    unittest.main()
