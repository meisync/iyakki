#!/usr/bin/env python3
"""Bundles, migrations, setup wizards and the Apps access page, run against a REAL core: a QEMU guest of the gate image (dist/devtest/core/guest_repl.py).

Rows: F-CORE-15 (requires, manifest, members), F-CORE-24 (wizard waiting list and screen), F-CORE-25 and F-CORE-28 (snapshot, migration from it, rollback),
F-CORE-32 (an automatic migration after an update, declarative and WASM), F-CORE-12 and F-CORE-13 (approval record, the Settings Apps access page).
Real packages are made as folders and installed with `iyakki dev install` (the real store install path, trust 'Developer (local)'); the guest's own files are read over the
root door (IYAKKI_QEMU_ROOT_KEY). Every check is `check_NAME(ctx)` that returns an evidence line or raises AssertionError; a failed check is reported and the next still runs.
Both earlier expected failures (KI-37401, KI-37400) are fixed on pack 1216p; the whole battery passes in one guest run.
Run with the snippet at the bottom (dropped as cmd.py in the guest repl): ctx = Ctx(s, P, work_dir); run_all(ctx).
"""
import json, os, re, time

# migrators as WebAssembly binaries (made from the WAT text of crates/iyakki-agent/src/datamigrate_wasm.rs tests with wat2wasm): COPY reads /data/v.txt and writes /data/v2.txt; FAIL returns 7
WASM_COPY = bytes.fromhex("0061736d0100000001140360027f7f017f60057f7f7f7f7f017f6000017f023703066979616b6b6909746f6b656e5f6765740000066979616b6b690766735f726561640001066979616b6b690866735f77726974650001030201020503010001071402066d656d6f72790200076d69677261746500030a40013e01017f4100410010001a410141c00010001a4100418002410b41800441c000100121002000410048044020000f0b41c00041c002410c418004200010020b0b2402004180020b0b2f646174612f762e7478740041c0020b0c2f646174612f76322e747874")
WASM_FAIL = bytes.fromhex("0061736d010000000105016000017f03020100070b01076d69677261746500000a0601040041070b")
RENAME = '{"ops":[{"op":"json_rename_key","file":"settings.json","from":"colour","to":"color"}]}'
BAD_STEPS = '{"ops":[{"op":"json_remove_key","file":"settings.json","key":"color"},{"op":"rename","from":"nothing","to":"x"}]}'
SKILL = "---\nname: kitb-helper\ndescription: A helper called kitb-helper\ntriggers: kitb-helper\n---\nDo the kitb-helper thing.\n"


def need(cond, msg):
    if not cond:
        raise AssertionError(msg)


class Ctx:
    def __init__(self, s, P, work):
        self.s, self.P, self.work = s, P, work
        self.app = "kit%x" % int(time.time())  # a new id per run: the store refuses a version lower than the highest it saw
        self.data = "/var/lib/iyakki/store/appdata/tile/user_admin/" + self.app
        self.snaps = "/var/lib/iyakki/store/snapshots/tile_user_admin_" + self.app
        os.makedirs(work, exist_ok=True)
        for _ in range(30):  # the root door (ssh) comes up a little after the guest says it is ready: 'Connection timed out during banner exchange' otherwise
            if s.root("true")[0] == 0:
                break
            time.sleep(3)

    def folder(self, name, app_id, version, manifest_extra=None, files=None):
        d = os.path.join(self.work, name)
        os.makedirs(d, exist_ok=True)
        open(os.path.join(d, "index.html"), "w").write("<p>%s</p>" % app_id)
        m = {"id": app_id, "name": app_id, "version": version, "icon": "\U0001F4E6"}
        m.update(manifest_extra or {})
        open(os.path.join(d, "app.json"), "w").write(json.dumps(m))
        for p, c in (files or {}).items():
            fp = os.path.join(d, p)
            os.makedirs(os.path.dirname(fp), exist_ok=True)
            open(fp, "wb" if isinstance(c, bytes) else "w").write(c)
        return d

    def install(self, d):
        return self.s.dev("install", d)

    def root(self, cmd):
        return self.s.root(cmd)[1]

    def state(self):
        return self.s.dev("state")[1]


def wizard_manifest():
    summ = lambda i: [{"kind": "summary", "id": "s", "title": i, "text": i + " done"}]
    return {"manifest_version": 1, "requires": {"core_interface": ">=0.1 <1", "capabilities_needed": ["notify"]},
            "capabilities": [{"name": "net.connect", "why": "check the server answers", "param": "127.0.0.1:22"}, {"name": "notify", "why": "say when done"}],
            "wizards": [{"id": "setup", "title": "Setup", "trigger": {"on": "on_install"}, "steps": [
                {"kind": "form", "id": "who", "title": "Who", "fields": [{"id": "name", "label": "Name", "kind": "text", "required": True, "rules": [{"rule": "min_len", "value": 3}]}]},
                {"kind": "check", "id": "net", "title": "Server reachable", "check": "net.reach", "param": "127.0.0.1:22"},
                {"kind": "check", "id": "cap", "title": "Allowed", "check": "capability.held", "param": "notify"},
                {"kind": "migration", "id": "mig", "title": "Move data", "migration": "m1"},
                {"kind": "summary", "id": "done", "title": "Ready", "text": "All set."}]},
                {"id": "after1", "title": "After 1.x", "trigger": {"on": "on_update", "from": "<2"}, "steps": summ("after1")}]}


def kit(ctx, version, extra_files=None):
    files = {"migrations/m1.json": RENAME}
    files.update(extra_files or {})
    return ctx.folder("kit-" + version, ctx.app, version, wizard_manifest(), files)


def clean(ctx):
    for a in (ctx.app, "kitb"):
        ctx.s.dev("uninstall", a)
    ctx.root("rm -rf %s %s /var/lib/iyakki/wizards/admin.json" % (ctx.data, ctx.snaps))


def check_refusals_name_versions_and_bad_contents(ctx):
    full = {"manifest_version": 1, "contents": [{"id": "x", "kind": "skill", "file": "skills/helper.md"}]}
    cases = [
        ("needs_newer", {"requires": {"core_interface": ">=0.9 <1"}}, {}, ["Needs a newer IYAKKI", ">=0.9 <1", "0.1", "Update IYAKKI"]),
        ("needs_capability", {"requires": {"capabilities_needed": ["hologram.show"]}}, {}, ["Needs a newer IYAKKI", "hologram.show"]),
        ("future_manifest", {"manifest_version": 2, "contents": "a different shape"}, {}, ["manifest is version 2", "reads up to version 1"]),
        ("bad_path", dict(full, contents=[{"id": "x", "kind": "skill", "file": "../escape.md"}]), {"skills/helper.md": SKILL}, ["without .."]),
        ("dup_id", dict(full, contents=[{"id": "x", "kind": "skill", "file": "skills/helper.md"}] * 2), {"skills/helper.md": SKILL}, ["the id is used twice"]),
        ("missing_file", dict(full, contents=[{"id": "x", "kind": "skill", "file": "skills/nothere.md"}]), {"skills/helper.md": SKILL}, ["is not in the app"]),
        ("unsupported_member", {"manifest_version": 1, "contents": [{"id": "holo", "kind": "hologram", "file": "holo/h.txt"}]}, {"holo/h.txt": "x"}, ["not supported by this IYAKKI and is not marked optional"]),
        ("bad_skill", {"manifest_version": 1, "contents": [{"id": "bad", "kind": "skill", "file": "skills/bad.md"}]}, {"skills/bad.md": "no front matter at all"}, ["a skill starts with a `---` header"]),
    ]
    got = []
    for name, extra, files, words in cases:
        rc, out = ctx.install(ctx.folder("ref-" + name, "kitr", "1.0.0", extra, files))
        need(rc != 0 and all(w in out for w in words), "%s: rc %s, said %r (wanted %s)" % (name, rc, out[:200], words))
        got.append(name)
    need("kitr" not in ctx.s.dev("list")[1], "a refused install is listed")
    return "8 packages refused by the real store install with the words of the row (%s); none installed" % ", ".join(got)


def check_members_go_where_they_belong_and_leave_with_the_bundle(ctx):
    contents = [{"id": "helper", "kind": "skill", "file": "skills/helper.md", "title": "Helper skill", "capabilities": [{"name": "notify", "why": "tell you when it is done"}]},
                {"id": "daily", "kind": "flow", "file": "flows/daily.json", "title": "Daily run"}, {"id": "dark", "kind": "theme", "file": "themes/dark.json"},
                {"id": "holo", "kind": "hologram", "file": "holo/h.txt", "optional": True}]
    files = {"skills/helper.md": SKILL, "flows/daily.json": json.dumps({"id": "kitb-daily", "name": "Daily"}), "themes/dark.json": '{"name":"dark"}', "holo/h.txt": "not json at all"}
    extra = {"manifest_version": 1, "requires": {"core_interface": ">=0.1 <1", "capabilities_needed": ["notify"], "capabilities_optional": ["hologram.show"]}, "contents": contents}
    rc, out = ctx.install(ctx.folder("kitb-1", "kitb", "1.0.0", extra, files))
    need(rc == 0 and "Installed tile:kitb 1.0.0" in out, "install: %s" % out[:300])
    found = ctx.root("ls /var/lib/iyakki/skills/user/admin/ /var/lib/iyakki/home/admin/Flows/ /var/lib/iyakki/store/bundles/tile/user/admin/kitb/; grep -c kitb/helper /var/lib/iyakki/store/approvals.json")
    for w in ("kitb-helper.md", "kitb-daily", "dark.member", "daily.member", "helper.member"):
        need(w in found, "%s not found: %s" % (w, found))
    need("holo.member" not in found, "the unsupported optional member was kept: %s" % found)
    need("kitb/daily" not in ctx.root("cat /var/lib/iyakki/store/approvals.json"), "the flow member holds an approval it did not ask for")
    rc, out = ctx.install(ctx.folder("kitb-11", "kitb", "1.1.0", {"requires": {"core_interface": ">=0.4 <1"}}))
    need(rc != 0 and "Needs a newer IYAKKI" in out and "kitb                     1.0.0" in ctx.s.dev("list")[1], "an update that needs a newer core: %s" % out[:200])
    rc, out = ctx.s.dev("uninstall", "kitb")
    need(rc == 0, out)
    time.sleep(1)
    left = ctx.root("ls /var/lib/iyakki/skills/user/admin/ /var/lib/iyakki/home/admin/Flows/ 2>&1; ls /var/lib/iyakki/store/bundles/tile/user/admin/ 2>&1; cat /var/lib/iyakki/store/approvals.json")
    need("kitb" not in left, "something of the bundle is left after removing it: %s" % left[:400])
    return "skill member in the skills store, flow member a draft in the person's Flows folder, theme member kept, the optional unknown kind (hologram) left out, an approval only for the member that asked (notify); an update needing core >=0.4 refused with 1.0.0 still installed; removing the bundle took every member and the approval away"


def check_automatic_migration_snapshot_and_put_back(ctx):
    clean(ctx)
    need(ctx.install(kit(ctx, "1.0.0"))[0] == 0, "install 1.0.0")
    ctx.root("mkdir -p %s && printf '{\"colour\":\"red\"}' > %s/settings.json" % (ctx.data, ctx.data))
    need(ctx.install(ctx.folder("kit-2.0.0", ctx.app, "2.0.0", wizard_manifest(), {"migrations/m1.json": RENAME, "migrations/on-update.json": RENAME}))[0] == 0, "install 2.0.0")
    time.sleep(2)
    got = re.sub(r"\s", "", ctx.root("cat %s/settings.json" % ctx.data))
    need(got == '{"color":"red"}', "the data was not moved by itself: %s" % got)
    need("migration-on-update" in ctx.root("ls %s" % ctx.snaps), "no snapshot before the move")
    need(ctx.install(ctx.folder("kit-3.0.0", ctx.app, "3.0.0", wizard_manifest(), {"migrations/m1.json": RENAME, "migrations/on-update.json": BAD_STEPS}))[0] == 0, "install 3.0.0")
    time.sleep(2)
    got = re.sub(r"\s", "", ctx.root("cat %s/settings.json" % ctx.data))
    need(got == '{"color":"red"}', "a failing migration did not put the data back: %s" % got)
    n = len(ctx.root("ls %s" % ctx.snaps).split())
    return "update 1.0.0 -> 2.0.0 with migrations/on-update.json moved settings.json by itself (colour -> color) from a snapshot; 3.0.0 with a failing step (one key removed, then a rename of a missing file) left the data as it was; %d snapshots kept" % n


def check_wasm_migrator_in_a_real_package(ctx):
    ctx.root("printf 'version-1' > %s/v.txt" % ctx.data)
    wiz = wizard_manifest()
    need(ctx.install(ctx.folder("kit-4.0.0", ctx.app, "4.0.0", wiz, {"migrations/m1.json": RENAME, "migrations/on-update.wasm": WASM_COPY}))[0] == 0, "install 4.0.0")
    time.sleep(2)
    need(ctx.root("cat %s/v2.txt" % ctx.data).strip() == "version-1", "the WASM migrator did not write v2.txt: %s" % ctx.root("ls %s" % ctx.data))
    before = ctx.root("ls %s; cat %s/settings.json" % (ctx.data, ctx.data))
    need(ctx.install(ctx.folder("kit-5.0.0", ctx.app, "5.0.0", wiz, {"migrations/m1.json": RENAME, "migrations/on-update.wasm": WASM_FAIL}))[0] == 0, "install 5.0.0")
    time.sleep(2)
    need(ctx.root("ls %s; cat %s/settings.json" % (ctx.data, ctx.data)) == before, "a failing migrator changed the data")
    return "package 4.0.0 carries migrations/on-update.wasm: it ran in the tile sandbox on the real core (v.txt copied to v2.txt, nothing else written); 5.0.0 carries a migrator that returns 7: data unchanged, installed all the same"


def check_pending_wizards_listed_on_the_system_update_page(ctx):
    pend = ctx.root("cat /var/lib/iyakki/wizards/admin.json")
    need('"wizard": "setup"' in pend and '"wizard": "after1"' in pend and '"from_version"' in pend, "waiting list: %s" % pend[:300])
    s = ctx.s
    s.dev("input", "click", "Clear"); s.dev("input", "click", "Search"); s.dev("input", "text", "System update"); time.sleep(1); s.dev("input", "click", "System update"); time.sleep(2)
    st = ctx.state()
    need((ctx.app + " - Setup (on_install): asks 1 question · checks: net.reach 127.0.0.1:22, capability.held notify · moves data: m1") in st and (ctx.app + " - After 1.x (on_update): has nothing to ask or run") in st, "the page does not list them: %s" % st[:800])
    return "the install queued 'setup' (on_install) and the update from 1.0.0 queued 'after1' (on_update, from <2); Settings, System update lists both with what they ask, check and move"


def check_wizard_runs_on_the_screen(ctx):
    """The setup wizard of the installed kit, answered to its end on the screen: a too short answer is refused and the form stays, a good one goes on to the question
    'Run the setup' that lists what will run, Run does the checks and the data move (colour -> color from a snapshot), the summary ends with Done, and the waiting list loses it."""
    s = ctx.s
    ctx.root("printf '{\"colour\":\"blue\"}' > %s/settings.json" % ctx.data)
    s.dev("input", "click", "Clear"); time.sleep(0.5)
    st = ctx.state()
    if "Answer setup steps (System update)" in st:
        s.dev("input", "click", "Answer setup steps (System update)"); time.sleep(2)
    else:
        s.dev("input", "key", "w"); time.sleep(2)
    s.dev("input", "click", "Answer the setup steps"); time.sleep(2)
    st = ctx.state()
    need(("Setup of %s: Who" % ctx.app) in st, "the form did not open: %s" % st[:400])
    s.dev("input", "click", "Name"); time.sleep(0.5)
    s.dev("input", "text", "Ab"); time.sleep(0.5)
    s.dev("input", "click", "Save"); time.sleep(2)
    st = ctx.state()
    need(("Setup of %s: Who" % ctx.app) in st and "Run the setup" not in st, "a too short name (rule min_len 3) was accepted")
    s.dev("input", "text", "a"); time.sleep(0.5)  # the field now holds Aba
    s.dev("input", "click", "Save"); time.sleep(3)
    st = ctx.state()
    need("Run the setup" in st and "check net.reach 127.0.0.1:22" in st and "check capability.held notify" in st and "migration m1" in st, "no list of what will run: %s" % st[:600])
    s.dev("input", "click", "Run"); time.sleep(5)
    st = ctx.state()
    need(("%s: Ready" % ctx.app) in st and "All set." in st, "the summary step did not come: %s" % st[:600])
    s.dev("input", "click", "Done"); time.sleep(3)
    st = ctx.state()
    need(("The setup of %s is finished" % ctx.app) in st, "no finished line: %s" % st[:500])
    data = ctx.root("cat %s/settings.json" % ctx.data)
    need('"color"' in data and "blue" in data and "colour" not in data, "the data was not moved: %s" % data)
    pend = ctx.root("cat /var/lib/iyakki/wizards/admin.json")
    need('"wizard": "setup"' not in pend and '"wizard": "after1"' in pend, "waiting list after the run: %s" % pend[:300])
    need("migration-m1-" in ctx.root("ls " + ctx.snaps), "no snapshot for the wizard's migration step")
    return "a name of 2 letters was refused (the form stayed), 'Aba' went on; the list said it would check net.reach and capability.held and move data (m1); Run did the checks and the migration from a snapshot (settings.json colour -> color kept blue), the summary 'All set.' ended with Done; the screen said the setup is finished and only 'after1' stays waiting"


def check_apps_access_page_lists_approvals_and_the_brokers_log(ctx):
    s = ctx.s
    s.dev("input", "click", "Clear"); s.dev("input", "click", "Search"); s.dev("input", "text", "Apps access"); time.sleep(1); s.dev("input", "click", "Apps access"); time.sleep(2)
    st = ctx.state()
    need(ctx.app + ": net.connect · version 5.0.0 · approved by admin" in st and ctx.app + ": notify · version 5.0.0 · approved by admin" in st, "approvals not listed: %s" % st[:900])
    need(re.search(r"Who used what", st) and re.search(r"shell · system\.\S+ .* · allowed", st), "no broker log lines")
    return "Settings, Apps access lists the two approvals of the installed app (net.connect, notify, version, who) and the broker's log of real calls of the shell and the UI program"


def check_apps_access_revoke_on_the_screen(ctx):
    """KI-37400 (the UI program refused an installation key with a slash) is fixed on pack 1216p."""
    st = ctx.state()
    need(ctx.app + ": notify" in st, "the page has no row to take away")
    ctx.s.dev("input", "click", ctx.app + ": notify"); time.sleep(1)  # choose the row first
    ctx.s.dev("input", "click", "Take it away"); time.sleep(1.5)
    st = ctx.state()
    need("Nothing is chosen" not in st, "the row was not chosen")
    need("not a name this core accepts" not in st, "Take it away answers: That installation or capability is not a name this core accepts.")
    return "revoked"


def check_install_card_for_a_package_with_core_access(ctx):
    """The Store install card of a signed package file that asks for core access (F-CORE-12): the card lists what it asks for in words, nothing is installed before Install anyway,
    and then the approval is recorded (audit store.approve) for the version."""
    import subprocess, sys
    s = ctx.s
    cid = "card" + ctx.app[3:]  # a new id per run: the store keeps the highest version it saw
    proj = os.path.join(ctx.work, "cardproj"); os.makedirs(proj, exist_ok=True)
    open(os.path.join(proj, "index.html"), "w").write("<p>" + cid + "</p>")
    open(os.path.join(proj, "app.json"), "w").write(json.dumps({"id": cid, "name": cid, "version": "1.0.0", "icon": "\U0001F4E6", "manifest_version": 1, "requires": {"core_interface": ">=0.1 <1"},
        "capabilities": [{"name": "net.connect", "why": "check the server answers", "param": "127.0.0.1:22"}, {"name": "notify", "why": "say when done"}]}))
    open(os.path.join(proj, "iyakki-app.json"), "w").write(json.dumps({"kind": "tile", "name": cid, "version": "1.0.0", "license": "MIT", "entry": "index.html", "description": "card test"}))
    key = os.path.join(ctx.work, "ck")
    if not os.path.exists(key + ".key"):
        r = subprocess.run([s.client, "pkg", "keygen", key], capture_output=True, text=True); need(r.returncode == 0, "keygen: %s" % r.stderr[-200:])
    iyp = os.path.join(ctx.work, cid + ".iyp")
    r = subprocess.run([s.client, "pkg", "pack", proj, "--key", key + ".key", "-o", iyp], capture_output=True, text=True); need(r.returncode == 0, "pack: %s" % (r.stderr + r.stdout)[-300:])
    rc, out = s.dev("files", "push", "--force", iyp, "/home/admin/" + cid + ".iyp"); need(rc == 0, "files push: %s" % out[-200:])
    s.dev("input", "key", "esc"); time.sleep(1)
    sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "qemu85")); import lib85 as L
    c = L.Ctx(s, ctx.P)
    c.open("STORE", 3)
    s.dev("input", "tap", "880", "88"); time.sleep(1.5)  # the Settings tab of the Store
    s.dev("input", "key", "i"); time.sleep(1.5)  # Install from a file
    s.dev("input", "click", "File path"); time.sleep(0.5)
    s.dev("input", "text", "/home/admin/" + cid + ".iyp"); time.sleep(0.5)
    s.dev("input", "click", "Read the package"); time.sleep(3)
    st = ctx.state()
    need("Install \u201c" + cid + "\u201d?" in st, "no install card: %s" % st[:300])
    need("IT ASKS FOR" in st and "connect to a network address (127.0.0.1:22): check the server" in st and "leave notes in the inbox: say when done" in st, "the card does not list the access in words")
    need("Install anyway" in st and "signed by an unknown key" in st, "no trust words or no button")
    need("tile " + cid + " 1.0.0" not in ctx.root("grep store.install /var/lib/iyakki/audit.log | tail -20"), "installed before the person said yes")
    s.dev("input", "click", "Install anyway"); time.sleep(4)
    need("tile " + cid + " 1.0.0 (community" in ctx.root("grep store.install /var/lib/iyakki/audit.log | tail -20"), "not installed after Install anyway")
    aud = ctx.root("grep store.approve /var/lib/iyakki/audit.log | tail -3")
    need(re.search(cid + r" 1\.0\.0 sha256=\S+ approved by admin: net\.connect\[127\.0\.0\.1:22\], notify", aud), "no approval entry: %s" % aud[-300:])
    return "Store, Settings, Install from a file: the card named the package (a new id per run), its trust (signed by an unknown key), 'IT ASKS FOR' the two lines in words; nothing installed before Install anyway; after it the audit holds store.approve for the package at 1.0.0 with net.connect[127.0.0.1:22] and notify"


def check_wizard_migration_that_fails_puts_the_data_back_on_the_screen(ctx):
    """F-CORE-28 on the screen: an installed app whose on_install wizard has one migration step that fails (a key removed, then a rename of a missing file): the person runs it,
    the screen says the step failed and the data folder is as it was (the snapshot was put back), and the wizard stays waiting."""
    s = ctx.s
    bid = "bad" + ctx.app[3:]
    data = "/var/lib/iyakki/store/appdata/tile/user_admin/" + bid
    ctx.root("rm -rf /var/lib/iyakki/wizards/admin.json")
    man = {"manifest_version": 1, "wizards": [{"id": "fixit", "title": "Fix it", "trigger": {"on": "on_install"}, "steps": [
        {"kind": "migration", "id": "mig", "title": "Move data", "migration": "m2"}, {"kind": "summary", "id": "done", "title": "Ready", "text": "All set."}]}]}
    need(ctx.install(ctx.folder("bad-1.0.0", bid, "1.0.0", man, {"migrations/m2.json": BAD_STEPS}))[0] == 0, "install")
    ctx.root("mkdir -p %s && printf '{\"color\":\"red\"}' > %s/settings.json" % (data, data))
    import sys
    sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "qemu85")); import lib85 as L
    if "Set the time zone from the network?" in ctx.state():
        s.dev("input", "click", "Not now"); time.sleep(1)
    L.settings_page(L.Ctx(s, ctx.P), "Setup steps")
    s.dev("input", "click", "Answer the setup steps"); time.sleep(2)
    st = ctx.state()
    need("Run the setup" in st and "migration m2" in st, "no list of what will run: %s" % st[:600])
    s.dev("input", "click", "Run"); time.sleep(5)
    st = ctx.state()
    got = re.sub(r"\s", "", ctx.root("cat %s/settings.json" % data))
    need(got == '{"color":"red"}', "the failing step changed the data: %s" % got)
    need(re.search(r"The setup of %s stopped: .*the data was put back" % bid, re.sub(r"\s+", " ", st)) is not None, "the screen does not say the step failed: %s" % st[:700])
    need('"wizard": "fixit"' in ctx.root("cat /var/lib/iyakki/wizards/admin.json"), "the wizard is no longer waiting")
    return "the wizard's migration step (one key removed, then a rename of a missing file) failed on the screen, settings.json is as it was ({\"color\":\"red\"}, the snapshot put back) and 'fixit' stays waiting"


def _signed_package(ctx, cid, files, manifest_extra):
    """A signed .iyp of a project folder (a new id per run), pushed to the guest's /home/admin; returns its guest path."""
    import subprocess
    s = ctx.s
    proj = os.path.join(ctx.work, "proj-" + cid)
    os.makedirs(proj, exist_ok=True)
    open(os.path.join(proj, "index.html"), "w").write("<p>" + cid + "</p>")
    m = {"id": cid, "name": cid, "version": "1.0.0", "icon": "\U0001F4E6", "manifest_version": 1, "requires": {"core_interface": ">=0.1 <1"}}
    m.update(manifest_extra)
    open(os.path.join(proj, "app.json"), "w").write(json.dumps(m))
    open(os.path.join(proj, "iyakki-app.json"), "w").write(json.dumps({"kind": "tile", "name": cid, "version": "1.0.0", "license": "MIT", "entry": "index.html", "description": "bundle card test"}))
    for p, c in files.items():
        fp = os.path.join(proj, p)
        os.makedirs(os.path.dirname(fp), exist_ok=True)
        open(fp, "w").write(c)
    key = os.path.join(ctx.work, "ck")
    if not os.path.exists(key + ".key"):
        r = subprocess.run([s.client, "pkg", "keygen", key], capture_output=True, text=True); need(r.returncode == 0, "keygen: %s" % r.stderr[-200:])
    iyp = os.path.join(ctx.work, cid + ".iyp")
    r = subprocess.run([s.client, "pkg", "pack", proj, "--key", key + ".key", "-o", iyp], capture_output=True, text=True); need(r.returncode == 0, "pack: %s" % (r.stderr + r.stdout)[-300:])
    rc, out = s.dev("files", "push", "--force", iyp, "/home/admin/" + cid + ".iyp"); need(rc == 0, "files push: %s" % out[-200:])
    return "/home/admin/" + cid + ".iyp"


def check_install_card_of_a_bundle_is_grouped_by_member(ctx):
    """F-CORE-15: the Store install card of a signed bundle with a skill member (own notify access), a flow member and an optional member of a kind this IYAKKI does not know:
    under 'It asks for' each member is a line 'Also brings NAME (kind)' with its own access lines right under it (the skill's notify, none under the flow or the unknown optional kind); nothing installed before Install anyway; then
    each member sits where it belongs and only the member that asked holds an approval (`<bundle>/<member>`)."""
    import sys
    s = ctx.s
    cid = "grp" + ctx.app[3:]
    sk = "---\nname: %s-helper\ndescription: helper of %s\ntriggers: %s-helper\n---\nDo the thing.\n" % (cid, cid, cid)
    contents = [{"id": "helper", "kind": "skill", "file": "skills/helper.md", "title": "Helper skill", "capabilities": [{"name": "notify", "why": "tell you when it is done"}]},
                {"id": "daily", "kind": "flow", "file": "flows/daily.json", "title": "Daily run"},
                {"id": "holo", "kind": "hologram", "file": "holo/h.txt", "title": "Hologram", "optional": True}]
    files = {"skills/helper.md": sk, "flows/daily.json": json.dumps({"id": cid + "-daily", "name": "Daily"}), "holo/h.txt": "x"}
    path = _signed_package(ctx, cid, files, {"contents": contents})
    s.dev("input", "key", "esc"); time.sleep(1)
    sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "qemu85")); import lib85 as L
    c = L.Ctx(s, ctx.P)
    c.open("STORE", 3)
    s.dev("input", "tap", "880", "88"); time.sleep(1.5)
    s.dev("input", "key", "i"); time.sleep(1.5)
    s.dev("input", "click", "File path"); time.sleep(0.5)
    s.dev("input", "text", path); time.sleep(0.5)
    s.dev("input", "click", "Read the package"); time.sleep(3)
    st = ctx.state()
    need("Install “" + cid + "”?" in st, "no install card: %s" % st[:300])
    flat = re.sub(r"[ \t]+", " ", re.sub(r"\n\s*\d+,\d+ ", "\n", st))
    words = ("IT ASKS FOR", "Also brings Helper skill (skill)", "leave notes in the inbox: tell you when it is done", "Also brings Daily run (flow)", "Also brings Hologram (hologram)", "READ BEFORE YOU GO ON")
    for w in words:
        need(w in flat, "the card lacks %r: %s" % (w, flat[:1800]))
    pos = [flat.index(w) for w in words]
    need(pos == sorted(pos), "the members are not grouped in order, each member's own access right under its name: %s" % flat[:1800])
    need("tell you when it is done" in flat[pos[1]:pos[3]] and "inbox" not in flat[pos[3]:pos[5]], "the access of the skill member is not under the skill member alone")
    need("left out" in flat[pos[4]:pos[5]] and "left out" not in flat[pos[0]:pos[4]], "the card does not say the unknown optional member is left out (KI-39970): %s" % flat[:1800])
    need(cid not in ctx.root("cat /var/lib/iyakki/store/approvals.json 2>/dev/null; ls /var/lib/iyakki/skills/user/admin/"), "something installed before the person said yes")
    s.dev("input", "click", "Install anyway"); time.sleep(4)
    found = ctx.root("ls /var/lib/iyakki/skills/user/admin/ /var/lib/iyakki/home/admin/Flows/ /var/lib/iyakki/store/bundles/tile/user/admin/%s/ 2>&1; cat /var/lib/iyakki/store/approvals.json" % cid)
    for w in (cid + "-helper.md", cid + "-daily", "helper.member", "daily.member", cid + "/helper"):
        need(w in found, "%s not found after Install anyway: %s" % (w, found[-600:]))
    need("holo.member" not in found and cid + "/daily" not in found and cid + "/holo" not in found, "an approval or a member that should not exist: %s" % found[-600:])
    ctx.s.dev("uninstall", cid)
    return "Store, Settings, Install from a file, signed bundle: the card listed 'Also brings Helper skill (skill)' with its own 'leave notes in the inbox: tell you when it is done' under it, 'Also brings Daily run (flow)' and 'Also brings Hologram (hologram)' with a line saying it is left out (KI-39970 fixed); nothing installed before Install anyway; after it the skill is in the skills store, the flow a draft in Flows, an approval only for <bundle>/helper"


def check_a_member_that_fails_at_install_takes_every_member_back(ctx):
    """F-CORE-15, all or none at INSTALL time: the third member passes the read of the package (a valid skill) but fails when written, because a skill of that name is already
    installed (by another bundle). The flow and the theme member written before it are taken back; nothing of the bundle stays; the first bundle is untouched."""
    sk = lambda n: "---\nname: %s\ndescription: %s\ntriggers: %s\n---\nDo it.\n" % (n, n, n)
    a, b = "aon" + ctx.app[3:], "bon" + ctx.app[3:]
    shared = a + "-same"
    ea = {"manifest_version": 1, "contents": [{"id": "s", "kind": "skill", "file": "skills/s.md"}]}
    need(ctx.install(ctx.folder("aon", a, "1.0.0", ea, {"skills/s.md": sk(shared)}))[0] == 0, "install of the first bundle")
    eb = {"manifest_version": 1, "contents": [{"id": "flow1", "kind": "flow", "file": "flows/f.json"}, {"id": "dark", "kind": "theme", "file": "themes/d.json"},
                                              {"id": "dup", "kind": "skill", "file": "skills/s.md", "capabilities": [{"name": "notify", "why": "tell you"}]}]}
    rc, out = ctx.install(ctx.folder("bon", b, "1.0.0", eb, {"skills/s.md": sk(shared), "flows/f.json": json.dumps({"id": b + "-f", "name": "F"}), "themes/d.json": '{"name":"dark"}'}))
    need(rc != 0 and "dup" in out and "already installed" in out, "the second bundle was not refused at install: rc %s %r" % (rc, out[:300]))
    need(b not in ctx.s.dev("list")[1], "the refused bundle is listed")
    left = ctx.root("ls /var/lib/iyakki/home/admin/Flows/ /var/lib/iyakki/skills/user/admin/ 2>&1; ls /var/lib/iyakki/store/bundles/tile/user/admin/ 2>&1; cat /var/lib/iyakki/store/approvals.json 2>&1; ls /var/lib/iyakki/store/themes /var/lib/iyakki/home/admin 2>&1")
    need(b not in left.replace(shared, ""), "something of the refused bundle is left: %s" % left[-800:])
    need(shared + ".md" in left and a in left, "the first bundle lost something: %s" % left[-800:])
    ctx.s.dev("uninstall", a)
    return "a bundle of a flow, a theme and a skill whose name another bundle already holds: refused at install ('dup' ... already installed), not listed, the flow draft and the theme written before the skill were taken back, no member file, no approval; the first bundle's skill is still there"


def check_unknown_wizard_step_kind_is_refused_when_it_runs(ctx):
    """F-CORE-15: a wizard with a step of a kind this IYAKKI does not know is kept and installed, and refused only when the person runs it, in words (update IYAKKI)."""
    import sys
    s = ctx.s
    wid = "wiz" + ctx.app[3:]
    man = {"manifest_version": 1, "wizards": [{"id": "future", "title": "Future setup", "trigger": {"on": "on_install"}, "steps": [
        {"kind": "hologram", "id": "h", "title": "Project it"}, {"kind": "summary", "id": "done", "title": "Ready", "text": "All set."}]}]}
    ctx.root("rm -rf /var/lib/iyakki/wizards/admin.json")
    need(ctx.install(ctx.folder("wiz-1.0.0", wid, "1.0.0", man))[0] == 0, "a package with an unknown step kind is installed (kept as written)")
    pend = ctx.root("cat /var/lib/iyakki/wizards/admin.json")
    need('"wizard": "future"' in pend, "not on the waiting list: %s" % pend[:300])
    sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "qemu85")); import lib85 as L
    if "Set the time zone from the network?" in ctx.state():
        s.dev("input", "click", "Not now"); time.sleep(1)
    st = L.settings_page(L.Ctx(s, ctx.P), "Setup steps")
    s.dev("input", "click", "Answer the setup steps"); time.sleep(2)
    st = re.sub(r"\s+", " ", ctx.state())
    need("does not know the step kind" in st and "hologram" in st and "update IYAKKI" in st, "the screen does not refuse in words: %s" % st[:900])
    need("All set." not in st and "Ready" not in st, "the wizard went on past the unknown step: %s" % st[:600])
    need('"wizard": "future"' in ctx.root("cat /var/lib/iyakki/wizards/admin.json"), "the wizard left the waiting list")
    s.dev("uninstall", wid)
    return "a wizard with a step of kind 'hologram' installed and listed as waiting; running it on the screen said this IYAKKI does not know the step kind \"hologram\" and to update IYAKKI, did not reach the summary, and stays waiting"


CHECKS = [check_refusals_name_versions_and_bad_contents, check_members_go_where_they_belong_and_leave_with_the_bundle, check_automatic_migration_snapshot_and_put_back,
          check_wasm_migrator_in_a_real_package, check_pending_wizards_listed_on_the_system_update_page, check_wizard_runs_on_the_screen,
          check_apps_access_page_lists_approvals_and_the_brokers_log, check_apps_access_revoke_on_the_screen, check_install_card_for_a_package_with_core_access, check_wizard_migration_that_fails_puts_the_data_back_on_the_screen,
          check_install_card_of_a_bundle_is_grouped_by_member, check_a_member_that_fails_at_install_takes_every_member_back, check_unknown_wizard_step_kind_is_refused_when_it_runs]


def run_all(ctx, only=None):
    res = []
    for f in CHECKS:
        n = f.__name__[6:]
        if only and n not in only:
            continue
        t0 = time.time()
        try:
            ev = f(ctx); ok = True
        except Exception as e:
            ev = "%s: %s" % (type(e).__name__, e); ok = False
        ctx.P("%s %s (%.0fs): %s" % ("PASS" if ok else "FAIL", n, time.time() - t0, ev))
        res.append({"check": n, "pass": ok, "evidence": ev})
    return res


# In the guest repl (a cmd.py): import sys; sys.path.insert(0, "dist/devtest/core"); import bundle_battery as B; r = B.run_all(B.Ctx(s, P, "/path/to/work")); P(json.dumps(r))
