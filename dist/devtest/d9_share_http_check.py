#!/usr/bin/env python3
"""Real-network check of a running shared folder (F-SHARE-01, F-SHARE-06; lane dev9, 2026-12-16).

The share is made and started on the device from Settings, Shared folders (the page tests of that are in the row); this script then
talks to its port over the real network, the way a phone would, and checks what the row says the server does:
a list (folders first, sizes, dates), a download with Range (single, suffix, invalid gives 416), HEAD, ETag and Last-Modified with 304,
the MIME table, `attachment` + sandbox CSP + nosniff for pages and scripts in a listing share, no cookies, and (with --site) website
mode: index.html is served at the root and no list is made.

  d9_share_http_check.py http://ADDRESS:PORT/s/SECRET [--site http://ADDRESS:PORT2/s/SECRET2]

The folder is expected to hold: hello.txt (61 bytes), page.html, app.js, s.css, data.json, pic.png, sub/inner.txt.
Standard library only; prints one PASS or FAIL line per check and exits 1 on a failure. Nothing is changed on the device.
"""
import re
import sys
import urllib.error
import urllib.request

BAD = []


def get(url, method="GET", headers=None):
    req = urllib.request.Request(url, method=method, headers=headers or {})
    try:
        with urllib.request.urlopen(req, timeout=15) as r:
            return r.status, {k.lower(): v for k, v in r.getheaders()}, r.read()
    except urllib.error.HTTPError as e:
        return e.code, {k.lower(): v for k, v in e.headers.items()}, e.read()


def check(name, ok, detail=""):
    print(("PASS " if ok else "FAIL ") + name + ((" :: " + str(detail)[:160]) if detail != "" else ""))
    if not ok:
        BAD.append(name)


def listing(base):
    st, h, body = get(base + "/")
    t = body.decode("utf-8", "replace")
    check("list answers 200 as html", st == 200 and h.get("content-type", "").startswith("text/html"), (st, h.get("content-type")))
    names = re.findall(r'<a class=(d|f) href="[^"]*"><bdi>([^<]*)</bdi>', t)
    kinds = "".join(k for k, _ in names)
    check("folders come first, then files", kinds.startswith("d") and "df" in kinds and "fd" not in kinds, [n for _, n in names])
    check("sizes and dates are listed", "61 B" in t and re.search(r"20\d\d-\d\d-\d\d \d\d:\d\d", t) is not None)
    check("no cookie is set", "set-cookie" not in h, sorted(h))
    check("nosniff, no referrer, no framing", h.get("x-content-type-options") == "nosniff" and h.get("referrer-policy") == "no-referrer" and h.get("x-frame-options") == "DENY", h.get("x-frame-options"))
    st, h, body = get(base + "/sub/")
    check("a sub folder is listed", st == 200 and b"inner.txt" in body, st)


def downloads(base):
    st, h, body = get(base + "/hello.txt")
    check("download answers 200 with the whole file", st == 200 and len(body) == 61 and body.startswith(b"hello from the d9 share"), (st, len(body)))
    etag, lm = h.get("etag"), h.get("last-modified")
    check("ETag and Last-Modified are given", bool(etag) and bool(lm), (etag, lm))
    check("ranges are offered", h.get("accept-ranges") == "bytes", h.get("accept-ranges"))
    st, h2, body = get(base + "/hello.txt", headers={"Range": "bytes=0-4"})
    check("single range gives 206 with Content-Range", st == 206 and body == b"hello" and h2.get("content-range") == "bytes 0-4/61", (st, h2.get("content-range"), body))
    st, h2, body = get(base + "/hello.txt", headers={"Range": "bytes=-5"})
    check("suffix range gives the last bytes", st == 206 and body == b"wxyz\n" and h2.get("content-range") == "bytes 56-60/61", (st, h2.get("content-range"), body))
    st, h2, body = get(base + "/hello.txt", headers={"Range": "bytes=500-600"})
    check("invalid range gives 416", st == 416 and h2.get("content-range") in ("bytes */61", None), (st, h2.get("content-range")))
    st, h2, body = get(base + "/hello.txt", method="HEAD")
    check("HEAD gives the headers and no body", st == 200 and body == b"" and h2.get("content-length") == "61", (st, h2.get("content-length"), len(body)))
    st, _, body = get(base + "/hello.txt", headers={"If-None-Match": etag})
    check("If-None-Match with the ETag gives 304", st == 304 and body == b"", st)
    st, _, body = get(base + "/hello.txt", headers={"If-Modified-Since": lm})
    check("If-Modified-Since with the date gives 304", st == 304 and body == b"", st)
    st, _, _ = get(base + "/hello.txt", headers={"If-None-Match": '"other"'})
    check("another ETag gives the file again", st == 200, st)
    for path, want in (("s.css", "text/css"), ("data.json", "application/json"), ("pic.png", "image/png"), ("hello.txt", "text/plain")):
        st, h2, _ = get(base + "/" + path)
        check("MIME of %s is %s" % (path, want), st == 200 and h2.get("content-type", "").startswith(want), h2.get("content-type"))
    for path in ("page.html", "app.js"):
        st, h2, _ = get(base + "/" + path)
        cd, csp = h2.get("content-disposition", ""), h2.get("content-security-policy", "")
        check("%s in a listing share is a download with sandbox CSP and nosniff" % path, st == 200 and cd.startswith("attachment") and "sandbox" in csp and h2.get("x-content-type-options") == "nosniff", (cd, csp[:60]))
    st, _, _ = get(base + "/../etc/passwd")
    check("a path out of the folder is refused", st in (400, 403, 404), st)
    st, _, _ = get(base.rsplit("/s/", 1)[0] + "/")
    check("the bare address answers 404", st == 404, st)


def website(base):
    st, h, body = get(base + "/")
    check("website mode serves index.html at the root", st == 200 and b"d9 site index" in body, (st, len(body)))
    check("website mode makes no list", b"<table>" not in body and b"Download this folder" not in body)
    check("website mode sends no cookie", "set-cookie" not in h)
    st, _, _ = get(base + "/missing.html")
    check("website mode answers 404 for a missing page", st == 404, st)


def main(argv):
    if len(argv) < 2:
        print(__doc__)
        return 2
    base = argv[1].rstrip("/")
    listing(base)
    downloads(base)
    if "--site" in argv:
        website(argv[argv.index("--site") + 1].rstrip("/"))
    print("%d failed" % len(BAD) if BAD else "all passed")
    return 1 if BAD else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
