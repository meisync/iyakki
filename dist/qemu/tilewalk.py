"""The tile walk of the UI program against the old way (F-SDK-724): the same walk over every launcher tile in two boots of the same image, once with the UI as
its own program (the default) and once with the shell as a thread of the core (`iyakki.ui=thread`, the old way), then a comparison that fails when a tile
behaves differently. A tile that opens in one way and not in the other, or draws nothing in one, or does not let the person leave, is a failing test, not a
reading of two logs.

  walk(s, way)              runs on a booted guest (a session `s` of session_lib): for each group and tile, open it, read what is drawn, go home. Returns the record.
  compare(program, thread)  pure: the list of differences between two records (empty when the two ways agree). Needs no guest.
  python3 tilewalk.py compare PROGRAM.json THREAD.json   exit 0 when they agree, 1 with the differences printed, 2 on a bad file.

A record is {"way": "program"|"thread", "tiles": [{"group", "tile", "opened", "app", "drew", "left", "note"}], "camera": {"device": bool, "opened": bool, ...}}.
`opened`: the app name after the click is not Home. `drew`: the screen has words or buttons. `left`: the home button (or Esc off Home) brought Home back.
The CAMERA tile is compared only when the guest has a virtual camera (`camera.device` true in BOTH ways); a guest without one records the tile as opened or not,
says so in `note`, and the comparison reports "camera not compared" instead of passing it silently: the virtual camera itself is a Manual step (see the row)."""
import json
import sys

ACCEPT_NOTE = "no camera in the guest"


def tile_key(t):
    return (t.get("group", ""), t.get("tile", ""))


def compare(program, thread):
    """The differences between the two ways, as plain sentences. Empty when they agree on every tile (and the camera tile, where both had a camera)."""
    out = []
    for name, rec, way in (("program", program, "program"), ("thread", thread, "thread")):
        if rec.get("way") != way:
            out.append("the %s record says its way is %r" % (name, rec.get("way")))
    a = {tile_key(t): t for t in program.get("tiles", [])}
    b = {tile_key(t): t for t in thread.get("tiles", [])}
    if not a or not b:
        out.append("a record has no tiles: nothing was walked (program %d, thread %d)" % (len(a), len(b)))
    for k in sorted(set(a) | set(b)):
        label = "%s / %s" % k
        if k not in a:
            out.append("%s: walked in the thread way only" % label)
            continue
        if k not in b:
            out.append("%s: walked in the program way only" % label)
            continue
        for field in ("opened", "drew", "left"):
            if bool(a[k].get(field)) != bool(b[k].get(field)):
                out.append("%s: %s is %s in the program and %s in the thread way" % (label, field, bool(a[k].get(field)), bool(b[k].get(field))))
        if a[k].get("opened") and b[k].get("opened") and a[k].get("app") != b[k].get("app"):
            out.append("%s: the program shows the app %r, the thread way %r" % (label, a[k].get("app"), b[k].get("app")))
    ca, cb = program.get("camera") or {}, thread.get("camera") or {}
    if not (ca.get("device") and cb.get("device")):
        out.append("camera not compared: the guest had no virtual camera in %s (Manual: run it with one)" % ("both ways" if not (ca.get("device") or cb.get("device")) else "one way"))
    elif bool(ca.get("opened")) != bool(cb.get("opened")):
        out.append("CAMERA: opened is %s in the program and %s in the thread way with a virtual camera" % (bool(ca.get("opened")), bool(cb.get("opened"))))
    return out


def blocking(diffs):
    """The differences that fail the run (everything but the note that the camera was not compared)."""
    return [d for d in diffs if not d.startswith("camera not compared")]


def _is_group(label):
    return label.startswith("group ")


def _is_tile(b):
    """A launcher tile is a big button (176x232 on the 1280x800 guest); the top bar's buttons (IYAKKI menu, inbox, layout, volume...), the page dots and the group arrows are small and are not tiles. A button with no size (a fake) counts."""
    return getattr(b, "h", 200) >= 100 and getattr(b, "w", 200) >= 100


def walk(s, way, has_camera=False):
    """Open every tile of every group of Home and say what happened. Uses the helpers of session_ui (never Esc on Home)."""
    import session_ui as U
    tiles = []
    st = U.home(s)
    groups = [b.label for b in st.buttons if _is_group(b.label)]
    for g in groups:
        U.home(s)
        U.click(s, g)
        names = [b.label for b in U.state(s).buttons if not _is_group(b.label) and b.label not in ("home", "back") and _is_tile(b)]
        for name in names:
            rec = {"group": g[len("group "):], "tile": name, "opened": False, "app": "", "drew": False, "left": False, "note": ""}
            try:
                U.home(s)
                U.click(s, g)
                U.click(s, name, 1.5)
                st = U.state(s)
                rec["app"] = st.app
                rec["opened"] = st.app.lower() != "home"
                rec["drew"] = bool(st.text().strip()) or bool(st.buttons)
                back = U.home(s)
                rec["left"] = back.app.lower() == "home"
            except Exception as e:  # noqa: BLE001
                rec["note"] = ("%s: %s" % (type(e).__name__, e))[:160]
            if name.upper() == "CAMERA" and not has_camera:
                rec["note"] = (rec["note"] + " " + ACCEPT_NOTE).strip()
            tiles.append(rec)
    cam = [t for t in tiles if t["tile"].upper() == "CAMERA"]
    return {"way": way, "tiles": tiles, "camera": {"device": bool(has_camera), "opened": bool(cam and cam[0]["opened"])}}


def main(argv):
    if len(argv) == 4 and argv[1] == "compare":
        try:
            a, b = (json.load(open(p)) for p in argv[2:4])
        except (OSError, ValueError) as e:
            print("cannot read the records: %s" % e)
            return 2
        diffs = compare(a, b)
        for d in diffs:
            print(("FAIL " if d in blocking(diffs) else "NOTE ") + d)
        print("%d tiles compared, %d failing difference(s)" % (len({tile_key(t) for t in a.get("tiles", [])}), len(blocking(diffs))))
        return 1 if blocking(diffs) else 0
    print(__doc__)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
