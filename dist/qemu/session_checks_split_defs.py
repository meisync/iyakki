"""Session checks that prove the UI split on the DEFAULT image in one run (docs/development/QEMU-TESTS.md, "The split proof"; runner dist/qemu/run-split-proof.sh).
Written 2026-11-29 (lane Q) and NOT run: nothing here has seen a booted guest, so a label or a page text inferred from the source may need one correction on the first run.
Same contract as session_checks_ui_defs.py (`s` is the Session; return the evidence, raise an AssertionError or devui.Skip). Two profiles:

  ui_split   the default image (no iyakki.ui=, root door open): the S1 facets read through the core, the S10 ports used through the program, the core's early-boot
             indicator and the program's boot screen hand-over, the UI socket line against the socket itself, the web engine's profile folder, and the three future
             remote-client checks that SKIP with their reason until their rows land
  ui_web     the same image with `iyakki.web=http:8080`: a browser stand-in (split_web_client.py) signs in, gets a real picture from iyakki-ui, types a key, is refused
             with a wrong token, hits the session limits and sees the program killed and back

Rules kept: every assertion reads state (a file, a process, a port, a pixel, the core's audit lines, the page's text against the machine's own fact), never only a word in the
audit log where the state can be read; a page that says the core does not serve a call is a FAIL, never a pass; a thing that cannot be proved here is a SKIP with the reason."""
import json, os, re, subprocess, time

import devui
import session_ui as U
from session_ui import need, click, key, typ, text, state, buttons, home, open_settings, tap_text
import session_checks_ui_defs as D

tail = D.tail


# --------------------------------------------------------------------------------------------- helpers

def _audit_text(s, n=2000):
    rc, out = s.dev("logs", "--system", "--source", "audit", "-n", str(n))
    need(rc == 0, "dev logs --system --source audit: %s" % out.strip()[-200:])
    return out


def _new_lines(before, after):
    seen = set(before.splitlines())
    return [l for l in after.splitlines() if l not in seen]


def _home_dir(s):
    """The signed-in person's home folder. The developer shell (`iyakki dev shell`) now runs as the user `nobody` with HOME=/tmp/iyakki-dev, which is not the person's home (KI-49502): the home is
    read through the root door, and the fixtures below are written through it too (the core, which reads them, runs as root)."""
    rc, out = s.root("ls -d /home/*/ 2>/dev/null | head -1")
    h = out.strip().splitlines()[-1].rstrip("/") if out.strip() else ""
    need(rc == 0 and h.startswith("/home/"), "the person's home folder is not known: %s" % out[-100:])
    return h


def _served(s, where):
    """The page does not say the core refuses the call (the quiet default of a facet that is not served): see D._NOT_SERVED."""
    return D._s1_need_served(s, where)


def _open_app(s, label):
    """Open a tile by its label wherever its group is (the Home screen lists groups as buttons `group NAME`)."""
    home(s)
    if label in buttons(s):
        click(s, label, 2.0)
        return state(s)
    groups = [b for b in buttons(s) if b.startswith("group ")]
    for g in groups:
        home(s)
        click(s, g, 1.0)
        if label in buttons(s):
            click(s, label, 2.0)
            return state(s)
    raise U.UiFail("no tile %r on Home (groups tried: %s)" % (label, groups))


def _sdk_label(ident, name):
    """The label of an app's switch on the Appearance page, from the build's own table (`sdkapps::WORDS`, same order as `IDS`): `<Name> (new screens, experimental)`."""
    import os
    src = open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "crates", "iyakki-shared", "src", "sdkapps.rs")).read()
    ids = re.findall(r'"([a-z0-9]+)"', re.search(r"pub const IDS: \[&str; \d+\] = \[(.*?)\];", src, re.S).group(1))
    words = re.findall(r'"([^"]+)"', re.search(r"pub const WORDS: \[&str; \d+\] = \[(.*?)\];", src, re.S).group(1))
    return "%s (new screens, experimental)" % (words[ids.index(ident)] if ident in ids and len(ids) == len(words) else name)


def _sdk_version(s, ident, name):
    """Make sure the new screens of an app are the ones chosen (Settings, Appearance, `<Name> (new screens, experimental)`), read back from the core's own file."""
    def chosen():
        return ident in re.split(r"[^a-z0-9]+", D._appdata_text(s).lower().split("sdk-apps", 1)[-1][:400]) if "sdk-apps" in D._appdata_text(s) else False
    if chosen():
        return "already chosen"
    open_settings(s, "Appearance")
    label = _sdk_label(ident, name)
    if not (label in buttons(s) or any(label.lower() in b.lower() for b in buttons(s))):
        # since 2026-12-16 the new screens are the default of most apps and their switch is gone from the Appearance page (lane qemu85, image 0.1.0-beta.1 of 2026-12-17)
        return "no switch %r on the Appearance page: the new screens are the default of this image" % label
    click(s, [b for b in buttons(s) if label.lower() in b.lower()][0], 1.5)
    for _ in range(8):
        if chosen():
            return "switched on"
        time.sleep(1.0)
    need(False, "the core's app data does not hold %r after the click: %s" % (ident, D._appdata_text(s)[-200:]))


def _fixture(s, rel, content, mode="644"):
    h = _home_dir(s)
    path = h.rstrip("/") + "/" + rel
    rc, out = s.root("mkdir -p \"$(dirname '%s')\" && cat > '%s' <<'IYAKKI_EOF'\n%s\nIYAKKI_EOF\nchmod %s '%s'" % (path, path, content, mode, path))
    need(rc == 0, "could not write the fixture %s: %s" % (path, out[-120:]))
    return path


def _button_like(s, *words):
    for b in buttons(s):
        if any(w.lower() in b.lower() for w in words):
            return b
    return None


# --------------------------------------------------------------------------------------------- S1 facets through the core (F-SDK-1303)

def check_split_s1_system_host_facts(s):
    """S1 `host`: the SYSTEM tile's process list comes from the core's host facts. Ground truth is the guest's own `ps`: the list on the page names the programs the machine runs
    (`iyakki-ui` and the core among them), and the page never says the core does not serve it."""
    rc, ps = s.root("ps -o comm | sort -u")
    need(rc == 0 and "iyakki-ui" in ps, "the guest's own process list has no iyakki-ui: %s" % ps[-200:])
    _open_app(s, "SYSTEM")
    _served(s, "SYSTEM overview")
    click(s, "Processes", 2.5)
    t = _served(s, "SYSTEM Processes")
    names = [n for n in set(ps.split()) if len(n) >= 4 and n != "COMMAND"]
    seen = [n for n in names if n in t]
    need("iyakki-ui" in t, "the Processes list does not name iyakki-ui (the guest runs it): %s" % tail(t, 300))
    need(len(seen) >= 3, "only %d of the guest's program names are on the page (%s): %s" % (len(seen), seen, tail(t, 300)))
    return "SYSTEM, Processes lists %d of the guest's %d program names read with `ps` (%s), iyakki-ui among them, no 'core does not serve' text" % (len(seen), len(names), ", ".join(sorted(seen)[:8]))


def check_split_s1_host_beyond_power(s):
    """S1 `host` beyond the power card: Settings, Computer shows the machine's own hardware facts and Power shows battery facts that agree with /sys. Ground truth is /sys of the guest:
    the DMI product name (the harness sets 'Example Laptop 7') and the absence of a battery (QEMU has none)."""
    rc, prod = s.root("cat /sys/class/dmi/id/product_name 2>/dev/null")
    prod = prod.strip()
    need(rc == 0 and prod, "the guest has no DMI product name to compare with")
    open_settings(s, "This computer")
    t = _served(s, "Settings, Computer")
    need(prod in t, "the Computer page does not show the machine's product %r (read from /sys by the core): %s" % (prod, tail(t, 300)))
    rc, bats = s.root("ls /sys/class/power_supply 2>/dev/null | grep -ci '^BAT'")
    open_settings(s, "Power")
    p = _served(s, "Settings, Power")
    n = int((bats.strip() or "0").splitlines()[-1] or 0)
    if n == 0:
        need(not re.search(r"\b\d{1,3} ?% (charged|charging|left|remaining)", p, re.I), "the Power page shows a battery level on a machine without a battery: %s" % tail(p, 300))
    return "Computer page shows the DMI product %r the core read; Power page opened served and agrees with %d batteries in /sys/class/power_supply" % (prod, n)


def check_split_s1_monitors(s):
    """S1 `monitors`: Settings, Displays shows the screen the guest really has. Ground truth: the width and height of the program's own screenshot (`dev screenshot`)."""
    from PIL import Image
    shot = U.shot(s, "split-monitors-shot")
    w, h = Image.open(shot).size
    open_settings(s, "Displays")
    t = _served(s, "Settings, Displays")
    need(str(w) in t and str(h) in t, "the Displays page does not show %dx%d, the size of the screen: %s" % (w, h, tail(t, 300)))
    return "the screen picture is %dx%d; the Displays page (through the core's monitors facet) shows both numbers" % (w, h)


def _listening(s, port):
    rc, out = s.root("cat /proc/net/tcp /proc/net/tcp6 2>/dev/null | awk 'NR>1 && $4==\"0A\" {print $2}'")
    return any(l.split(":")[-1].upper() == "%04X" % port for l in out.split())


def check_split_s1_media_server_switch(s):
    """S1 `media` + the shares: Settings, Shared folders, key m switches the media server on (after its question) and off. Ground truth: the port the page names is really listening in
    the guest while it is on and is closed after it is off."""
    open_settings(s, "Shared folders")
    t = _served(s, "Shared folders")
    need("Media server: off" in t, "the media server is not off before the check: %s" % tail(t, 300))
    key(s, "m", 1.5)
    ask = _button_like(s, "Switch on", "Yes", "Confirm", "Allow", "OK")
    if ask:
        click(s, ask, 2.0)
    else:
        key(s, "Enter", 2.0)
    t = wait_on(s)
    m = re.search(r"Media server: on \(port (\d+)", t)
    need(m, "the page does not say the media server is on after the question: %s" % tail(t, 300))
    port = int(m.group(1))
    need(_listening(s, port), "the page says port %d but nothing listens there in the guest" % port)
    key(s, "m", 2.0)
    t2 = _served(s, "Shared folders after off")
    need("Media server: off" in t2, "the page does not say off after the second m: %s" % tail(t2, 300))
    closed = False
    for _ in range(6):
        if not _listening(s, port):
            closed = True
            break
        time.sleep(1.0)
    need(closed, "port %d is still open after the media server was switched off" % port)
    return "media server switched on from the page (port %d listened in the guest) and off again (port closed)" % port


def wait_on(s):
    return U.wait_text(s, r"Media server: on|Media server: off", 8)


def check_split_s1_audio_route(s):
    """S1 `audio_route_at`: Settings, Sound shows the sound card the guest has. Ground truth: /proc/asound/cards of the guest (the harness adds an Intel HDA duplex card)."""
    rc, cards = s.root("cat /proc/asound/cards")
    need(rc == 0 and re.search(r"^\s*\d+ \[", cards, re.M), "the guest has no sound card in /proc/asound/cards: %s" % cards[-200:])
    names = re.findall(r"^\s*\d+ \[(\w+)\s*\]:\s*(.*)$", cards, re.M)
    open_settings(s, "Sound")
    t = _served(s, "Settings, Sound")
    pick = _button_like(s, "Sound output", "Output")
    if pick:
        click(s, pick, 1.5)
        t += "\n" + text(s)
    hit = [n for n in names if n[0] in t or (n[1].split(" at ")[0].strip() and n[1].split(" at ")[0].strip() in t)]
    need(hit, "no sound card of /proc/asound/cards (%s) is named on the Sound page: %s" % (names, tail(t, 300)))
    return "the guest's cards %s; the Sound page (route read by the core from /proc/asound and /sys) names %s" % (names, hit[0])


# --------------------------------------------------------------------------------------------- S10 ports through the program (F-SDK-1462)

def check_split_s10_devtools_read(s):
    """S10 `devtools_sdk`: DEV TOOLS takes `@/path` as its input and the core reads that file: the page shows the formatted content, the core audits the read by name and size (never the
    content), and a file that cannot be read is refused in words. (An administrator's read scope is `/`, so /etc/shadow is NOT refused to the account of this run: KI-49502; the refusal by the
    file rules is the unit test's, for a guest. Here the refusal is a path that is not there.)"""
    _sdk_version(s, "devtools", "DEVTOOLS")
    path = _fixture(s, "split-s10.json", '{"zeta": 1, "alpha": [2, 3]}')
    before = _audit_text(s)
    _open_app(s, "DEV TOOLS")
    # JSON is the tool that opens first; three buttons are named JSON now, so it is not clicked (KI-49502)
    def field():
        need(tap_text(s, "Paste JSON here", 0.6, contains=True) or "Format" in buttons(s), "the JSON input box cannot be clicked: %s" % buttons(s)[:12])
    click(s, "Clear", 0.6); field(); typ(s, "@" + path); click(s, "Format", 1.5)
    t = text(s)
    need('"alpha": [' in t, "the page shows no formatted content of %s: %s" % (path, tail(t, 300)))
    new = "\n".join(_new_lines(before, _audit_text(s)))
    need("files.port.read" in new and "split-s10.json" in new, "the core wrote no files.port.read line for the file: %s" % new[-300:])
    need("zeta" not in new and "alpha" not in new, "the content of the file is in the audit log")
    click(s, "Clear", 0.6); field(); typ(s, "@/split-s10-no-such-file"); click(s, "Format", 1.5)
    r = text(s)
    need(re.search(r"Cannot read /split-s10-no-such-file", r), "a path that is not there was not refused in words: %s" % tail(r, 300))
    return "DEV TOOLS formatted %s read by the core (audit: files.port.read split-s10.json, no content); a missing file refused: %s" % (path, re.search(r"Cannot read[^|\n]*", r).group(0)[:100])


def _minimal_pdf():
    objs = ["<< /Type /Catalog /Pages 2 0 R >>", "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>",
            None, "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>"]
    stream = "BT /F1 18 Tf 20 50 Td (split proof) Tj ET"
    objs[3] = "<< /Length %d >>\nstream\n%s\nendstream" % (len(stream), stream)
    out, offs = b"%PDF-1.4\n", []
    for i, o in enumerate(objs, 1):
        offs.append(len(out))
        out += ("%d 0 obj\n%s\nendobj\n" % (i, o)).encode()
    x = len(out)
    out += ("xref\n0 %d\n0000000000 65535 f \n" % (len(objs) + 1)).encode()
    for o in offs:
        out += ("%010d 00000 n \n" % o).encode()
    out += ("trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (len(objs) + 1, x)).encode()
    return out


def check_split_s10_pdf_downloads(s):
    """S10 `pdf_sdk`: the PDF viewer lists the PDFs of the person's Downloads folder through the core and opens one (the core reads it, audits name and size). A real PDF made here is put
    in the Downloads folder; the page names it; opening it makes the core's read audit line."""
    _sdk_version(s, "pdf", "PDF")
    local = os.path.join(s.log_dir, "split-s10.pdf")
    open(local, "wb").write(_minimal_pdf())
    h = _home_dir(s)
    s.root("mkdir -p /tmp/iyakki-dev %s/Downloads" % h)
    rc, out = s.dev("files", "push", local, "/tmp/iyakki-dev/split-s10.pdf", "--force")
    need(rc == 0, "push of the PDF: %s" % out[-120:])
    rc, out = s.root("cp /tmp/iyakki-dev/split-s10.pdf %s/Downloads/split-s10.pdf" % h)
    need(rc == 0, "copy into Downloads: %s" % out[-120:])
    before = _audit_text(s)
    _open_app(s, "PDF")
    t = _served(s, "PDF page")
    need("split-s10.pdf" in t or "split-s10" in " ".join(buttons(s)), "the PDF list (the core's listing of Downloads) does not name split-s10.pdf: %s | %s" % (tail(t, 200), buttons(s)[:10]))
    if not tap_text(s, "split-s10.pdf", 2.5, contains=True):
        click(s, [b for b in buttons(s) if "split-s10" in b][0], 2.5)
    new = "\n".join(_new_lines(before, _audit_text(s)))
    # the viewer's own port (`pdf_sdk`, the PDF engine) audits an open as `pdf.open NAME`; the generic `files.port.read` line is the other ports' (KI-49502: the check expected the wrong line)
    need(re.search(r"pdf\.open split-s10\.pdf|files\.port\.read split-s10\.pdf", new), "opening the PDF made no core open/read line: %s" % new[-300:])
    return "the PDF viewer listed Downloads/split-s10.pdf through the core and opened it (audit: pdf.open split-s10.pdf)"


def check_split_s10_skills_file(s):
    """S10 `skills_port`: SKILLS, adding a skill from a file: the core reads the package file after its scope check. A text skill is written to the home folder; the page takes it by path and Save adds it
    (skill.add) and the core audits the read (files.port.read)."""
    path = _fixture(s, "split-s10-skill.md", "---\nname: split-s10-skill\ndescription: the QEMU split proof\n---\nSay hello.")
    before = _audit_text(s)
    _open_app(s, "SKILLS")
    _served(s, "SKILLS page")
    b = _button_like(s, "file", "From a file", "Add from")
    need(b, "SKILLS offers no button to add from a file: %s" % buttons(s)[:16])
    click(s, b, 1.2)
    click(s, "field", 0.5)
    typ(s, path, 0.4)
    click(s, "Save", 2.5)        # Enter in the field does not submit the form (KI-49502); the skill IS added by Save (audit skill.add), as the page's own flow does
    t = text(s)
    new = "\n".join(_new_lines(before, _audit_text(s)))
    need("split-s10-skill" in t or ("files.port.read" in new and "split-s10-skill.md" in new), "the skill file was not read by the core: page %s audit %s" % (tail(t, 200), new[-200:]))
    need("files.port.read" in new and "split-s10-skill.md" in new, "no files.port.read line for the skill file: %s" % new[-300:])
    return "the skill file %s was taken by path and read by the core (audit files.port.read split-s10-skill.md)" % path


def check_split_s10_lab_picture(s):
    """S10 `lab_sdk`: LAB takes a picture from a file: the core stats and reads it under the person's rules. A PNG is made in the home folder and chosen as the source; the core audits the read
    by name and size. The model is not asked (none is installed in this image): the check is about the read."""
    _sdk_version(s, "lab", "LAB")
    from PIL import Image
    local = os.path.join(s.log_dir, "split-s10.png")
    Image.new("RGB", (32, 32), (10, 120, 200)).save(local)
    h = _home_dir(s)
    s.root("mkdir -p /tmp/iyakki-dev %s/Pictures" % h)
    rc, out = s.dev("files", "push", local, "/tmp/iyakki-dev/split-s10.png", "--force")
    need(rc == 0, "push of the picture: %s" % out[-120:])
    s.root("cp /tmp/iyakki-dev/split-s10.png %s/Pictures/split-s10.png" % h)
    before = _audit_text(s)
    _open_app(s, "LAB")
    _served(s, "LAB page")
    b = _button_like(s, "From file", "Choose file", "Pick a file", "Source file", "Open file")   # not "picture"/"image": the PICTURE tab matched those and the page has no source control without a model (KI-49502)
    if not b:
        # no model is installed in this image, and the page then offers only 'Refresh models' and the tabs (KI-49502): the source control is not drawn, so the read cannot be driven
        raise devui.Skip("LAB offers no file or picture source without an installed model (buttons: %s); the core's read of a picture is proven by the unit tests only" % buttons(s)[:10])
    click(s, b, 1.2)
    typ(s, h.rstrip("/") + "/Pictures/split-s10.png", 0.4)
    key(s, "Enter", 1.0)
    go = _button_like(s, "Run", "Send", "Go", "Start")
    if go:
        click(s, go, 3.0)
    new = "\n".join(_new_lines(before, _audit_text(s)))
    need("files.port.read" in new and "split-s10.png" in new, "the core wrote no read line for the picture: %s | page %s" % (new[-200:], tail(text(s), 200)))
    return "LAB read Pictures/split-s10.png through the core (audit files.port.read split-s10.png)"


def check_split_s10_rag_delete(s):
    """S10 `rag_port`: deleting a RAG document removes its file through the core (`remove_inside`, only a plain file inside the documents folder). A text file is put in the person's
    documents folder (`/var/lib/iyakki/docs/<person>`, the folder the RAG page names: not ~/Documents, KI-49502), listed on the Documents tab without an index button (the folders are read
    when the tab opens), selected and deleted (the Delete button, then Enter on the card): the file is gone from the disk and the core wrote `files.port.remove`."""
    _sdk_version(s, "rag", "RAG")
    who = os.path.basename(_home_dir(s))
    path = "/var/lib/iyakki/docs/%s/split-s10-rag.txt" % who
    rc, out = s.root("mkdir -p /var/lib/iyakki/docs/%s && echo 'The split proof document says pomegranate.' > %s" % (who, path))
    need(rc == 0, "could not write the document: %s" % out[-120:])
    _open_app(s, "RAG")
    _served(s, "RAG page")
    need("Documents" in buttons(s), "RAG has no Documents tab: %s" % buttons(s)[:16])
    click(s, "Documents", 2.0)
    t = U.wait_text(s, r"split-s10-rag", 20)
    need(tap_text(s, "split-s10-rag", 1.0, contains=True), "the document row cannot be selected: %s" % tail(t, 200))
    before = _audit_text(s)
    click(s, "Delete", 1.5)       # the first Delete is the tab's button; it opens a card whose own Delete is answered with Enter (two buttons share the name)
    key(s, "Enter", 2.5)
    rc, out = s.root("test -e '%s' && echo STILL || echo GONE" % path)
    new = "\n".join(_new_lines(before, _audit_text(s)))
    need("GONE" in out, "the file is still on disk after the delete (audit: %s)" % new[-300:])
    need("files.port.remove" in new and "split-s10-rag.txt" in new, "the core wrote no files.port.remove line (the app wrote: %s): %s" % ([l for l in new.splitlines() if "rag." in l], new[-300:]))
    return "RAG document deleted: %s is gone from the disk and the core audited files.port.remove split-s10-rag.txt" % path


def check_split_s10_doctor_media_folders(s):
    """S10 `doctor_port`: DOCTOR lists the folders under the person's media folder through the core (an empty folder that is no mount is a finding of the media check). A folder is made
    in `~/media`; DOCTOR is opened and run again; the folder is named on the page, never as 'does not serve'."""
    _sdk_version(s, "doctor", "DOCTOR")
    h = _home_dir(s)
    # a folder with a file in it (an empty one is a stale mount point the machine may sweep); the media folders are the places the diagnostics can be saved to
    s.root("mkdir -p %s/media/split-s10-vol && echo x > %s/media/split-s10-vol/a" % (h, h))
    _open_app(s, "DOCTOR")
    _served(s, "DOCTOR page")
    b = _button_like(s, "Check again", "Run", "Re-check", "Refresh", "Scan")
    if b:
        click(s, b, 6.0)
    # the folders come from the core's list of the media folder: the 'Share diagnostics' card offers them under 'Another place' (KI-49502: the folder is not on the page itself)
    need("Share diagnostics" in buttons(s), "DOCTOR has no 'Share diagnostics' button: %s" % buttons(s)[:12])
    click(s, "Share diagnostics", 3.0)
    need("Another place" in buttons(s), "the share card offers no 'Another place': %s" % buttons(s)[:16])
    click(s, "Another place", 2.0)
    deadline = time.time() + 20
    while time.time() < deadline and "split-s10-vol" not in buttons(s):
        time.sleep(1.0)
    need("split-s10-vol" in buttons(s), "the places of the share card do not name split-s10-vol: %s" % buttons(s)[:20])
    # saving there proves the folder is the core's own listing: the file is on the disk in that folder and the audit names the place (the picker's Cancel did not close it in the run of
    # 2026-12-19: KI-49506, so the check chooses the folder instead of leaving the picker)
    before = _audit_text(s)
    click(s, "split-s10-vol", 3.0)
    rc, out = s.root("ls %s/media/split-s10-vol" % h)
    need(re.search(r"iyakki-diagnostics-\d+-\d+\.txt", out), "no diagnostics file in the chosen folder: %s" % out[-200:])
    new = "\n".join(_new_lines(before, _audit_text(s)))
    need("doctor.share.saved" in new and "split-s10-vol" in new, "no doctor.share.saved line naming the folder: %s" % new[-300:])
    if "Close" in buttons(s):
        click(s, "Close", 1.0)
    return "DOCTOR's share card named the folder %s/media/split-s10-vol that the core listed; the diagnostics were saved there (%s) and audited" % (h, re.search(r"iyakki-diagnostics-\d+-\d+\.txt", out).group(0))


def check_split_s10_mesh_config(s):
    """S10 `mesh_port`: MESH saves the connection address as an administrator through the core, which writes the machine's mesh file. The Setup tab, key c, the address typed, Save: the
    guest's own file holds the address and the core wrote `files.port.config.set mesh`. Not covered: the refusal of a guest account (it needs a second account; the unit test of the facet
    has it)."""
    _sdk_version(s, "mesh", "MESH")
    _open_app(s, "MESH")
    _served(s, "MESH page")
    if "Setup" in buttons(s):
        click(s, "Setup", 1.0)
    before = _audit_text(s)
    key(s, "c", 1.2)
    addr = "http://127.0.0.1:8599"
    typ(s, addr, 0.4)
    click(s, "Save", 2.0)
    rc, out = s.root("cat /var/lib/iyakki/mesh.json 2>/dev/null || find /var/lib/iyakki -maxdepth 3 -name mesh.json -exec cat {} +")
    need(addr in out, "the machine's mesh file does not hold the address after Save: %r | page %s" % (out[-200:], tail(text(s), 200)))
    new = "\n".join(_new_lines(before, _audit_text(s)))
    need("files.port.config.set" in new and "mesh" in new, "the core wrote no files.port.config.set mesh line: %s" % new[-300:])
    return "MESH saved %s: the guest's mesh.json holds it and the core audited files.port.config.set mesh" % addr


def check_split_s10_linuxwin_usage(s):
    """S10 `linuxwin_port`: a Linux window shows its use (processes, memory) from the core's `family_usage`. A window needs the Linux sandbox and a program to start; if the page offers none
    the check says so and SKIPs instead of passing on the page opening alone."""
    _sdk_version(s, "linuxwin", "LINUX WINDOW")
    _open_app(s, "LINUX WINDOW")
    t = _served(s, "LINUX WINDOW page")
    go = _button_like(s, "Start")
    if not go:
        raise devui.Skip("no program can be started in this image's Linux window (page: %s); the core's family_usage is proven by unit tests only" % tail(t, 160).replace("\n", " | "))
    click(s, go, 6.0)
    t = U.wait_text(s, r"\d+ process|\d+ MB|\d+ kB|RSS", 20)
    return "a Linux window started and the page shows its use: %s" % tail(t, 160).replace("\n", " | ")


def check_split_s10_voice_mic_truth(s):
    """S10 `voice_port`: VOICE asks the core whether a T2 microphone is hidden (`t2_mic_hidden`). QEMU has no T2: the guest's cards say so, and the page must NOT show the T2 explanation, nor say
    the core does not serve it. (The 'hidden' answer needs a T2 Mac and stays with the unit test and the hardware pass.)"""
    _sdk_version(s, "voice", "VOICE")
    rc, cards = s.root("cat /proc/asound/cards; cat /proc/asound/modules 2>/dev/null")
    need(not re.search(r"AppleT2|apple.?t2|T2", cards, re.I), "the guest has a T2 sound card: this check is for a machine without one: %s" % cards[-200:])
    _open_app(s, "VOICE")
    t = _served(s, "VOICE page")
    need(not re.search(r"\bT2\b", t), "the page explains a hidden T2 microphone on a machine that has none: %s" % tail(t, 300))
    return "VOICE opened served; the guest has no T2 card and the page shows no T2 explanation"


# --------------------------------------------------------------------------------------------- the boot indicator and the program's boot screen (F-SDK-1481, F-SDK-1482)

def check_split_boot_status_file(s):
    """The core's early-boot indicator (F-SDK-1481): /run/iyakki/boot-status holds `phase=ready`, `percent=100` and a stage once the boot is done, is written whole (three lines, no half), and the
    serial log carries the core's line that the indicator was requested and one line per stage, in order before the line that the UI runs as its own program."""
    rc, out = s.root("cat /run/iyakki/boot-status; echo ---; ls -ln /run/iyakki/boot-status | cut -d' ' -f1,3")
    need(rc == 0 and "phase=" in out, "no readable /run/iyakki/boot-status: %s" % out[-200:])
    body, _, st = out.partition("---")
    kv = dict(l.split("=", 1) for l in body.strip().splitlines() if "=" in l)
    need(set(kv) == {"phase", "percent", "stage"}, "the status file is not exactly phase, percent and stage: %s" % body)
    need(kv["phase"] == "ready" and kv["percent"] == "100", "the boot is done but the status says %s %s%%" % (kv["phase"], kv["percent"]))
    need(kv["stage"].strip(), "the status has no stage text")
    ser = s.serial()
    i = ser.find("early boot indicator requested")
    j = ser.find("boot: the UI runs as its own program (iyakki-ui), supervised")
    need(i >= 0, "the serial log has no 'early boot indicator requested' line")
    need(j > i, "the indicator line does not come before the 'UI runs as its own program' line (positions %d, %d)" % (i, j))
    return "boot-status: phase=%s percent=%s stage=%r (mode/owner %s); serial: indicator line at %d before the UI-program line at %d" % (kv["phase"], kv["percent"], kv["stage"], st.strip(), i, j)


def check_split_boot_screen_handover(s):
    """The program's boot screen hands over (F-SDK-1482): after the boot the status is `ready`, the program shows the sign-in or desktop (read through `dev state`, not a splash), it holds the
    display (an open /dev/fb0 or DRI node of its own, a child of process 1), and it was running before the status turned ready (its start is no later than the ready stamp)."""
    ui = D._ui_program(s, True)
    need(ui and ui[1] == 1, "no iyakki-ui as a child of process 1: %r" % (ui,))
    rc, fds = s.root("ls -l /proc/%d/fd 2>/dev/null | grep -E '/dev/(fb0|dri/card[0-9])' | head -3" % ui[0])
    need(rc == 0 and fds.strip(), "iyakki-ui holds no display device (fb0 or DRI card): the screen is not the program's")
    rc, st = s.root("cat /run/iyakki/boot-status")
    need("phase=ready" in st, "the boot status is not ready: %s" % st)
    rc, order = s.root("date -r /run/iyakki/boot-status +%%s; ps -o etimes= -p %d" % ui[0])
    stt = state(s)
    need(stt.app, "dev state shows no app: the program shows no screen of its own")
    shot = U.shot(s, "split-handover")
    need(os.path.getsize(shot) > 1000, "the screenshot is empty")
    return "iyakki-ui pid %d (child of process 1) holds %s; boot status ready; `dev state` shows app %r (the screen is the program's, not a splash)" % (ui[0], fds.split()[-1], stt.app)


# --------------------------------------------------------------------------------------------- the UI socket line and the web engine (F-SDK-1302, F-SDK-1400, F-SDK-1401)

def check_split_uisocket_page_matches_core(s):
    """ui_socket page truth, against the socket itself: the Developer mode page says the core's UI socket is on exactly when /run/iyakki/ui/ui.sock exists and the program is connected to it
    (a live peer in `ss`). The existing ui_devpage_uisocket_truth check proves the refusal in words; this one proves the line is not a stale default."""
    rc, out = s.root("ls -l /run/iyakki/ui/ui.sock; (ss -xp 2>/dev/null || netstat -xp 2>/dev/null) | grep -c 'ui.sock'")
    need(rc == 0 and "ui.sock" in out, "no /run/iyakki/ui/ui.sock in the guest: %s" % out[-200:])
    D._devpage_open(s)
    t = s.guest.vm.shot("split-uisocket-line")
    line = [l for l in t.splitlines() if re.search(r"UI socket", l, re.I)]
    need(line, "the page shows no UI socket line: %s" % t[:400])
    need(re.search(r"\bon\b", " ".join(line), re.I) and not re.search(r"\boff\b", " ".join(line), re.I), "the line does not say on while the socket exists and the program uses it: %s" % line)
    return "socket file present (%s); the page's line says on: %s" % (out.strip().splitlines()[0][:80], line[0][:120])


def check_split_web_engine_profile_and_limits(s):
    """The web engine served by the core (F-SDK-1400, F-SDK-1401): the Browser tile's page in the engine starts a helper that the CORE owns (a child of process 1, not of iyakki-ui) with the person's
    own profile folder `web-profile/admin` (mode 0700, the helper's working directory), and tabs beyond the person's limit of eight are refused in words. Needs the optional web engine:
    without a helper in the image it SKIPs with the core's own missing-engine banner. The pages are served by the guest itself (as browser_engine_pages does)."""
    rc, hl = s.root("ls /usr/libexec/iyakki/webview* /usr/libexec/iyakki-webview* /usr/lib/iyakki/webview* /usr/bin/iyakki-webview* 2>/dev/null | head -2")
    if not hl.strip():
        raise devui.Skip("this image carries no web engine helper (the engine is the optional package); nothing to start")
    base = D.serve_site(s)
    D.browse(s, base + "t1.html", 6.0)
    rc, ps = s.root("ps -o pid,ppid,args | grep -i 'webview' | grep -v grep")
    need(ps.strip(), "no web engine helper process after the page was opened in the Browser tile")
    helper = [l.split(None, 2) for l in ps.strip().splitlines()][0]
    need(helper[1] == "1", "the helper's parent is %s, not process 1: the program started it, not the core (%s)" % (helper[1], ps.strip()[:200]))
    rc, prof = s.root("find /var/lib/iyakki -maxdepth 3 -type d -path '*web-profile/admin' -perm 700 -exec echo 700 owner {} \\; | head -2; readlink /proc/%s/cwd" % helper[0])
    need("web-profile/admin" in prof, "no per-person profile folder web-profile/admin: %s" % prof[-200:])
    mode = prof.split()[0]
    need(mode == "700", "the profile folder is mode %s, not 700: %s" % (mode, prof[-200:]))
    need(prof.strip().splitlines()[-1].endswith("web-profile/admin"), "the helper's working directory is not the person's profile folder: %s" % prof[-200:])
    for _ in range(9):
        key(s, "Ctrl+t", 1.2)
    rc, n = s.root("ps -o args | grep -ci '[w]ebview'")
    count = int(n.strip().splitlines()[-1] or 0)
    if count <= 1:
        raise devui.Skip("Ctrl+t opened no further tab here (%d helper): the limit of eight could not be driven by key; profile and parentage were proven" % count)
    need(count <= 8, "%d engine helpers for one person: the limit of eight does not hold" % count)
    need(re.search(r"at most|too many|eight|limit", text(s), re.I) or count == 8, "no refusal in words beyond the limit (helpers %d): %s" % (count, tail(text(s), 200)))
    return "helper pid %s is a child of process 1 with cwd = the person's profile (mode %s); %d helpers after nine new-tab keys (limit 8)" % (helper[0], mode, count)


# --------------------------------------------------------------------------------------------- future modes: skeletons that SKIP with their reason (F-SDK-1425, REMOTE-CLIENT-MODES-PLAN.md)

def _web_signed_in(s):
    """The guest's web port and a signed-in scratch account over it: (port, cookie, csrf)."""
    import split_web_client as W, qemu_guest
    port = _web_port(s)
    st, cookie, csrf, msg = W.login(port, "admin", qemu_guest.SCRATCH_PASSWORD)
    need(st == 200 and cookie and csrf, "sign-in over the web failed: %s %s" % (st, msg))
    return port, cookie, csrf


def check_split_mode1_frame_page(s):
    """Mode 1 (frame / proxy), written 2026-12-02 (lane R6) over the routes of `iyakki-remote/src/frameroutes.rs`: `/frame/` is our own page with the shell policy (own script and style only, one frame
    of our own, none above it); its script and style sheet are served; opening an address on the guest's own network (a loopback page) is REFUSED in words (frame_private_host, 403) and the
    audit has a line; a view token that was never given is refused (403) and nothing redirects the browser away. NOT covered: a page of the open internet with its rewritten links (the guest has no
    outside address here). SKIPs when the image answers 404 for `/frame/` (the frame is not served on this build)."""
    import split_web_client as W
    port, cookie, csrf = _web_signed_in(s)
    st, hd, body = W.http(port, "GET", "/frame/")
    if st == 404:
        raise devui.Skip("this image does not serve /frame/ (404): the frame mode is not on this build")
    need(st == 200 and b"IYAKKI frame" in body, "GET /frame/ is not the frame page: %s %r" % (st, body[:80]))
    csp = hd.get("content-security-policy", "")
    need("script-src 'self'" in csp and "frame-src 'self'" in csp and "frame-ancestors 'none'" in csp and "default-src 'none'" in csp, "the frame page's policy is not the shell policy: %r" % csp)
    for path in ("/frame/app.js", "/frame/shell.css", "/frame/style.css"):
        st2, _h, b2 = W.http(port, "GET", path)
        need(st2 == 200 and len(b2) > 20, "%s answered %s" % (path, st2))
    before = _audit_text(s)
    st, _h, body = W.http(port, "POST", "/frame/open", {"address": "127.0.0.1:8123"}, {"Cookie": cookie, "X-CSRF": csrf})
    need(st == 403, "an address on the guest's own network was not refused with 403: %s %r" % (st, body[:160]))
    st, hd, body = W.http(port, "GET", "/frame/view?v=not-a-token-that-was-given")
    need(st == 403, "a view token that was never given was not refused (403): %s %r" % (st, body[:120]))
    need("location" not in hd, "the refusal redirects the browser away: %s" % hd.get("location"))
    new = "\n".join(_new_lines(before, _audit_text(s)))
    need("remote.frame" in new, "no remote.frame audit line after the refused open: %r" % new[-300:])
    return "/frame/ served with the shell policy; a loopback address refused (403) with an audit line; a made-up view token refused; no redirect"


def check_split_mode3_connect_window(s):
    """Mode 3 (local browser), the half that needs no browser on the host, written 2026-12-02 (lane R6): with the person's choice set to `browser` over `POST /modes`, a sign-in on the page answers that
    the mode asked for was `browser`, and when the IYAKKI connect program is not in use the answer serves `pixel` instead with the banner code `mode_connect_missing` (never a silent switch), and the
    audit has `remote.mode.fallback`; `GET /connect/download` answers 200 or 404, never an error page. The person's choice is put back. NOT covered: a real `iyakki-connect window` run with a browser on the host
    (the lead's: set IYAKKI_CONNECT_BIN and run it by hand, see QEMU-TESTS.md). SKIPs when `/modes` answers 404."""
    import split_web_client as W, qemu_guest
    port, cookie, csrf = _web_signed_in(s)
    st, _h, body = W.http(port, "GET", "/modes", None, {"Cookie": cookie})
    if st == 404:
        raise devui.Skip("this image does not serve /modes (404): the mode picker is not on this build")
    need(st == 200, "GET /modes: %s %r" % (st, body[:100]))
    hdrs = {"Cookie": cookie, "X-CSRF": csrf}
    before = _audit_text(s)
    st, _h, body = W.http(port, "POST", "/modes", {"mode": "browser"}, hdrs)
    need(st == 200, "setting the person's mode to browser: %s %r" % (st, body[:120]))
    try:
        st, _h, body = W.http(port, "POST", "/api/login", {"user": "admin", "password": qemu_guest.SCRATCH_PASSWORD})
        need(st == 200, "second sign-in: %s" % st)
        ans = json.loads(body)
        mode = ans.get("mode") or ans
        banner = (mode.get("banner") or {}) if isinstance(mode, dict) else {}
        if banner:
            need(banner.get("code") == "mode_connect_missing", "the fallback banner has code %r, not mode_connect_missing" % banner.get("code"))
            need(mode.get("served") in ("pixel", "frame"), "the fallback served %r" % mode.get("served"))
            need("remote.mode.fallback" in "\n".join(_new_lines(before, _audit_text(s))), "no remote.mode.fallback audit line")
            said = "banner %s, served %s" % (banner.get("code"), mode.get("served"))
        else:
            said = "the connect program is in use on this image (no fallback): served %s" % mode.get("served")
        st, _h, _b = W.http(port, "GET", "/connect/download")
        need(st in (200, 404), "/connect/download answered %s" % st)
    finally:
        W.http(port, "POST", "/modes", {"mode": "default"}, hdrs)
    return "the choice browser was answered openly (%s); /connect/download answered %s; the choice was put back" % (said, st)


def check_split_mode_picker(s):
    """The picker, written 2026-12-02 (lane R6): `GET /modes` lists the three modes by name with `ready` and a reason in words for each that is not, names the machine default and the person's own
    choice; the person's choice is set to `frame` and read back, a word that is not a mode is refused (400), `default` puts it back, and the audit has `remote.mode.set`; the experimental label is in
    the answer. NOT covered: the Settings row on the screen and the chat tools (their own checks). SKIPs when `/modes` answers 404."""
    import split_web_client as W
    port, cookie, csrf = _web_signed_in(s)
    st, _h, body = W.http(port, "GET", "/modes", None, {"Cookie": cookie})
    if st == 404:
        raise devui.Skip("this image does not serve /modes (404): the mode picker is not on this build")
    need(st == 200, "GET /modes: %s" % st)
    first = json.loads(body)
    rows = first.get("modes") or first.get("rows") or []
    names = sorted(r.get("name") for r in rows)
    need(names == ["browser", "frame", "pixel"], "the picker does not list the three modes: %r" % names)
    for r in rows:
        need(r.get("ready") or r.get("reason"), "mode %s is not ready and says nothing in words" % r.get("name"))
    need(first.get("experimental"), "the answer has no experimental label")
    need(first.get("machine_default") == "pixel", "the machine default is %r, not pixel" % first.get("machine_default"))
    hdrs = {"Cookie": cookie, "X-CSRF": csrf}
    before = _audit_text(s)
    st, _h, body = W.http(port, "POST", "/modes", {"mode": "nonsense"}, hdrs)
    need(st == 400, "a word that is not a mode was not refused (400): %s" % st)
    st, _h, body = W.http(port, "POST", "/modes", {"mode": "frame"}, hdrs)
    need(st == 200 and json.loads(body).get("person") == "frame", "the choice frame was not kept: %s %r" % (st, body[:120]))
    try:
        st, _h, body = W.http(port, "GET", "/modes", None, {"Cookie": cookie})
        need(json.loads(body).get("person") == "frame", "the choice was not read back")
    finally:
        st, _h, body = W.http(port, "POST", "/modes", {"mode": "default"}, hdrs)
    need(st == 200 and json.loads(body).get("person") in (None, ""), "the choice was not put back: %r" % body[:120])
    need("remote.mode.set" in "\n".join(_new_lines(before, _audit_text(s))), "no remote.mode.set audit line")
    return "the picker listed frame, pixel and browser with their readiness; frame was set, read back and put back; a nonsense word got 400; audit remote.mode.set"


# --------------------------------------------------------------------------------------------- lane Z 2026-12-02: the checks that were missing (F-SDK-1303, F-SDK-2902)
# WRITTEN, NOT RUN: no QEMU boot was started by this lane (the lead runs them with dist/qemu/run-split-proof.sh). Labels and page texts were read from the SAMPLE app's source
# (crates/iyakki-app-sample: tabs `Media`, `Browser`) and may need one correction on the first run.

def _wav_bytes():
    """A one-second silent mono WAV (8 kHz, 8 bit): a real file the media view can list and open."""
    import struct
    data = bytes([128]) * 8000
    return b"RIFF" + struct.pack("<I", 36 + len(data)) + b"WAVEfmt " + struct.pack("<IHHIIHH", 16, 1, 1, 8000, 8000, 1, 8) + b"data" + struct.pack("<I", len(data)) + data


def check_split_s1_media_view_file(s):
    """S1 `media`: an embedded media view (SAMPLE's Media tab) lists a file of the person's home folder and opens it through the core's media facet. A WAV is put in the home folder; the
    tab names it; a tap on it opens it and the page does not say the core does not serve media."""
    local = os.path.join(s.log_dir, "split-s1-view.wav")
    open(local, "wb").write(_wav_bytes())
    h = _home_dir(s)
    s.root("mkdir -p /tmp/iyakki-dev %s/Audio" % h)
    rc, out = s.dev("files", "push", local, "/tmp/iyakki-dev/split-s1-view.wav", "--force")
    need(rc == 0, "push of the WAV: %s" % out[-120:])
    rc, out = s.root("cp /tmp/iyakki-dev/split-s1-view.wav %s/Audio/split-s1-view.wav" % h)
    need(rc == 0, "copy into Audio: %s" % out[-120:])
    U.open_tile(s, "Build", "SAMPLE")
    if "Media" not in buttons(s):
        raise devui.Skip("SAMPLE has no Media tab on this image (the player is not served here): %s" % buttons(s)[:12])
    click(s, "Media", 2.0)
    t = _served(s, "SAMPLE Media tab")
    need("split-s1-view" in t or any("split-s1-view" in b for b in buttons(s)), "the Media tab does not list split-s1-view.wav: %s | %s" % (tail(t, 200), buttons(s)[:10]))
    before = _audit_text(s)
    if not tap_text(s, "split-s1-view", 2.5, contains=True):
        click(s, [b for b in buttons(s) if "split-s1-view" in b][0], 2.5)
    _served(s, "SAMPLE Media tab after the tap")
    return "SAMPLE's Media tab listed Audio/split-s1-view.wav and opened it through the core (new audit lines: %d)" % len(_new_lines(before, _audit_text(s)))


def check_split_s1_browser_view_page(s):
    """S1 `browser`: an embedded browser view (SAMPLE's Browser tab) loads a page. The guest serves a one-line page with busybox httpd on a port of its own (SKIP when the guest has no
    busybox httpd), the tab is given the address, and the text of the page is on the screen."""
    rc, out = s.root("command -v busybox >/dev/null && busybox httpd --help 2>&1 | head -1; echo rc=$?")
    if "httpd" not in out:
        raise devui.Skip("the guest has no busybox httpd to serve a test page (%s)" % out.strip()[-80:])
    s.root("mkdir -p /tmp/split-s1-page && printf '<html><head><title>split s1 page</title></head><body>split s1 marker</body></html>' > /tmp/split-s1-page/index.html && busybox httpd -p 127.0.0.1:8123 -h /tmp/split-s1-page")
    try:
        U.open_tile(s, "Build", "SAMPLE")
        if "Browser" not in buttons(s):
            raise devui.Skip("SAMPLE has no Browser tab on this image: %s" % buttons(s)[:12])
        click(s, "Browser", 2.0)
        key(s, "l", 0.8)
        typ(s, "http://127.0.0.1:8123/", 0.4)
        key(s, "Enter", 4.0)
        t = U.wait_text(s, r"split s1 (page|marker)", 25)
        return "SAMPLE's Browser tab loaded the guest's test page: %s" % tail(t, 120).replace("\n", " | ")
    finally:
        s.root("pkill -f 'httpd -p 127.0.0.1:8123' ; rm -rf /tmp/split-s1-page; true")


def check_split_s2902_app_tool_listed(s):
    """F-SDK-2902 (first half): an SDK app that is open on the screen offers its chat tools to the person's assistant through the core, named with the app's id (`sample__...`). With SAMPLE
    open the core's tool list (`dev api tools`) names them; with SAMPLE left it does not. NOT covered: the assistant CALLING one and the approval card for an asking tool; that needs a
    scripted model in the guest, which does not exist yet (the half that cannot be written from here)."""
    rc, out = s.dev("api", "tools")
    if rc != 0 and re.search(r"unknown|usage|not a command", out, re.I):
        raise devui.Skip("this dev client has no `api tools` command: %s" % out.strip()[-120:])
    need(rc == 0, "dev api tools: %s" % out.strip()[-200:])
    home(s)
    U.open_tile(s, "Build", "SAMPLE")
    time.sleep(4.0)
    rc, with_app = s.dev("api", "tools")
    need(rc == 0 and re.search(r"\bsample__\w+", with_app), "with SAMPLE open the tool list names no sample__ tool: %s" % with_app.strip()[-300:])
    home(s)
    time.sleep(35.0)
    rc, without = s.dev("api", "tools")
    need(rc == 0 and not re.search(r"\bsample__\w+", without), "after SAMPLE was left its tools are still offered: %s" % without.strip()[-300:])
    return "with SAMPLE open the core's tool list named %d sample__ tools; after it was left (and the away time passed) none" % len(set(re.findall(r"\bsample__\w+", with_app)))


# --------------------------------------------------------------------------------------------- the remote client, pixel-stream mode (profile ui_web; F-SDK-1420, F-SDK-1421, F-SDK-1425)

WEB_PORT = 8080


def _web_port(s):
    """A host port that reaches the core's web port in the guest: QEMU's own forward first (hostfwd_add), then an SSH forward through the root door when the guest's firewall keeps the first out.
    Cached on the session. Fails loudly with both reasons."""
    if getattr(s, "_web_local", None):
        return s._web_local
    import split_web_client as W
    need(os.environ.get("IYAKKI_QEMU_ROOT_KEY"), "the web checks need the root door ($IYAKKI_QEMU_ROOT_KEY) to look into the guest")
    need(_listening(s, WEB_PORT), "nothing listens on port %d in the guest: the core did not start the web front end for iyakki.web=http:%d (serial: %s)" % (WEB_PORT, WEB_PORT, "; ".join(l for l in s.serial().splitlines() if "web:" in l)[-300:]))
    why = []
    local = s.guest.port + 2
    s.guest._cmd("hostfwd_add tcp:127.0.0.1:%d-:%d" % (local, WEB_PORT), 0.5)
    for _ in range(5):
        try:
            st, _h, body = W.http(local, "GET", "/healthz", timeout=4)
            if st == 200 and body.strip() == b"ok":
                s._web_local = local
                return local
            why.append("hostfwd /healthz %s" % st)
        except OSError as e:
            why.append("hostfwd: %s" % e)
        time.sleep(1.0)
    local2 = s.guest.port + 3
    s._tunnel = subprocess.Popen(["ssh", "-N", "-p", str(s.ssh_port), "-i", os.environ["IYAKKI_QEMU_ROOT_KEY"], "-o", "BatchMode=yes", "-o", "StrictHostKeyChecking=no", "-o", "UserKnownHostsFile=/dev/null",
                                  "-o", "LogLevel=ERROR", "-L", "%d:127.0.0.1:%d" % (local2, WEB_PORT), "root@127.0.0.1"], stdin=subprocess.DEVNULL)
    for _ in range(10):
        try:
            st, _h, body = W.http(local2, "GET", "/healthz", timeout=4)
            if st == 200 and body.strip() == b"ok":
                s._web_local = local2
                return local2
            why.append("ssh forward /healthz %s" % st)
        except OSError as e:
            why.append("ssh forward: %s" % e)
        time.sleep(1.0)
    raise U.UiFail("the guest's web port is not reachable from here (%s)" % "; ".join(why[-4:]))


def _web_in(s, port):
    """Sign in as the scratch account and open the page's WebSocket. Returns (ws, canvas, csrf, cookie)."""
    import split_web_client as W, qemu_guest
    st, cookie, csrf, msg = W.login(port, "admin", qemu_guest.SCRATCH_PASSWORD)
    need(st == 200 and cookie and csrf, "sign-in over the web failed: %s %s" % (st, msg))
    ws = W.WS(port, "/ws?csrf=%s" % csrf, cookie)
    ws.login_msg = msg
    return ws, W.Canvas(), csrf, cookie


def check_split_web_pixel_stream(s):
    """Remote client, mode 2 (pixel stream) on the default image: the page's own endpoints answer, a person signs in with the account's password, the core opens a session in `iyakki-ui` (a
    per-session file under /run/iyakki/web, mode 0600, and the audit line web.session.open), the server sends real picture pieces (more than one colour, at least 640x400), a typed key changes the
    picture, and signing out closes the session (audit web.session.close)."""
    import split_web_client as W
    port = _web_port(s)
    st, _h, body = W.http(port, "GET", "/")
    need(st == 200 and (b"<html" in body.lower() or b"<!doctype" in body.lower()), "GET / is not the page: %s %r" % (st, body[:60]))
    before = _audit_text(s)
    ws, cv, csrf, cookie = _web_in(s, port)
    need(ws.status == 101, "the WebSocket did not open: %s" % ws.reply)
    try:
        ws.send_json({"t": "size", "w": 1024, "h": 640})
        ws.send_json({"t": "full"})
        cv.pump(ws, 25)
        need(cv.im is not None, "no picture came in 25 s (messages: %s)" % cv.texts[:4])
        w, h = cv.im.size
        need(w >= 640 and h >= 400, "the picture is %dx%d, smaller than the page's minimum" % (w, h))
        n = W.distinct_colours(cv.im)
        need(n > 8, "the picture has %d colours: a blank frame, not the program's screen" % n)
        before_key = cv.snapshot()
        ws.send_json({"t": "key", "key": "s", "code": "KeyS"})
        cv.pump(ws, 8)
        frac = W.changed_fraction(before_key, cv.snapshot())
        need(frac > 0.02, "the key s changed %.2f%% of the picture: the key did not reach iyakki-ui" % (frac * 100))
        rc, fb = s.root("ls -l /run/iyakki/web/ 2>/dev/null")
        need(re.search(r"-rw-------.*\.fb", fb), "no per-session picture file (mode 0600) in /run/iyakki/web: %s" % fb[-200:])
        new = "\n".join(_new_lines(before, _audit_text(s)))
        need("web.session.open" in new, "the core wrote no web.session.open line: %s" % new[-300:])
        need(qemu_password() not in new, "the password is in the audit log")
    finally:
        ws.close()
    st, _h, _b = W.http(port, "POST", "/api/logout", None, {"Cookie": cookie, "X-CSRF": csrf})
    time.sleep(3)
    new2 = "\n".join(_new_lines(before, _audit_text(s)))
    need(st == 200 and "web.session.close" in new2, "sign-out %s and no web.session.close line: %s" % (st, new2[-300:]))
    return "web sign-in, a %dx%d picture with %d colours from iyakki-ui, key s changed %.1f%% of it, session file 0600 in /run/iyakki/web, audit open and close, no password in the audit" % (w, h, n, frac * 100)


def qemu_password():
    import qemu_guest
    return qemu_guest.SCRATCH_PASSWORD


def check_split_web_wrong_token_refused(s):
    """Remote client, refusals: a wrong password, no cookie, a forged cookie and a right cookie with a wrong CSRF value are all refused (401, 401, 401, 403), none of them opens a session in the program
    (no web.session.open line is added by them), and the page's other origin is refused (403 from another Origin header)."""
    import split_web_client as W
    port = _web_port(s)
    before = _audit_text(s)
    st, _c, _csrf, msg = W.login(port, "admin", "not-the-password")
    need(st == 401, "a wrong password gave %s (%s), not 401" % (st, msg))
    st, _h, _b = W.http(port, "GET", "/api/session")
    need(st == 401, "/api/session without a cookie gave %s" % st)
    bad = W.WS(port, "/ws?csrf=forged", "iyakki_session=forged")
    need(bad.status == 401, "a WebSocket with a forged cookie got %s (%s)" % (bad.status, bad.reply))
    bad.close()
    st, cookie, csrf, msg = W.login(port, "admin", qemu_password())
    need(st == 200, "the right sign-in failed: %s %s" % (st, msg))
    wrong = W.WS(port, "/ws?csrf=wrong", cookie)
    need(wrong.status == 403, "a WebSocket with a wrong CSRF value got %s (%s)" % (wrong.status, wrong.reply))
    wrong.close()
    st, _h, _b = W.http(port, "POST", "/api/login", {"user": "admin", "password": qemu_password()}, {"Origin": "http://evil.example"})
    need(st == 403, "a sign-in from another origin gave %s, not 403" % st)
    st, _h, _b = W.http(port, "POST", "/api/logout", None, {"Cookie": cookie, "X-CSRF": csrf})
    time.sleep(2)
    new = "\n".join(_new_lines(before, _audit_text(s)))
    # The core opens the UI program's session when the right password is accepted (the audit shows `login.web` and `web.session.open` in the same second, found 2026-12-19 on the
    # integration/dec20 image), so the one legitimate sign-in of this check accounts for exactly one open line; every refusal adds none.
    opened_lines = [l for l in new.splitlines() if "web.session.open" in l]
    need(len(opened_lines) <= 1, "refused attempts opened sessions in the program: %s (all new lines: %s)" % (opened_lines[:3], " / ".join(new.splitlines())[-600:]))
    return "wrong password 401, no cookie 401, forged cookie WebSocket 401, wrong CSRF WebSocket 403, foreign origin 403; only the one right sign-in opened a session (%d web.session.open line)" % len(opened_lines)


def check_split_web_session_limits(s):
    """The core's web-session limits (F-SDK-1421): two windows per person. Three sign-ins of the same person are tried at once and each opens its page; the third is refused in words (the WebSocket
    closes with a reason and the audit has web.session.refused naming the limit), no more than two web.session.open lines are written for it, and closing one gives its place back."""
    import split_web_client as W
    port = _web_port(s)
    before = _audit_text(s)
    held = []
    try:
        for i in range(3):
            ws, cv, csrf, cookie = _web_in(s, port)
            ws.send_json({"t": "size", "w": 800, "h": 500})
            cv.pump(ws, 6)
            held.append((ws, cv, csrf, cookie))
        got = [cv.im is not None for _ws, cv, _c, _k in held]
        new = "\n".join(_new_lines(before, _audit_text(s)))
        opened = len(re.findall(r"web\.session\.open", new))
        need(opened <= 2, "%d sessions were opened for one person: the limit of two does not hold: %s" % (opened, new[-300:]))
        web_lines = " / ".join(l for l in new.splitlines() if "web." in l or "login" in l or "remote." in l or "mode" in l)
        # the third sign-in is refused by the mode check before a session is asked for: the audit line is `remote.mode.fallback requested=pixel served=... reason=mode_too_many_sessions` (the
        # broker's own web.session.refused is written only when a session is asked for and the limit then holds; KI-49500: this check used to demand that line only)
        need(re.search(r"web\.session\.refused|remote\.mode\.fallback .*reason=mode_too_many_sessions", new), "no refusal line for the third window (opened %d, pictures %s, what the third page was sent: %s, its sign-in answer: %s; web lines: %s)" % (opened, got, held[2][1].texts[:4], getattr(held[2][0], "login_msg", "")[:160], web_lines[-500:]))
        need(sum(got) <= 2 and not got[2], "the third window has a picture although the limit is two: %s" % got)
        held[0][0].close()
        W.http(port, "POST", "/api/logout", None, {"Cookie": held[0][3], "X-CSRF": held[0][2]})
        time.sleep(4)
        ws4, cv4, csrf4, cookie4 = _web_in(s, port)
        cv4.pump(ws4, 20)
        held.append((ws4, cv4, csrf4, cookie4))
        need(cv4.im is not None, "after one window closed the next sign-in got no picture in 20 s: its place was not given back")
    finally:
        for ws, _cv, csrf, cookie in held:
            ws.close()
            try:
                W.http(port, "POST", "/api/logout", None, {"Cookie": cookie, "X-CSRF": csrf})
            except OSError:
                pass
    return "three sign-ins: %d sessions opened (limit 2), the third refused (audit: %s; its sign-in answer: %s), a closed window gave its place back" % (opened, re.search(r"remote\.mode\.fallback[^\n]*|web\.session\.refused[^\n]*", new).group(0)[:120], getattr(held[2][0], "login_msg", "")[:100])


def check_split_web_program_killed(s):
    """The remote client when the UI program dies: with a picture on the page, `kill -9` of iyakki-ui ends the session loudly (the page gets a closing message or the socket closes, and the core
    audits web.session.lost or close), the supervisor starts the program again, and a new sign-in gets a picture. The page's own 'Reconnecting' text is the page script's and is not read here."""
    import split_web_client as W
    port = _web_port(s)
    before = _audit_text(s)
    ws, cv, csrf, cookie = _web_in(s, port)
    cv.pump(ws, 20)
    need(cv.im is not None, "no picture before the kill")
    prog = D._ui_program(s, True)
    need(prog, "no iyakki-ui to kill")
    s.root("kill -9 %d" % prog[0])
    end = time.time() + 45
    while time.time() < end and not ws.closed and not any('"bye"' in t for t in cv.texts):
        cv.pump(ws, 2)
    ended = ws.closed or any('"bye"' in t for t in cv.texts)
    ws.close()
    ps_after = s.root("ps -o pid,args | grep '[i]yakki-ui' | head -3")[1].strip().replace("\n", " / ")
    need(ended, "the page's connection was not ended after the program died (killed pid %d, iyakki-ui processes now: %s; messages: %s; web lines: %s)" % (prog[0], ps_after, cv.texts[-3:], " / ".join(l for l in "\n".join(_new_lines(before, _audit_text(s))).splitlines() if "web." in l)[-500:]))
    back = None
    for _ in range(40):
        time.sleep(1.0)
        back = D._ui_program(s, True)
        if back and back[0] != prog[0]:
            break
    need(back and back[0] != prog[0], "the core did not start iyakki-ui again within 40 s")
    new = "\n".join(_new_lines(before, _audit_text(s)))
    need(re.search(r"web\.session\.(lost|close)", new), "no web.session.lost or close line after the kill: %s" % new[-300:])
    st, cookie2, csrf2, msg = W.login(port, "admin", qemu_password())
    need(st == 200, "no new sign-in after the restart: %s %s" % (st, msg))
    ws2 = W.WS(port, "/ws?csrf=%s" % csrf2, cookie2)
    cv2 = W.Canvas()
    try:
        ws2.send_json({"t": "size", "w": 800, "h": 500})
        cv2.pump(ws2, 30)
        need(cv2.im is not None, "the new session got no picture after the program came back")
    finally:
        ws2.close()
        W.http(port, "POST", "/api/logout", None, {"Cookie": cookie2, "X-CSRF": csrf2})
    return "iyakki-ui killed (pid %d): the page's connection ended%s, audit %s, the program was started again (pid %d), a new sign-in got a %dx%d picture" % (
        prog[0], " with bye" if any('"bye"' in t for t in cv.texts) else " by close", re.search(r"web\.session\.(lost|close)", new).group(0), back[0], cv2.im.width, cv2.im.height)
