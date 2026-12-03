#!/usr/bin/env python3
"""Run the row proofs (dist/qemu/row-proofs.list, proof files in dist/qemu/proofs.d/) in ONE QEMU boot per profile and write a result file.

    python3 dist/qemu/row-proofs.py [BUILD_DIR] [--only PROOF[,PROOF]] [--list] [--out DIR] [--keep]
    python3 dist/qemu/row-proofs.py --host BIN [--only ...]      # development only: run the scripts on THIS computer with the `iyakki` BIN; the result says host and is never accepted for a raise

BUILD_DIR holds images/bzImage and images/rootfs.cpio.zst (default $IYAKKI_QEMU_BUILD). $IYAKKI_CLIENT is a built `iyakki` (the runner builds nothing). The guest is
booted like the one of session-checks.py (a scratch account made by typing, developer mode, pairing by the code read off the screen) and every proof script runs
inside it through `iyakki dev shell`. The guest is on 127.0.0.1 and deleted at the end.
Output (--out, default ~/iyakki-work/row-proof-runs/<date-time>, `latest` links to it): results.json (per proof and per ROW: PASS, FAIL or SKIP and the evidence line),
one PROOF.txt per proof with the full output, serial.log. `python3 dist/features/propose-raise.py RESULTS.json` turns a real run into a proposed FEATURES.md change.
Exit status: 0 every selected proof passed, 1 a proof failed, 2 the guest could not be booted or paired.
"""
import argparse, json, os, shutil, subprocess, sys, tempfile, time, traceback

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.join(ROOT, "dist", "devtest"))
import row_proofs_lib as lib

PROFILES = {"ram": {}, "data": {"data_disk": True}}


def run_host(script, bin_dir, timeout, scratch):
    env = dict(os.environ, PATH=bin_dir + os.pathsep + os.environ["PATH"], IYAKKI_PROOF_DIR=scratch, HOME=scratch)
    try:
        r = subprocess.run(["sh", "-c", script], capture_output=True, text=True, timeout=timeout, env=env, stdin=subprocess.DEVNULL)
    except subprocess.TimeoutExpired:
        return 124, "timed out after %ss" % timeout
    return r.returncode, r.stdout + r.stderr


def run_ui(sess, proof):
    """The steps of a `--- ui` proof on the guest's own screen; the output is the screen text at every `snap` (and the button labels at `buttons`)."""
    import session_ui as ui
    out = []
    for step in proof["ui"]:
        why = lib.ui_step_safe(step, ui.state(sess).app.lower() == "home")
        if why:
            return 98, "refused step %r: %s" % (step, why)
        verb, _, arg = step.partition(" ")
        if verb == "settings":
            ui.open_settings(sess, arg)
        elif verb == "tile":
            group, tile = [x.strip() for x in arg.split("|", 1)]
            ui.open_tile(sess, group, tile)
        elif verb == "home":
            ui.home(sess)
        elif verb == "key":
            ui.key(sess, arg)
        elif verb == "click":
            ui.click(sess, arg, 1.2)
        elif verb == "wait":
            ui.wait_text(sess, arg)
        elif verb == "snap":
            out.append(ui.text(sess))
        elif verb == "buttons":
            out.append("BUTTONS: " + " ; ".join(ui.buttons(sess)))
        elif verb == "ocr":
            name, l, t, r, b = arg.split()
            out.append("OCR %s: %s" % (name, lib.ocr_box(ui.shot(sess, "ocr-" + name), [int(l), int(t), int(r), int(b)])))
        elif verb == "swatch":
            name, fx, fy, label = arg.split(None, 3)
            st = ui.state(sess)
            b = st.button(label)
            if b is None:
                return 99, "swatch %s: no button %r" % (name, label)
            out.append("PIXEL %s %s" % (name, lib.pixel_in_box(ui.shot(sess, "swatch-" + name), (b.x, b.y, b.w, b.h), (st.width, st.height), int(fx), int(fy))))
        elif verb == "pixel":
            name, x, y = arg.split()
            out.append("PIXEL %s %s" % (name, lib.pixel_at(ui.shot(sess, "pixel-" + name), int(x), int(y))))
    ui.home(sess)
    return 0, "\n".join(out)


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("build", nargs="?")
    ap.add_argument("--only")
    ap.add_argument("--list", action="store_true")
    ap.add_argument("--out")
    ap.add_argument("--keep", action="store_true")
    ap.add_argument("--host", metavar="BIN_DIR")
    a = ap.parse_args()
    entries = lib.read_list()
    problems = lib.check_consistency(entries)
    if problems:
        print("\n".join(problems)); return 2
    procs = lib.proofs_by_name(entries)
    if a.list:
        for n, (prof, rows, what) in procs.items():
            print("%-30s %-5s %-34s %s" % (n, prof, ",".join(rows), what))
        return 0
    want = list(procs)
    if a.only:
        want = a.only.split(",")
        unknown = [w for w in want if w not in procs]
        if unknown:
            print("unknown proof(s): %s (see --list)" % ", ".join(unknown)); return 2
    base = os.path.join(os.path.expanduser("~"), "iyakki-work", "row-proof-runs")
    out = os.path.abspath(a.out) if a.out else os.path.join(base, time.strftime("%Y%m%d-%H%M%S") + ("-host" if a.host else ""))
    os.makedirs(out, exist_ok=True)
    results, guest, boot_failed = {}, {}, False
    serial = []

    def record(name, prof, rc, output, t0):
        proof = lib.load_proof(name)
        ok, ev = lib.judge(proof, rc, output)
        status = "PASS" if ok else "FAIL"
        open(os.path.join(out, name + ".txt"), "w").write(output + "\n")
        results[name] = (status, ev, prof, round(time.time() - t0, 1))
        for r in procs[name][1]:
            print("%s %s %s (%.1f s)" % (status, r, name, time.time() - t0), flush=True)
        print("    " + ev[:400], flush=True)

    if a.host:
        scratch = tempfile.mkdtemp(prefix="row-proofs-", dir=os.environ.get("TMPDIR") or None)
        for n in want:
            proof = lib.load_proof(n)
            t0 = time.time()
            if proof["ui"]:
                print("SKIP %s: a screen proof needs the guest" % n); continue
            rc, o = run_host(lib.script_for(n, proof), os.path.abspath(a.host), proof["timeout"], scratch)
            record(n, procs[n][0], rc, o, t0)
        shutil.rmtree(scratch, ignore_errors=True)
        guest = {"host": True}
    else:
        build = os.path.abspath(a.build or os.environ.get("IYAKKI_QEMU_BUILD") or os.path.join(ROOT, "target", "buildroot-libre"))
        client = os.environ.get("IYAKKI_CLIENT") or os.path.join(ROOT, "target", "debug", "iyakki")
        if not os.access(client, os.X_OK):
            print("no client at %s (set IYAKKI_CLIENT to a built `iyakki`)" % client); return 2
        import session_lib
        for prof in [p for p in PROFILES if any(procs[n][0] == p for n in want)]:
            t0 = time.time()
            sess, err = None, None
            for attempt in (1, 2):
                sess = session_lib.Session(build, client, out, keep=a.keep, **PROFILES[prof])
                try:
                    sess.boot()
                    err = None
                    break
                except Exception as e:  # noqa: BLE001
                    err = e
                    print("profile %s: boot attempt %d failed: %s" % (prof, attempt, e), flush=True)
                    sess.stop()
            if err:
                print("profile %s: the guest could not be booted and paired: %s" % (prof, err)); boot_failed = True; continue
            print("profile %s: guest up and paired in %.0f s; shell approval %s" % (prof, time.time() - t0, "given" if sess.shell_ok else "NOT given"), flush=True)
            rc, ident = sess.sh('uname -r; . /etc/iyakki-release 2>/dev/null; echo "release=$VERSION"; iyakki --version | head -1; sha256sum /usr/bin/iyakki | cut -c1-16')
            guest[prof] = [l.strip() for l in ident.splitlines() if l.strip() and not l.startswith("Shell access")]   # kernel, release=, program version, sha of /usr/bin/iyakki
            for n in [x for x in want if procs[x][0] == prof]:
                proof = lib.load_proof(n)
                t1 = time.time()
                try:
                    rc, o = run_ui(sess, proof) if proof["ui"] else sess.sh(lib.script_for(n, proof), proof["timeout"])
                except Exception as e:  # noqa: BLE001
                    rc, o = 99, "%s: %s\n%s" % (type(e).__name__, e, traceback.format_exc()[-400:])
                record(n, prof, rc, o, t1)
            serial.append("===== profile %s =====\n%s" % (prof, sess.serial()))
            sess.stop()
        open(os.path.join(out, "serial.log"), "w").write("\n".join(serial))
    rows = lib.row_status(entries, {n: (v[0], v[1]) for n, v in results.items()})
    ran = set(results)
    rows = {r: v for r, v in rows.items() if set(v[1]) & ran}
    commit = ""
    if not a.host:
        try:
            commit = open(os.path.join(os.path.dirname(os.path.abspath(a.build or os.environ.get("IYAKKI_QEMU_BUILD") or "")), "COMMIT")).read().split()[1]
        except (OSError, IndexError):
            try:
                commit = open(os.path.join(os.path.abspath(a.build or os.environ.get("IYAKKI_QEMU_BUILD") or ""), "COMMIT")).read().split()[1]
            except (OSError, IndexError):
                commit = ""
    doc = {"kind": "row-proofs", "runner": "dist/qemu/row-proofs.py", "host": bool(a.host), "build": a.host or (a.build or os.environ.get("IYAKKI_QEMU_BUILD") or ""),
           "image_commit": commit, "date": time.strftime("%Y-%m-%d %H:%M:%S"), "guest": guest,
           "proofs": {n: {"status": v[0], "evidence": v[1], "profile": v[2], "seconds": v[3]} for n, v in results.items()},
           "rows": {r: {"status": v[0], "proofs": v[1], "evidence": v[2]} for r, v in rows.items()}}
    json.dump(doc, open(os.path.join(out, "results.json"), "w"), indent=1)
    try:
        link = os.path.join(os.path.dirname(out), "latest")
        if os.path.islink(link) or os.path.exists(link):
            os.remove(link)
        os.symlink(out, link)
    except OSError:
        pass
    npass = sum(v[0] == "PASS" for v in results.values()); nfail = sum(v[0] == "FAIL" for v in results.values())
    rpass = sum(v["status"] == "PASS" for v in doc["rows"].values())
    print("evidence: %s" % out)
    print("%d proofs passed, %d failed; %d rows proved (PASS), %d rows not" % (npass, nfail, rpass, len(doc["rows"]) - rpass))
    return 2 if boot_failed and not results else (1 if nfail else 0)


if __name__ == "__main__":
    sys.exit(main())
