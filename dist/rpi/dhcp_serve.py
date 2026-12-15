#!/usr/bin/env python3
"""A tiny DHCP responder for a direct cable between the developer PC and a Raspberry Pi 5 (F-SDK-2423). python3 standard library only.

ONE lease, to ONE client at a time, on ONE interface address. It answers DISCOVER with an OFFER and REQUEST with an ACK (or a NAK for
another address), sets `siaddr` (next-server) and option 66 (TFTP server name) to the PC, and echoes the vendor class so the Pi firmware
accepts the answer. It gives no router and no DNS: the Pi needs only the address and the TFTP server. LAB NETWORK ONLY: DHCP has no
authentication; never run it on a network that has a real DHCP server.

  dhcp_serve.py --bind PC_IPV4 --lease-ip IPV4 [--netmask 255.255.255.0] [--lease-secs 600] [--boot-file NAME] [--only-mac AA:BB:..]
                [--port 67]

UDP port 67 needs root (`sudo`), and the interface must already have the PC address (a fixed address on the cable). Replies are
broadcast to 255.255.255.255:68 (the client has no address yet). Every packet is logged on stderr. Exit 0 on SIGINT/SIGTERM.

The packet code (`parse`, `build_reply`, `options_of`) and the lease logic (`Brain`) are pure and tested with hand-built bytes;
`Server` is the thin socket loop (loopback-tested). To remove: delete this file and `test_dhcp_serve.py`.
"""
import argparse
import ipaddress
import logging
import re
import select
import signal
import socket
import struct
import sys
import time

DISCOVER, OFFER, REQUEST, DECLINE, ACK, NAK, RELEASE, INFORM = 1, 2, 3, 4, 5, 6, 7, 8
COOKIE = b"\x63\x82\x53\x63"
MAX_PACKET = 1500
log = logging.getLogger("dhcp")
NAMES = {DISCOVER: "DISCOVER", OFFER: "OFFER", REQUEST: "REQUEST", DECLINE: "DECLINE", ACK: "ACK", NAK: "NAK", RELEASE: "RELEASE", INFORM: "INFORM"}


class Refused(Exception):
    """A packet that is not a well-formed client message."""


class Request:
    """The fields of a client packet that the responder uses."""

    def __init__(self, op, xid, mac, flags, ciaddr, msg_type, requested_ip, server_id, vendor_class, giaddr):
        self.op, self.xid, self.mac, self.flags, self.ciaddr = op, xid, mac, flags, ciaddr
        self.msg_type, self.requested_ip, self.server_id, self.vendor_class, self.giaddr = msg_type, requested_ip, server_id, vendor_class, giaddr

    @property
    def broadcast(self):
        return bool(self.flags & 0x8000)


def options_of(packet):
    """The options of a packet as {code: bytes}, read after the magic cookie. Raises Refused on a bad cookie or a cut option."""
    if len(packet) < 241 or packet[236:240] != COOKIE:
        raise Refused("no DHCP magic cookie")
    out, i = {}, 240
    while i < len(packet):
        code = packet[i]
        if code == 255:
            return out
        if code == 0:
            i += 1
            continue
        if i + 1 >= len(packet) or i + 2 + packet[i + 1] > len(packet):
            raise Refused("an option runs past the end of the packet")
        out[code] = packet[i + 2:i + 2 + packet[i + 1]]
        i += 2 + packet[i + 1]
    raise Refused("the options have no end marker")


def parse(packet):
    """Decodes a BOOTREQUEST (Ethernet, 6-byte hardware address). Raises Refused on anything else."""
    if len(packet) < 241:
        raise Refused("packet too short")
    if len(packet) > MAX_PACKET:
        raise Refused("packet too long")
    op, htype, hlen = packet[0], packet[1], packet[2]
    if op != 1:
        raise Refused("not a BOOTREQUEST")
    if htype != 1 or hlen != 6:
        raise Refused("only Ethernet clients are served")
    xid = struct.unpack("!I", packet[4:8])[0]
    flags = struct.unpack("!H", packet[10:12])[0]
    opts = options_of(packet)
    if 53 not in opts or len(opts[53]) != 1:
        raise Refused("no message type")
    ip = lambda b: socket.inet_ntoa(b) if len(b) == 4 else None  # noqa: E731
    return Request(op, xid, bytes(packet[28:34]), flags, socket.inet_ntoa(packet[12:16]), opts[53][0],
                   ip(opts.get(50, b"")), ip(opts.get(54, b"")), opts.get(60), socket.inet_ntoa(packet[24:28]))


class Config:
    """What is served. Validated at once: a wrong value raises ValueError before a socket exists."""

    def __init__(self, server_ip, lease_ip, netmask="255.255.255.0", lease_secs=600, boot_file=None, allow_loopback=False):
        try:
            s, l = ipaddress.IPv4Address(server_ip), ipaddress.IPv4Address(lease_ip)
            nm = ipaddress.IPv4Address(netmask)
        except ValueError as e:
            raise ValueError(f"bad address: {e}")
        for name, a in (("server address", s), ("lease address", l)):
            if a.is_unspecified or a.is_multicast or a == ipaddress.IPv4Address("255.255.255.255"):
                raise ValueError(f"the {name} {a} cannot be used")
            if not allow_loopback and a.is_loopback:
                raise ValueError(f"the {name} {a} is a loopback address")
            if not allow_loopback and not (a.is_private or a.is_link_local):
                raise ValueError(f"the {name} {a} is public: this responder is for a private lab cable only")
        if s == l:
            raise ValueError("the lease address is the PC's own address")
        bits = bin(int(nm))[2:].zfill(32)
        if "01" in bits or bits == "0" * 32:
            raise ValueError(f"the netmask {netmask} is not a netmask")
        if ipaddress.ip_network(f"{s}/{netmask}", strict=False) != ipaddress.ip_network(f"{l}/{netmask}", strict=False):
            raise ValueError("the lease address is not in the PC's subnet")
        if not 30 <= int(lease_secs) <= 86400:
            raise ValueError("lease seconds must be 30 to 86400")
        if boot_file is not None and not re.fullmatch(r"[A-Za-z0-9._-][A-Za-z0-9._/-]{0,127}", boot_file) or (boot_file and ".." in boot_file):
            raise ValueError("the boot file name holds a character outside letters, digits and . _ - / or has ..")
        self.server_ip, self.lease_ip, self.netmask, self.lease_secs, self.boot_file = str(s), str(l), str(nm), int(lease_secs), boot_file


def build_reply(req, msg_type, cfg):
    """The BOOTREPLY for `req`. OFFER and ACK carry the lease address; a NAK carries none. Always: server id (54), vendor class echoed (60)
    when the client sent one, and for OFFER/ACK also the lease time, the netmask, option 66 (the PC as text) and, if configured, 67."""
    yiaddr = socket.inet_aton(cfg.lease_ip) if msg_type in (OFFER, ACK) else b"\0\0\0\0"
    siaddr = socket.inet_aton(cfg.server_ip) if msg_type in (OFFER, ACK) else b"\0\0\0\0"
    fname = (cfg.boot_file or "").encode().ljust(128, b"\0") if msg_type in (OFFER, ACK) else b"\0" * 128
    head = struct.pack("!BBBBIHH", 2, 1, 6, 0, req.xid, 0, req.flags & 0x8000) + socket.inet_aton("0.0.0.0") + yiaddr + siaddr
    head += socket.inet_aton(req.giaddr) + req.mac + b"\0" * 10 + b"\0" * 64 + fname + COOKIE
    o = bytes([53, 1, msg_type]) + bytes([54, 4]) + socket.inet_aton(cfg.server_ip)
    if req.vendor_class:
        o += bytes([60, len(req.vendor_class)]) + req.vendor_class
    if msg_type in (OFFER, ACK):
        o += bytes([51, 4]) + struct.pack("!I", cfg.lease_secs) + bytes([1, 4]) + socket.inet_aton(cfg.netmask)
        host = cfg.server_ip.encode()
        o += bytes([66, len(host)]) + host
        if cfg.boot_file:
            b = cfg.boot_file.encode()
            o += bytes([67, len(b)]) + b
    return head + o + b"\xff"


class Brain:
    """The lease logic: pure, with an injectable clock. One lease; the first client to DISCOVER holds it until its lease runs out or
    it RELEASEs; a second client is not answered (silence, not a NAK, so it is not disturbed)."""

    def __init__(self, cfg, only_mac=None, clock=time.monotonic):
        self.cfg, self.only_mac, self.clock = cfg, only_mac, clock
        self.holder, self.expires = None, 0.0

    def _free_for(self, mac):
        if self.holder is not None and self.clock() >= self.expires:
            self.holder = None
        return self.holder in (None, mac)

    def answer(self, req):
        """The reply bytes, or None for 'say nothing'."""
        if self.only_mac is not None and req.mac != self.only_mac:
            return None
        if req.msg_type == RELEASE:
            if req.mac == self.holder:
                self.holder = None
            return None
        if req.msg_type == DISCOVER:
            if not self._free_for(req.mac):
                return None
            self.holder, self.expires = req.mac, self.clock() + self.cfg.lease_secs
            return build_reply(req, OFFER, self.cfg)
        if req.msg_type == REQUEST:
            if req.server_id is not None and req.server_id != self.cfg.server_ip:
                return None  # the client chose another server
            if not self._free_for(req.mac):
                return None
            want = req.requested_ip or (req.ciaddr if req.ciaddr != "0.0.0.0" else None)
            if want != self.cfg.lease_ip:
                return build_reply(req, NAK, self.cfg)
            self.holder, self.expires = req.mac, self.clock() + self.cfg.lease_secs
            return build_reply(req, ACK, self.cfg)
        return None  # DECLINE, INFORM and anything else: not served


def fmt_mac(m):
    return ":".join("%02x" % b for b in m)


class Server:
    """The socket loop. `port=0` picks a free port (tests); `reply_to` replaces the broadcast destination (tests)."""

    def __init__(self, cfg, bind, port=67, only_mac=None, reply_to=("255.255.255.255", 68)):
        if bind in ("0.0.0.0", ""):
            raise ValueError("--bind must be one interface address, never 0.0.0.0")
        self.brain, self.reply_to, self.log_lines = Brain(cfg, only_mac), reply_to, []
        self.sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        self.sock.setsockopt(socket.SOL_SOCKET, socket.SO_BROADCAST, 1)
        self.sock.bind((bind, port))
        self.port = self.sock.getsockname()[1]
        self._stop = False

    def _note(self, text):
        self.log_lines.append(text)
        log.info("%s", text)

    def stop(self):
        self._stop = True

    def serve_forever(self):
        while not self._stop:
            if not select.select([self.sock], [], [], 0.2)[0]:
                continue
            try:
                data, src = self.sock.recvfrom(2048)
            except OSError:
                continue
            try:
                req = parse(data)
            except Refused as e:
                self._note(f"{src[0]}: ignored a packet ({e})")
                continue
            reply = self.brain.answer(req)
            if reply is None:
                self._note(f"{fmt_mac(req.mac)}: {NAMES.get(req.msg_type, req.msg_type)} (no answer)")
                continue
            kind = reply[240 + 2] if reply[240] == 53 else 0
            self._note(f"{fmt_mac(req.mac)}: {NAMES.get(req.msg_type, req.msg_type)} -> {NAMES.get(kind, kind)}")
            try:
                self.sock.sendto(reply, self.reply_to)
            except OSError as e:
                self._note(f"send failed: {e}")
        self.sock.close()


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--bind", required=True)
    ap.add_argument("--lease-ip", required=True)
    ap.add_argument("--netmask", default="255.255.255.0")
    ap.add_argument("--lease-secs", type=int, default=600)
    ap.add_argument("--boot-file")
    ap.add_argument("--only-mac")
    ap.add_argument("--port", type=int, default=67)
    a = ap.parse_args(argv)
    logging.basicConfig(level=logging.INFO, stream=sys.stderr, format="dhcp: %(message)s")
    try:
        only = None
        if a.only_mac:
            if not re.fullmatch(r"([0-9a-fA-F]{2}:){5}[0-9a-fA-F]{2}", a.only_mac):
                raise ValueError("--only-mac must look like aa:bb:cc:dd:ee:ff")
            only = bytes.fromhex(a.only_mac.replace(":", ""))
        srv = Server(Config(a.bind, a.lease_ip, a.netmask, a.lease_secs, a.boot_file), a.bind, a.port, only)
    except (ValueError, OSError) as e:
        print("dhcp_serve:", e, file=sys.stderr)
        return 1
    signal.signal(signal.SIGTERM, lambda *_: srv.stop())
    signal.signal(signal.SIGINT, lambda *_: srv.stop())
    log.info("serving %s to one client from %s (next-server %s)", a.lease_ip, a.bind, a.bind)
    srv.serve_forever()
    return 0


if __name__ == "__main__":
    sys.exit(main())
