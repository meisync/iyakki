#!/usr/bin/env python3
"""The ratchet of direct port calls in the SDK apps (owner 2026-12-20: a press that calls a port on the thread that draws holds the mouse).

Counts, for every crate crates/iyakki-app-*, the places in its product source (src/, files whose name does not end in tests.rs) that call the
app's port directly (`self.port.` or `self.desk.`). The numbers are kept in docs/development/ui-port-call-sites.txt; the test
`iyakki-ui-sdk::portcalls_tests::no_app_gains_a_direct_port_call` counts the same way and fails when a crate has MORE than its line says.
A new call belongs in a job (`iyakki_ui_sdk::jobs`); when one is truly quick and needed, raise the line by hand and say why in the commit.

  python3 dist/features/ui-port-calls.py            # compare, exit 1 when a crate has more than its line
  python3 dist/features/ui-port-calls.py --write    # write the file from the source (after calls were REMOVED, or at a merge)
"""
import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
LIST = ROOT / "docs/development/ui-port-call-sites.txt"
NEEDLES = ("self.port.", "self.desk.")


def count():
    out = {}
    for crate in sorted((ROOT / "crates").glob("iyakki-app-*")):
        src = crate / "src"
        if not src.is_dir():
            continue
        n = 0
        for f in sorted(src.rglob("*.rs")):
            if f.name.endswith("tests.rs"):
                continue
            text = f.read_text(encoding="utf-8", errors="replace")
            n += sum(text.count(x) for x in NEEDLES)
        out[crate.name] = n
    return out


def kept():
    out = {}
    for line in LIST.read_text().splitlines():
        line = line.strip()
        if line and not line.startswith("#"):
            name, n = line.split()
            out[name] = int(n)
    return out


def main():
    now = count()
    if "--write" in sys.argv:
        head = "# crate and its number of direct port calls (self.port. / self.desk.) in product source; see dist/features/ui-port-calls.py\n# a number may only fall; total {}\n".format(sum(now.values()))
        LIST.write_text(head + "".join("{} {}\n".format(k, v) for k, v in now.items()))
        print("wrote", LIST, "total", sum(now.values()))
        return 0
    old = kept()
    bad = [(k, old.get(k, 0), v) for k, v in now.items() if v > old.get(k, 0)]
    for k, was, v in bad:
        print("{}: {} direct port calls, the list allows {}".format(k, v, was))
    lower = [(k, old[k], v) for k, v in now.items() if k in old and v < old[k]]
    for k, was, v in lower:
        print("note: {} fell from {} to {}: lower its line (--write)".format(k, was, v))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
