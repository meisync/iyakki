#!/usr/bin/env python3
"""Make the folder of $IYAKKI_LIVE_BUILDS for the hot-push checks (session_checks_live_defs.py) from an image, building nothing.

    python3 dist/qemu/make-live-builds.py IMAGE_DIR OUT_DIR

IMAGE_DIR holds images/rootfs.cpio.zst. OUT_DIR gets stock-core and stock-ui (the image's own usr/bin/iyakki and iyakki-ui), ui-built (= stock-ui), ui-new (stock-ui
with bytes appended), core-A (= stock-core: the program the device runs when the chain starts) and core-B, C, D (the same program with the build note text
`iyakki-build-note=default-0000000000` replaced by `iyakki-build-note=pushed-X-000000000`, same length). Needs zstd and cpio."""
import os, subprocess, sys

NOTE = b"iyakki-build-note=default-0000000000"


def main(image, out):
    os.makedirs(out, exist_ok=True)
    tmp = os.path.join(out, "x")
    os.makedirs(tmp, exist_ok=True)
    z = subprocess.Popen(["zstd", "-dc", os.path.join(image, "images", "rootfs.cpio.zst")], stdout=subprocess.PIPE)
    subprocess.run(["cpio", "-idm", "--quiet", "usr/bin/iyakki", "usr/bin/iyakki-ui"], stdin=z.stdout, cwd=tmp, check=True)
    core = open(os.path.join(tmp, "usr/bin/iyakki"), "rb").read()
    ui = open(os.path.join(tmp, "usr/bin/iyakki-ui"), "rb").read()
    if core.count(NOTE) != 1:
        sys.exit("the image's core carries the build note text %d times, not once" % core.count(NOTE))
    files = {"stock-core": core, "core-A": core, "stock-ui": ui, "ui-built": ui, "ui-new": ui + b"\0" * 4096 + b"q4"}
    for n in "BCD":
        files["core-" + n] = core.replace(NOTE, b"iyakki-build-note=pushed-%s-000000000" % n.encode())
    for name, data in files.items():
        p = os.path.join(out, name)
        open(p, "wb").write(data)
        os.chmod(p, 0o755)
    subprocess.run(["rm", "-rf", tmp], check=True)
    print("made %s in %s" % (", ".join(sorted(files)), out))


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    main(sys.argv[1], sys.argv[2])
