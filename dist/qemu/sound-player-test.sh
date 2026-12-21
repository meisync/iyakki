#!/bin/sh
# The built-in sound player on a real kernel and an emulated sound card (F-SND-24, docs/development/AUDIO-PLAYER-DESIGN.md).
#   [CORE=path/to/iyakki] [SECONDS_PLAYED=60] dist/qemu/sound-player-test.sh [build-output-dir]
# Needs: the built image, qemu-system-x86_64 (KVM recommended), python3, cpio (only with CORE).
# The guest (iyakki.selftest=soundplayer iyakki.testsound=SECONDS) plays a 440 Hz tone of 44.1 kHz through the mixer into the kernel's
# playback device of card 0 (Intel HDA, emulated) with NO fallback to aplay, and checks itself: the device opened, the card paced the
# player (no sleeps on the mixer's clock, about one wake-up per period), the card never ran dry, and the mixer thread stayed under its
# processor limit. QEMU writes what the card played to a WAV file; this script then checks that the file holds the tone, loud, for about
# the time asked. PASS = the guest printed RESULT PASS with every check PASS, and the tone is in the file.
# CORE: a core program to test instead of the image's (it is laid over /usr/bin/iyakki in a copy of the RAM disk; the image is not changed).
set -eu
. "$(dirname "$0")/lib.sh"
check_images; need python3
SECS="${SECONDS_PLAYED:-60}"
if [ -n "${CORE:-}" ]; then
  need cpio
  [ -f "$CORE" ] || fail "CORE=$CORE is not a file"
  mkdir -p "$WORK/over/usr/bin" "$WORK/img/images"
  cp "$CORE" "$WORK/over/usr/bin/iyakki"; chmod 755 "$WORK/over/usr/bin/iyakki"
  (cd "$WORK/over" && find . | cpio -o -H newc --owner=0:0 2>/dev/null) > "$WORK/over.cpio"
  python3 - "$OUT/images/rootfs.cpio.zst" "$WORK/over.cpio" "$WORK/img/images/rootfs.cpio.zst" <<'PY'
import sys
a = open(sys.argv[1], "rb").read()
open(sys.argv[3], "wb").write(a + b"\0" * (-len(a) % 4) + open(sys.argv[2], "rb").read())
PY
  ln -s "$OUT/images/bzImage" "$WORK/img/images/bzImage"
  OUT="$WORK/img"
  echo "=== core under test: $CORE"
fi
WAV="$WORK/played.wav"
echo "=== guest: iyakki.selftest=soundplayer, $SECS seconds"
TIMEOUT="${TIMEOUT:-$((SECS + 180))}" boot "$WORK/sound.log" "iyakki.selftest=soundplayer iyakki.testsound=$SECS" \
  -audiodev "wav,id=snd0,path=$WAV" -device intel-hda -device hda-duplex,audiodev=snd0
tr -d '\r' < "$WORK/sound.log" | grep -a "IYAKKI-SELFTEST soundplayer" | sed 's/^/  /' || true
result "$WORK/sound.log" soundplayer
[ -s "$WAV" ] || fail "QEMU wrote no sound file ($WAV)"
python3 "$here/wav-tone-check.py" "$WAV" 440 "$SECS" || fail "the tone is not in what the card played ($WAV)"
echo "PASS (soundplayer)"
