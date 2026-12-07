"""F-QA-19/20/21 glue for the autotest runner: the `net:` and `seed:` scenario headers.

  net: model web git registry matrix kubeapi     the fakes (netfakes.py) this scenario reads; started once per boot profile group, request logs cleared before each scenario
  seed: dashboard flow ide-workspace provider    data put into the scratch account before the steps (seeds.py)

`group_net(entries)` = the fakes a group of scenarios needs; `prepare(entry, prof, sess, out)` clears the logs and applies the seed of one scenario through the paired client.
A scenario whose header names an unknown fake or seed item is a format problem (`header_problems`), never silently run without it."""
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import cluster  # noqa: E402,F401  (registers the stub Kubernetes API as the fake `kubeapi`)
import netfakes  # noqa: E402
import seeds  # noqa: E402


def header_nets(meta):
    t = (meta or {}).get("net", "")
    return netfakes.names_from_header(t) if t.strip() else []


def header_seed(meta):
    t = (meta or {}).get("seed", "")
    return seeds.parse_header(t) if t.strip() else []


def scenario_nets(entry):
    meta = entry.get("meta", {})
    names = header_nets(meta)
    for n in seeds.needed_fakes(header_seed(meta)):
        if n not in names:
            names.append(n)
    return names


def group_net(entries):
    names = []
    for e in entries:
        for n in scenario_nets(e):
            if n not in names:
                names.append(n)
    return names


def header_problems(entry):
    """[] or the format problems of the `net:` and `seed:` headers of one entry."""
    bad = []
    try:
        names = scenario_nets(entry)
        items = header_seed(entry.get("meta", {}))
        if items and netfakes.FAKES:
            seeds.plan(items, {n: "http://x" for n in names})   # every fake the seed needs is named (or implied)
    except (ValueError, seeds.SeedError) as ex:
        bad.append("%s: %s" % (os.path.basename(entry.get("file", "?")), ex))
    return bad


class SessionDev:
    """The part of core_scenarios.Dev that seeds.apply uses, over a Session of the autotest runner (its client, home and shell)."""

    def __init__(self, sess):
        self.sess = sess

    def run(self, *args, input=None):
        p = subprocess.run([self.sess.client, "dev"] + [str(a) for a in args] + ["--home", self.sess.home], capture_output=True, text=True, input=input, timeout=120)
        return p.returncode, (p.stdout + p.stderr).strip("\n")

    def sh(self, script):
        return self.sess.sh(script)


def prepare(entry, prof, dev, workdir):
    """Before a scenario's steps: empty the fakes' logs, apply the seed. Returns the lines of what was seeded (for the notes)."""
    if prof:
        prof.clear()
    items = header_seed(entry.get("meta", {}))
    if not items:
        return []
    urls = {n: prof.guest_url(n) for n in prof.names} if prof else {}
    return seeds.apply(seeds.plan(items, urls), dev, workdir)
