"""KI-42500: the public repository names no build account and no address of a person's own network next to an account name.

Two generic checks (the private denylist of dist/release/personal-scan.sh stays outside the repository and is the full check):
  * no tracked text file holds `user@192.168.x.y` / `user@10.x.y.z` for a user that is not a generic example name (a build host login);
  * no tracked text file holds the home path or the name of the account that runs this test (unless it is a generic name).
"""
import os
import pwd
import re
import subprocess
import unittest

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", ".."))
GENERIC = {"admin", "root", "pi", "user", "iyakki", "git", "bob", "alice", "me", "you", "name", "builder", "test", "tester", "dev", "ubuntu", "debian", "nobody", "pat"}
LOGIN_AT_LAN = re.compile(r"\b([a-z][a-z0-9_-]*)@(?:192\.168|10|172\.(?:1[6-9]|2\d|3[01]))\.\d+\.\d+(?:\.\d+)?\b")


def tracked_text():
    out = subprocess.run(["git", "-C", ROOT, "ls-files", "-z"], capture_output=True).stdout.split(b"\0")
    for rel in out:
        if not rel or rel.endswith((b".lock", b".png", b".wav", b".bin", b".zst", b".gz", b".woff2", b".ttf")):
            continue
        path = os.path.join(ROOT, rel.decode())
        try:
            with open(path, "rb") as f:
                data = f.read()
        except OSError:
            continue
        if b"\0" in data[:4096]:
            continue
        yield rel.decode(), data.decode("utf-8", "replace")


class NoAccountNames(unittest.TestCase):
    def test_no_login_at_a_private_address(self):
        hits = []
        for rel, text in tracked_text():
            if rel.startswith("crates/"):
                continue  # test fixtures there use example logins and passwords in URLs
            for m in LOGIN_AT_LAN.finditer(text):
                if m.group(1) not in GENERIC:
                    hits.append(rel)
                    break
        self.assertEqual(hits, [], "a login name beside a private address (use a placeholder such as BUILD_USER@BUILD_HOST): %s" % hits)

    def test_no_home_path_or_name_of_the_account_that_runs_the_test(self):
        me = pwd.getpwuid(os.getuid()).pw_name
        if me in GENERIC or len(me) < 4:
            self.skipTest("the running account has a generic name")
        hits = [rel for rel, text in tracked_text() if ("/home/" + me) in text or ("@" + me) in text]
        self.assertEqual(hits, [], "the account that runs this test is named in: %s" % hits)


if __name__ == "__main__":
    unittest.main()
