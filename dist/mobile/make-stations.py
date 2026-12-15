#!/usr/bin/env python3
"""Make the phone app's station list from the instance's own (crates/iyakki-tile-api/src/radio_languages.rs), so there is one list.

    python3 dist/mobile/make-stations.py OUT.json

Only stations with an https:// address are taken (the phone app sends nothing unprotected), and the ones the instance marks as needing
its audio add-on by their ending (.aac, .aacp, .m3u8) are kept: the phone's own player decodes AAC and HLS. Output:
[{"lang": "Tamil", "stations": [["Sooriyan FM", "https://..."], ...]}, ...]
"""
import json, os, re, sys

HERE = os.path.dirname(os.path.abspath(__file__))
SRC = os.path.join(HERE, "..", "..", "crates", "iyakki-tile-api", "src", "radio_languages.rs")


def main():
    out, lang = [], None
    for line in open(SRC, encoding="utf-8"):
        m = re.match(r'\s*Language \{ name: "([^"]+)", stations: &\[', line)
        if m:
            lang = {"lang": m.group(1), "stations": []}
            out.append(lang)
            continue
        m = re.match(r'\s*\("((?:[^"\\]|\\.)*)", "((?:[^"\\]|\\.)*)"\),', line)
        if m and lang is not None:
            name, url = (bytes(g, "utf-8").decode("unicode_escape").encode("latin-1").decode("utf-8") if "\\" in g else g for g in m.groups())
            if url.startswith("https://") and not any(c in url for c in ' "<>\\'):
                lang["stations"].append([name, url])
    out = [l for l in out if l["stations"]]
    if not out:
        sys.exit("make-stations: no station was read from " + SRC)
    with open(sys.argv[1], "w", encoding="utf-8") as f:
        json.dump(out, f, ensure_ascii=False, separators=(",", ":"))
    print("stations: %d languages, %d stations" % (len(out), sum(len(l["stations"]) for l in out)))


if __name__ == "__main__":
    main()
