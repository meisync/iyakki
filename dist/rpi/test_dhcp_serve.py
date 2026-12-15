"""Unit tests of dist/rpi/dhcp_serve.py (F-SDK-2423):  python3 -m unittest dist/rpi/test_dhcp_serve.py  (loopback only, no root).

Written BEFORE the module (first run: ModuleNotFoundError). The packet tests use hand-built byte strings from RFC 2131/2132, not the
module's own encoder, so a wrong encoder cannot pass by agreeing with a wrong decoder."""
import os
import socket
import struct
import sys
import threading
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import dhcp_serve as D  # noqa: E402

MAC = bytes.fromhex("d83adda1b2c3")
COOKIE = b"\x63\x82\x53\x63"


def raw_request(xid=0x1234ABCD, mac=MAC, mtype=1, requested=None, server_id=None, ciaddr=b"\0\0\0\0", extra=b""):
    """A client packet built by hand: BOOTREQUEST, Ethernet, broadcast flag."""
    p = struct.pack("!BBBBIHH", 1, 1, 6, 0, xid, 0, 0x8000) + ciaddr + b"\0" * 12 + mac + b"\0" * 10 + b"\0" * 64 + b"\0" * 128 + COOKIE
    p += bytes([53, 1, mtype])
    if requested:
        p += bytes([50, 4]) + socket.inet_aton(requested)
    if server_id:
        p += bytes([54, 4]) + socket.inet_aton(server_id)
    p += bytes([60, 9]) + b"PXEClient" + extra + b"\xff"
    return p


class Packets(unittest.TestCase):
    def test_a_discover_is_decoded(self):
        r = D.parse(raw_request())
        self.assertEqual((r.op, r.xid, r.mac, r.msg_type, r.broadcast), (1, 0x1234ABCD, MAC, D.DISCOVER, True))
        self.assertEqual(r.vendor_class, b"PXEClient")
        self.assertIsNone(r.requested_ip)

    def test_a_request_carries_the_address_and_the_server(self):
        r = D.parse(raw_request(mtype=3, requested="192.168.50.20", server_id="192.168.50.2"))
        self.assertEqual((r.msg_type, r.requested_ip, r.server_id), (D.REQUEST, "192.168.50.20", "192.168.50.2"))

    def test_malformed_packets_are_refused(self):
        good = raw_request()
        for bad in (b"", good[:100], good[:236], good[:236] + b"\0\0\0\0", good.replace(COOKIE, b"\0\0\0\0"),
                    b"\x02" + good[1:], good[:1] + b"\x06" + good[2:], good[:2] + b"\x03" + good[3:], good[:-1] + b"\x35"):
            with self.assertRaises(D.Refused):
                D.parse(bad)

    def test_options_with_a_length_past_the_end_are_refused(self):
        with self.assertRaises(D.Refused):
            D.parse(raw_request()[:-1] + bytes([53, 9]))

    def test_the_offer_has_the_fields_a_pi_needs_at_the_right_places(self):
        cfg = D.Config(server_ip="192.168.50.2", lease_ip="192.168.50.20", netmask="255.255.255.0", lease_secs=600, boot_file=None)
        out = D.build_reply(D.parse(raw_request()), D.OFFER, cfg)
        self.assertEqual(out[0], 2, "BOOTREPLY")
        self.assertEqual(out[4:8], struct.pack("!I", 0x1234ABCD), "xid is echoed")
        self.assertEqual(out[16:20], socket.inet_aton("192.168.50.20"), "yiaddr")
        self.assertEqual(out[20:24], socket.inet_aton("192.168.50.2"), "siaddr = next-server = the PC")
        self.assertEqual(out[28:34], MAC, "chaddr echoed")
        self.assertEqual(out[236:240], COOKIE)
        opts = D.options_of(out)
        self.assertEqual(opts[53], bytes([D.OFFER]))
        self.assertEqual(opts[54], socket.inet_aton("192.168.50.2"))
        self.assertEqual(opts[51], struct.pack("!I", 600))
        self.assertEqual(opts[1], socket.inet_aton("255.255.255.0"))
        self.assertEqual(opts[66], b"192.168.50.2", "option 66 (TFTP server name) is the PC address as text")
        self.assertNotIn(67, opts, "no boot file name unless asked: the Pi asks for config.txt itself")
        self.assertEqual(opts[60], b"PXEClient", "the Pi's firmware answers only a server that echoes its vendor class")
        self.assertEqual(out[-1], 255)

    def test_a_boot_file_name_goes_to_option_67_and_the_file_field(self):
        cfg = D.Config(server_ip="10.0.0.2", lease_ip="10.0.0.9", netmask="255.255.255.0", lease_secs=60, boot_file="bootcode.bin")
        out = D.build_reply(D.parse(raw_request()), D.ACK, cfg)
        self.assertEqual(D.options_of(out)[67], b"bootcode.bin")
        self.assertEqual(out[108:121], b"bootcode.bin\0")

    def test_the_config_refuses_unsafe_values(self):
        for kw in (dict(server_ip="0.0.0.0"), dict(lease_ip="255.255.255.255"), dict(lease_ip="10.0.0.2"), dict(lease_ip="8.8.8.8"),
                   dict(netmask="255.0.255.0"), dict(lease_secs=5), dict(boot_file="../x"), dict(boot_file="a" * 200), dict(lease_ip="10.9.9.9")):
            base = dict(server_ip="10.0.0.2", lease_ip="10.0.0.9", netmask="255.255.255.0", lease_secs=600, boot_file=None)
            base.update(kw)
            with self.assertRaises(ValueError, msg=str(kw)):
                D.Config(**base)


class Lease(unittest.TestCase):
    def cfg(self, **kw):
        return D.Config(server_ip="10.0.0.2", lease_ip="10.0.0.9", netmask="255.255.255.0", lease_secs=600, boot_file=None, **kw)

    def test_one_lease_goes_to_one_client_at_a_time(self):
        b = D.Brain(self.cfg())
        a = b.answer(D.parse(raw_request()))
        self.assertEqual(D.options_of(a)[53], bytes([D.OFFER]))
        other = bytes.fromhex("020000000001")
        self.assertIsNone(b.answer(D.parse(raw_request(mac=other))), "a second machine gets no answer while the first holds the lease")
        ack = b.answer(D.parse(raw_request(mtype=3, requested="10.0.0.9", server_id="10.0.0.2")))
        self.assertEqual(D.options_of(ack)[53], bytes([D.ACK]))
        self.assertEqual(b.holder, MAC)
        self.assertIsNone(b.answer(D.parse(raw_request(mac=other, mtype=3, requested="10.0.0.9", server_id="10.0.0.2"))))

    def test_a_request_for_another_address_is_nakked(self):
        b = D.Brain(self.cfg())
        nak = b.answer(D.parse(raw_request(mtype=3, requested="10.0.0.77", server_id="10.0.0.2")))
        self.assertEqual(D.options_of(nak)[53], bytes([D.NAK]))
        self.assertEqual(nak[16:20], b"\0\0\0\0")

    def test_a_request_to_another_server_is_ignored(self):
        b = D.Brain(self.cfg())
        self.assertIsNone(b.answer(D.parse(raw_request(mtype=3, requested="10.0.0.9", server_id="10.0.0.99"))))

    def test_release_frees_the_lease_and_inform_decline_are_ignored(self):
        b = D.Brain(self.cfg())
        b.answer(D.parse(raw_request()))
        self.assertIsNone(b.answer(D.parse(raw_request(mtype=7))))
        self.assertIsNone(b.holder)
        self.assertIsNone(b.answer(D.parse(raw_request(mtype=8))))
        self.assertIsNone(b.answer(D.parse(raw_request(mtype=4))))

    def test_the_client_lock_answers_only_the_named_mac(self):
        b = D.Brain(self.cfg(), only_mac=MAC)
        self.assertIsNone(b.answer(D.parse(raw_request(mac=bytes.fromhex("020000000001")))))
        self.assertIsNotNone(b.answer(D.parse(raw_request())))

    def test_a_lease_that_ran_out_is_free_again(self):
        t = [100.0]
        b = D.Brain(self.cfg(), clock=lambda: t[0])
        b.answer(D.parse(raw_request()))
        other = bytes.fromhex("020000000001")
        self.assertIsNone(b.answer(D.parse(raw_request(mac=other))))
        t[0] += 601
        self.assertIsNotNone(b.answer(D.parse(raw_request(mac=other))))


class Loopback(unittest.TestCase):
    def test_a_discover_over_udp_gets_an_offer(self):
        cfg = D.Config(server_ip="127.0.0.1", lease_ip="127.0.0.9", netmask="255.255.255.0", lease_secs=600, boot_file=None, allow_loopback=True)
        client = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        client.bind(("127.0.0.1", 0))
        client.settimeout(3)
        srv = D.Server(cfg, bind="127.0.0.1", port=0, reply_to=("127.0.0.1", client.getsockname()[1]))
        t = threading.Thread(target=srv.serve_forever, daemon=True)
        t.start()
        try:
            client.sendto(raw_request(), ("127.0.0.1", srv.port))
            data, _ = client.recvfrom(1500)
            self.assertEqual(D.options_of(data)[53], bytes([D.OFFER]))
            self.assertEqual(data[16:20], socket.inet_aton("127.0.0.9"))
            client.sendto(b"garbage", ("127.0.0.1", srv.port))  # must not kill the loop
            client.sendto(raw_request(mtype=3, requested="127.0.0.9", server_id="127.0.0.1"), ("127.0.0.1", srv.port))
            data, _ = client.recvfrom(1500)
            self.assertEqual(D.options_of(data)[53], bytes([D.ACK]))
            self.assertTrue(any("ACK" in line for line in srv.log_lines))
        finally:
            srv.stop()
            t.join(3)
            client.close()

    def test_the_server_will_not_bind_every_interface(self):
        cfg = D.Config(server_ip="10.0.0.2", lease_ip="10.0.0.9", netmask="255.255.255.0", lease_secs=600, boot_file=None)
        with self.assertRaises(ValueError):
            D.Server(cfg, bind="0.0.0.0")


if __name__ == "__main__":
    unittest.main()
