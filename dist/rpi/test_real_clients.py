"""The Pi netboot servers against REAL programs, not our own client (F-SDK-2420, F-SDK-2425; lane test-i):
   python3 -m unittest dist/rpi/test_real_clients.py

The server runs as the real command line (`tftp_serve.py`, `http_serve.py` as a child process on a loopback port, no root) and the client is `curl`
(`tftp://` and `http://`), a program we did not write. A missing curl is a FAILURE (not a skip) unless IYAKKI_ALLOW_SKIP=1.
Every child is stopped in a cleanup, so a failed assert cannot leave a server running; waits poll the port, there are no fixed sleeps."""
import hashlib
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
HAVE_CURL = shutil.which("curl") is not None


def free_port(kind):
    s = socket.socket(socket.AF_INET, kind)
    s.bind(("127.0.0.1", 0))
    p = s.getsockname()[1]
    s.close()
    return p


def wait_until(check, what, budget=20.0):
    end = time.monotonic() + budget
    while time.monotonic() < end:
        if check():
            return
        time.sleep(0.05)
    raise AssertionError("never happened: " + what)


class Real(unittest.TestCase):
    def setUp(self):
        if not HAVE_CURL:
            if os.environ.get("IYAKKI_ALLOW_SKIP") == "1":
                print("IYAKKI-SKIP: curl is not available")
                self.skipTest("curl missing")
            self.fail("curl is not available on this machine: a FAILURE, not a pass (IYAKKI_ALLOW_SKIP=1 skips knowingly)")
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = os.path.join(self.tmp.name, "root")
        os.makedirs(os.path.join(self.root, "iyakki"))
        self.blob = bytes((i * 7) % 251 for i in range(3_000_000))  # 3 MB, many blocks
        self.write("iyakki/boot.img", self.blob)
        self.write("iyakki/small.txt", b"hello netboot\n")
        self.write(os.path.join("..", "secret"), b"secret")
        os.symlink(os.path.join(self.tmp.name, "secret"), os.path.join(self.root, "iyakki", "link"))

    def write(self, rel, data):
        p = os.path.normpath(os.path.join(self.root, rel))
        with open(p, "wb") as f:
            f.write(data)

    def start(self, script, port, kind, extra=()):
        child = subprocess.Popen([sys.executable, os.path.join(HERE, script), "--root", self.root, "--bind", "127.0.0.1", "--port", str(port), *extra],
                                 stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)

        def stop():
            if child.poll() is None:
                child.terminate()
                try:
                    child.wait(5)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait()
            if child.stderr:
                self.log = child.stderr.read().decode("utf-8", "replace")
                child.stderr.close()
        self.addCleanup(stop)
        if kind == socket.SOCK_STREAM:
            def up():
                assert child.poll() is None, "the server ended: " + (child.stderr.read().decode() if child.stderr else "")
                with socket.socket() as s:
                    s.settimeout(0.5)
                    return s.connect_ex(("127.0.0.1", port)) == 0
            wait_until(up, "the HTTP port accepts")
        return child

    def curl(self, *args):
        o = subprocess.run(["curl", "-sS", "--max-time", "60", *args], capture_output=True, timeout=90)
        return o.returncode, o.stdout, o.stderr.decode("utf-8", "replace")

    # ---------------------------------------------------------------- HTTP (F-SDK-2425)
    def test_curl_gets_ranges_and_heads_and_cannot_leave_the_root_over_http(self):
        port = free_port(socket.SOCK_STREAM)
        self.start("http_serve.py", port, socket.SOCK_STREAM)
        base = "http://127.0.0.1:%d/iyakki/" % port
        rc, out, err = self.curl(base + "boot.img")
        self.assertEqual(rc, 0, err)
        self.assertEqual(hashlib.sha256(out).hexdigest(), hashlib.sha256(self.blob).hexdigest())
        rc, out, err = self.curl("-r", "1000-1999", base + "boot.img")
        self.assertEqual((rc, out), (0, self.blob[1000:2000]), err)
        rc, out, err = self.curl("-r", "-500", base + "boot.img")  # the last 500 bytes
        self.assertEqual((rc, out), (0, self.blob[-500:]), err)
        rc, out, err = self.curl("-I", base + "boot.img")  # HEAD
        self.assertEqual(rc, 0, err)
        self.assertIn(b"Content-Length: %d" % len(self.blob), out)
        # a resumed download: curl asks for the rest of a half file and the bytes join up
        part = os.path.join(self.tmp.name, "part.bin")
        with open(part, "wb") as f:
            f.write(self.blob[:1_234_567])
        rc, _, err = self.curl("-C", "-", "-o", part, base + "boot.img")
        self.assertEqual(rc, 0, err)
        with open(part, "rb") as f:
            self.assertEqual(f.read(), self.blob)
        # the root is a jail: dot dots, a link out, a folder and a write all fail
        for path in ("../secret", "%2e%2e/secret", "link", ""):
            rc, out, err = self.curl("--path-as-is", "-f", base + path)
            self.assertNotEqual(rc, 0, "curl got %r for %r" % (out[:40], path))
            self.assertNotIn(b"secret", out)
        rc, out, err = self.curl("--path-as-is", "-f", "-T", os.path.join(self.root, "iyakki", "small.txt"), base + "put.txt")
        self.assertNotEqual(rc, 0)
        self.assertFalse(os.path.exists(os.path.join(self.root, "iyakki", "put.txt")))

    def test_the_http_server_with_an_allow_list_refuses_another_client(self):
        port = free_port(socket.SOCK_STREAM)
        self.start("http_serve.py", port, socket.SOCK_STREAM, ("--allow-client", "10.99.99.99"))
        rc, out, err = self.curl("-f", "http://127.0.0.1:%d/iyakki/small.txt" % port)
        self.assertNotEqual(rc, 0)
        self.assertEqual(out, b"")

    # ---------------------------------------------------------------- TFTP (F-SDK-2420)
    def test_curl_reads_a_file_over_tftp_with_the_servers_options_and_cannot_leave_the_root(self):
        port = free_port(socket.SOCK_DGRAM)
        child = self.start("tftp_serve.py", port, socket.SOCK_DGRAM)
        wait_until(lambda: child.poll() is None, "the TFTP server runs")
        url = "tftp://127.0.0.1:%d/" % port
        # UDP has no accept: try the first read until the server answers (it needs a moment to bind)
        deadline = time.monotonic() + 20
        while True:
            rc, out, err = self.curl("--tftp-blksize", "1428", url + "iyakki/small.txt")
            if rc == 0 or time.monotonic() > deadline:
                break
            time.sleep(0.1)
        self.assertEqual((rc, out), (0, b"hello netboot\n"), err)
        rc, out, err = self.curl("--tftp-blksize", "1428", url + "iyakki/boot.img")
        self.assertEqual(rc, 0, err)
        self.assertEqual(hashlib.sha256(out).hexdigest(), hashlib.sha256(self.blob).hexdigest())
        rc, out, err = self.curl("--tftp-no-options", url + "iyakki/small.txt")  # a client that asks for no options at all
        self.assertEqual((rc, out), (0, b"hello netboot\n"), err)
        for name in ("../secret", "iyakki/link", "nothing-here"):
            rc, out, err = self.curl("--path-as-is", url + name)
            self.assertNotEqual(rc, 0, "curl got %r for %r" % (out[:40], name))
            self.assertNotIn(b"secret", out)
        rc, out, err = self.curl("-T", os.path.join(self.root, "iyakki", "small.txt"), url + "iyakki/put.txt")  # a write is refused
        self.assertNotEqual(rc, 0)
        self.assertFalse(os.path.exists(os.path.join(self.root, "iyakki", "put.txt")))
        self.assertIsNone(child.poll(), "the server survived the refused requests")


if __name__ == "__main__":
    unittest.main()
