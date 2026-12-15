#!/usr/bin/env python3
"""The distributed gate: the test programs of both layers run as shards, in parallel, one build at a time on each host (F-REL-14).

  gate-shards.py run          [--wt DIR] [--out DIR] [--plan F] [--hosts F] [--linux-only F] [--summary F] [--no-result]
  gate-shards.py plan         [--plan F] [--linux-only F]       print every shard with the cargo arguments it runs; exit 1 when the plan is wrong
  gate-shards.py suggest      --list FULL.txt [--pkg P] [--parts 4]       print plan lines that split one crate by module prefix (balanced by test count)
  gate-shards.py proof-script [--pkg P]   print a bash script that lists the crate's tests in full and per shard with real cargo and compares them (run it where cargo works)
  gate-shards.py verify-split --list FULL.txt [--pkg P] [--shard-dir DIR]   prove that the shards of one crate cover every test exactly once

What it does (docs/development/SMART-GATE.md, "The distributed gate"):
  * dist/release/gate-shards.plan names the shards: which crates (or a share of "the rest"), on which pool of hosts (linux, mac, amd, any), and for a
    crate with very many tests (iyakki-agent) the module prefixes of each shard. dist/release/gate-hosts.txt names the hosts and the command that runs
    cargo on each. dist/release/linux-only-tests.txt names what cannot pass on macOS (whole crates, or tests by name filter).
  * every host runs one shard at a time; a free host takes the heaviest waiting shard its pool allows (a Mac prefers Mac-only shards).
  * each shard streams through gate-progress.py (one line per shard in OUT/PROGRESS.txt, one STALL line when a program shows nothing for 20 minutes).
  * test-with-rerun semantics: a test that failed in the parallel run is run again alone, on the same host: still failing = a REAL failure; passing = a
    load flake (listed; a flake that is not in known-flaky.txt is a note that the gate is not green). RESULT.txt has the format release-green.sh writes.
  * it never kills a process by itself; a stall only reports. A shard that did not run at all (no test result, host or ssh problem) is tried once on
    another host of its pool, and a second miss is a FAIL: nothing is lost silently.
A test that is added later lands in a shard by itself: a crate is in "the rest" unless the plan names it, and a test of a sharded crate that no module
prefix names lands in the shard that has `rest=1` (it skips every prefix the others run).
"""
import argparse, importlib.util, os, re, subprocess, sys, threading, time, zlib

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(os.path.dirname(HERE))
LAYERS = ("core", "apps")


def _load_progress():
    spec = importlib.util.spec_from_file_location("gate_progress", os.path.join(HERE, "gate-progress.py"))
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


# ---------------------------------------------------------------- files

def clean_lines(path):
    with open(path) as f:
        for raw in f:
            line = raw.split("#", 1)[0].strip()
            if line:
                yield line


def parse_kv(words):
    d = {}
    for w in words:
        k, _, v = w.partition("=")
        d[k] = v
    return d


class Inv(tuple):
    """One cargo invocation (layer, packages, arguments after `--`); `.features` are the `--features` the plan asks for."""
    features = ()


class Shard:
    def __init__(self, name, pool, pkgs, filters, rest, weight, layer, total, features=(), skips=()):
        self.features = list(features)
        self.skips = list(skips)
        self.name, self.pool, self.pkgs, self.filters, self.rest = name, pool, pkgs, filters, rest
        self.weight, self.layer, self.total = weight, layer, total
        self.invocations = []   # [(layer, [pkg...], [cargo args after --])]


def parse_plan(path):
    shards = []
    for line in clean_lines(path):
        w = line.split()
        if w[0] != "shard" or len(w) < 3:
            raise SystemExit(f"gate-shards: {path}: not a shard line: {line}")
        kv = parse_kv(w[2:])
        pool = kv.get("pool", "any")
        if pool not in ("linux", "mac", "amd", "any"):
            raise SystemExit(f"gate-shards: shard {w[1]}: pool must be linux, mac, amd or any, not {pool}")
        shards.append(Shard(w[1], pool, [p for p in kv.get("pkgs", "").split(",") if p],
                            [f for f in kv.get("filter", "").split(",") if f], kv.get("rest") == "1",
                            float(kv.get("weight", "10")), kv.get("layer", ""), int(kv.get("total", "0")), [f for f in kv.get("features", "").split(",") if f], [f for f in kv.get("skip", "").split(",") if f]))
    names = [s.name for s in shards]
    if len(set(names)) != len(names):
        raise SystemExit("gate-shards: a shard name is used twice")
    return shards


def parse_linux_only(path):
    """crate NAME  (a whole crate)   |   test NAME FILTER  (the tests of a crate whose name contains FILTER). Returns (crates, {crate: [filters]})."""
    crates, tests = set(), {}
    if not path or not os.path.exists(path):
        return crates, tests
    for line in clean_lines(path):
        w = line.split()
        if w[0] == "crate" and len(w) >= 2:
            crates.add(w[1])
        elif w[0] == "test" and len(w) >= 3:
            for c in w[1].split(","):   # `test a,b FILTER`: the same filter for several crates
                tests.setdefault(c, []).append(w[2])
        else:
            raise SystemExit(f"gate-shards: {path}: not a crate/test line: {line}")
    return crates, tests


def layer_crates(layers_file=None):
    """{layer: sorted crates}: from dist/scripts/testlayers.py, or from a file `layer crate` (the tests use that)."""
    out = {l: [] for l in LAYERS}
    if layers_file:
        for line in clean_lines(layers_file):
            l, c = line.split()[:2]
            out[l].append(c)
    else:
        for l in LAYERS:
            r = subprocess.run([sys.executable, os.path.join(REPO, "dist/scripts/testlayers.py"), "crates", l], capture_output=True, text=True, cwd=REPO)
            if r.returncode != 0:
                raise SystemExit(f"gate-shards: testlayers.py crates {l} failed: {r.stderr.strip()[-300:]}")
            out[l] = r.stdout.split()
    return {l: sorted(set(v)) for l, v in out.items()}


def share(items, spec):
    """`1of3` -> the items whose index mod 3 is 0 (the list is sorted, so the share is stable)."""
    if not spec:
        return list(items)
    m = re.fullmatch(r"(\d+)of(\d+)", spec)
    if not m or not (1 <= int(m.group(1)) <= int(m.group(2))):
        raise SystemExit(f"gate-shards: bad share {spec}")
    k, n = int(m.group(1)) - 1, int(m.group(2))
    return [c for i, c in enumerate(items) if i % n == k]


def expand(shards, layers, lo_crates, lo_tests):
    """Fills shard.invocations; returns a list of problems (empty when the plan covers every crate of both layers exactly once)."""
    problems = []
    layer_of = {c: l for l, cs in layers.items() for c in cs}
    named = {c for s in shards for c in s.pkgs if not c.startswith("@")}
    for c in sorted(named):
        if c not in layer_of:
            problems.append(f"the plan names {c}, which is in no test layer")
    # portable rest: not named, not linux-only; linux-only: whole crates (and the crates with test entries get a Linux-only invocation)
    rest = {l: [c for c in layers[l] if c not in named and c not in lo_crates] for l in LAYERS}
    lonly = {l: [c for c in layers[l] if c not in named and c in lo_crates] for l in LAYERS}
    lonly_tests = {l: [c for c in layers[l] if c not in named and c in lo_tests] for l in LAYERS}
    for c in lo_crates & set(lo_tests):
        problems.append(f"{c} is listed as a whole Linux-only crate and with test entries")
    for c in sorted(set(lo_tests) | lo_crates):
        if c not in layer_of:
            problems.append(f"linux-only list names {c}, which is in no test layer")
    covered = {}
    for s in shards:
        layer = s.layer
        batch = []   # crates run together without filters
        for tok in s.pkgs:
            if tok.startswith("@"):
                m = re.fullmatch(r"@(rest|linux-only|linux-only-tests):(core|apps)(?:/(\d+of\d+))?", tok)
                if not m:
                    problems.append(f"shard {s.name}: bad token {tok}")
                    continue
                kind, l, sh = m.groups()
                layer = layer or l
                if layer != l:
                    problems.append(f"shard {s.name}: mixes layers {layer} and {l}")
                src = {"rest": rest, "linux-only": lonly, "linux-only-tests": lonly_tests}[kind][l]
                for c in share(src, sh):
                    if kind == "linux-only-tests":
                        s.invocations.append((l, [c], ["--"] + lo_tests[c]))
                    elif kind == "rest" and c in lo_tests:
                        s.invocations.append((l, [c], ["--"] + [x for f in lo_tests[c] for x in ("--skip", f)]))
                    else:
                        batch.append(c)
                    covered.setdefault((c, kind == "linux-only-tests"), []).append(s.name)
            else:
                layer = layer or layer_of.get(tok, "")
                if layer_of.get(tok, layer) != layer:
                    problems.append(f"shard {s.name}: {tok} is in layer {layer_of.get(tok)}, the shard is {layer}")
                if tok in lo_crates and s.pool in ("mac", "any"):
                    problems.append(f"shard {s.name}: {tok} is Linux-only but the shard may run on a Mac")
                if tok in lo_tests and (s.filters or s.rest):
                    problems.append(f"shard {s.name}: {tok} has Linux-only test entries and module filters: use one or the other")
                if tok in lo_tests and s.pool == "linux":
                    pass   # a Linux pool runs every test of the crate
                elif tok in lo_tests:
                    problems.append(f"shard {s.name}: {tok} has Linux-only test entries and is named here: put it in the rest, or in a linux pool")
                batch.append(tok)
                covered.setdefault((tok, False), []).append(s.name)
        if not layer:
            problems.append(f"shard {s.name}: no layer")
        s.layer = layer
        if batch:
            tail = []
            if s.filters:
                tail = ["--"] + s.filters + [x for k in s.skips for x in ("--skip", k)]
            elif s.rest:
                sibs = [x for o in shards if o is not s and set(o.pkgs) & set(batch) for x in o.filters]
                if not sibs:
                    problems.append(f"shard {s.name}: rest=1 but no other shard has filters for {batch}")
                tail = ["--"] + [x for f in sibs for x in ("--skip", f)]
            if tail and len(batch) != 1:
                problems.append(f"shard {s.name}: filters or rest=1 need exactly one crate")
            s.invocations.insert(0, (layer, batch, tail))
    # every crate exactly once; a crate with test entries once portable and once Linux-only
    for l in LAYERS:
        for c in layers[l]:
            if (c, False) not in covered and c not in set(lo_tests) | lo_crates | named:
                problems.append(f"{c} ({l}) is in no shard")
    for (c, lt), names in sorted(covered.items()):
        sharded = c in named and all(sh.filters or sh.rest for sh in shards if c in sh.pkgs)   # a crate split by module prefix is in several shards on purpose
        if len(names) > 1 and not sharded:
            problems.append(f"{c} is in more than one shard: {', '.join(names)}")
    for c in sorted(set(lo_tests)):
        if c in layer_of and c not in named and (c, True) not in covered:
            problems.append(f"{c} has Linux-only test entries but no shard runs them (add a shard with @linux-only-tests:{layer_of[c]})")
    for c in sorted(lo_crates):
        if c in layer_of and (c, False) not in covered:
            problems.append(f"{c} is Linux-only but no shard runs it (add a shard with @linux-only:{layer_of[c]})")
    for s in shards:
        if s.features:
            s.invocations = [_with(inv, s.features) for inv in s.invocations]
        if not s.invocations and not (s.pkgs and all(t.startswith("@") for t in s.pkgs)):
            problems.append(f"shard {s.name} runs nothing")
    return problems


def _with(inv, features):
    i = Inv(inv)
    i.features = tuple(features)
    return i


def _feat(inv):
    f = getattr(inv, "features", ())
    return ["--features", ",".join(f)] if f else []


def cargo_args(inv, extra_head=()):
    layer, pkgs, tail = inv
    a = ["test"]
    for p in pkgs:
        a += ["-p", p]
    return a + ["--locked", "--no-fail-fast"] + _feat(inv) + list(extra_head) + list(tail)


# ---------------------------------------------------------------- the split proof

def parse_list(text):
    """`cargo test -- --list` output -> {(program, test name)}. A program starts at a `Running` line (or a `Doc-tests` line)."""
    prog, out = "?", []
    for line in text.splitlines():
        m = re.match(r"^\s*(?:Running|Doc-tests)\s+(.*)$", line)
        if m:
            prog = m.group(1).split(" (")[0]   # `unittests src/lib.rs` or `tests/x.rs`: the path inside the crate names the program
            continue
        m = re.match(r"^(.*): (?:test|benchmark)$", line)
        if m:
            out.append((prog, m.group(1)))
    return out


def selects(name, filters, skips):
    """libtest without --exact: a name is chosen when it contains a filter (or there is none) and contains no --skip."""
    if filters and not any(f in name for f in filters):
        return False
    return not any(s in name for s in skips)


def shard_filters(tail):
    """The filters and skips of a cargo argument tail `-- a b --skip c`."""
    f, s, it = [], [], iter(tail[1:] if tail and tail[0] == "--" else tail)
    for x in it:
        if x == "--skip":
            s.append(next(it, ""))
        elif not x.startswith("--"):
            f.append(x)
    return f, s


def verify_split(full_text, shards, pkg, shard_texts=None):
    """Returns (report lines, ok). Each test of the crate must be chosen by exactly one shard of the crate."""
    full = parse_list(full_text)
    mine = [s for s in shards if any(pkg in inv[1] and len(inv[1]) == 1 for inv in s.invocations)]
    rep, ok = [], True
    counts = {s.name: 0 for s in mine}
    if shard_texts is not None:   # the real lists of every shard: compare with the full list
        seen = {}
        for s in mine:
            lst = parse_list(shard_texts.get(s.name, ""))
            counts[s.name] = len(lst)
            for t in lst:
                seen.setdefault(t, []).append(s.name)
        miss = [t for t in full if t not in seen]
        dup = [(t, n) for t, n in seen.items() if len(n) > 1]
        extra = [t for t in seen if t not in set(full)]
    else:   # simulate libtest's filter on the full list
        seen = {}
        for t in full:
            for s in mine:
                for inv in s.invocations:
                    if pkg in inv[1] and len(inv[1]) == 1:
                        f, sk = shard_filters(inv[2])
                        if selects(t[1], f, sk):
                            seen.setdefault(t, []).append(s.name)
                            counts[s.name] += 1
        miss = [t for t in full if t not in seen]
        dup = [(t, n) for t, n in seen.items() if len(n) > 1]
        extra = []
    rep.append(f"{pkg}: {len(full)} tests in the full list, {len(mine)} shards: " + ", ".join(f"{n} {c}" for n, c in counts.items()))
    for t in miss[:20]:
        rep.append(f"  NOT RUN by any shard: {t[1]}")
    for t, n in dup[:20]:
        rep.append(f"  RUN TWICE ({', '.join(n)}): {t[1]}")
    for t in extra[:20]:
        rep.append(f"  in a shard list but not in the full list: {t[1]}")
    ok = not (miss or dup or extra) and bool(full)
    rep.append(f"{pkg}: " + ("every test is in exactly one shard" if ok else "THE SPLIT IS WRONG"))
    return rep, ok


def proof_script(shards, pkg):
    """A bash script for the real proof: cargo's own `--list` of the whole crate against the union of the `--list` of every shard (nothing missing, nothing twice)."""
    mine = [s for s in shards if any(pkg in inv[1] and len(inv[1]) == 1 for inv in s.invocations)]
    out = ["set -u", "d=$(mktemp -d)",
           f"cargo test -p {pkg} --locked -- --list 2>/dev/null | grep ': test$' | sort > $d/full"]
    for s in mine:
        for inv in s.invocations:
            if pkg in inv[1] and len(inv[1]) == 1:
                out.append(f"cargo test -p {pkg} --locked -- --list {' '.join(inv[2][1:] if inv[2] and inv[2][0] == '--' else inv[2])} 2>/dev/null | grep ': test$' | sort > $d/{s.name}")
    names = " ".join(f"$d/{s.name}" for s in mine)
    out += [f"cat {names} | sort > $d/union",
            'echo "PROOF full=$(wc -l < $d/full) union=$(wc -l < $d/union) missing_or_extra=$(diff $d/full $d/union | grep -c "^[<>]") "' + " ".join(f"{s.name}=$(wc -l < $d/{s.name})" for s in mine),
            'diff $d/full $d/union | head -20', 'rm -rf $d']
    return "\n".join(out)


def suggest(full_text, pkg, parts, layer="core", pool="linux", min_tests=10):
    """Plan lines for `parts` shards of one crate: the biggest top-level modules are spread over parts-1 shards (modules whose prefix matches inside
    each other's tests, such as `flows::` inside `webservice::flows::`, stay in one shard), everything else is the `rest=1` shard."""
    names = [n for _, n in parse_list(full_text)]
    count = {}
    for n in names:
        if "::" in n:
            count[n.split("::")[0]] = count.get(n.split("::")[0], 0) + 1
    cand = sorted((m for m, c in count.items() if c >= min_tests), key=lambda m: -count[m])
    parent = {m: m for m in cand}
    def find(x):
        while parent[x] != x:
            parent[x] = parent[parent[x]]
            x = parent[x]
        return x
    for m in cand:
        for n in names:
            if m + "::" in n and not n.startswith(m + "::") and "::" in n and n.split("::")[0] in parent:
                parent[find(n.split("::")[0])] = find(m)
    groups = {}
    for m in cand:
        groups.setdefault(find(m), []).append(m)
    items = sorted(groups.values(), key=lambda g: -sum(count[m] for m in g))
    k = parts - 1
    load = [0] * parts                  # the last bin is the `rest=1` shard: it starts with every module too small to be named
    load[k] = len(names) - sum(count[m] for m in cand)
    bins = [[] for _ in range(parts)]
    for g in items:                     # longest first onto the lightest shard
        i = min(range(parts), key=lambda j: load[j])
        bins[i] += g
        load[i] += sum(count[m] for m in g)
    out = []
    for i in range(k):
        out.append(f"shard agent-{i + 1} pool={pool} layer={layer} pkgs={pkg} filter={','.join(m + '::' for m in sorted(bins[i]))} weight={load[i] // 40}   # {load[i]} tests")
    out.append(f"shard agent-{parts} pool={pool} layer={layer} pkgs={pkg} rest=1 weight={load[k] // 40}   # {load[k]} tests, every module not named above")
    return out


# ---------------------------------------------------------------- hosts

class Host:
    def __init__(self, name, cls, cmd):
        self.name, self.cls, self.cmd = name, cls, cmd


def parse_hosts(path, env):
    """`name class command...`; a name ending in `*` with `@HOST@` in the command makes one host per word of $MAC_BUILD_HOSTS (mac1, mac2...)."""
    hosts = []
    for line in clean_lines(path):
        w = line.split(None, 2)
        if len(w) < 3:
            raise SystemExit(f"gate-shards: {path}: not a host line: {line}")
        name, cls, cmd = w
        if name.endswith("*"):
            for i, h in enumerate(env.get("MAC_BUILD_HOSTS", "").split(), 1):
                hosts.append(Host(f"{name[:-1]}{i}", cls, cmd.replace("@HOST@", h)))
        else:
            hosts.append(Host(name, cls, cmd))
    if os.environ.get("GATE_HOSTS_ONLY"):
        keep = set(os.environ["GATE_HOSTS_ONLY"].split(","))
        hosts = [h for h in hosts if h.name in keep]
    return hosts


def eligible(shard, host):
    return shard.pool == "any" or shard.pool == host.cls or (shard.pool == "amd" and host.name == "amd")


# ---------------------------------------------------------------- running

FAILED_LINE = re.compile(r"^test (.*) \.\.\. FAILED$")
STDOUT_HEAD = re.compile(r"^---- (.*) stdout ----$")


def failed_names(text):
    """The three sources of test-with-rerun.sh: the FAILED line, the `---- X stdout ----` headings and the `failures:` name lists."""
    names, inlist = set(), False
    for line in text.splitlines():
        m = FAILED_LINE.match(line) or STDOUT_HEAD.match(line)
        if m:
            names.add(m.group(1))
        if line == "failures:":
            inlist = True
            continue
        if inlist:
            if line.startswith("    ") and line[4:5] not in (" ", ""):
                names.add(line[4:])
            elif not line.startswith("    "):
                inlist = False
    return sorted(names)


def failed_count(text):
    return sum(int(m.group(1)) for m in re.finditer(r"^test result: FAILED\. \d+ passed; (\d+) failed", text, re.M))


def ran_ok_count(text):
    return sum(int(m.group(1)) for m in re.finditer(r"^test result: ok\. (\d+) passed", text, re.M))


class Runner:
    def __init__(self, a, shards, hosts, known_flaky):
        self.a, self.shards, self.hosts, self.known = a, shards, hosts, known_flaky
        self.gp = _load_progress()
        self.lock = threading.Lock()
        self.status_lock = threading.Lock()
        self.seen = {}   # (crate, test name) -> shards that ran it, for the shards of a split crate
        self.queue = sorted(shards, key=lambda s: -s.weight)
        self.tried = {s.name: set() for s in shards}
        self.fails, self.flakes, self.notes, self.times = [], [], [], []
        os.makedirs(os.path.join(a.out, "shards"), exist_ok=True)
        self.start = time.time()

    def take(self, host):
        with self.lock:
            cand = [s for s in self.queue if eligible(s, host) and host.name not in self.tried[s.name]]
            if not cand:
                return None
            # a host prefers the shards only its own class can run; a shard that only a busier host could take stays in the queue
            own = [s for s in cand if s.pool in (host.cls, "amd")] or cand
            pick = own[0]
            self.queue.remove(pick)
            self.tried[pick.name].add(host.name)
            return pick

    def run_cmd(self, host, args, logs, progress):
        """Runs the host command with cargo's arguments; every line goes to the logs and the progress bar. Returns (rc, text)."""
        env = dict(os.environ, GATE_WT=self.a.wt)
        p = subprocess.Popen(["bash", "-c", host.cmd, "gate-cargo"] + args, cwd=self.a.wt, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace")
        text = []
        for line in p.stdout:
            text.append(line)
            for lg in logs:
                lg.write(line if line.endswith("\n") else line + "\n")
            with progress[1]:
                progress[0].feed(line, time.time())
        return p.wait(), "".join(text)

    def run_shard(self, shard, host):
        gp, t0 = self.gp, time.time()
        base = os.path.join(self.a.out, "shards", shard.name)
        total = shard.total or sum(len(i[1]) for i in shard.invocations)
        prog = gp.Progress(f"{shard.name}@{host.name}", total, self.a.stall_minutes * 60)
        plock, stop = threading.Lock(), threading.Event()
        def emit(final=False):
            with plock, self.status_lock:   # every shard rewrites the one PROGRESS.txt: one writer at a time
                gp.write_status(self.a.out, prog, time.time(), final)
        def ticker():
            while not stop.wait(self.a.every):
                emit()
        emit()
        threading.Thread(target=ticker, daemon=True).start()
        verdict, ran_any = "ok", False
        with open(base + ".log", "a", buffering=1, errors="replace") as lg, open(base + ".rerun.log", "a", buffering=1, errors="replace") as rl:
            lg.write(f"== shard {shard.name} on {host.name}\n")
            for inv in shard.invocations:
                args = cargo_args(inv)
                lg.write(f"== cargo {' '.join(args)}\n")
                rc, text = self.run_cmd(host, args, [lg], (prog, plock))
                if rc == 0:
                    ran_any = True
                    continue
                if re.search(r"^error(\[E\d+\])?: could not compile|^error: failed to", text, re.M):
                    self.add_fail(f"{shard.layer}: shard {shard.name} on {host.name}: the build failed (see {base}.log)")
                    verdict = "failed"
                    continue
                names = failed_names(text)
                if not names:
                    if "test result:" not in text and not ran_any:
                        verdict = "no-run"   # nothing ran: a host or ssh problem, tried again elsewhere
                        break
                    self.add_fail(f"{shard.layer}: shard {shard.name} on {host.name}: the run did not end (exit {rc}, see {base}.log)")
                    verdict = "failed"
                    continue
                ran_any = True
                # a failure in parallel: again alone, on the same host (the rest rule of test-with-rerun.sh)
                rtext = ""
                for part in chunks(names):   # a long list of names does not fit one command line (ssh: "Argument list too long")
                    rrc, t = self.run_cmd(host, rerun_args(inv, part), [rl], (prog, plock))
                    rtext += t
                still = failed_names(rtext)
                counted = failed_count(text)
                if counted > len(names):   # libtest counted more failures than the output names (a cut or filtered output): never lose one silently
                    self.add_fail(f"{shard.layer}: shard {shard.name} on {host.name}: {counted} tests failed but only {len(names)} are named in the output (see {base}.log)")
                    verdict = "failed"
                if still:
                    for n in still:
                        self.add_fail(f"{shard.layer}: {n}")
                    with self.lock:   # the others passed alone: they are load flakes even when another test failed for real
                        for n in names:
                            if n not in still:
                                self.flakes.append(f"{shard.layer}: {n}")
                    verdict = "failed"
                elif ran_ok_count(rtext) < len(names):
                    self.add_fail(f"{shard.layer}: shard {shard.name}: only {ran_ok_count(rtext)} of {len(names)} failed tests ran again (see {base}.rerun.log)")
                    verdict = "failed"
                else:
                    with self.lock:
                        for n in names:
                            self.flakes.append(f"{shard.layer}: {n}")
                            if n not in self.known:
                                self.unknown_flake(shard, n)
                        with open(os.path.join(self.a.out, f"{shard.layer}-flaky-first-run.txt"), "a") as fr:
                            for n in names:
                                fr.write(f"=== {n} ===\n" + first_run_output(text, n) + "\n")
        stop.set()
        emit(final=True)
        dt = time.time() - t0
        with open(os.path.join(self.a.out, "shards", shard.name + ".log"), errors="replace") as f:
            sk = sum(1 for l in f if "IYAKKI-SKIP" in l and not l.startswith("+ "))   # a `+ ` line is the shell trace of the builder's filter command
            f.seek(0)
            if shard.filters or shard.rest:
                for line in f:
                    m = re.match(r"^test (.+?) \.\.\. (?:ok|FAILED|ignored)", line)
                    if m:
                        with self.lock:
                            self.seen.setdefault((shard.pkgs[0], m.group(1)), set()).add(shard.name)
        if sk:
            self.notes.append(f"{shard.layer}: {sk} test(s) SKIPPED on purpose (IYAKKI-SKIP lines in {base}.log): the gate is not a full pass")
        with self.lock:
            self.times.append((shard.name, host.name, dt, verdict))
        return verdict

    def unknown_flake(self, shard, n):
        note = f"{shard.layer}: flaky and NOT in dist/release/known-flaky.txt: {n} (the gate is not green)"
        if note not in self.notes:
            self.notes.append(note)

    def add_fail(self, s):
        with self.lock:
            if s not in self.fails:
                self.fails.append(s)

    def host_loop(self, host):
        while True:
            shard = self.take(host)
            if shard is None:
                return
            try:
                v = self.run_shard(shard, host)
            except Exception as e:   # a bug in the runner must be a FAIL in the result, not a silent thread
                self.add_fail(f"{shard.layer}: shard {shard.name} on {host.name}: the gate runner itself failed: {type(e).__name__}: {e}")
                continue
            if v == "no-run":
                with self.lock:
                    others = [h for h in self.hosts if h.name not in self.tried[shard.name] and eligible(shard, h)]
                    if others:
                        self.notes.append(f"{shard.layer}: shard {shard.name} did not run on {host.name} (no test result): tried on another host")
                        self.queue.insert(0, shard)
                    else:
                        self.fails.append(f"{shard.layer}: shard {shard.name} did not run on any host of its pool (last {host.name}, see {self.a.out}/shards/{shard.name}.log)")

    def run(self):
        ths = [threading.Thread(target=self.host_loop, args=(h,)) for h in self.hosts]
        for t in ths:
            t.start()
        for t in ths:
            t.join()
        with self.lock:
            twice = sorted((k, v) for k, v in self.seen.items() if len(v) > 1)
            for (crate, name), v in twice[:20]:
                self.notes.append(f"{crate}: the test {name} ran in more than one shard ({', '.join(sorted(v))}): its name contains the module prefixes of both: move one prefix (gate-shards.py verify-split)")
            for s in self.queue:
                self.fails.append(f"{s.layer}: shard {s.name} never ran: no host of its pool ({s.pool}) is in the hosts file")
        return time.time() - self.start


def rerun_args(inv, names):
    layer, pkgs, tail = inv
    a = ["test"]
    for p in pkgs:
        a += ["-p", p]
    return a + ["--locked", "--no-fail-fast"] + _feat(inv) + ["--", "--exact", "--test-threads=1"] + list(names)


def chunks(names, max_chars=40000, max_n=300):
    """The failed names in pieces that fit a command line (the shell, ssh and devbuild all have a limit)."""
    out, cur, size = [], [], 0
    for n in names:
        if cur and (size + len(n) + 1 > max_chars or len(cur) >= max_n):
            out.append(cur)
            cur, size = [], 0
        cur.append(n)
        size += len(n) + 1
    return out + ([cur] if cur else [])


def first_run_output(text, n):
    out, f, found = [], False, False
    for line in text.splitlines():
        if line == f"---- {n} stdout ----":
            f = found = True
            continue
        if f and (STDOUT_HEAD.match(line) or line == "failures:"):
            f = False
        if f:
            out.append(line)
    return "\n".join(out) if found else "(no output section for this test in the first run: libtest prints one only for a test that panicked)"


def write_summary(path, fails, flakes, notes, times, total):
    with open(path, "w") as f:
        for x in fails:
            f.write(f"FAIL {x}\n")
        for x in flakes:
            f.write(f"FLAKE {x}\n")
        for x in notes:
            f.write(f"NOTE {x}\n")
        for n, h, dt, v in sorted(times):
            f.write(f"DUR shard {n} on {h} {int(dt)}s ({v})\n")
        f.write(f"TOTAL {int(total)}\n")


def write_result(a, fails, flakes, notes, times, total):
    commit = subprocess.run(["git", "rev-parse", "HEAD"], cwd=a.wt, capture_output=True, text=True).stdout.strip()
    verdict = "FAIL" if fails else "PASS"
    if flakes and verdict == "PASS":
        verdict = "PASS-WITH-FLAKES (not green: flakes must be fixed)"
    lines = [f"RESULT: {verdict}", "mode: distributed (dist/release/gate-shards.py)", f"commit: {commit}",
             "durations: " + "; ".join(f"{n} {int(dt)}s" for n, h, dt, v in sorted(times)) + f"; total {int(total)}s",
             "failing tests (also failed alone):"]
    lines += [f"  {x}" for x in fails] or ["  none"]
    lines.append("load flakes (failed in parallel, passed alone):")
    lines += [f"  {x}" for x in flakes] or ["  none"]
    if notes:
        lines += ["notes:"] + [f"  {x}" for x in notes]
    lines.append("shards (host, seconds):")
    lines += [f"  {n} on {h}: {int(dt)}s {v}" for n, h, dt, v in sorted(times)]
    lines.append("stamps (./run.sh release-check --status):")
    r = subprocess.run(a.status_cmd, shell=True, cwd=a.wt, capture_output=True, text=True)
    lines += ["  " + l for l in (r.stdout + r.stderr).splitlines()]
    with open(os.path.join(a.out, "RESULT.txt"), "w") as f:
        f.write("\n".join(lines) + "\n")


def load_all(a):
    shards = parse_plan(a.plan)
    crates, tests = parse_linux_only(a.linux_only)
    layers = layer_crates(a.layers_file)
    return shards, layers, crates, tests


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("cmd", choices=("run", "plan", "verify-split", "suggest", "proof-script"))
    ap.add_argument("--wt", default=os.getcwd())
    ap.add_argument("--out", default=None)
    ap.add_argument("--plan", default=os.path.join(HERE, "gate-shards.plan"))
    ap.add_argument("--hosts", default=os.path.join(HERE, "gate-hosts.txt"))
    ap.add_argument("--linux-only", default=os.path.join(HERE, "linux-only-tests.txt"))
    ap.add_argument("--known-flaky", default=os.path.join(HERE, "known-flaky.txt"))
    ap.add_argument("--layers-file", default=None, help="a file of `layer crate` lines instead of dist/scripts/testlayers.py (tests)")
    ap.add_argument("--summary", default=None)
    ap.add_argument("--no-result", action="store_true", help="write only the summary (release-green.sh writes RESULT.txt itself)")
    ap.add_argument("--status-cmd", default="./run.sh release-check --status 2>&1")
    ap.add_argument("--every", type=float, default=30)
    ap.add_argument("--stall-minutes", type=float, default=20)
    ap.add_argument("--list", default=None)
    ap.add_argument("--pkg", default="iyakki-agent")
    ap.add_argument("--shard-dir", default=None)
    ap.add_argument("--parts", type=int, default=4)
    ap.add_argument("--only", default=None, help="run only these shards (a dry run): the verdict then says it is not a gate result")
    a = ap.parse_args(argv)
    a.wt = os.path.abspath(a.wt)
    if a.cmd == "suggest":
        print("\n".join(suggest(open(a.list, errors="replace").read(), a.pkg, a.parts)))
        return 0
    shards, layers, lo_c, lo_t = load_all(a)
    problems = expand(shards, layers, lo_c, lo_t)
    if a.cmd == "plan":
        for s in shards:
            print(f"{s.name}  pool={s.pool} layer={s.layer} weight={s.weight:g}")
            for inv in s.invocations:
                print("    cargo " + " ".join(cargo_args(inv)))
        for p in problems:
            print("PROBLEM:", p)
        print(f"{len(shards)} shards, " + ("the plan covers every crate of both layers" if not problems else f"{len(problems)} problem(s)"))
        return 1 if problems else 0
    if problems:
        for p in problems:
            print("gate-shards: PLAN PROBLEM:", p, file=sys.stderr)
        return 2
    if a.cmd == "proof-script":
        print(proof_script(shards, a.pkg))
        return 0
    if a.cmd == "verify-split":
        full = open(a.list, errors="replace").read()
        texts = None
        if a.shard_dir:
            texts = {s.name: open(os.path.join(a.shard_dir, s.name + ".list"), errors="replace").read() for s in shards if os.path.exists(os.path.join(a.shard_dir, s.name + ".list"))}
        rep, ok = verify_split(full, shards, a.pkg, texts)
        print("\n".join(rep))
        return 0 if ok else 1
    a.out = os.path.abspath(a.out or os.path.join(a.wt, "target/gate-shards"))
    os.makedirs(a.out, exist_ok=True)
    env = dict(os.environ)
    bh = os.environ.get("IYAKKI_BUILDHOSTS_ENV", os.path.expanduser("~/.config/iyakki/buildhosts.env"))
    if "MAC_BUILD_HOSTS" not in env and os.path.exists(bh):
        m = re.search(r'^MAC_BUILD_HOSTS="?([^"\n]*)"?', open(bh).read(), re.M)
        if m:
            env["MAC_BUILD_HOSTS"] = m.group(1)
    hosts = parse_hosts(a.hosts, env)
    known = set(l for l in clean_lines(a.known_flaky)) if os.path.exists(a.known_flaky) else set()
    only = set(a.only.split(",")) if a.only else None
    skipped = [s.name for s in shards if only is not None and s.name not in only]
    shards = [s for s in shards if s.invocations and (only is None or s.name in only)]
    r = Runner(a, shards, hosts, known)
    if skipped:
        r.notes.append("only part of the plan ran (--only): not run: " + ", ".join(skipped) + ": this is not a gate result")
    total = r.run()
    summary = a.summary or os.path.join(a.out, "shards.summary")
    write_summary(summary, r.fails, r.flakes, r.notes, r.times, total)
    if not a.no_result:
        write_result(a, r.fails, r.flakes, r.notes, r.times, total)
    return 1 if r.fails else 0


if __name__ == "__main__":
    sys.exit(main())
