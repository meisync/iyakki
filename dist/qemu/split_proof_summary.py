#!/usr/bin/env python3
"""Merge the per-group runs of dist/qemu/run-split-proof.sh into ONE results.json and a one-page summary.md (docs/development/QEMU-TESTS.md, "The split proof").

    python3 split_proof_summary.py OUT_DIR            # OUT_DIR holds groups.json (the runner's manifest) and one folder per group with the session runner's results.json

Never silent: a check the manifest expects but a group did not report is MISSING and counts as a failure; a group whose guest could not be booted (exit 2, recorded by the
runner in groups.json as `exit`) fails all its checks; a SKIP is listed with its reason and is not a failure. Exit 0 only when nothing failed, is missing or did not boot."""
import json, os, sys, time


def merge(out):
    man = json.load(open(os.path.join(out, "groups.json")))
    results, problems = [], []
    for g in man["groups"]:
        name, expect, code = g["name"], g["checks"], g.get("exit")
        got = {}
        rj = os.path.join(out, name, "results.json")
        if os.path.isfile(rj):
            for r in json.load(open(rj)).get("results", []):
                got[r["name"]] = r
        if g.get("skipped"):
            for c in expect:
                results.append({"group": name, "name": c, "status": "SKIP", "seconds": 0, "evidence": "skipped by the runner: %s" % g["skipped"], "rows": []})
            continue
        if code not in (0, 1) and not got:
            problems.append("group %s: the guest could not be booted or paired (exit %s)" % (name, code))
        for c in expect:
            r = got.get(c)
            if r is None:
                results.append({"group": name, "name": c, "status": "MISSING", "seconds": 0, "rows": [],
                                "evidence": "the group reported no result for this check (exit %s)" % code})
            else:
                results.append({"group": name, "name": c, "status": r["status"], "seconds": r.get("seconds", 0), "evidence": r.get("evidence", ""), "rows": r.get("rows", [])})
    counts = {k: sum(1 for r in results if r["status"] == k) for k in ("PASS", "FAIL", "SKIP", "MISSING")}
    failed = counts["FAIL"] + counts["MISSING"] + len(problems)
    return {"date": man.get("date", time.strftime("%Y-%m-%d %H:%M:%S")), "image": man.get("image", ""), "client": man.get("client", ""), "results": results,
            "counts": counts, "problems": problems, "ok": failed == 0}


def one_line(ev, n=110):
    first = (ev.strip().splitlines() or [""])[0]
    return (first[:n] + "...") if len(first) > n else first


def markdown(m):
    c = m["counts"]
    out = ["# Split proof, %s" % m["date"], "", "Image: `%s`. **%s**: %d pass, %d fail, %d missing, %d skip (of %d checks)." % (
        m["image"], "ALL GREEN" if m["ok"] and not c["SKIP"] else ("NO FAILURE" if m["ok"] else "FAILED"), c["PASS"], c["FAIL"], c["MISSING"], c["SKIP"], len(m["results"])), ""]
    for p in m["problems"]:
        out.append("* **%s**" % p)
    out += ["", "| Group | Check | Result | s | First line of the evidence |", "|---|---|---|---|---|"]
    for r in m["results"]:
        out.append("| %s | `%s` | %s | %s | %s |" % (r["group"], r["name"], r["status"], r["seconds"], one_line(r["evidence"]).replace("|", "/")))
    skips = [r for r in m["results"] if r["status"] == "SKIP"]
    if skips:
        out += ["", "Skipped (not a pass; each says why):"] + ["* `%s`: %s" % (r["name"], one_line(r["evidence"], 220)) for r in skips]
    out += ["", "Only a check that printed PASS here raises its row's Test column, and only for what the check says it looked at."]
    return "\n".join(out) + "\n"


def main(argv):
    if len(argv) != 2:
        print(__doc__)
        return 2
    out = argv[1]
    m = merge(out)
    json.dump(m, open(os.path.join(out, "results.json"), "w"), indent=1)
    open(os.path.join(out, "summary.md"), "w").write(markdown(m))
    c = m["counts"]
    print("split proof: %d pass, %d fail, %d missing, %d skip; %s" % (c["PASS"], c["FAIL"], c["MISSING"], c["SKIP"], os.path.join(out, "summary.md")))
    for p in m["problems"]:
        print("PROBLEM: " + p)
    for r in m["results"]:
        if r["status"] in ("FAIL", "MISSING"):
            print("%s %s: %s" % (r["status"], r["name"], one_line(r["evidence"], 200)))
    return 0 if m["ok"] else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
