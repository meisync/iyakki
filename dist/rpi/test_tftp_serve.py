"""Unit tests of dist/rpi/tftp_serve.py:  python3 -m unittest dist/rpi/test_tftp_serve.py  (loopback only, no root)."""
import os
import socket
import struct
import sys
import tempfile
import threading
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tftp_serve as T  # noqa: E402


def rrq(name, mode="octet", **opts):
    b = struct.pack("!H", T.RRQ) + name.encode() + b"\0" + mode.encode() + b"\0"
    for k, v in opts.items():
        b += k.encode() + b"\0" + str(v).encode() + b"\0"
    return b


def fetch(port, name, mode="octet", **opts):
    """A minimal client: returns (bytes, None) or (None, error code)."""
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.settimeout(3)
    s.sendto(rrq(name, mode, **opts), ("127.0.0.1", port))
    out, expect, peer = b"", 1, None
    blk = int(opts.get("blksize", 512))
    try:
        while True:
            pkt, src = s.recvfrom(2048)
            peer = peer or src
            op, num = struct.unpack("!HH", pkt[:4])
            if op == T.ERR:
                return None, num
            if op == T.OACK:
                s.sendto(struct.pack("!HH", T.ACK, 0), peer)
                continue
            assert op == T.DATA
            if num == expect & 0xFFFF:
                out += pkt[4:]
                expect += 1
            s.sendto(struct.pack("!HH", T.ACK, num), peer)
            if len(pkt) - 4 < blk:
                return out, None
    finally:
        s.close()


class Base(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = os.path.realpath(self.tmp.name)
        os.mkdir(os.path.join(self.root, "sub"))
        for n, d in {"config.txt": b"arm_64bit=1\n", "empty.bin": b"", "exact.bin": b"x" * 1024,
                     "big.bin": bytes(range(256)) * 600, "sub/a.txt": b"A"}.items():
            with open(os.path.join(self.root, n), "wb") as f:
                f.write(d)
        self.outside = tempfile.TemporaryDirectory()
        with open(os.path.join(self.outside.name, "secret"), "wb") as f:
            f.write(b"secret")
        os.symlink(os.path.join(self.outside.name, "secret"), os.path.join(self.root, "link"))
        self.servers = []

    def start(self, **kw):
        srv = T.Server(self.root, "127.0.0.1", 0, **kw)
        threading.Thread(target=srv.serve_forever, daemon=True).start()
        self.servers.append(srv)
        return srv

    def tearDown(self):
        for s in self.servers:
            s.shutdown()
        self.tmp.cleanup()
        self.outside.cleanup()


class Resolve(Base):
    def test_good_names(self):
        self.assertEqual(T.resolve(self.root, "config.txt"), os.path.join(self.root, "config.txt"))
        self.assertEqual(T.resolve(self.root, "./sub//a.txt"), os.path.join(self.root, "sub", "a.txt"))

    def test_traversal_and_odd_names_are_access_violations(self):
        for bad in ["../x", "sub/../../x", "/etc/passwd", "a\\b", "", "a\0b", "..", "sub/.."]:
            with self.assertRaises(T.Refused, msg=bad) as c:
                T.resolve(self.root, bad)
            self.assertEqual(c.exception.code, T.E_ACCESS, bad)

    def test_symlink_out_of_root_is_refused(self):
        with self.assertRaises(T.Refused) as c:
            T.resolve(self.root, "link")
        self.assertEqual(c.exception.code, T.E_ACCESS)

    def test_missing_file_and_folder_are_not_found(self):
        for n in ["nope", "sub"]:
            with self.assertRaises(T.Refused) as c:
                T.resolve(self.root, n)
            self.assertEqual(c.exception.code, T.E_NOTFOUND)

    def test_serial_allow_list_strips_and_refuses(self):
        al = {"10000000"}
        self.assertEqual(T.resolve(self.root, "10000000/config.txt", al), os.path.join(self.root, "config.txt"))
        for n in ["config.txt", "20000000/config.txt", "10000000"]:
            with self.assertRaises(T.Refused, msg=n):
                T.resolve(self.root, n, al)

    def test_strip_serial_only_for_eight_hex_digits(self):
        self.assertTrue(T.resolve(self.root, "1a2b3c4d/config.txt", None, True).endswith("config.txt"))
        with self.assertRaises(T.Refused):
            T.resolve(self.root, "zz/config.txt", None, True)


class Parse(unittest.TestCase):
    def test_options_and_errors(self):
        op, name, mode, o = T.parse_request(rrq("f", "OCTET", blksize=1024, tsize=0))
        self.assertEqual((op, name, mode, o), (T.RRQ, "f", "octet", {"blksize": "1024", "tsize": "0"}))
        for bad in [b"", b"\0\1f\0", struct.pack("!H", 9) + b"f\0octet\0", struct.pack("!H", 1) + b"f\0octet\0blksize\0"]:
            with self.assertRaises(T.Refused):
                T.parse_request(bad)


class Wire(Base):
    def test_small_file_default_block(self):
        srv = self.start()
        self.assertEqual(fetch(srv.port, "config.txt"), (b"arm_64bit=1\n", None))

    def test_empty_and_exact_multiple_of_block(self):
        srv = self.start()
        self.assertEqual(fetch(srv.port, "empty.bin"), (b"", None))
        self.assertEqual(fetch(srv.port, "exact.bin", blksize=512)[0], b"x" * 1024)

    def test_options_negotiated_and_big_file(self):
        srv = self.start()
        self.assertEqual(fetch(srv.port, "big.bin", blksize=1024, tsize=0)[0], bytes(range(256)) * 600)

    def test_block_numbers_wrap_after_65535(self):
        data = os.urandom(8 * 66000 + 3)
        with open(os.path.join(self.root, "wrap.bin"), "wb") as f:
            f.write(data)
        srv = self.start()
        self.assertEqual(fetch(srv.port, "wrap.bin", blksize=8), (data, None))

    def test_errors_on_the_wire(self):
        srv = self.start()
        self.assertEqual(fetch(srv.port, "nope"), (None, T.E_NOTFOUND))
        self.assertEqual(fetch(srv.port, "../etc/passwd"), (None, T.E_ACCESS))
        self.assertEqual(fetch(srv.port, "link"), (None, T.E_ACCESS))
        self.assertEqual(fetch(srv.port, "config.txt", mode="netascii"), (None, T.E_ILLEGAL))

    def test_write_request_is_refused(self):
        srv = self.start()
        s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        s.settimeout(3)
        s.sendto(struct.pack("!H", T.WRQ) + b"new\0octet\0", ("127.0.0.1", srv.port))
        pkt, _ = s.recvfrom(512)
        s.close()
        self.assertEqual(struct.unpack("!HH", pkt[:4]), (T.ERR, T.E_ACCESS))
        self.assertFalse(os.path.exists(os.path.join(self.root, "new")))

    def test_serial_allow_list_on_the_wire(self):
        srv = self.start(allow_serial=["10000000"])
        self.assertEqual(fetch(srv.port, "10000000/config.txt")[0], b"arm_64bit=1\n")
        self.assertEqual(fetch(srv.port, "20000000/config.txt"), (None, T.E_ACCESS))
        self.assertEqual(fetch(srv.port, "config.txt"), (None, T.E_ACCESS))

    def test_client_allow_list_ignores_others(self):
        srv = self.start(allow_client=["192.0.2.1"])
        s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        s.settimeout(0.8)
        s.sendto(rrq("config.txt"), ("127.0.0.1", srv.port))
        with self.assertRaises(socket.timeout):
            s.recvfrom(512)
        s.close()

    def test_request_is_logged_by_name(self):
        srv = self.start()
        with self.assertLogs("tftp", level="INFO") as cm:
            fetch(srv.port, "config.txt")
            fetch(srv.port, "../x")
        text = "\n".join(cm.output)
        self.assertIn("'config.txt' -> 12 bytes sent", text)
        self.assertIn("'../x' refused", text)

    def test_the_server_never_writes(self):
        before = sorted(os.listdir(self.root))
        srv = self.start()
        fetch(srv.port, "config.txt")
        self.assertEqual(sorted(os.listdir(self.root)), before)


class Cli(unittest.TestCase):
    def test_wildcard_bind_and_bad_serial_are_refused(self):
        for args in (["--root", ".", "--bind", "0.0.0.0"], ["--root", ".", "--bind", "127.0.0.1", "--allow-serial", "xyz"]):
            with self.assertRaises(SystemExit):
                T.main(args)

    def test_missing_root_is_exit_1(self):
        self.assertEqual(T.main(["--root", "/nonexistent-dir-xyz", "--bind", "127.0.0.1", "--port", "0"]), 1)


if __name__ == "__main__":
    unittest.main()
