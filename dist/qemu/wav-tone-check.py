#!/usr/bin/env python3
"""Is a tone in a WAV file that QEMU's sound card wrote (16-bit PCM)?

    wav-tone-check.py FILE HERTZ SECONDS

Reads the samples (QEMU does not finish the header when it is stopped, so the sizes in the header are not trusted), takes the first
channel, and checks three things: the sound lasts at least 80 % of SECONDS above a quarter of its own peak, its peak is at least 10 % of
full scale (a muted or 48 dB quiet card fails), and its pitch, counted by zero crossings over the loud part, is within 3 % of HERTZ.
Prints what it measured. Exit 0: all three hold. Exit 1: one does not. Exit 2: usage or an unreadable file.
"""
import struct, sys


def measure(data, want_hz):
    if len(data) < 44 or data[:4] != b"RIFF" or data[8:12] != b"WAVE":
        return None
    i, rate, channels, bits, body = 12, 0, 0, 0, b""
    while i + 8 <= len(data):
        tag, size = data[i:i + 4], struct.unpack("<I", data[i + 4:i + 8])[0]
        if tag == b"fmt ":
            _, channels, rate, _, _, bits = struct.unpack("<HHIIHH", data[i + 8:i + 24])
        if tag == b"data":
            body = data[i + 8:]  # to the end of the file: the size may be 0 in an unfinished file
            break
        i += 8 + size + (size & 1)
    if bits != 16 or not rate or not channels:
        return None
    frame = 2 * channels
    n = len(body) // frame
    first = [struct.unpack_from("<h", body, k * frame)[0] for k in range(n)]
    peak = max((abs(v) for v in first), default=0)
    if peak == 0:
        return {"rate": rate, "channels": channels, "seconds": n / rate, "peak": 0.0, "loud_seconds": 0.0, "hertz": 0.0}
    # loud part: blocks of 20 ms whose own peak is over a quarter of the file's
    block = max(1, rate // 50)
    loud = [b for b in range(n // block) if max(abs(v) for v in first[b * block:(b + 1) * block]) > peak / 4]
    crossings = 0
    for b in loud:
        seg = first[b * block:(b + 1) * block + 1]
        crossings += sum(1 for x, y in zip(seg, seg[1:]) if x < 0 <= y)
    loud_s = len(loud) * block / rate
    return {"rate": rate, "channels": channels, "seconds": n / rate, "peak": peak / 32768.0, "loud_seconds": loud_s, "hertz": crossings / loud_s if loud_s else 0.0}


def verdict(m, want_hz, want_s):
    bad = []
    if m["loud_seconds"] < want_s * 0.8:
        bad.append("the sound lasts %.1f s, wanted at least %.1f" % (m["loud_seconds"], want_s * 0.8))
    if m["peak"] < 0.10:
        bad.append("the peak is %.3f of full scale, wanted at least 0.10" % m["peak"])
    if abs(m["hertz"] - want_hz) > want_hz * 0.03:
        bad.append("the pitch is %.1f Hz, wanted %.0f" % (m["hertz"], want_hz))
    return bad


def main(argv):
    if len(argv) != 4:
        print(__doc__)
        return 2
    try:
        data = open(argv[1], "rb").read()
        want_hz, want_s = float(argv[2]), float(argv[3])
    except (OSError, ValueError) as e:
        print("wav-tone-check: %s" % e)
        return 2
    m = measure(data, want_hz)
    if m is None:
        print("wav-tone-check: %s is not a 16-bit WAV file" % argv[1])
        return 2
    print("played: %d Hz, %d channel(s), %.1f s in the file, loud for %.1f s, peak %.3f of full scale, pitch %.1f Hz" % (m["rate"], m["channels"], m["seconds"], m["loud_seconds"], m["peak"], m["hertz"]))
    bad = verdict(m, want_hz, want_s)
    for b in bad:
        print("FAIL: " + b)
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
