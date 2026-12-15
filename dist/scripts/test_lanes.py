"""Tests for dist/scripts/lanes.py: a branch with work the release does not hold must be in the ledger with a state, and a row's history lists every branch that mentions it."""
import os, subprocess, sys, tempfile, unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import lanes  # noqa: E402


def git(d, *a):
    return subprocess.run(["git", "-C", d, "-c", "user.name=t", "-c", "user.email=t@example.org", *a], capture_output=True, text=True, check=True).stdout


def repo():
    d = tempfile.mkdtemp(prefix="lanes-test-")
    git(d, "init", "-q", "-b", "release")
    open(os.path.join(d, "a.txt"), "w").write("one\n")
    git(d, "add", "."); git(d, "commit", "-qm", "base")
    return d


def lane(d, name, msg, fname="b.txt", body="x\n"):
    git(d, "switch", "-q", "-c", name, "release")
    open(os.path.join(d, fname), "w").write(body)
    git(d, "add", "."); git(d, "commit", "-qm", msg)
    git(d, "switch", "-q", "release")


class Lanes(unittest.TestCase):
    def test_a_branch_with_work_the_release_lacks_is_found(self):
        d = repo(); lane(d, "lane-x", "feat: F-SDK-1 thing")
        self.assertEqual([b for b, n in lanes.unmerged(d, "release")], ["lane-x"])

    def test_a_branch_merged_by_squash_is_not_reported_as_a_fast_forward_but_a_cherry_pick_is_seen_as_present(self):
        d = repo(); lane(d, "lane-y", "feat: F-SDK-2 thing")
        git(d, "cherry-pick", "lane-y")
        self.assertEqual(lanes.unmerged(d, "release"), [])

    def test_the_check_fails_for_a_branch_missing_from_the_ledger_and_passes_once_it_has_a_state(self):
        d = repo(); lane(d, "lane-z", "feat: F-SDK-3 thing")
        ledger = os.path.join(d, "ledger.txt")
        open(ledger, "w").write("# branch<TAB>state<TAB>note\n")
        problems = lanes.check(d, "release", ledger)
        self.assertTrue(any("lane-z" in p and "not in the ledger" in p for p in problems), problems)
        open(ledger, "w").write("lane-z\tparked\tneeds a design decision\n")
        self.assertEqual(lanes.check(d, "release", ledger), [])

    def test_a_state_must_be_known_and_a_note_is_required(self):
        d = repo(); lane(d, "lane-q", "feat: F-SDK-4 thing")
        ledger = os.path.join(d, "ledger.txt")
        open(ledger, "w").write("lane-q\tdone-ish\tx\n")
        self.assertTrue(any("state" in p for p in lanes.check(d, "release", ledger)))
        open(ledger, "w").write("lane-q\tparked\t\n")
        self.assertTrue(any("note" in p for p in lanes.check(d, "release", ledger)))

    def test_the_ledger_names_a_branch_that_no_longer_exists_is_reported_so_it_does_not_rot(self):
        d = repo()
        ledger = os.path.join(d, "ledger.txt")
        open(ledger, "w").write("gone-branch\tsite\tnot product code\n")
        self.assertTrue(any("gone-branch" in p and "no longer exists" in p for p in lanes.check(d, "release", ledger)))

    def test_row_history_lists_every_branch_commit_that_names_the_row(self):
        d = repo(); lane(d, "lane-a", "feat: F-SDK-327 spinner", "s.txt"); lane(d, "lane-b", "feat: unrelated", "u.txt")
        h = lanes.row_history(d, "F-SDK-327")
        self.assertEqual([b for b, c, s in h], ["lane-a"])
        self.assertIn("spinner", h[0][2])

    def test_row_history_does_not_match_a_longer_id_that_starts_with_the_same_digits(self):
        d = repo(); lane(d, "lane-c", "feat: F-SDK-3270 other")
        self.assertEqual(lanes.row_history(d, "F-SDK-327"), [])


if __name__ == "__main__":
    unittest.main()
