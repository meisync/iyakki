#!/usr/bin/env python3
"""Advisory gate and release-notes section (owner decision 2026-12-09: on every release, run the security check, say which crates were bumped).

  advisory-check.py gate  [--ignores FILE] [--today YYYY-MM-DD] [--max-age DAYS] [--json-file FILE ...] [ROOT]
  advisory-check.py notes [--ignores FILE] [--today YYYY-MM-DD] [--since-tag TAG] [--current-tag TAG] [--json-file FILE ...] [ROOT]

The data is `cargo deny --format json check advisories` of the two lock files (ROOT/Cargo.toml and ROOT/crates/iyakki-gui/Cargo.toml), or
saved output given with --json-file (tests). `gate` exits 1 when an advisory (or yanked crate) is not in the ignore list, when an ignore is
older than --max-age days (default 30), or when an ignore line is malformed. `notes` prints the "## Security check" section (always exit 0 unless
the check itself could not run: then it exits 2 and says so, it never prints a made-up result)."""
import argparse, datetime, json, os, re, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))


def parse_ignores(path, today, max_age):
    """-> (dict id -> (date, reason, owner), problems)"""
    ign, bad = {}, []
    if not os.path.isfile(path):
        return ign, ["ignore list missing: %s" % path]
    for n, line in enumerate(open(path, encoding="utf-8"), 1):
        s = line.strip()
        if not s or s.startswith("#"):
            continue
        f = [x.strip() for x in s.split(" | ")]
        if len(f) != 4 or not re.fullmatch(r"RUSTSEC-\d{4}-\d{4}|GHSA-[\w-]+|CVE-\d{4}-\d+", f[0]) or not f[2] or not f[3]:
            bad.append("%s:%d: malformed ignore (want: ID | DATE | REASON | OWNER DECISION NEEDED)" % (path, n))
            continue
        try:
            d = datetime.date.fromisoformat(f[1])
        except ValueError:
            bad.append("%s:%d: %s: bad date %r" % (path, n, f[0], f[1]))
            continue
        age = (today - d).days
        if age > max_age:
            bad.append("%s:%d: %s: ignore is %d days old (limit %d); re-read the reason and renew the date, or fix the crate" % (path, n, f[0], age, max_age))
        elif age < 0:
            bad.append("%s:%d: %s: date %s is in the future" % (path, n, f[0], f[1]))
        ign[f[0]] = (f[1], f[2], f[3])
    return ign, bad


def parse_deny(text):
    """-> (list of (id or None, crate, kind, severity), error text or None)"""
    out, saw = [], False
    for l in text.splitlines():
        l = l.strip()
        if not l.startswith("{"):
            continue
        try:
            d = json.loads(l)
        except ValueError:
            continue
        saw = True
        f = d.get("fields", {})
        if d.get("type") == "summary":
            continue
        a = f.get("advisory")
        code = f.get("code")
        if a:
            out.append((a["id"], a.get("package", "?"), code or "advisory", f.get("severity", "error")))
        elif code == "yanked":
            out.append((None, f.get("message", "yanked crate"), "yanked", f.get("severity", "warning")))
        elif f.get("severity") == "error" and code in ("advisory-not-detected", "parse-error", "index-failure", "advisory-db-error"):
            return out, "cargo deny error: %s" % f.get("message", code)
    if not saw:
        return out, "no cargo-deny output could be read"
    return out, None


def run_deny(manifest):
    p = subprocess.run(["cargo", "deny", "--manifest-path", manifest, "--format", "json", "check", "advisories"], capture_output=True, text=True)
    txt = p.stderr + "\n" + p.stdout
    items, err = parse_deny(txt)
    if err is None and not items and p.returncode not in (0,):
        err = "cargo deny failed (exit %d) with no advisory result: %s" % (p.returncode, txt.strip()[-300:])
    return items, err


def collect(root, files):
    """-> list of (label, items), error"""
    res = []
    if files:
        for f in files:
            items, err = parse_deny(open(f, encoding="utf-8").read())
            if err:
                return None, err
            res.append((os.path.basename(f), items))
        return res, None
    for label, m in (("workspace", "Cargo.toml"), ("crates/iyakki-gui", "crates/iyakki-gui/Cargo.toml")):
        items, err = run_deny(os.path.join(root, m))
        if err:
            return None, "%s: %s" % (label, err)
        res.append((label, items))
    return res, None


def advisory_db_commit():
    base = os.path.expanduser("~/.cargo/advisory-dbs")
    try:
        for d in sorted(os.listdir(base)):
            p = os.path.join(base, d)
            if os.path.isdir(os.path.join(p, ".git")):
                r = subprocess.run(["git", "-C", p, "log", "-1", "--format=%h %cs"], capture_output=True, text=True)
                if r.returncode == 0 and r.stdout.strip():
                    return r.stdout.strip()
    except OSError:
        pass
    return "unknown"


def lock_versions(text):
    out = {}
    for m in re.finditer(r'\[\[package\]\]\nname = "([^"]+)"\nversion = "([^"]+)"\n(source = "[^"]*"\n)?', text):
        if m.group(3):  # outside crates only
            out.setdefault(m.group(1), set()).add(m.group(2))
    return out


def previous_tag(root, current):
    r = subprocess.run(["git", "-C", root, "tag", "--list", "v*", "--sort=-v:refname"], capture_output=True, text=True)
    for t in r.stdout.split():
        if t != current:
            return t
    return None


def bumped(root, tag):
    """-> (lines, note)"""
    r = subprocess.run(["git", "-C", root, "show", "%s:Cargo.lock" % tag], capture_output=True, text=True)
    if r.returncode != 0:
        return [], "the lock file of %s could not be read" % tag
    old = lock_versions(r.stdout)
    new = lock_versions(open(os.path.join(root, "Cargo.lock"), encoding="utf-8").read())
    lines, added, removed = [], [], []
    for n in sorted(set(old) | set(new)):
        o, w = old.get(n, set()), new.get(n, set())
        if o == w:
            continue
        if not o:
            added.append("%s %s" % (n, ", ".join(sorted(w))))
        elif not w:
            removed.append("%s %s" % (n, ", ".join(sorted(o))))
        else:
            lines.append("%s %s -> %s" % (n, ", ".join(sorted(o)), ", ".join(sorted(w))))
    return lines, (added, removed)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("mode", choices=["gate", "notes"])
    ap.add_argument("root", nargs="?", default=os.path.abspath(os.path.join(HERE, "..", "..")))
    ap.add_argument("--ignores", default=os.path.join(HERE, "advisory-ignores.txt"))
    ap.add_argument("--today", default=None)
    ap.add_argument("--max-age", type=int, default=30)
    ap.add_argument("--json-file", action="append", default=[])
    ap.add_argument("--since-tag", default=None)
    ap.add_argument("--current-tag", default=None)
    a = ap.parse_args()
    today = datetime.date.fromisoformat(a.today) if a.today else datetime.date.today()
    ign, problems = parse_ignores(a.ignores, today, a.max_age)
    res, err = collect(a.root, a.json_file)
    if err:
        print("advisory-check: the check could not run: %s" % err, file=sys.stderr)
        return 2
    ids = {}
    n_yanked = 0
    for label, items in res:
        for i, crate, kind, sev in items:
            if i is None:
                n_yanked += 1
                problems.append("%s: yanked crate: %s" % (label, crate))
            else:
                ids.setdefault(i, set()).add(crate)
                if i not in ign:
                    problems.append("%s: %s (%s, %s) is not in the ignore list: fix it (cargo update) or add a dated, reasoned ignore" % (label, i, crate, kind))
    unused = sorted(set(ign) - set(ids))
    if a.mode == "gate":
        for p in problems:
            print("FAIL " + p)
        for u in unused:
            print("note: %s is in the ignore list but no longer reported: remove the line" % u)
        print("advisories: %d reported id(s), %d ignored, %d yanked, %d problem(s)" % (len(ids), len(set(ids) & set(ign)), n_yanked, len(problems)))
        return 1 if problems else 0
    # notes
    print("## Security check\n")
    print("* Date: %s. Tool: `cargo deny check advisories` on both lock files (`Cargo.lock`, `crates/iyakki-gui/Cargo.lock`); advisory database commit: %s." % (today.isoformat(), advisory_db_commit() if not a.json_file else "(saved run)"))
    for label, items in res:
        errs = len({i for i, _, _, s in items if i})
        print("* %s: %d advisory id(s) reported, %d yanked crate(s)." % (label, errs, sum(1 for i, *_ in items if i is None)))
    new_unlisted = [p for p in problems if "not in the ignore list" in p or "yanked" in p]
    print("* Not in the ignore list: %d. Every remaining advisory below is listed with its reason and the owner decision it waits for.%s" % (len(new_unlisted), "" if not [p for p in problems if p not in new_unlisted] else " Ignore-list problems: " + "; ".join(p for p in problems if p not in new_unlisted)))
    tag = a.since_tag or previous_tag(a.root, a.current_tag)
    print("\n### Crates updated since %s\n" % (tag or "the last release"))
    if not tag:
        print("No earlier release tag was found in this checkout, so no list of updated crates can be given.")
    else:
        lines, extra = bumped(a.root, tag)
        if isinstance(extra, str):
            print("Not available: %s." % extra)
        else:
            added, removed = extra
            if not lines and not added and not removed:
                print("No outside crate changed.")
            for l in lines:
                print("* %s" % l)
            if added:
                print("* added: %s" % "; ".join(added))
            if removed:
                print("* removed: %s" % "; ".join(removed))
    print("\n### Advisories that remain (ignored for now, dated)\n")
    left = sorted(set(ids) & set(ign))
    if not left:
        print("None.")
    for i in left:
        d, reason, owner = ign[i]
        print("* %s (%s), listed %s: %s. Owner decision needed: %s" % (i, ", ".join(sorted(ids[i])), d, reason, owner))
    return 0


if __name__ == "__main__":
    sys.exit(main())
