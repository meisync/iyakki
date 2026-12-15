#!/usr/bin/env python3
"""Make the archive of the engine layer (F-BROW-106): the files a `web` image build adds to the base image, as one tar.

    python3 dist/webview/make-engine-layer.py --web-target DIR --base-target DIR --out engine.tar.zst
            [--arch aarch64|x86_64] [--report FILE] [--strict] [--no-compress]
            [--web-legal DIR --base-legal DIR] [--for-store]

DIR is a Buildroot `target/` folder: the web build's (rpi5web, web) and the base build's of the same release (rpi5, libre). The
archive holds only what the device accepts (crates/iyakki-agent/src/enginelayer.rs, `allowed_path` and `check_tree`):

  * files and relative links below usr/lib/, usr/libexec/, usr/share/ and etc/fonts/, never kernel modules, firmware or IYAKKI's
    own folders except the engine's helper, the screen portal, the web extension and the graphics marker;
  * a shared library the web build keeps in /lib (libudev) that a file of the layer asks for is carried in usr/lib/, where the
    loader finds it as well; a library that neither the layer nor the base has is a failure (the engine could not start);
  * only paths the base image does not have. A path the base has with the same content is the image's and is skipped. A path the
    base has with OTHER content stays the image's too and is listed in the report (the device never replaces a file of the image);
    with --strict that is a failure, so a publisher can demand a layer that matches its base exactly;
  * with --web-legal and --base-legal (the builds' `legal-info` folders): the licence texts of every package the web build has and
    the base has not, and the web build's package list, under usr/share/doc/iyakki-browser-engine/. --for-store demands them;
  * no owner, no time, modes 0644 or 0755, names in order: the same trees give the same bytes.

Nothing is signed or uploaded here. `iyakki engine-layer build` unpacks the archive, applies the device's checks again and signs the
description (dist/webview/make-engine-layer.sh runs both). Exit status: 0 written, 1 a problem (nothing is written), 2 usage.
"""
import argparse
import io
import os
import shutil
import stat
import subprocess
import sys
import tarfile

# The same words as enginelayer.rs (PLACES, NEVER, OWN_FILES, MUST_HAVE, the limits); tests on both sides keep them equal.
PLACES = ("usr/lib/", "usr/libexec/", "usr/share/", "etc/fonts/")
NEVER = ("usr/lib/modules/", "usr/lib/firmware/", "usr/share/doc/iyakki/")
HELPER = "usr/libexec/iyakki/webview-helper"
OWN_FILES = (HELPER, "usr/libexec/iyakki/iyakki-screenportal", "usr/share/iyakki/web-gl-drivers", "usr/lib/iyakki/webext/libiyakkiwebext.so")
OWN_DIRS = ("usr/libexec/iyakki/", "usr/share/iyakki/", "usr/lib/iyakki/")
MUST_HAVE = (HELPER, "usr/libexec/wpe-webkit-2.0/WPEWebProcess", "usr/libexec/wpe-webkit-2.0/WPENetworkProcess")
ENGINE_LIB = "usr/lib/libWPEWebKit-"
MAX_FILES = 1800
MAX_UNPACKED = 900 << 20
ELF_MACHINE = {"x86_64": 62, "aarch64": 183}
# the inactive audio and video bridge (WEB_AV_ADDON): its plug-in asks for libraries that only the add-on brings, by design
AV_BRIDGE = "usr/lib/iyakki-av/"
# where the licence texts of the engine's packages sit inside the layer (from the builds' legal-info folders)
DOC = "usr/share/doc/iyakki-browser-engine/"


def allowed_path(rel):
    """Whether the device takes a file at this path (no leading slash)."""
    parts = rel.split("/")
    clean = bool(rel) and len(rel) <= 400 and not rel.startswith("/") and "\n" not in rel and "\0" not in rel and all(p not in ("", ".", "..") for p in parts)
    if not clean or not rel.startswith(PLACES) or rel.startswith(NEVER):
        return False
    if rel.startswith(OWN_DIRS):
        return rel in OWN_FILES
    return True


def link_stays_inside(rel, target):
    """A relative link target, followed from where the link sits, stays inside the tree."""
    if target.startswith("/"):
        return False
    depth = len(rel.split("/")) - 1
    for c in target.split("/"):
        if c in ("", "."):
            continue
        depth += -1 if c == ".." else 1
        if depth < 0:
            return False
    return True


def same(a, b):
    """Two paths hold the same thing: the same link target, or the same bytes."""
    try:
        sa, sb = os.lstat(a), os.lstat(b)
    except OSError:
        return False
    if stat.S_ISLNK(sa.st_mode) or stat.S_ISLNK(sb.st_mode):
        return stat.S_ISLNK(sa.st_mode) and stat.S_ISLNK(sb.st_mode) and os.readlink(a) == os.readlink(b)
    if not (stat.S_ISREG(sa.st_mode) and stat.S_ISREG(sb.st_mode)) or sa.st_size != sb.st_size:
        return False
    with open(a, "rb") as fa, open(b, "rb") as fb:
        while True:
            x, y = fa.read(1 << 20), fb.read(1 << 20)
            if x != y:
                return False
            if not x:
                return True


def is_elf_for(path, arch):
    try:
        with open(path, "rb") as f:
            h = f.read(20)
    except OSError:
        return False
    return len(h) == 20 and h[:4] == b"\x7fELF" and h[4] == 2 and h[5] == 1 and int.from_bytes(h[18:20], "little") == ELF_MACHINE.get(arch)


def needed_libraries(path):
    """The names of the shared libraries a 64-bit little-endian ELF file asks for (DT_NEEDED); an empty list for anything else."""
    import struct
    try:
        with open(path, "rb") as f:
            data = f.read()
    except OSError:
        return []
    if len(data) < 64 or data[:4] != b"\x7fELF" or data[4] != 2 or data[5] != 1:
        return []
    phoff, = struct.unpack_from("<Q", data, 32)
    phentsize, phnum = struct.unpack_from("<HH", data, 54)
    loads, dynamic = [], None
    for i in range(phnum):
        at = phoff + i * phentsize
        if at + 56 > len(data):
            return []
        p_type, _flags, p_offset, p_vaddr, _paddr, p_filesz = struct.unpack_from("<IIQQQQ", data, at)
        if p_type == 1:
            loads.append((p_vaddr, p_offset, p_filesz))
        elif p_type == 2:
            dynamic = (p_offset, p_filesz)
    if not dynamic:
        return []
    needed, strtab = [], None
    for at in range(dynamic[0], min(dynamic[0] + dynamic[1], len(data) - 15), 16):
        tag, val = struct.unpack_from("<QQ", data, at)
        if tag == 0:
            break
        if tag == 1:
            needed.append(val)
        elif tag == 5:
            strtab = val
    if strtab is None:
        return []
    base = next((off + (strtab - vaddr) for vaddr, off, size in loads if vaddr <= strtab < vaddr + size), None)
    if base is None:
        return []
    names = []
    for n in needed:
        end = data.find(b"\0", base + n)
        if end > 0:
            names.append(data[base + n:end].decode("utf-8", "replace"))
    return names


# where the image's loader looks (musl: /lib, /usr/local/lib, /usr/lib)
LIB_DIRS = ("lib", "usr/lib")


def missing_libraries(web, base, take, sources=None):
    """(library, one file that asks for it) for every library a file of the layer needs that neither the layer (in usr/lib) nor
    the base image has. Such a layer installs and then cannot start."""
    have = {os.path.basename(t) for t in take if os.path.dirname(t) == "usr/lib"}
    missing = {}
    for rel in take:
        full = os.path.join(web, (sources or {}).get(rel, rel))
        if os.path.islink(full):
            continue
        for lib in needed_libraries(full):
            if lib in have or lib in missing:
                continue
            if any(os.path.exists(os.path.join(base, d, lib)) for d in LIB_DIRS):
                have.add(lib)
            else:
                missing[lib] = rel
    return sorted(missing.items())


class Plan:
    def __init__(self):
        self.take = []  # paths that go into the archive, in order
        self.left_out = []  # (path, why): new in the web build but not for the layer
        self.problems = []  # what makes the layer unusable: nothing is written
        self.bytes = 0  # bytes of the plain files taken
        self.sources = {}  # archive path -> path in the web tree, where they differ (a library of /lib carried in /usr/lib)
        self.moved = []  # (path in the web tree, what was done)
        self.notes = []  # lines for the report that are no problem
        self.licence_packages = []  # the packages whose licence texts are inside


def add_licences(p, web_legal, base_legal):
    """The licence texts of the packages the web build has and the base has not (Buildroot `legal-info/licenses/<package>/`), and
    the web build's package list, under DOC. Plain files only, stored as texts."""
    top = os.path.join(web_legal, "licenses")
    have = set(os.listdir(os.path.join(base_legal, "licenses"))) if os.path.isdir(os.path.join(base_legal, "licenses")) else set()
    if not os.path.isdir(top):
        p.problems.append(f"{web_legal} has no licenses folder: run the build's legal-info step")
        return
    for pkg in sorted(set(os.listdir(top)) - have):
        added = False
        for folder, dirs, files in os.walk(os.path.join(top, pkg)):
            dirs.sort()
            for name in sorted(files):
                full = os.path.join(folder, name)
                dest = DOC + "licenses/" + os.path.relpath(full, top)
                if os.path.islink(full) or not os.path.isfile(full) or not allowed_path(dest):
                    continue
                p.take.append(dest)
                p.sources[dest] = full
                p.bytes += os.path.getsize(full)
                added = True
        if added:
            p.licence_packages.append(pkg)
    if not p.licence_packages:
        p.problems.append("the web build's licence folder names no package the base lacks: these are not a web build and its base")
    manifest = os.path.join(web_legal, "manifest.csv")
    if os.path.isfile(manifest) and not os.path.islink(manifest):
        p.take.append(DOC + "manifest.csv")
        p.sources[DOC + "manifest.csv"] = manifest
        p.bytes += os.path.getsize(manifest)


def plan(web, base, strict=False, arch=None, max_files=MAX_FILES, max_unpacked=MAX_UNPACKED, web_legal=None, base_legal=None):
    """Decide, path by path, what the layer holds."""
    p = Plan()
    for folder, dirs, files in os.walk(web):
        dirs.sort()
        # a link to a folder is listed among the folders by os.walk: it is an entry of its own, not walked
        entries = sorted(files + [d for d in dirs if os.path.islink(os.path.join(folder, d))])
        for name in entries:
            full = os.path.join(folder, name)
            rel = os.path.relpath(full, web)
            in_base = os.path.lexists(os.path.join(base, rel))
            if in_base and same(full, os.path.join(base, rel)):
                continue
            if not allowed_path(rel):
                if not in_base:
                    p.left_out.append((rel, "not a place the engine may add to"))
                continue
            if in_base:
                p.left_out.append((rel, "the base image has this path with other content: the image's stays"))
                if strict:
                    p.problems.append(f"{rel}: the base image has this path with other content (--strict)")
                continue
            st = os.lstat(full)
            if stat.S_ISLNK(st.st_mode):
                target = os.readlink(full)
                if not link_stays_inside(rel, target):
                    p.left_out.append((rel, f"a link that is absolute or leaves the tree ({target})"))
                    continue
                if len(target.encode()) > 100:
                    p.problems.append(f"{rel}: the link target is longer than 100 bytes")
                    continue
            elif stat.S_ISREG(st.st_mode):
                if st.st_mode & 0o6000 or st.st_mode & 0o002:
                    p.problems.append(f"{rel}: set-user-id, set-group-id or write-for-everyone rights")
                    continue
                p.bytes += st.st_size
            else:
                p.problems.append(f"{rel}: neither a file nor a link")
                continue
            p.take.append(rel)
    # Libraries the layer's own files ask for. One the web build keeps in /lib (not a place of the layer) comes along in /usr/lib,
    # where the loader finds it just as well; one that neither the layer nor the base has would leave an engine that cannot start.
    missing = []
    for _round in range(8):
        missing = missing_libraries(web, base, p.take, p.sources)
        progress = False
        for lib, _asker in missing:
            name = lib
            for _hop in range(4):
                src, dest = f"lib/{name}", f"usr/lib/{name}"
                full = os.path.join(web, src)
                if "/" in name or not os.path.lexists(full) or os.path.lexists(os.path.join(base, src)) or dest in p.take:
                    break
                st = os.lstat(full)
                if not (stat.S_ISLNK(st.st_mode) or (stat.S_ISREG(st.st_mode) and not st.st_mode & 0o6002)):
                    break
                p.take.append(dest)
                p.sources[dest] = src
                p.moved.append((src, f"needed by the layer: carried as {dest}"))
                progress = True
                if not stat.S_ISLNK(st.st_mode):
                    p.bytes += st.st_size
                    break
                name = os.readlink(full)
        if not progress:
            break
    for lib, asker in missing:
        if asker.startswith(AV_BRIDGE):
            p.notes.append(f"{asker} asks for {lib}: it stays inactive until the audio and video add-on is installed")
        else:
            p.problems.append(f"{asker} needs {lib}, which neither the layer nor the base image has")
    if web_legal:
        add_licences(p, web_legal, base_legal or "")
    p.take.sort()
    for must in MUST_HAVE:
        if must not in p.take or not os.path.isfile(os.path.join(web, must)):
            p.problems.append(f"the web build adds no {must}: this is not a web engine build, or the base tree is not the base")
    if not any(t.startswith(ENGINE_LIB) for t in p.take):
        p.problems.append(f"the web build adds no {ENGINE_LIB}* library")
    if arch and HELPER in p.take and not is_elf_for(os.path.join(web, HELPER), arch):
        p.problems.append(f"the helper is not a program for {arch}")
    if len(p.take) > max_files:
        p.problems.append(f"{len(p.take)} files, the device takes at most {max_files}")
    if p.bytes > max_unpacked:
        p.problems.append(f"{p.bytes >> 20} MB unpacked, the device takes at most {max_unpacked >> 20} MB")
    return p


def write_tar(web, take, out, sources=None):
    """The archive of `take` into the file object `out`: no folders, no owner, no time, modes 0644 or 0755. `sources` names the
    path in the web tree for an entry that is stored under another name."""
    with tarfile.open(fileobj=out, mode="w", format=tarfile.GNU_FORMAT) as t:
        for rel in sorted(take):
            full = os.path.join(web, (sources or {}).get(rel, rel))
            st = os.lstat(full)
            info = tarfile.TarInfo(rel)
            info.uid = info.gid = 0
            info.uname = info.gname = ""
            info.mtime = 0
            if stat.S_ISLNK(st.st_mode):
                info.type = tarfile.SYMTYPE
                info.linkname = os.readlink(full)
                info.mode = 0o777
                t.addfile(info)
            else:
                info.size = st.st_size
                info.mode = 0o755 if st.st_mode & 0o111 and not rel.startswith(DOC) else 0o644
                with open(full, "rb") as f:
                    t.addfile(info, f)


def report_text(p, web, base, out):
    lines = [f"engine layer from {os.path.basename(os.path.dirname(web.rstrip('/'))) or web} over {os.path.basename(os.path.dirname(base.rstrip('/'))) or base}",
             f"{len(p.take)} files, {p.bytes >> 20} MB unpacked -> {out}"]
    if p.problems:
        lines.append("PROBLEMS (nothing was written):")
        lines += [f"  {x}" for x in p.problems]
    if p.moved:
        lines.append(f"carried from /lib ({len(p.moved)}):")
        lines += [f"  {src}: {what}" for src, what in p.moved]
    if p.licence_packages:
        lines.append(f"licence texts inside for {len(p.licence_packages)} packages: {' '.join(p.licence_packages)}")
    else:
        lines.append("NO licence texts inside: not for a store")
    if p.notes:
        lines.append("notes:")
        lines += [f"  {n}" for n in p.notes]
    if p.left_out:
        lines.append(f"left out ({len(p.left_out)}): new or changed in the web build, not part of the layer")
        lines += [f"  {rel}: {why}" for rel, why in p.left_out]
    return "\n".join(lines) + "\n"


def main(argv=None):
    ap = argparse.ArgumentParser(description="Make the archive of the engine layer from a web build's target tree and its base.")
    ap.add_argument("--web-target", required=True)
    ap.add_argument("--base-target", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--arch", choices=sorted(ELF_MACHINE))
    ap.add_argument("--report")
    ap.add_argument("--strict", action="store_true")
    ap.add_argument("--web-legal", help="the web build's legal-info folder: the licence texts of what it adds go into the layer")
    ap.add_argument("--base-legal", help="the base build's legal-info folder")
    ap.add_argument("--for-store", action="store_true", help="the archive is meant for a store: the licence texts must be inside")
    ap.add_argument("--no-compress", action="store_true", help="write a plain tar (tests)")
    try:
        a = ap.parse_args(argv)
    except SystemExit:
        return 2
    for d in (a.web_target, a.base_target):
        if not os.path.isdir(os.path.join(d, "usr")):
            print(f"{d} is not a target tree (no usr folder)", file=sys.stderr)
            return 2
    if not a.no_compress and not shutil.which("zstd"):
        print("the zstd program is needed to compress the archive", file=sys.stderr)
        return 2
    p = plan(a.web_target, a.base_target, strict=a.strict, arch=a.arch, web_legal=a.web_legal, base_legal=a.base_legal)
    if a.for_store and not a.web_legal:
        p.problems.append("an archive for a store carries the licence texts of what is inside: name --web-legal and --base-legal")
    text = report_text(p, a.web_target, a.base_target, a.out)
    if a.report:
        with open(a.report, "w") as f:
            f.write(text)
    if p.problems:
        sys.stderr.write(text)
        return 1
    part = a.out + ".part"
    try:
        if a.no_compress:
            with open(part, "wb") as f:
                write_tar(a.web_target, p.take, f, p.sources)
        else:
            buf = part + ".tar"
            with open(buf, "wb") as f:
                write_tar(a.web_target, p.take, f, p.sources)
            # level 19 with a long window: the device reads any zstd frame; fewer bytes to download
            done = subprocess.run(["zstd", "-q", "-19", "-T0", "-f", buf, "-o", part])
            os.remove(buf)
            if done.returncode != 0:
                raise OSError(f"zstd ended with status {done.returncode}")
        os.replace(part, a.out)
    except OSError as e:
        for leftover in (part, part + ".tar"):
            if os.path.exists(leftover):
                os.remove(leftover)
        print(f"could not write {a.out}: {e}", file=sys.stderr)
        return 1
    print(f"{a.out}: {len(p.take)} files, {p.bytes >> 20} MB unpacked, {os.path.getsize(a.out) >> 20} MB; left out {len(p.left_out)}" + (f" (see {a.report})" if a.report else ""))
    return 0


if __name__ == "__main__":
    sys.exit(main())
