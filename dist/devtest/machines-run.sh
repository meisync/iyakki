#!/bin/sh
# machines-run.sh: the run kit of the real two-machine test of the Machines switcher (F-FLEET-23).
# A thin wrapper of machines-run.py (see its top for what the kit does and what it never does).
# Without --go it only prints the checklist; with --go it talks to the two paired devices (default: macmini-disk = master, lenovo-ssd = host).
#   dist/devtest/machines-run.sh                      print the checklist
#   dist/devtest/machines-run.sh --go                 run it (the owner's go-ahead is needed; both computers on the same build)
#   dist/devtest/machines-run.sh --go --steps 2,6     only some steps (step 1 always runs first)
exec python3 "$(dirname "$0")/machines-run.py" "$@"
