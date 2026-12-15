#!/usr/bin/env python3
"""The id of the first stage's source (KI-7652): stage1-source-id.py CRATE_DIR prints 16 hex digits.

A 64-bit FNV-1a hash of Cargo.toml and every src/*.rs of the crate, in name order, each as `name NUL bytes NUL`. The crate's build.rs
works out the same number and puts `iyakki-stage1-source-id=<id>` into the program, so stage1-fresh.sh can tell whether a program was
built from this source. Standard library only.
"""
import os
import sys


def source_id(crate):
    files = [("Cargo.toml", os.path.join(crate, "Cargo.toml"))]
    src = os.path.join(crate, "src")
    for name in os.listdir(src):
        if name.endswith(".rs"):
            files.append(("src/" + name, os.path.join(src, name)))
    files.sort()
    h = 0xCBF29CE484222325
    mask = 0xFFFFFFFFFFFFFFFF
    for name, path in files:
        with open(path, "rb") as f:
            data = name.encode() + b"\0" + f.read() + b"\0"
        for b in data:
            h = ((h ^ b) * 0x100000001B3) & mask
    return "%016x" % h


if __name__ == "__main__":
    if len(sys.argv) != 2 or not os.path.isdir(os.path.join(sys.argv[1], "src")):
        sys.stderr.write("usage: stage1-source-id.py CRATE_DIR (the folder that holds Cargo.toml and src/)\n")
        sys.exit(2)
    print(source_id(sys.argv[1]))
