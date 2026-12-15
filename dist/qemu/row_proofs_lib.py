"""Row proofs: the table (dist/qemu/row-proofs.list) and the proof files (dist/qemu/proofs.d/NAME.proof). Pure functions, no guest needed, so the
factory itself has unit tests (dist/features/tests/test_row_proofs.py). The runner is dist/qemu/row-proofs.py, the proposal of a FEATURES.md raise is
dist/features/propose-raise.py. See docs/development/TEST-RAISE-PLAN.md.

The list, one proof per line:   ROW[,ROW...] | PROOF | PROFILE | what the proof shows (and what it does not)
A proof file:
    # comment
    timeout: 120                  (seconds, optional)
    --- run
    shell lines run in the guest as the restricted account, in a fresh folder $W (the proof's name under /tmp/iyakki-dev)
    --- ui                        (instead of `run`: steps on the guest's own screen, read with `dev state`; the output is the screen text at each `snap`)
    settings PAGE | tile GROUP | TILE | home | key NAME | click LABEL | wait REGEX | snap | buttons
    ocr NAME L T R B              (the shell's own screenshot cropped to a box given in per cent of the screen, read with tesseract; lines `OCR NAME: text`)
    pixel NAME X Y                (the colour of one point of the screenshot, X and Y in per cent of the screen; a line `PIXEL NAME #rrggbb`)
    swatch NAME FX FY LABEL       (the colour inside the button LABEL at FX, FY per cent of the button box; a line `PIXEL NAME #rrggbb`)
    --- expect
    must REGEX                    (a line of the output matches; the first match is the evidence)
    not REGEX                     (no line matches)
    times REGEX N                 (exactly N lines match: "the volume button was there once of two screens")
    distinct REGEX N              (group 1 of REGEX, over all matching lines, takes at least N different values: "five wallpapers look different")
A proof passes when the script's exit status is 0 (unless the file says `rc: any`) and every expectation holds. A row is proved when EVERY proof that names it passed.
"""
import os, re

HERE = os.path.dirname(os.path.abspath(__file__))
LIST = os.path.join(HERE, "row-proofs.list")
PROOFS = os.path.join(HERE, "proofs.d")
PROFILES = ("ram", "data")
ROW_RE = re.compile(r"^F-[A-Z0-9]+-\d+[a-z]?$")


# The screen steps a ui proof may use. Never a password, never a key that signs out or powers off on Home (Esc q o p r), never a label that deletes.
UI_STEP = re.compile(r"^(settings .+|tile .+ \| .+|home|snap|buttons|ocr [A-Za-z0-9_]+ \d+ \d+ \d+ \d+|pixel [A-Za-z0-9_]+ \d+ \d+|swatch [A-Za-z0-9_]+ \d+ \d+ .+|wait .+|key (Enter|Tab|Down|Up|Left|Right|PageDown|PageUp|[a-zA-Z0-9]|\[|\]|F[0-9]+|Ctrl\+[a-z])|click .+)$")
UNSAFE_LABEL = re.compile(r"power|restart|sign out|log ?out|delete|remove|format|erase|reset|forget|wipe|unlock|password", re.I)
HOME_DANGER = ("Esc", "q", "o", "p", "r")


class ProofError(Exception):
    pass


def read_list(path=LIST):
    """[(rows, proof, profile, what)] from the list file; raises ProofError on a bad line."""
    out = []
    for n, line in enumerate(open(path, encoding="utf-8"), 1):
        line = line.rstrip("\n")
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        parts = [x.strip() for x in line.split("|", 3)]
        if len(parts) != 4:
            raise ProofError("%s:%d: expected `ROWS | PROOF | PROFILE | what`" % (os.path.basename(path), n))
        rows = [r.strip() for r in parts[0].split(",") if r.strip()]
        if not rows or not all(ROW_RE.match(r) for r in rows):
            raise ProofError("%s:%d: bad row id in %r" % (os.path.basename(path), n, parts[0]))
        if not re.match(r"^[a-z0-9_]+$", parts[1]):
            raise ProofError("%s:%d: proof name %r must be lower case letters, digits and _" % (os.path.basename(path), n, parts[1]))
        if parts[2] not in PROFILES:
            raise ProofError("%s:%d: profile %r is not one of %s" % (os.path.basename(path), n, parts[2], ", ".join(PROFILES)))
        if not parts[3]:
            raise ProofError("%s:%d: say what the proof shows" % (os.path.basename(path), n))
        out.append((rows, parts[1], parts[2], parts[3]))
    return out


def proofs_by_name(entries):
    """{proof: (profile, rows, what)}; a proof named on several lines must keep one profile and gathers its rows."""
    d = {}
    for rows, name, prof, what in entries:
        if name in d:
            if d[name][0] != prof:
                raise ProofError("proof %s is listed with two profiles" % name)
            d[name][1].extend(r for r in rows if r not in d[name][1])
        else:
            d[name] = (prof, list(rows), what)
    return d


def parse_proof(text, name="proof"):
    """A proof file as {timeout, rc_any, run, must, not}."""
    p = {"timeout": 120, "rc_any": False, "run": [], "ui": [], "must": [], "not": [], "distinct": [], "times": []}
    sect = None
    for n, line in enumerate(text.splitlines(), 1):
        if line.startswith("--- "):
            sect = line[4:].strip()
            if sect not in ("run", "ui", "expect"):
                raise ProofError("%s:%d: unknown section %r" % (name, n, sect))
            continue
        if sect is None:
            m = re.match(r"^timeout:\s*(\d+)$", line)
            if m:
                p["timeout"] = int(m.group(1))
            elif re.match(r"^rc:\s*any$", line):
                p["rc_any"] = True
            elif line.strip() and not line.lstrip().startswith("#"):
                raise ProofError("%s:%d: only `timeout:`, `rc: any` and comments come before the first section" % (name, n))
        elif sect == "run":
            p["run"].append(line)
        elif sect == "ui":
            if line.strip() and not line.lstrip().startswith("#"):
                step = line.strip()
                if not UI_STEP.match(step):
                    raise ProofError("%s:%d: unknown or unsafe ui step %r" % (name, n, step))
                if ui_step_safe(step, False) and step.startswith("click"):
                    raise ProofError("%s:%d: %s" % (name, n, ui_step_safe(step, False)))
                p["ui"].append(step)
        else:
            if not line.strip() or line.lstrip().startswith("#"):
                continue
            md = re.match(r"^distinct\s+(.+)\s+(\d+)$", line)
            if md:
                try:
                    if re.compile(md.group(1)).groups < 1:
                        raise ProofError("%s:%d: distinct needs a regex with a group" % (name, n))
                except re.error as e:
                    raise ProofError("%s:%d: bad regex: %s" % (name, n, e))
                p["distinct"].append((md.group(1), int(md.group(2))))
                continue
            mt = re.match(r"^times\s+(.+)\s+(\d+)$", line)
            if mt:
                try:
                    re.compile(mt.group(1))
                except re.error as e:
                    raise ProofError("%s:%d: bad regex: %s" % (name, n, e))
                p["times"].append((mt.group(1), int(mt.group(2))))
                continue
            m = re.match(r"^(must|not)\s+(.+)$", line)
            if not m:
                raise ProofError("%s:%d: expected `must REGEX` or `not REGEX`" % (name, n))
            try:
                re.compile(m.group(2))
            except re.error as e:
                raise ProofError("%s:%d: bad regex: %s" % (name, n, e))
            p[m.group(1)].append(m.group(2))
    if not "".join(p["run"]).strip() and not p["ui"]:
        raise ProofError("%s: no `--- run` script and no `--- ui` steps" % name)
    if "".join(p["run"]).strip() and p["ui"]:
        raise ProofError("%s: a proof is a shell script or screen steps, not both" % name)
    if p["ui"] and not any(x in ("snap", "buttons") or x.startswith(("ocr ", "pixel ", "swatch ")) for x in p["ui"]):
        raise ProofError("%s: ui steps need at least one `snap`, `buttons`, `ocr` or `pixel` (what the screen showed)" % name)
    if not p["must"] and not p["distinct"] and not p["times"]:
        raise ProofError("%s: a proof needs at least one `must` line (what it saw)" % name)
    return p


def load_proof(name, folder=PROOFS):
    path = os.path.join(folder, name + ".proof")
    if not os.path.exists(path):
        raise ProofError("proof file %s is missing" % path)
    return parse_proof(open(path, encoding="utf-8").read(), name)


def pixel_at(png, xp, yp):
    """`#rrggbb` of the point (xp, yp), both in per cent of the picture's width and height."""
    from PIL import Image
    im = Image.open(png).convert("RGB")
    w, h = im.size
    r, g, b = im.getpixel((min(w - 1, w * xp // 100), min(h - 1, h * yp // 100)))
    return "#%02x%02x%02x" % (r, g, b)


def pixel_in_box(png, box, screen, fx=50, fy=50):
    """`#rrggbb` of the point (fx, fy per cent) inside a button box (x, y, w, h in the shell's screen units, `screen` = (width, height) of the shell);
    the picture may have another size than the shell's units, the point is scaled."""
    from PIL import Image
    im = Image.open(png).convert("RGB")
    w, h = im.size
    sw, sh = screen if screen[0] and screen[1] else (w, h)
    x, y, bw, bh = box
    px = min(w - 1, max(0, int((x + bw * fx / 100.0) * w / sw)))
    py = min(h - 1, max(0, int((y + bh * fy / 100.0) * h / sh)))
    r, g, b = im.getpixel((px, py))
    return "#%02x%02x%02x" % (r, g, b)


def ocr_box(png, box, scale=3):
    """The text tesseract reads in a box (left, top, right, bottom in per cent of the picture), on one line."""
    import subprocess
    from PIL import Image
    im = Image.open(png).convert("L")
    w, h = im.size
    c = im.crop((w * box[0] // 100, h * box[1] // 100, w * box[2] // 100, h * box[3] // 100))
    c = c.resize((c.size[0] * scale, c.size[1] * scale))
    cp = png[:-4] + "-crop.png"
    c.save(cp)
    said = subprocess.run(["tesseract", cp, "-", "--psm", "6"], capture_output=True, text=True).stdout
    return " ".join(said.split())


def ui_step_safe(step, on_home):
    """None when the step may run, else the reason it is refused."""
    m = re.match(r"^click (.+)$", step)
    if m and UNSAFE_LABEL.search(m.group(1)):
        return "click on %r is refused (it could delete, reset, sign out or power off)" % m.group(1)
    m = re.match(r"^key (.+)$", step)
    if m and on_home and m.group(1) in HOME_DANGER:
        return "key %s on Home signs out or opens the power menu" % m.group(1)
    return None


def script_for(name, proof, base="/tmp/iyakki-dev"):
    """The shell text the guest runs: a fresh folder, then the proof's lines."""
    pre = 'W="${IYAKKI_PROOF_DIR:-%s}/%s"; rm -rf "$W"; mkdir -p "$W" && cd "$W" || exit 97\n' % (base, name)
    return pre + "\n".join(proof["run"]) + "\n"


def judge(proof, rc, output):
    """(passed, evidence) for one run of a proof."""
    lines = output.splitlines()
    ev = []
    if rc != 0 and not proof["rc_any"]:
        tail = " | ".join(l for l in lines[-3:])
        return False, "exit status %s: %s" % (rc, tail[:300])
    for rx in proof["must"]:
        hit = next((l for l in lines if re.search(rx, l)), None)
        if hit is None:
            return False, "expected a line matching /%s/ and found none; last lines: %s" % (rx, " | ".join(lines[-3:])[:300])
        ev.append(hit.strip()[:110])
    for rx in proof["not"]:
        hit = next((l for l in lines if re.search(rx, l)), None)
        if hit is not None:
            return False, "a line matched /%s/ which must not appear: %s" % (rx, hit.strip()[:200])
    for rx, want in proof.get("times", []):
        got = sum(1 for l in lines if re.search(rx, l))
        if got != want:
            return False, "expected exactly %d lines matching /%s/ and found %d" % (want, rx, got)
        ev.append("%d line%s match /%s/" % (got, "" if got == 1 else "s", rx[:40]))
    for rx, want in proof.get("distinct", []):
        vals = []
        for l in lines:
            m = re.search(rx, l)
            if m and m.group(1) not in vals:
                vals.append(m.group(1))
        if len(vals) < want:
            return False, "expected at least %d different values of /%s/ and found %d (%s)" % (want, rx, len(vals), ", ".join(vals)[:200])
        ev.append("%d different values (%s)" % (len(vals), ", ".join(vals)[:80]))
    return True, " ; ".join(ev)


def check_consistency(entries, folder=PROOFS):
    """Problems in the table: a listed proof without a file, a file nobody lists. Returns a list of text lines."""
    problems = []
    names = proofs_by_name(entries)
    for n in names:
        try:
            load_proof(n, folder)
        except ProofError as e:
            problems.append(str(e))
    if os.path.isdir(folder):
        for f in sorted(os.listdir(folder)):
            if f.endswith(".proof") and f[:-6] not in names:
                problems.append("proof file %s is not in row-proofs.list" % f)
    return problems


def row_status(entries, results):
    """{row: (status, [proof names], evidence)} where results is {proof: (status, evidence)}. A row is PASS only when every proof naming it passed."""
    rows = {}
    for rws, name, _prof, _what in entries:
        for r in rws:
            rows.setdefault(r, [])
            if name not in rows[r]:
                rows[r].append(name)
    out = {}
    for r, names in rows.items():
        sts = [results.get(n, ("SKIP", "not run"))[0] for n in names]
        st = "FAIL" if "FAIL" in sts else ("PASS" if all(s == "PASS" for s in sts) else "SKIP")
        out[r] = (st, names, " || ".join("%s: %s" % (n, results.get(n, ("SKIP", "not run"))[1]) for n in names))
    return out
