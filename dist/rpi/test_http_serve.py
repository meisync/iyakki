"""Unit tests of dist/rpi/http_serve.py (F-SDK-2425):  python3 -m unittest dist/rpi/test_http_serve.py  (loopback only, no root).

Written BEFORE the module (first run: ModuleNotFoundError)."""
import hashlib
import http.client
import os
import sys
import tempfile
import threading
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import http_serve as H  # noqa: E402


class Served(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = os.path.join(self.tmp.name, "root")
        os.makedirs(os.path.join(self.root, "iyakki", "overlays"))
        self.blob = bytes(range(256)) * 4000  # 1 MB
        for name, data in (("iyakki/boot.img", self.blob), ("iyakki/boot.sig", b"x\n"), ("iyakki/overlays/a.dtbo", b"o")):
            with open(os.path.join(self.root, name), "wb") as f:
                f.write(data)
        with open(os.path.join(self.tmp.name, "secret"), "wb") as f:
            f.write(b"secret")
        os.symlink(os.path.join(self.tmp.name, "secret"), os.path.join(self.root, "iyakki", "link"))
        self.srv = H.make_server(self.root, "127.0.0.1", 0)
        self.port = self.srv.server_address[1]
        self.t = threading.Thread(target=self.srv.serve_forever, daemon=True)
        self.t.start()

    def tearDown(self):
        self.srv.shutdown()
        self.srv.server_close()
        self.t.join(3)
        self.tmp.cleanup()

    def get(self, path, method="GET", headers=None):
        c = http.client.HTTPConnection("127.0.0.1", self.port, timeout=5)
        c.request(method, path, headers=headers or {})
        r = c.getresponse()
        body = r.read()
        c.close()
        return r.status, dict(r.getheaders()), body

    def test_a_file_is_served_whole_with_its_length(self):
        st, h, body = self.get("/iyakki/boot.img")
        self.assertEqual((st, body), (200, self.blob))
        self.assertEqual(h["Content-Length"], str(len(self.blob)))
        self.assertEqual(h["Content-Type"], "application/octet-stream")

    def test_head_gives_the_length_and_no_body(self):
        st, h, body = self.get("/iyakki/boot.img", "HEAD")
        self.assertEqual((st, body), (200, b""))
        self.assertEqual(h["Content-Length"], str(len(self.blob)))

    def test_a_range_is_answered_with_206(self):
        st, h, body = self.get("/iyakki/boot.img", headers={"Range": "bytes=10-19"})
        self.assertEqual((st, body), (206, self.blob[10:20]))
        self.assertEqual(h["Content-Range"], f"bytes 10-19/{len(self.blob)}")
        st, h, body = self.get("/iyakki/boot.img", headers={"Range": "bytes=-5"})
        self.assertEqual((st, body), (206, self.blob[-5:]))
        st, _, _ = self.get("/iyakki/boot.img", headers={"Range": "bytes=99999999-"})
        self.assertEqual(st, 416)

    def test_open_ended_clamped_and_whole_file_ranges_give_exactly_the_bytes_asked(self):
        n = len(self.blob)
        st, h, body = self.get("/iyakki/boot.img", headers={"Range": f"bytes={n - 3}-"})
        self.assertEqual((st, body), (206, self.blob[-3:]))
        self.assertEqual(h["Content-Range"], f"bytes {n - 3}-{n - 1}/{n}")
        st, h, body = self.get("/iyakki/boot.img", headers={"Range": f"bytes=5-{n * 10}"})
        self.assertEqual((st, body), (206, self.blob[5:]), "an end past the file is cut at the file")
        self.assertEqual(h["Content-Range"], f"bytes 5-{n - 1}/{n}")
        st, h, body = self.get("/iyakki/boot.img", headers={"Range": "bytes=0-0"})
        self.assertEqual((st, body, h["Content-Length"]), (206, self.blob[:1], "1"))
        st, _, body = self.get("/iyakki/boot.img", headers={"Range": f"bytes=-{n * 5}"})
        self.assertEqual((st, body), (206, self.blob), "a suffix longer than the file is the whole file")

    def test_a_range_the_server_cannot_answer_is_416_and_a_head_with_a_range_has_no_body(self):
        n = len(self.blob)
        for bad in ("bytes=-", "bytes=abc-def", "bytes=5-2", "bytes=0-1,3-4", "items=0-1", f"bytes={n}-"):
            st, _, body = self.get("/iyakki/boot.img", headers={"Range": bad})
            self.assertEqual(st, 416, bad)
            self.assertNotIn(self.blob[:64], body, bad)
        st, h, body = self.get("/iyakki/boot.img", headers={"Range": f"bytes={n}-"})
        self.assertEqual(h.get("Content-Range"), f"bytes */{n}", "the 416 says how long the file is")
        st, h, body = self.get("/iyakki/boot.img", "HEAD", {"Range": "bytes=10-19"})
        self.assertEqual((st, body, h["Content-Length"]), (206, b"", "10"))
        self.assertTrue(any("HEAD" in line and "206" in line for line in self.srv.access_log))

    def test_everything_but_get_and_head_is_refused(self):
        for m in ("POST", "PUT", "DELETE", "PATCH"):
            self.assertEqual(self.get("/iyakki/boot.sig", m)[0], 405, m)

    def test_traversal_symlinks_folders_and_odd_names_are_refused(self):
        for p in ("/../secret", "/iyakki/../../secret", "/iyakki/link", "/iyakki/", "/iyakki/overlays", "/%2e%2e/secret",
                  "/iyakki/boot.img%00", "/iyakki\\boot.img", "//etc/passwd", "/nonexistent", "/iyakki/%2e%2e/%2e%2e/secret"):
            st = self.get(p)[0]
            self.assertIn(st, (400, 403, 404), p)

    def test_the_query_is_ignored_and_the_log_names_the_file(self):
        self.assertEqual(self.get("/iyakki/boot.sig?x=1")[0], 200)
        self.assertTrue(any("/iyakki/boot.sig" in line and "200" in line for line in self.srv.access_log))
        self.get("/iyakki/nope")
        self.assertTrue(any("/iyakki/nope" in line and "404" in line for line in self.srv.access_log))

    def test_the_server_will_not_bind_every_interface(self):
        with self.assertRaises(ValueError):
            H.make_server(self.root, "0.0.0.0", 0)

    def test_the_client_allow_list(self):
        srv = H.make_server(self.root, "127.0.0.1", 0, allow_clients={"10.9.9.9"})
        t = threading.Thread(target=srv.serve_forever, daemon=True)
        t.start()
        try:
            c = http.client.HTTPConnection("127.0.0.1", srv.server_address[1], timeout=5)
            c.request("GET", "/iyakki/boot.sig")
            self.assertEqual(c.getresponse().status, 403)
        finally:
            srv.shutdown()
            srv.server_close()


class FileSet(unittest.TestCase):
    def test_the_set_check_names_what_is_missing(self):
        with tempfile.TemporaryDirectory() as d:
            self.assertEqual(H.check_fileset(d), ["boot.img", "boot.sig"])
            with open(os.path.join(d, "boot.img"), "wb") as f:
                f.write(b"img")
            self.assertEqual(H.check_fileset(d), ["boot.sig"])
            with open(os.path.join(d, "boot.sig"), "wb") as f:
                f.write(H.make_sig(b"other", ts=1))
            self.assertEqual(H.check_fileset(d), ["boot.sig does not match boot.img"])
            with open(os.path.join(d, "boot.sig"), "wb") as f:
                f.write(H.make_sig(b"img", ts=1))
            self.assertEqual(H.check_fileset(d), [])

    def test_the_sig_is_the_sha256_line_and_a_timestamp(self):
        self.assertEqual(H.make_sig(b"abc", ts=1700000000), (hashlib.sha256(b"abc").hexdigest() + "\nts: 1700000000\n").encode())

    def test_no_vendor_blob_or_eeprom_image_may_be_in_the_set(self):
        with tempfile.TemporaryDirectory() as d:
            for n, ok in (("start4.elf", False), ("recovery.bin", False), ("pieeprom.bin", False), ("kernel8.img", True)):
                with open(os.path.join(d, n), "wb") as f:
                    f.write(b"x")
            self.assertEqual(sorted(H.forbidden_files(d)), ["pieeprom.bin", "recovery.bin", "start4.elf"])


if __name__ == "__main__":
    unittest.main()
