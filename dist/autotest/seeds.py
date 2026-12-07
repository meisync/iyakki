#!/usr/bin/env python3
"""F-QA-20: the seeded guest. A scenario header `seed: ITEM [ITEM ...]` puts data into the scratch account BEFORE the steps, using only what a paired
developer computer may already do (`dev files push`, `dev config`, `dev config provider add`, `dev shell`): no new core API, no write into the core's own data folder.

Items (one word each, `NAME` or `NAME:ARG`):
  dashboard[:ID]        a dashboard file `Dashboards/ID.json` with a title and two text panels (default id `seed-board`)
  flow[:ID]             a flow `Flows/ID/flow.json`: a Start, one HTTP GET node and an End, with a manual trigger, that calls the `web` fake's /healthz (default `seed-flow`; needs the `web` fake)
  git-repo[:NAME]       `Documents/NAME` as a Git repository with two commits (default `seed-repo`)
  ide-workspace[:NAME]  `Workspaces/NAME`: a Git repository with a README, a FEATURES.md board of three rows and two commits (default `seed-ws`)
A repository is built on the HOST with the host's `git` (fixed dates and names, an empty template: no hooks) and pushed folder and all with `dev files push`: the account's
folders are not writable by the guest shell (it runs as `nobody`), so nothing in the guest has to run for the seed.
  provider[:ID]         a chat provider ID (kind compat, a key the fake ignores) that points at the `model` fake (default `fakeai`)
  chat-model[:ID/MODEL] sets model.chat (default `fakeai/fake-small`)
  config:KEY=VALUE      one setting through `dev config set`
Not seedable through the dev interface today (so not here, and a scenario that needs them is not written): a store catalogue and an installed store item (the store
paths are added in the Store tile, the installed list lives in the core's data folder), a flow RUN record (a run is made by pressing Run), a second account.

The planning is pure (`plan(items, urls)` returns a list of operations, unit tested); `apply(plan, dev)` runs them and refuses to go on after a failed step.
"""
import json
import os
import re
import shlex
import shutil
import subprocess

ITEMS = ("dashboard", "flow", "git-repo", "ide-workspace", "provider", "chat-model", "config")
NEEDS = {"flow": ["web"], "provider": ["model"], "chat-model": ["model"]}

BOARD_ROWS = [
    ("F-DEMO-01", "A seeded feature that is planned", "planned", "0/0"),
    ("F-DEMO-02", "A seeded feature that is half done", "partial", "60/30"),
    ("F-DEMO-03", "A seeded feature that is done", "done", "100/100"),
]


class SeedError(Exception):
    pass


def parse_header(text):
    """`dashboard flow:my-flow config:time.seconds=true` -> [('dashboard', ''), ('flow', 'my-flow'), ('config', 'time.seconds=true')]."""
    out = []
    for w in shlex.split(text):
        name, _, arg = w.partition(":")
        if name not in ITEMS:
            raise SeedError("unknown seed item %r (known: %s)" % (name, ", ".join(ITEMS)))
        out.append((name, arg))
    return out


def needed_fakes(items):
    """The fakes a list of seed items needs (the runner starts them)."""
    names = []
    for name, _ in items:
        for n in NEEDS.get(name, []):
            if n not in names:
                names.append(n)
    return names


def dashboard_json(id_="seed-board"):
    def panel(pid, title, text, x):
        return {"id": pid, "title": title, "source": "", "query": {"text": text}, "visual": "text", "grid": {"x": x, "y": 0, "w": 12, "h": 4}, "options": {"legend": True}}
    return {"version": 1, "id": id_, "title": "Seeded board", "description": "made by the autotest seed", "refresh_s": 0,
            "panels": [panel("p1", "Seed panel one", "First seeded note", 0), panel("p2", "Seed panel two", "Second seeded note", 12)]}


def flow_json(id_, url):
    return {"id": id_, "name": "Seeded flow", "description": "made by the autotest seed: one HTTP GET of the web fake",
            "nodes": [{"id": "s", "kind": "start", "name": "Start"},
                      {"id": "n1", "kind": "http", "name": "Ask the fake host", "config": {"method": "GET", "url": url + "/healthz"}},
                      {"id": "e", "kind": "end", "name": "End"}],
            "edges": [{"from": "s", "port": "out", "to": "n1"}, {"from": "n1", "port": "out", "to": "e"}], "triggers": [{"id": "t1", "kind": "manual"}]}


def features_md():
    head = "# Seeded board\n\n| ID | Feature | Phase | Status | Pri | Impl/Test | Manual | Tests | Notes |\n|---|---|---|---|---|---|---|---|---|\n"
    return head + "".join("| %s | %s | P1 | %s | P2 | %s | none | — | seeded |\n" % r for r in BOARD_ROWS)


def plan(items, urls=None, home="/home/admin"):
    """The operations for the items. `home` is the account's home folder (`dev shell` runs with HOME=/tmp/iyakki-dev, so the path is spelled out). `urls` maps a fake name to the URL the GUEST uses ({'model': 'http://10.0.2.2:30000', ...})."""
    urls = urls or {}
    ops = []

    def need(fake, item):
        if fake not in urls:
            raise SeedError("the seed %r needs the %r fake (header `net: %s`)" % (item, fake, fake))
        return urls[fake]
    for name, arg in items:
        if name == "dashboard":
            i = arg or "seed-board"
            ops.append(("push", "Dashboards/%s.json" % i, json.dumps(dashboard_json(i), indent=1)))
        elif name == "flow":
            i = arg or "seed-flow"
            ops.append(("push", "Flows/%s/flow.json" % i, json.dumps(flow_json(i, need("web", "flow")), indent=1)))
        elif name == "git-repo":
            n = arg or "seed-repo"
            ops.append(("repo", "Documents/%s" % n, [("README.md", "# seed repo\n"), ("notes.txt", "second\n")]))
        elif name == "ide-workspace":
            n = arg or "seed-ws"
            ops.append(("repo", "Workspaces/%s" % n, [("README.md", "# seeded workspace\n"), ("FEATURES.md", features_md())]))
        elif name == "provider":
            i = arg or "fakeai"
            ops.append(("provider", i, need("model", "provider") + "/v1"))
        elif name == "chat-model":
            need("model", "chat-model")
            ops.append(("config", "model.chat", arg or "fakeai/fake-small"))
        elif name == "config":
            k, sep, v = arg.partition("=")
            if not sep or not re.match(r"^[a-z][a-z0-9_.]+$", k):
                raise SeedError("config seed is config:KEY=VALUE, got %r" % arg)
            ops.append(("config", k, v))
    return ops


def build_repo(folder, files):
    """A Git repository in `folder` (made here, on the host): the files in two commits, fixed names and dates, no hooks or sample files."""
    if not shutil.which("git"):
        raise SeedError("a repository seed needs `git` on this computer")
    os.makedirs(folder, exist_ok=True)
    env = dict(os.environ, GIT_AUTHOR_NAME="Seed", GIT_AUTHOR_EMAIL="seed@seed.test", GIT_COMMITTER_NAME="Seed", GIT_COMMITTER_EMAIL="seed@seed.test",
               GIT_AUTHOR_DATE="2026-01-01T00:00:00Z", GIT_COMMITTER_DATE="2026-01-01T00:00:00Z", GIT_CONFIG_GLOBAL="/dev/null", GIT_CONFIG_SYSTEM="/dev/null")

    def git(*a):
        r = subprocess.run(["git"] + list(a), cwd=folder, env=env, capture_output=True, text=True)
        if r.returncode:
            raise SeedError("git %s: %s" % (" ".join(a), r.stderr.strip()[:200]))
    git("init", "-q", "-b", "main", "--template=")
    half = max(1, len(files) // 2)
    for i, chunk in enumerate((files[:half], files[half:])):
        for name, text in chunk:
            with open(os.path.join(folder, name), "w") as f:
                f.write(text)
        git("add", "-A")
        git("commit", "-q", "-m", "seed commit %d" % (i + 1))


def apply(ops, dev, workdir):
    """Run the operations through `dev` (core_scenarios.Dev: .run(*args, input=) and .sh(script)). Returns one line per operation; raises SeedError on the first failure."""
    done = []
    for n, op in enumerate(ops):
        kind = op[0]
        if kind == "push":
            _, rel, text = op
            local = os.path.join(workdir, "seed-%d.dat" % n)
            with open(local, "w") as f:
                f.write(text)
            parent = os.path.dirname(rel)
            if parent:
                dev.run("files", "mkdir", parent)
            rc, out = dev.run("files", "push", "--force", local, rel)
        elif kind == "repo":
            _, rel, files = op
            folder = os.path.join(workdir, "seedrepo-%d" % n)
            shutil.rmtree(folder, ignore_errors=True)
            build_repo(folder, files)
            dev.run("files", "mkdir", os.path.dirname(rel))
            rc, out = dev.run("files", "push", "--force", folder, rel)
        elif kind == "sh":
            rc, out = dev.sh(op[1])
        elif kind == "provider":
            rc, out = dev.run("config", "provider", "add", op[1], "--kind", "compat", "--url", op[2], "--key-stdin", input="seed-key")
        elif kind == "config":
            rc, out = dev.run("config", "set", op[1], op[2])
        else:
            raise SeedError("unknown operation %r" % kind)
        if rc != 0:
            raise SeedError("seed step %d (%s %s) failed with rc=%s: %s" % (n + 1, kind, op[1][:60].replace("\n", " "), rc, out[:200]))
        done.append("%s %s" % (kind, op[1][:60].replace("\n", " ")))
    return done
