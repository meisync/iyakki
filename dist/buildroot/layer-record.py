#!/usr/bin/env python3
"""Write etc/iyakki/layers.json into a root tree: one record per layer (F-UPD-32, docs/development/LAYER-VERSIONS-PLAN.md).

    layer-record.py ROOT --profile P --target T --version V [--rules FILE] [--repo DIR]
                    [--built UNIX] [--host-class NAME] [--patch NAME]

The layers and their provides/requires come from layers.txt (the same rules layers.py uses; each file goes to the first
rule that matches it). The commit comes from `git rev-parse` in --repo (default: the folder of this script) and the tree
is clean when `git status --porcelain` prints nothing. Standard library only. The record is written by the Rust reader
and writer in crates/iyakki-shared/src/layerrecord.rs: same field order, sorted map keys, a trailing newline.

sha256 is the SHA-256 of the layer's files (path, then content or link target, in sorted order). The squashfs hash that
the layered image uses is filled in when lean-image.sh wires this script in (the next slice); this slice does not build images.
"""
import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import layers  # noqa: E402  (dist/buildroot/layers.py: parse_rules, assign)

SCHEMA = 1
RECORD_REL = "etc/iyakki/layers.json"
VER = re.compile(r"^[0-9]+(\.[0-9]+)*$")
RANGE = re.compile(r"^([0-9]+(\.[0-9]+)*)?\.\.([0-9]+(\.[0-9]+)*)?$")


def git(repo, *args):
    r = subprocess.run(["git", "-C", repo, *args], capture_output=True, text=True)
    if r.returncode != 0:
        sys.exit(f"layer-record: git {' '.join(args)} failed in {repo}: {r.stderr.strip() or 'no message'}")
    return r.stdout


def layer_sha256(root, rels):
    h = hashlib.sha256()
    for rel in sorted(rels):
        p = os.path.join(root, rel)
        h.update(rel.encode("utf-8", "surrogateescape") + b"\0")
        if os.path.islink(p):
            h.update(b"L" + os.readlink(p).encode("utf-8", "surrogateescape"))
        elif os.path.isfile(p):
            h.update(b"F")
            with open(p, "rb") as f:
                for blk in iter(lambda: f.read(1 << 20), b""):
                    h.update(blk)
        h.update(b"\0")
    return h.hexdigest()


def numbers(d, what):
    out = {}
    for k, v in sorted(d.items()):
        if not VER.match(v):
            sys.exit(f"layer-record: {what} {k}={v} is not an interface number (dotted numbers such as 1 or 0.2)")
        out[k] = v
    return out


def ranges(d):
    out = {}
    for k, v in sorted(d.items()):
        if not RANGE.match(v):
            sys.exit(f"layer-record: requires {k}={v} is not a range (lo..hi)")
        out[k] = v
    return out


def main(argv):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("root")
    ap.add_argument("--profile", required=True)
    ap.add_argument("--target", required=True)
    ap.add_argument("--version", required=True)
    ap.add_argument("--rules", default=os.path.join(HERE, "layers.txt"))
    ap.add_argument("--repo", default=HERE)
    ap.add_argument("--built", type=int, default=None, help="build time, unix seconds (default: now)")
    ap.add_argument("--host-class", default="build", help="a class of build host, never a machine or person name")
    ap.add_argument("--patch", default=None, help="the record came from this named patch, not the image")
    a = ap.parse_args(argv)

    if not os.path.isdir(a.root):
        sys.exit(f"layer-record: no root folder {a.root}")
    full = git(a.repo, "rev-parse", "HEAD").strip()
    short = git(a.repo, "rev-parse", "--short=7", "HEAD").strip()
    clean = git(a.repo, "status", "--porcelain").strip() == ""
    built = a.built if a.built is not None else int(time.time())

    spec, rules = layers.parse_rules(a.rules)
    owner = layers.assign(a.root, rules, spec)
    # the record describes the layers, so it is not part of any layer's hash (else a rebuild would hash its own previous output)
    owner.pop(RECORD_REL, None)
    records = []
    for l in spec:
        rels = [p for p, name in owner.items() if name == l["name"]]
        if not rels:
            if l["optional"]:
                continue
            sys.exit(f"layer-record: layer {l['name']} would be empty: no file matches its rules")
        via = {"kind": "patch", "name": a.patch} if a.patch else {"kind": "image"}
        records.append({
            "layer": l["name"],
            "version": a.version,
            "commit": short,
            "commit_full": full,
            "tree_clean": clean,
            "profile": a.profile,
            "target": a.target,
            "built": built,
            "host_class": a.host_class,
            "sha256": layer_sha256(a.root, rels),
            "provides": numbers(l["provides"], "provides"),
            "requires": ranges(l["requires"]),
            "via": via,
        })

    doc = {"schema": SCHEMA, "layers": records}
    etc = os.path.join(a.root, "etc", "iyakki")
    os.makedirs(etc, exist_ok=True)
    path = os.path.join(etc, "layers.json")
    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(doc, f, indent=2, ensure_ascii=False)
        f.write("\n")
    os.replace(tmp, path)
    print(path)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
