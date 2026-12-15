#!/bin/sh
# Starts the IYAKKI window (macOS, experimental). Data: ~/Library/Application Support/iyakki-dev (IYAKKI_DEV_DIR picks another folder).
d=$(cd "$(dirname "$0")" && pwd)
exec "$d/iyakki-desktop" "$@"
