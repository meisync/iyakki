#!/usr/bin/env python3
"""Tests of make-engine-layer.py (F-BROW-106) on small made-up trees: no build, no network, no compressor.

    python3 -m unittest dist/webview/test_make_engine_layer.py -q

Written before the script: the first run failed with "No such file" for make-engine-layer.py.
"""
import importlib.util
import io
import os
import stat
import sys
import tarfile
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))


def load():
    spec = importlib.util.spec_from_file_location("make_engine_layer", os.path.join(HERE, "make-engine-layer.py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def put(root, rel, data=b"x", mode=0o644):
    p = os.path.join(root, rel)
    os.makedirs(os.path.dirname(p), exist_ok=True)
    with open(p, "wb") as f:
        f.write(data)
    os.chmod(p, mode)


def link(root, rel, target):
    p = os.path.join(root, rel)
    os.makedirs(os.path.dirname(p), exist_ok=True)
    os.symlink(target, p)


ELF = b"\x7fELF\x02\x01" + b"\0" * 12 + (183).to_bytes(2, "little") + b"\0" * 40


def elf_needing(*libs, machine=183):
    """A 64-bit little-endian ELF file whose dynamic section asks for `libs` (header, two program headers, dynamic entries, names)."""
    import struct
    strtab = b"\0" + b"".join(l.encode() + b"\0" for l in libs)
    offs, at = [], 1
    for l in libs:
        offs.append(at)
        at += len(l) + 1
    dyn_off = 64 + 2 * 56
    str_off = dyn_off + 16 * (len(libs) + 2)
    dyn = b"".join(struct.pack("<QQ", 1, o) for o in offs) + struct.pack("<QQ", 5, 0x1000 + str_off) + struct.pack("<QQ", 0, 0)
    total = str_off + len(strtab)
    head = b"\x7fELF\x02\x01\x01" + b"\0" * 9 + struct.pack("<HHIQQQIHHHHHH", 3, machine, 1, 0, 64, 0, 0, 64, 56, 2, 64, 0, 0)
    load = struct.pack("<IIQQQQQQ", 1, 5, 0, 0x1000, 0x1000, total, total, 0x1000)
    dynamic = struct.pack("<IIQQQQQQ", 2, 6, dyn_off, 0x1000 + dyn_off, 0x1000 + dyn_off, len(dyn), len(dyn), 8)
    return head + load + dynamic + dyn + strtab


class Trees(unittest.TestCase):
    def setUp(self):
        self.m = load()
        self.tmp = tempfile.TemporaryDirectory()
        self.base = os.path.join(self.tmp.name, "base")
        self.web = os.path.join(self.tmp.name, "web")
        # the base image: a C library, one shared library, IYAKKI's own files
        for root in (self.base, self.web):
            put(root, "usr/lib/libz.so.1.3", b"zlib")
            link(root, "usr/lib/libz.so.1", "libz.so.1.3")
            put(root, "usr/bin/iyakki", b"the program", 0o755)
            put(root, "usr/share/iyakki/os-release", b"alpha")
            put(root, "etc/passwd", b"root")
        # what the web build adds
        put(self.web, "usr/libexec/iyakki/webview-helper", ELF, 0o755)
        put(self.web, "usr/lib/libWPEWebKit-2.0.so.1.6.10", b"W" * 5000, 0o755)
        link(self.web, "usr/lib/libWPEWebKit-2.0.so.1", "libWPEWebKit-2.0.so.1.6.10")
        put(self.web, "usr/libexec/wpe-webkit-2.0/WPEWebProcess", b"web", 0o755)
        put(self.web, "usr/libexec/wpe-webkit-2.0/WPENetworkProcess", b"net", 0o755)
        put(self.web, "usr/lib/gstreamer-1.0/libgstvpx.so", b"vpx", 0o755)
        put(self.web, "usr/share/fontconfig/conf.avail/10-x.conf", b"<fontconfig/>")
        link(self.web, "etc/fonts/conf.d/10-x.conf", "../../../usr/share/fontconfig/conf.avail/10-x.conf")
        put(self.web, "usr/share/iyakki/web-gl-drivers", b"software\n")

    def tearDown(self):
        self.tmp.cleanup()

    def plan(self, **kw):
        return self.m.plan(self.web, self.base, **kw)

    def test_only_what_the_web_build_adds_in_the_engines_places_is_taken(self):
        p = self.plan()
        self.assertEqual(
            sorted(p.take),
            sorted([
                "etc/fonts/conf.d/10-x.conf",
                "usr/lib/gstreamer-1.0/libgstvpx.so",
                "usr/lib/libWPEWebKit-2.0.so.1",
                "usr/lib/libWPEWebKit-2.0.so.1.6.10",
                "usr/libexec/iyakki/webview-helper",
                "usr/libexec/wpe-webkit-2.0/WPENetworkProcess",
                "usr/libexec/wpe-webkit-2.0/WPEWebProcess",
                "usr/share/fontconfig/conf.avail/10-x.conf",
                "usr/share/iyakki/web-gl-drivers",
            ]),
        )
        self.assertEqual(p.left_out, [])
        self.assertEqual(p.problems, [])

    def test_a_new_file_outside_the_places_or_in_iyakkis_own_folders_is_left_out_and_listed(self):
        put(self.web, "usr/bin/gst-launch-1.0", b"tool", 0o755)
        put(self.web, "etc/init.d/S99web", b"start")
        put(self.web, "usr/lib/modules/6.12/extra.ko", b"ko")
        put(self.web, "usr/lib/firmware/x.bin", b"fw")
        put(self.web, "usr/share/iyakki/other", b"o")
        put(self.web, "usr/libexec/iyakki/another-tool", b"t", 0o755)
        p = self.plan()
        self.assertEqual(len(p.take), 9)
        why = dict(p.left_out)
        for rel in ("usr/bin/gst-launch-1.0", "etc/init.d/S99web", "usr/lib/modules/6.12/extra.ko", "usr/lib/firmware/x.bin", "usr/share/iyakki/other", "usr/libexec/iyakki/another-tool"):
            self.assertIn(rel, why)
            self.assertIn("not a place", why[rel])

    def test_a_file_the_base_image_has_with_other_content_stays_the_images_and_strict_refuses(self):
        put(self.web, "usr/lib/libz.so.1.3", b"another zlib")
        p = self.plan()
        self.assertNotIn("usr/lib/libz.so.1.3", p.take)
        self.assertIn(("usr/lib/libz.so.1.3", "the base image has this path with other content: the image's stays"), p.left_out)
        self.assertEqual(p.problems, [])
        strict = self.plan(strict=True)
        self.assertTrue(any("libz.so.1.3" in x for x in strict.problems), strict.problems)

    def test_a_link_that_leaves_the_tree_is_absolute_or_differs_from_the_base_is_never_taken(self):
        link(self.web, "usr/lib/libbad.so", "/usr/lib/libz.so.1")
        link(self.web, "usr/lib/libout.so", "../../../../etc/passwd")
        p = self.plan()
        self.assertNotIn("usr/lib/libbad.so", p.take)
        self.assertNotIn("usr/lib/libout.so", p.take)
        why = dict(p.left_out)
        self.assertIn("link", why["usr/lib/libbad.so"])
        self.assertIn("link", why["usr/lib/libout.so"])

    def test_a_set_user_id_or_world_writable_file_and_a_device_node_are_problems(self):
        put(self.web, "usr/lib/libsuid.so", b"s", 0o4755)
        put(self.web, "usr/lib/libopen.so", b"s", 0o666)
        p = self.plan()
        self.assertTrue(any("libsuid.so" in x for x in p.problems), p.problems)
        self.assertTrue(any("libopen.so" in x for x in p.problems), p.problems)

    def test_a_tree_without_the_engine_or_over_the_limits_is_a_problem(self):
        os.remove(os.path.join(self.web, "usr/libexec/wpe-webkit-2.0/WPEWebProcess"))
        p = self.plan()
        self.assertTrue(any("WPEWebProcess" in x for x in p.problems), p.problems)
        os.remove(os.path.join(self.web, "usr/lib/libWPEWebKit-2.0.so.1.6.10"))
        os.remove(os.path.join(self.web, "usr/lib/libWPEWebKit-2.0.so.1"))
        self.assertTrue(any("libWPEWebKit-" in x for x in self.plan().problems))
        # the limits are the device's (enginelayer.rs)
        self.assertEqual((self.m.MAX_FILES, self.m.MAX_UNPACKED), (1800, 900 << 20))
        self.assertTrue(any("files" in x for x in self.m.plan(self.web, self.base, max_files=3).problems))
        self.assertTrue(any("MB" in x for x in self.m.plan(self.web, self.base, max_unpacked=10).problems))

    def test_the_helper_must_be_a_program_for_the_named_machine(self):
        self.assertEqual(self.plan(arch="aarch64").problems, [])
        self.assertTrue(any("not a program for x86_64" in x for x in self.plan(arch="x86_64").problems))

    def test_the_libraries_a_file_asks_for_are_read_from_its_dynamic_section(self):
        put(self.web, "usr/lib/libq.so", elf_needing("libz.so.1", "libc.so"))
        self.assertEqual(self.m.needed_libraries(os.path.join(self.web, "usr/lib/libq.so")), ["libz.so.1", "libc.so"])
        self.assertEqual(self.m.needed_libraries(os.path.join(self.web, "usr/share/iyakki/web-gl-drivers")), [])
        self.assertEqual(self.m.needed_libraries(os.path.join(self.web, "usr/libexec/iyakki/webview-helper")), [], "a file cut short")

    def test_a_library_the_layer_needs_that_nobody_has_is_a_problem_and_one_of_the_base_is_not(self):
        put(self.base, "lib/libc.so", b"musl")
        put(self.web, "lib/libc.so", b"musl")
        put(self.web, "usr/lib/libuses.so", elf_needing("libz.so.1", "libc.so", "libWPEWebKit-2.0.so.1"), 0o755)
        self.assertEqual(self.plan().problems, [], "the base has libz and libc, the layer has the engine library")
        put(self.web, "usr/lib/libwants.so", elf_needing("libnowhere.so.3"), 0o755)
        p = self.plan()
        self.assertTrue(any("libnowhere.so.3" in x and "libwants.so" in x for x in p.problems), p.problems)

    def test_a_new_library_in_lib_that_the_layer_needs_comes_along_in_usr_lib(self):
        # the web build puts libudev into /lib, which is not a place of the layer; the loader finds it in /usr/lib just as well
        put(self.web, "lib/libudev.so.1.6.3", elf_needing("libz.so.1"), 0o755)
        link(self.web, "lib/libudev.so.1", "libudev.so.1.6.3")
        put(self.web, "lib/libunused.so.1", b"nobody asks for it")
        put(self.web, "usr/lib/libinput.so.10", elf_needing("libudev.so.1"), 0o755)
        p = self.plan()
        self.assertEqual(p.problems, [])
        self.assertIn("usr/lib/libudev.so.1", p.take)
        self.assertIn("usr/lib/libudev.so.1.6.3", p.take)
        self.assertEqual(p.sources["usr/lib/libudev.so.1"], "lib/libudev.so.1")
        self.assertNotIn("usr/lib/libunused.so.1", p.take)
        self.assertIn(("lib/libudev.so.1", "needed by the layer: carried as usr/lib/libudev.so.1"), p.moved)
        out = io.BytesIO()
        self.m.write_tar(self.web, p.take, out, p.sources)
        out.seek(0)
        with tarfile.open(fileobj=out) as t:
            got = {m.name: m for m in t.getmembers()}
        self.assertEqual(got["usr/lib/libudev.so.1"].linkname, "libudev.so.1.6.3")
        self.assertTrue(got["usr/lib/libudev.so.1.6.3"].isfile())

    def test_the_inactive_audio_and_video_bridge_may_wait_for_its_add_on(self):
        put(self.web, "usr/lib/iyakki-av/gstreamer-1.0/libgstlibav.so", elf_needing("libavcodec.so.60"), 0o755)
        p = self.plan()
        self.assertEqual(p.problems, [])
        self.assertIn("usr/lib/iyakki-av/gstreamer-1.0/libgstlibav.so", p.take)
        self.assertTrue(any("libavcodec.so.60" in n for n in p.notes), p.notes)

    def legal(self):
        wl, bl = os.path.join(self.tmp.name, "web-legal"), os.path.join(self.tmp.name, "base-legal")
        for root in (wl, bl):
            put(root, "licenses/zlib-1.3/LICENSE", b"zlib licence")
            put(root, "manifest.csv", b"PACKAGE,VERSION\nzlib,1.3\n")
        put(wl, "licenses/wpewebkit-2.50.5/Source/WebCore/LICENSE-LGPL-2.1", b"LGPL text")
        put(wl, "licenses/wpewebkit-2.50.5/Source/WebCore/LICENSE-APPLE", b"BSD text", 0o755)
        put(wl, "licenses/mesa3d-25.0/docs/license.rst", b"MIT text")
        os.symlink("/etc/passwd", os.path.join(wl, "licenses/mesa3d-25.0/odd-link"))
        with open(os.path.join(wl, "manifest.csv"), "wb") as f:
            f.write(b"PACKAGE,VERSION\nzlib,1.3\nwpewebkit,2.50.5\n")
        return wl, bl

    def test_the_licence_texts_of_what_the_web_build_adds_go_into_the_layer(self):
        wl, bl = self.legal()
        p = self.m.plan(self.web, self.base, web_legal=wl, base_legal=bl)
        self.assertEqual(p.problems, [])
        doc = "usr/share/doc/iyakki-browser-engine/"
        got = sorted(t for t in p.take if t.startswith(doc))
        self.assertEqual(got, [doc + "licenses/mesa3d-25.0/docs/license.rst", doc + "licenses/wpewebkit-2.50.5/Source/WebCore/LICENSE-APPLE", doc + "licenses/wpewebkit-2.50.5/Source/WebCore/LICENSE-LGPL-2.1", doc + "manifest.csv"])
        self.assertEqual(p.licence_packages, ["mesa3d-25.0", "wpewebkit-2.50.5"])
        self.assertTrue(all(self.m.allowed_path(t) for t in got))
        out = io.BytesIO()
        self.m.write_tar(self.web, p.take, out, p.sources)
        out.seek(0)
        with tarfile.open(fileobj=out) as t:
            got = {m.name: m for m in t.getmembers()}
            self.assertEqual(t.extractfile(got[doc + "licenses/mesa3d-25.0/docs/license.rst"]).read(), b"MIT text")
        self.assertEqual(stat.S_IMODE(got[doc + "licenses/wpewebkit-2.50.5/Source/WebCore/LICENSE-APPLE"].mode), 0o644, "a text, whatever the build's mode")

    def test_a_layer_for_a_store_needs_the_licence_texts(self):
        out = os.path.join(self.tmp.name, "engine.tar")
        common = ["--web-target", self.web, "--base-target", self.base, "--out", out, "--arch", "aarch64", "--no-compress"]
        self.assertEqual(self.m.main(common), 0, "an archive for looking at")
        os.remove(out)
        self.assertEqual(self.m.main(common + ["--for-store"]), 1, "no licence folders named")
        self.assertFalse(os.path.exists(out))
        wl, bl = self.legal()
        self.assertEqual(self.m.main(common + ["--for-store", "--web-legal", wl, "--base-legal", bl]), 0)
        with tarfile.open(out) as t:
            self.assertEqual(len(t.getmembers()), 13)
        # a web build whose licence folder adds nothing new is not a web build's
        os.remove(out)
        self.assertEqual(self.m.main(common + ["--for-store", "--web-legal", bl, "--base-legal", bl]), 1)

    def test_the_archive_is_the_same_bytes_every_time_and_holds_no_owner_time_or_folder_entry(self):
        p = self.plan()
        a, b = io.BytesIO(), io.BytesIO()
        self.m.write_tar(self.web, p.take, a)
        os.utime(os.path.join(self.web, "usr/lib/libWPEWebKit-2.0.so.1.6.10"), (1, 1))
        self.m.write_tar(self.web, p.take, b)
        self.assertEqual(a.getvalue(), b.getvalue())
        a.seek(0)
        with tarfile.open(fileobj=a) as t:
            members = t.getmembers()
        self.assertEqual([m.name for m in members], sorted(p.take))
        for m in members:
            self.assertEqual((m.uid, m.gid, m.uname, m.gname, m.mtime), (0, 0, "", "", 0))
            self.assertTrue(m.isfile() or m.issym())
            if m.isfile():
                self.assertIn(stat.S_IMODE(m.mode), (0o644, 0o755))
        links = {m.name: m.linkname for m in members if m.issym()}
        self.assertEqual(links["usr/lib/libWPEWebKit-2.0.so.1"], "libWPEWebKit-2.0.so.1.6.10")

    def test_the_command_writes_the_archive_and_a_report_and_fails_with_a_problem(self):
        out = os.path.join(self.tmp.name, "engine.tar")
        rep = os.path.join(self.tmp.name, "report.txt")
        put(self.web, "usr/bin/gst-launch-1.0", b"tool", 0o755)
        rc = self.m.main(["--web-target", self.web, "--base-target", self.base, "--out", out, "--report", rep, "--arch", "aarch64", "--no-compress"])
        self.assertEqual(rc, 0)
        with tarfile.open(out) as t:
            self.assertEqual(len(t.getmembers()), 9)
        with open(rep) as f:
            text = f.read()
        self.assertIn("9 files", text)
        self.assertIn("usr/bin/gst-launch-1.0", text)
        # a problem: nothing is written, the exit status says so
        os.remove(out)
        os.remove(os.path.join(self.web, "usr/libexec/iyakki/webview-helper"))
        rc = self.m.main(["--web-target", self.web, "--base-target", self.base, "--out", out, "--report", rep, "--arch", "aarch64", "--no-compress"])
        self.assertEqual(rc, 1)
        self.assertFalse(os.path.exists(out))
        self.assertEqual(self.m.main(["--web-target", os.path.join(self.tmp.name, "missing"), "--base-target", self.base, "--out", out]), 2)

    def test_the_places_are_the_devices(self):
        # the same words as crates/iyakki-agent/src/enginelayer.rs (a Rust test reads this file and checks them too)
        self.assertEqual(self.m.PLACES, ("usr/lib/", "usr/libexec/", "usr/share/", "etc/fonts/"))
        self.assertEqual(self.m.NEVER, ("usr/lib/modules/", "usr/lib/firmware/", "usr/share/doc/iyakki/"))
        self.assertIn("usr/libexec/iyakki/webview-helper", self.m.OWN_FILES)


if __name__ == "__main__":
    sys.exit(unittest.main())
