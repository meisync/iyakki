#!/usr/bin/env python3
"""Every real-image scenario in one chain (core_scenarios, rc4_scenarios, extra_scenarios), one boot:

    python3 all_scenarios.py run OUTDIR --image IMG [--keep]  |  attach OUTDIR [--only ID,ID]  |  list
"""
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import core_scenarios as C  # noqa: E402
import rc4_scenarios  # noqa: E402,F401  (registers its scenarios)
import extra_scenarios  # noqa: E402,F401
import qemu70_scenarios  # noqa: E402,F401
import qemu70b_scenarios  # noqa: E402,F401

if __name__ == "__main__":
    sys.exit(C.main(sys.argv))
