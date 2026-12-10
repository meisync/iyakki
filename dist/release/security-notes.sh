#!/bin/sh
# Prints the "## Security check" section of the release notes (owner decision 2026-12-09: on every release, run the security check, say which crates
# were bumped and which advisories remain). Needs cargo-deny and the git history of the previous release tag. Exit 2 and a message on stderr when the
# check could not run (stage-release.sh then stops; a release is never staged with a made-up security section).
#   sh dist/release/security-notes.sh [--current-tag vX.Y.Z-label] [--since-tag TAG] [--json-file FILE ...] [ROOT]
exec python3 -I "$(dirname "$0")/advisory-check.py" notes "$@"
