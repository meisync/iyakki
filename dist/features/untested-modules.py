#!/usr/bin/env python3
"""Coverage by module: how many source modules of 100 lines or more have no tests at all.

  python3 dist/features/untested-modules.py [COMMIT ...]       default: HEAD

A module is untested when its file has no `#[cfg(test)]` or `#[test]` and no `<module>_tests.rs` beside it. This is a different number from
the Test % of FEATURES.md (the proof level of each feature row, which unit tests cannot raise past 50): see docs/development/TEST-PENDING-MAP.md.
"""
import subprocess, sys, re, collections
def modules(commit):
    lines = {}
    for l in subprocess.run(["git","grep","-c","",commit,"--","crates/*/src/*.rs","crates/*/src/**/*.rs"],capture_output=True,text=True).stdout.splitlines():
        m = re.match(r"[^:]+:(.+):(\d+)$", l)
        if m: lines[m.group(1)] = int(m.group(2))
    has = set()
    for l in subprocess.run(["git","grep","-l","-e",r"#\[cfg(test)\]","-e",r"#\[test\]",commit,"--","crates/*/src/*.rs","crates/*/src/**/*.rs"],capture_output=True,text=True).stdout.splitlines():
        has.add(l.split(":",1)[1])
    files = set(lines)
    out = {"modules":0,"untested":0}
    per = collections.Counter()
    for f in files:
        if f.endswith("_tests.rs") or f.endswith("_test.rs") or "/tests/" in f or f.endswith("/tests.rs"): continue
        if lines[f] < 100: continue
        out["modules"] += 1
        base = f[:-3]
        sib = base + "_tests.rs"
        if f in has or sib in files: continue
        out["untested"] += 1; per[f.split("/")[1]] += 1
    return out, per
for c in (sys.argv[1:] or ["HEAD"]):
    o, p = modules(c)
    print(c[:9], o, "untested share %.1f%%" % (100*o["untested"]/o["modules"]), p.most_common(4))
