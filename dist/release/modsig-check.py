#!/usr/bin/env python3
"""Module signature check (KI-3944): every kernel module under DIR/lib/modules must carry a signature (the kernel's sign-file format: module bytes,
signature, a 12-byte module_signature struct whose last four bytes are the signature length (big endian), then "~Module signature appended~\\n").
Secure Boot locks the kernel down and refuses unsigned modules. Prints the signer (issuer and serial of the PKCS#7 signature, read with openssl) of
the signed ones; with --cert FILE every signature must come from that certificate's serial and issuer (the enrolled public certificate).
  modsig-check.py [--cert CERT] DIR      exit 0 all signed (and matching), 1 unsigned or foreign, 2 bad use / nothing to check
"""
import os
import re
import subprocess
import sys

MARK = b"~Module signature appended~\n"


def trailer(path):
    """(signed, sig_der_or_None) for one module file."""
    size = os.path.getsize(path)
    if size < 40:
        return False, None
    with open(path, "rb") as f:
        f.seek(size - len(MARK))
        if f.read(len(MARK)) != MARK:
            return False, None
        f.seek(size - len(MARK) - 12)
        t = f.read(12)
        n = int.from_bytes(t[8:], "big")
        if n <= 0 or n + 12 + len(MARK) > size:
            return False, None
        f.seek(size - len(MARK) - 12 - n - t[3] - t[4])
        raw = f.read(n + t[3] + t[4])
        return True, raw[t[3] + t[4]:]


def signer(der):
    r = subprocess.run(["openssl", "cms", "-cmsout", "-inform", "DER", "-print"], input=der, capture_output=True)
    text = r.stdout.decode("latin-1")
    ser = re.search(r"serialNumber:\s*0x([0-9A-Fa-f]+)", text)
    iss = re.search(r"issuer:\s*(.+)", text)
    return (ser.group(1).upper().lstrip("0") if ser else "?", iss.group(1).strip() if iss else "?")


def cert_id(path):
    for form in ("PEM", "DER"):
        r = subprocess.run(["openssl", "x509", "-inform", form, "-in", path, "-noout", "-serial", "-issuer"], capture_output=True, text=True)
        if r.returncode == 0:
            ser = re.search(r"serial=([0-9A-Fa-f]+)", r.stdout).group(1).upper().lstrip("0")
            iss = re.search(r"issuer=\s*(.+)", r.stdout).group(1).strip()
            return ser, iss
    sys.exit("modsig-check: cannot read the certificate %s" % path)


def main(argv):
    cert = None
    if argv[:1] == ["--cert"] and len(argv) >= 3:
        cert, argv = argv[1], argv[2:]
    if len(argv) != 1 or not os.path.isdir(argv[0]):
        print(__doc__, file=sys.stderr)
        return 2
    mods = []
    for d, _, fs in os.walk(os.path.join(argv[0], "lib/modules")):
        mods += [os.path.join(d, f) for f in fs if re.search(r"\.ko(\.(xz|zst|gz))?$", f)]
    mods.sort()
    if not mods:
        print("modsig-check: FAIL no kernel module found under lib/modules")
        return 2
    unsigned, signers = [], {}
    for m in mods:
        ok, der = trailer(m)
        if not ok:
            unsigned.append(os.path.relpath(m, argv[0]))
        else:
            signers.setdefault(signer(der), []).append(m)
    rc = 0
    if unsigned:
        rc = 1
        print("modsig-check: FAIL %d of %d modules carry no signature (Secure Boot refuses them), first: %s" % (len(unsigned), len(mods), ", ".join(unsigned[:5])))
    for (ser, iss), ms in sorted(signers.items()):
        print("modsig-check: %d module(s) signed by issuer=%s serial=%s" % (len(ms), iss, ser))
    if cert:
        want = cert_id(cert)
        for k in signers:
            if k != want:
                rc = 1
                print("modsig-check: FAIL %d module(s) are signed by serial=%s, not by the enrolled certificate (serial=%s)" % (len(signers[k]), k[0], want[0]))
        if not signers and not unsigned:
            rc = 1
    if rc == 0:
        print("modsig-check: ok %d modules, all signed" % len(mods))
    return rc


sys.exit(main(sys.argv[1:]))
