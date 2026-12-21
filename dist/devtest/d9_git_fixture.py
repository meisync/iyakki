#!/usr/bin/env python3
"""A small git fixture for a real-device run of the Git app (lane dev9, 2026-12-16; F-SDK-947, 1182, 1522, 2104).

Makes, on this computer, a repository `d9git` (three commits, tracking `origin/main`) and a bare remote `d9remote.git` that is two commits
AHEAD of it (and d9git already knows: it is `behind 2`), then copies both into the device's Repositories folder with `iyakki dev files`. The origin of `d9git` is the remote's path ON THE DEVICE, so
the device's git reads it from its own disk: no network and no host is involved. The identity is set in the repository's own config (a made-up
address), nothing global is touched on the device.

  d9_git_fixture.py CLIENT DEV_HOME DEVICE [--home-dir /home/admin]

CLIENT is the `iyakki` developer client, DEV_HOME its --home folder, DEVICE the paired device name. Standard library and `git` only.
"""
import os
import subprocess
import sys
import tempfile

ENV = dict(os.environ, GIT_AUTHOR_NAME="d9 test", GIT_AUTHOR_EMAIL="d9@example.invalid", GIT_COMMITTER_NAME="d9 test", GIT_COMMITTER_EMAIL="d9@example.invalid")


def sh(*a, cwd=None):
    subprocess.run(a, cwd=cwd, env=ENV, check=True, stdout=subprocess.DEVNULL)


def main(argv):
    if len(argv) < 4:
        print(__doc__)
        return 2
    client, home, dev = argv[1:4]
    base = argv[argv.index("--home-dir") + 1] if "--home-dir" in argv else "/home/admin"
    repos = base + "/Repositories"
    remote_path = repos + "/d9remote.git"

    def dev_run(*a):
        subprocess.run([client, "dev", *a, "--device", dev, "--home", home], check=True, stdout=subprocess.DEVNULL)

    with tempfile.TemporaryDirectory(prefix="d9git-") as t:
        w = os.path.join(t, "w")
        sh("git", "init", "-q", "-b", "main", w)
        sh("git", "config", "user.name", "d9 test", cwd=w)
        sh("git", "config", "user.email", "d9@example.invalid", cwd=w)
        open(os.path.join(w, "a.txt"), "w").write("".join("line %d\n" % i for i in range(1, 41)))
        open(os.path.join(w, "b.txt"), "w").write("beta\n")
        sh("git", "add", "-A", cwd=w)
        sh("git", "commit", "-q", "-m", "first commit", cwd=w)
        open(os.path.join(w, "b.txt"), "a").write("more\n")
        sh("git", "commit", "-q", "-am", "second commit: b grows", cwd=w)
        open(os.path.join(w, "c.txt"), "w").write("three\n")
        sh("git", "add", "c.txt", cwd=w)
        sh("git", "commit", "-q", "-m", "third commit: c.txt", cwd=w)
        bare = os.path.join(t, "d9remote.git")
        sh("git", "clone", "-q", "--bare", w, bare)
        work = os.path.join(t, "d9git")
        sh("git", "clone", "-q", bare, work)  # tracks origin/main at the third commit
        sh("git", "config", "user.name", "d9 test", cwd=work)
        sh("git", "config", "user.email", "d9@example.invalid", cwd=work)
        sh("git", "remote", "set-url", "origin", remote_path, cwd=work)
        other = os.path.join(t, "other")
        sh("git", "clone", "-q", bare, other)
        open(os.path.join(other, "d.txt"), "w").write("four\n")
        sh("git", "add", "d.txt", cwd=other)
        sh("git", "commit", "-q", "-m", "fourth commit (remote only): d.txt", cwd=other)
        open(os.path.join(other, "d.txt"), "a").write("five\n")
        sh("git", "commit", "-q", "-am", "fifth commit (remote only): d grows", cwd=other)
        sh("git", "push", "-q", "origin", "main", cwd=other)
        # d9git learns of the two remote commits (its origin/main is two ahead of its main: "behind 2"); its origin is then the path on the device
        sh("git", "remote", "set-url", "origin", bare, cwd=work)
        sh("git", "fetch", "-q", "origin", cwd=work)
        sh("git", "remote", "set-url", "origin", remote_path, cwd=work)
        # two changes in the working copy: a.txt changed in two places far apart (two parts) and a new file e.txt
        open(os.path.join(work, "a.txt"), "w").write("".join(("line %d CHANGED\n" if i in (3, 35) else "line %d\n") % i for i in range(1, 41)))
        open(os.path.join(work, "e.txt"), "w").write("new file\n")
        for src, dest in ((work, repos + "/d9git"), (bare, remote_path)):
            for root, dirs, files in os.walk(src):
                rel = os.path.relpath(root, src)
                here = dest if rel == "." else dest + "/" + rel
                dev_run("files", "mkdir", here)
                for f in files:
                    dev_run("files", "push", os.path.join(root, f), here + "/" + f)
            print("pushed", dest)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
