#!/usr/bin/env python3
"""Pi 5 EEPROM set-up for network boot (F-SDK-2422): the `boot.conf` generator and the pure checks. python3 standard library only.

What this file does NOT do: it never writes an EEPROM, never touches a card and holds no Raspberry Pi file. The vendor's tools
(`rpi-eeprom-config`, `rpi-eeprom-digest`) and the release files (`pieeprom-<date>.bin`, `recovery.bin`) are fetched by the PERSON
from the vendor's repository (`recipe` prints what to fetch and the commands); `build` only runs the vendor's own tools from the
folders the person names, on the PC, to make `pieeprom.upd`, `pieeprom.sig` and `recovery.bin` in an output folder. The person then
copies that folder to a spare FAT32 card and powers the Pi from it: the person writes the EEPROM, not IYAKKI.

  pi5_eeprom.py conf   --tftp-ip IPV4 [--order netfirst|sdfirst|http|0xHEX] [--dhcp-timeout MS] [--file-timeout MS]
                       [--http-host HOST] [--http-path PATH] [--no-uart]          prints boot.conf (after the checks)
  pi5_eeprom.py check  boot.conf                                                   checks a file, exit 0 or 1
  pi5_eeprom.py recipe                                                              prints the person's steps and the way back
  pi5_eeprom.py build  --conf boot.conf --tool-dir DIR --release DIR --out DIR      runs the vendor tools (no network access)

To remove: delete this file and `test_pi5_eeprom.py`; nothing else refers to them but the row notes.
"""
import argparse
import ipaddress
import os
import re
import shutil
import subprocess
import sys

# One digit per boot mode, read RIGHT TO LEFT (the rightmost digit is tried first). Source: the Raspberry Pi bootloader
# configuration documentation. 0x5 (BCM-USB-MSD) does not exist on a Pi 5 and 0x3 (RPIBOOT) is a USB device-mode step: both refused.
MODES = {"1": "SD", "2": "NETWORK", "4": "USB-MSD", "6": "NVME", "7": "HTTP", "e": "STOP", "f": "RESTART"}
NAMED_ORDERS = {
    "netfirst": 0xF12,  # network, then the SD card, then again: a Pi on the lab net netboots and falls back to the card
    "sdfirst": 0xF21,  # SD card first: the Pi keeps booting its IYAKKI card, and netboots only when the card has none
    "http": 0xF127,  # tried right to left: HTTP boot (7), network (2), the card (1), restart (F); see F-SDK-2425
}
# the factory order of a Pi 5, read from the serial log of 2026-11-24: SD, NVMe, USB, restart. The way back.
FACTORY_ORDER = 0xF461
KEYS = ("BOOT_UART", "BOOT_ORDER", "TFTP_IP", "NET_BOOT_MAX_RETRIES", "DHCP_TIMEOUT", "TFTP_FILE_TIMEOUT", "HTTP_HOST", "HTTP_PATH")
HOST_RE = re.compile(r"^[A-Za-z0-9]([A-Za-z0-9.-]{0,251}[A-Za-z0-9])?$")
PATH_RE = re.compile(r"^[A-Za-z0-9._/-]{1,128}$")


def order_digits(value):
    """The digits of a BOOT_ORDER in the order they are TRIED (right to left): 0xf12 -> ['2', '1', 'f'].
    Raises ValueError on anything that is not 0x followed by 1 to 8 hex digits."""
    v = str(value).strip().lower()
    if not re.fullmatch(r"0x[0-9a-f]{1,8}", v):
        raise ValueError("BOOT_ORDER must be 0x followed by 1 to 8 hex digits, e.g. 0xf12")
    return list(reversed(v[2:]))


def order_digits_safe(v):
    try:
        return order_digits(v)
    except ValueError:
        return []


def check_order(value):
    """Problems (empty list = fine) of a BOOT_ORDER. Rules from the plan's 'risk of a wrong order' section: the list ends with the
    restart digit f (or stop e), names only digits a Pi 5 knows, lists a mode once, and keeps the SD card (1) in any order that uses
    the network so an IYAKKI card still boots when no server answers."""
    try:
        d = order_digits(value)
    except ValueError as e:
        return [str(e)]
    problems = []
    for c in d:
        if c not in MODES:
            known = ", ".join(k + "=" + v for k, v in MODES.items())
            problems.append(f"digit {c} is not a boot mode a Pi 5 has (known: {known}); 0x5 does not exist on a Pi 5")
    if d[-1] not in ("f", "e"):
        problems.append("the order must end with f (restart the list) or e (stop); without it the Pi runs off the end of the list")
    if "f" in d[:-1]:
        problems.append("f may appear only once, as the last digit tried")
    modes = [c for c in d if c in "124567"]
    if len(modes) != len(set(modes)):
        problems.append("a boot mode is listed twice")
    if ("2" in d or "7" in d) and "1" not in d:
        problems.append("a network order without the SD card (digit 1) leaves no way to boot the card when the server is away: keep 1 as a later digit (0xf12)")
    if not modes:
        problems.append("the order names no boot mode")
    return problems


def check_ip(v):
    try:
        ip = ipaddress.IPv4Address(v)
    except ValueError:
        return [f"TFTP_IP {v!r} is not an IPv4 address"]
    if ip.is_unspecified or ip.is_multicast or ip.is_loopback or ip == ipaddress.IPv4Address("255.255.255.255"):
        return [f"TFTP_IP {v} cannot be a server address"]
    if not (ip.is_private or ip.is_link_local):
        return [f"TFTP_IP {v} is a public address: a netboot is for a private lab segment only (plan, Security)"]
    return []


def check_ms(k, v, lo, hi):
    if not re.fullmatch(r"[0-9]{1,7}", v) or not lo <= int(v) <= hi:
        return [f"{k} must be {lo} to {hi} milliseconds"]
    return []


def check_conf(text):
    """Parses a boot.conf text and returns (settings dict, problems list). Unknown keys, repeated keys and bad values are problems."""
    cfg, problems = {}, []
    for n, raw in enumerate(text.splitlines(), 1):
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        if line.startswith("["):
            if line != "[all]":
                problems.append(f"line {n}: only the [all] section is used here, not {line}")
            continue
        if "=" not in line:
            problems.append(f"line {n}: not a KEY=VALUE line")
            continue
        k, v = (x.strip() for x in line.split("=", 1))
        if k not in KEYS:
            problems.append(f"line {n}: key {k} is not one this tool writes ({', '.join(KEYS)})")
            continue
        if k in cfg:
            problems.append(f"line {n}: {k} appears twice")
        cfg[k] = v
    digits = order_digits_safe(cfg.get("BOOT_ORDER", ""))
    if "BOOT_ORDER" not in cfg:
        problems.append("BOOT_ORDER is missing")
    else:
        problems += check_order(cfg["BOOT_ORDER"])
    if "TFTP_IP" in cfg:
        problems += check_ip(cfg["TFTP_IP"])
    elif "2" in digits:
        problems.append("the order uses the network but TFTP_IP is missing: the Pi would take the server address of the DHCP reply (set TFTP_IP for a lab net)")
    for k in ("DHCP_TIMEOUT", "TFTP_FILE_TIMEOUT"):
        if k in cfg:
            problems += check_ms(k, cfg[k], 1000, 120000)
    if "NET_BOOT_MAX_RETRIES" in cfg and not re.fullmatch(r"-1|[0-9]{1,3}", cfg["NET_BOOT_MAX_RETRIES"]):
        problems.append("NET_BOOT_MAX_RETRIES must be -1 (forever) or 0 to 999")
    if "BOOT_UART" in cfg and cfg["BOOT_UART"] not in ("0", "1"):
        problems.append("BOOT_UART must be 0 or 1")
    if "HTTP_HOST" in cfg and not HOST_RE.fullmatch(cfg["HTTP_HOST"]):
        problems.append("HTTP_HOST is not a host name or address")
    if "HTTP_PATH" in cfg and not PATH_RE.fullmatch(cfg["HTTP_PATH"]):
        problems.append("HTTP_PATH holds a character outside letters, digits and . _ / -")
    if "7" in digits and "HTTP_HOST" not in cfg:
        problems.append("the order uses HTTP boot (digit 7) but HTTP_HOST is missing: the Pi would fetch from Raspberry Pi's own server")
    return cfg, problems


def make_conf(tftp_ip=None, order="netfirst", dhcp_timeout=10000, file_timeout=10000, http_host=None, http_path=None, uart=True):
    """boot.conf text for the lab (plan section 1). Raises ValueError listing every problem; nothing is written."""
    n = NAMED_ORDERS.get(order)
    value = "0x%x" % n if n is not None else str(order)
    lines = ["[all]"]
    if uart:
        lines.append("BOOT_UART=1")
    lines.append(f"BOOT_ORDER={value}")
    if tftp_ip:
        lines.append(f"TFTP_IP={tftp_ip}")
    lines += ["NET_BOOT_MAX_RETRIES=0", f"DHCP_TIMEOUT={dhcp_timeout}", f"TFTP_FILE_TIMEOUT={file_timeout}"]
    if http_host:
        lines.append(f"HTTP_HOST={http_host}")
    if http_path:
        lines.append(f"HTTP_PATH={http_path}")
    text = "\n".join(lines) + "\n"
    _, problems = check_conf(text)
    if problems:
        raise ValueError("; ".join(problems))
    return text


def recipe():
    return """Pi 5 EEPROM for network boot (the person does this; IYAKKI writes no EEPROM and ships no Raspberry Pi file).
0. FIRST write down the old setting. On a Pi that runs an OS: `rpi-eeprom-config > boot.conf.before`.
   Without an OS the factory order is 0xf461 (SD, NVMe, USB, restart): the way back is a boot.conf with BOOT_ORDER=0xf461.
1. Fetch from the vendor (click, not shipped): the rpi-eeprom repository at a tag you choose (scripts rpi-eeprom-config and
   rpi-eeprom-digest, and firmware-2712/default/pieeprom-<date>.bin and recovery.bin). Read their licence first.
2. python3 dist/rpi/pi5_eeprom.py conf --tftp-ip <PC address> > boot.conf
3. python3 dist/rpi/pi5_eeprom.py build --conf boot.conf --tool-dir <rpi-eeprom checkout> --release <folder with pieeprom-*.bin and recovery.bin> --out <new folder>
4. Copy the out folder's files to the ROOT of a spare FAT32 card (not the IYAKKI card), put it in the Pi 5, power on, wait for the green
   screen (or read the serial log), remove the card. The Pi now follows the new order.
Way back: the same steps with `conf --order 0xf461` (the factory order) and no TFTP_IP, or Raspberry Pi Imager's Bootloader utility image.
The ROM reads recovery.bin from the SD card BEFORE the EEPROM, so a wrong order never bricks the Pi.
One value per power-up when something is being found out; keep SD (digit 1) as a later digit so the IYAKKI card still boots.
"""


def build(conf_path, tool_dir, release_dir, out_dir, run=subprocess.run):
    """Runs the vendor's rpi-eeprom-config and rpi-eeprom-digest from the folders the person names. Returns the files made.
    Refuses a conf with problems, a missing tool or release file, and an output folder that already holds files. No network access."""
    with open(conf_path, encoding="utf-8") as f:
        text = f.read()
    _, problems = check_conf(text)
    if problems:
        raise ValueError("the boot.conf has problems: " + "; ".join(problems))
    cfgtool, digest = (os.path.join(tool_dir, n) for n in ("rpi-eeprom-config", "rpi-eeprom-digest"))
    for t in (cfgtool, digest):
        if not os.path.isfile(t):
            raise FileNotFoundError(f"{t} is missing: fetch the rpi-eeprom repository first (recipe, step 1)")
    bins = sorted(f for f in os.listdir(release_dir) if re.fullmatch(r"pieeprom-[0-9-]+\.bin", f)) if os.path.isdir(release_dir) else []
    if not bins or not os.path.isfile(os.path.join(release_dir, "recovery.bin")):
        raise FileNotFoundError(f"{release_dir} needs pieeprom-<date>.bin and recovery.bin (recipe, step 1)")
    if os.path.isdir(out_dir) and os.listdir(out_dir):
        raise FileExistsError(f"{out_dir} is not empty; nothing was overwritten")
    os.makedirs(out_dir, exist_ok=True)
    upd, sig = os.path.join(out_dir, "pieeprom.upd"), os.path.join(out_dir, "pieeprom.sig")
    run([sys.executable, cfgtool, "--config", conf_path, "--out", upd, os.path.join(release_dir, bins[-1])], check=True)
    run([sys.executable, digest, "-i", upd, "-o", sig], check=True)
    shutil.copyfile(os.path.join(release_dir, "recovery.bin"), os.path.join(out_dir, "recovery.bin"))
    return ["recovery.bin", "pieeprom.upd", "pieeprom.sig"]


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    c = sub.add_parser("conf")
    c.add_argument("--tftp-ip")
    c.add_argument("--order", default="netfirst")
    c.add_argument("--dhcp-timeout", type=int, default=10000)
    c.add_argument("--file-timeout", type=int, default=10000)
    c.add_argument("--http-host")
    c.add_argument("--http-path")
    c.add_argument("--no-uart", action="store_true")
    k = sub.add_parser("check")
    k.add_argument("file")
    sub.add_parser("recipe")
    b = sub.add_parser("build")
    for n in ("--conf", "--tool-dir", "--release", "--out"):
        b.add_argument(n, required=True)
    a = ap.parse_args(argv)
    try:
        if a.cmd == "conf":
            sys.stdout.write(make_conf(a.tftp_ip, a.order, a.dhcp_timeout, a.file_timeout, a.http_host, a.http_path, not a.no_uart))
        elif a.cmd == "check":
            with open(a.file, encoding="utf-8") as f:
                _, problems = check_conf(f.read())
            for p in problems:
                print("problem:", p, file=sys.stderr)
            return 1 if problems else 0
        elif a.cmd == "recipe":
            sys.stdout.write(recipe())
        else:
            for f in build(a.conf, a.tool_dir, a.release, a.out):
                print(os.path.join(a.out, f))
    except (ValueError, OSError, subprocess.CalledProcessError) as e:
        print("pi5_eeprom:", e, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
