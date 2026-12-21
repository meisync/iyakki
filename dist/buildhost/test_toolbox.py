#!/usr/bin/env python3
"""Tests of toolbox.py (F-SDK-8000): python3 -m unittest dist/buildhost/test_toolbox.py

WHAT: the pure parts (patch path safety, log markers, file selection and size cap, quoting, exit codes, pod diagnosis) and whole runs against a
stub `iyakki` client that runs the Job's script on this machine instead of in a cluster. No device, no cluster, no network.
WHY: the toolbox applies text that came out of a container to a person's folder; every refusal must be proven before a real run.
REMOVE: delete this file together with toolbox.py (nothing else imports either).
"""
import base64, os, shutil, stat, subprocess, sys, tempfile, unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import toolbox  # noqa: E402

HAVE_GIT = shutil.which("git") is not None and shutil.which("bash") is not None
NONCE = "abc123"


def markers_other():
    return toolbox.markers("other")


def git(cwd, *a):
    subprocess.run(["git", "-C", cwd, "-c", "user.name=t", "-c", "user.email=t@localhost", *a], check=True, capture_output=True)


def make_repo(files):
    d = tempfile.mkdtemp(prefix="tbtest")
    git(d, "init", "-q")
    for name, text in files.items():
        p = os.path.join(d, name)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        open(p, "w").write(text)
    git(d, "add", "-A")
    git(d, "commit", "-q", "-m", "start")
    return d


def diff_for(path, body="x", mode="100644", new=True):
    """A small patch text as `git diff` would write it."""
    return (f"diff --git a/{path} b/{path}\n" + (f"new file mode {mode}\n" if new else "") + f"--- {'/dev/null' if new else 'a/' + path}\n+++ b/{path}\n@@ -0,0 +1 @@\n+{body}\n")


class PathSafety(unittest.TestCase):
    def setUp(self):
        self.ws = tempfile.mkdtemp(prefix="tbws")

    def problems(self, patch):
        return toolbox.patch_problems(patch, self.ws)

    def test_an_ordinary_path_is_fine(self):
        self.assertEqual(self.problems(diff_for("crates/a/src/lib.rs")), [])

    def test_dot_dot_is_refused(self):
        self.assertTrue(self.problems(diff_for("../outside.txt")))
        self.assertTrue(self.problems(diff_for("a/../../outside.txt")))

    def test_absolute_paths_are_refused(self):
        self.assertTrue(self.problems("diff --git a//etc/passwd b//etc/passwd\n--- a//etc/passwd\n+++ b//etc/passwd\n@@ -1 +1 @@\n-a\n+b\n"))
        self.assertTrue(self.problems("--- /etc/passwd\n+++ /etc/passwd\n"))

    def test_the_git_folder_and_our_own_folder_are_refused(self):
        self.assertTrue(self.problems(diff_for(".git/config")))
        self.assertTrue(self.problems(diff_for(".toolbox/patches/x.patch")))

    def test_a_new_symlink_to_the_outside_is_refused_and_a_relative_one_inside_is_not(self):
        self.assertTrue(self.problems(diff_for("link", body="/etc", mode="120000")))
        self.assertTrue(self.problems(diff_for("link", body="../../etc", mode="120000")))
        self.assertEqual(self.problems(diff_for("link", body="sibling.txt", mode="120000")), [])

    def test_a_path_through_an_existing_local_symlink_is_refused(self):
        out = tempfile.mkdtemp(prefix="tbout")
        os.symlink(out, os.path.join(self.ws, "dir"))
        self.assertTrue(self.problems(diff_for("dir/file.txt")))
        os.symlink("/etc/hostname", os.path.join(self.ws, "f"))
        self.assertTrue(self.problems(diff_for("f", new=False)))

    def test_rename_and_copy_lines_are_checked_too(self):
        p = "diff --git a/a b/b\nsimilarity index 100%\nrename from a\nrename to ../b\n"
        self.assertTrue(self.problems(p))

    def test_a_quoted_name_is_decoded_before_the_check(self):
        self.assertTrue(self.problems('diff --git "a/..\\/x" "b/..\\/x"\n--- "a/..\\/x"\n+++ "b/..\\/x"\n'))
        self.assertTrue(self.problems('diff --git "a/\\056\\056/x" "b/\\056\\056/x"\n'))

    def test_a_backslash_or_empty_name_is_refused(self):
        self.assertTrue(self.problems(diff_for("a\\b")))
        self.assertTrue(self.problems("--- a/\n+++ b/\n"))

    @unittest.skipUnless(HAVE_GIT, "git needed")
    def test_apply_writes_inside_and_refuses_a_bad_patch_without_touching_anything(self):
        ws = make_repo({"a.txt": "one\n"})
        ok = toolbox.apply_patch(diff_for("new.txt", "hello").encode(), ws)
        self.assertEqual(ok, [])
        self.assertEqual(open(os.path.join(ws, "new.txt")).read(), "hello\n")
        bad = toolbox.apply_patch(diff_for("../escape.txt", "no").encode(), ws)
        self.assertTrue(bad)
        self.assertFalse(os.path.exists(os.path.join(os.path.dirname(ws), "escape.txt")))
        # a patch that does not fit the local state (the file was edited meanwhile) is refused and saved
        conflict = ("diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -1 +1 @@\n-zzz\n+two\n").encode()
        self.assertTrue(toolbox.apply_patch(conflict, ws))
        self.assertEqual(open(os.path.join(ws, "a.txt")).read(), "one\n")
        self.assertTrue(os.listdir(os.path.join(ws, ".toolbox")))


class LogMarkers(unittest.TestCase):
    def log(self, out="hello\n", code=0, patch=b"", commits=None, nonce=NONCE, extra=""):
        m = toolbox.markers(nonce)
        s = f"{m['run']}\n{out}\n{m['exit']} {code}\n{m['pb']}\n{base64.encodebytes(patch).decode()}{m['pe']}\n"
        if commits is not None:
            s += f"{m['cb']}\n{base64.encodebytes(commits).decode()}{m['ce']}\n"
        return s + extra

    def test_a_whole_log_is_split(self):
        r = toolbox.split_log(self.log(patch=b"PATCH", commits=b"MAIL"), NONCE)
        self.assertEqual((r.exit, r.patch, r.commits, r.problems), (0, b"PATCH", b"MAIL", []))
        self.assertIn("hello", r.output)
        self.assertNotIn("TOOLBOX", r.output)

    def test_the_exit_code_of_the_command_is_kept(self):
        self.assertEqual(toolbox.split_log(self.log(code=101), NONCE).exit, 101)

    def test_no_exit_marker_means_the_run_did_not_finish(self):
        r = toolbox.split_log("some output\n", NONCE)
        self.assertIsNone(r.exit)

    def test_a_marker_with_another_nonce_is_only_output(self):
        forged = self.log(out="x", patch=b"EVIL", nonce="other")
        r = toolbox.split_log(forged, NONCE)
        self.assertIsNone(r.exit)
        self.assertIsNone(r.patch)

    def test_a_patch_block_without_its_end_is_a_problem_not_a_patch(self):
        m = toolbox.markers(NONCE)
        r = toolbox.split_log(f"{m['run']}\nx\n{m['exit']} 0\n{m['pb']}\nQUJD\n", NONCE)
        self.assertEqual(r.exit, 0)
        self.assertIsNone(r.patch)
        self.assertTrue(r.problems)

    def test_bad_base64_is_a_problem(self):
        m = toolbox.markers(NONCE)
        r = toolbox.split_log(f"{m['exit']} 0\n{m['pb']}\n!!!notbase64\n{m['pe']}\n", NONCE)
        self.assertIsNone(r.patch)
        self.assertTrue(r.problems)

    def test_a_checksum_that_does_not_match_refuses_the_block_a_good_one_passes(self):
        import hashlib
        m = toolbox.markers(NONCE)
        good = hashlib.sha256(b"PATCH").hexdigest()
        good = " ".join(good[i:i + 8] for i in range(0, 64, 8))  # in words: the client hides a bare 64-character hex line as a credential (real run)
        enc = " ".join(base64.b64encode(b"PATCH").decode()[i:i + 8] for i in range(0, 8, 8))
        ok = toolbox.split_log(f"{m['exit']} 0\n{m['pb']} {good}\n{enc}\n{m['pe']}\n", NONCE)
        self.assertEqual((ok.patch, ok.problems), (b"PATCH", []))
        bad = toolbox.split_log(f"{m['exit']} 0\n{m['pb']} {'0' * 64}\n{enc}\n{m['pe']}\n", NONCE)
        self.assertIsNone(bad.patch)
        self.assertTrue(any("checksum" in p for p in bad.problems))

    def test_too_big_is_said(self):
        m = toolbox.markers(NONCE)
        r = toolbox.split_log(f"{m['exit']} 0\n{m['big']} 99999999\n", NONCE)
        self.assertTrue(any("too big" in p for p in r.problems))

    def test_an_error_marker_from_the_job_is_reported(self):
        m = toolbox.markers(NONCE)
        r = toolbox.split_log(f"{m['err']} the workspace folder is missing\n", NONCE)
        self.assertTrue(any("workspace folder is missing" in p for p in r.problems))

    def test_streaming_shows_complete_lines_only_until_the_exit_marker(self):
        m = toolbox.markers(NONCE)
        self.assertEqual(toolbox.visible_lines(f"{m['run']}\nl1\nl2\npart", NONCE, final=False), ["l1", "l2"])
        self.assertEqual(toolbox.visible_lines(f"{m['run']}\nl1\nl2\npart", NONCE, final=True), ["l1", "l2", "part"])
        self.assertEqual(toolbox.visible_lines(f"{m['run']}\nl1\n\n{m['exit']} 1\n{m['pb']}\n", NONCE, final=True), ["l1"])
        # the one empty line the script prints before the marker is dropped, a real empty line before it stays
        self.assertEqual(toolbox.visible_lines(f"{m['run']}\nl1\n\n\n{m['exit']} 1\n", NONCE, final=True), ["l1", ""])
        # output without a final newline: the marker follows on the same line
        self.assertEqual(toolbox.visible_lines(f"{m['run']}\nl1\npart{m['exit']} 1\n", NONCE, final=True), ["l1", "part"])

    def test_the_done_line_counts_the_lines_to_fetch(self):
        m = toolbox.markers(NONCE)
        self.assertEqual(toolbox.done_count(f"x\n{m['done']} 42\n", NONCE), 42)
        self.assertIsNone(toolbox.done_count("x\n", NONCE))
        self.assertIsNone(toolbox.done_count(f"{markers_other()['done']} 5\n", NONCE))


class StagedBlock(unittest.TestCase):
    """F-SDK-8001: the paths the command put in the container's git index (`git add`) come back as a block of NUL-separated names."""

    def log(self, names, nonce=NONCE):
        m = toolbox.markers(nonce)
        body = base64.encodebytes(b"\0".join(n.encode() for n in names) + (b"\0" if names else b"")).decode()
        return f"{m['run']}\nout\n{m['exit']} 0\n{m['sb']}\n{body}{m['se']}\n"

    def test_the_staged_names_are_read_from_their_block(self):
        r = toolbox.split_log(self.log(["a.txt", "src/b c.txt"]), NONCE)
        self.assertEqual((r.staged, r.problems), (["a.txt", "src/b c.txt"], []))

    def test_no_block_means_none_and_an_empty_block_means_nothing_staged(self):
        m = toolbox.markers(NONCE)
        self.assertIsNone(toolbox.split_log(f"{m['run']}\nx\n{m['exit']} 0\n", NONCE).staged)
        self.assertEqual(toolbox.split_log(self.log([]), NONCE).staged, [])

    def test_a_block_of_another_run_is_only_output(self):
        r = toolbox.split_log(self.log(["a.txt"], nonce="other") + f"{toolbox.markers(NONCE)['exit']} 0\n", NONCE)
        self.assertIsNone(r.staged)

    def test_a_block_without_its_end_is_a_problem(self):
        m = toolbox.markers(NONCE)
        r = toolbox.split_log(f"{m['run']}\n{m['exit']} 0\n{m['sb']}\nYQ==\n", NONCE)
        self.assertIsNone(r.staged)
        self.assertTrue(r.problems)

    def test_the_job_script_records_the_index_before_and_after_the_command(self):
        script = toolbox.job_script(["true"], "tb-1", NONCE, 60, 8 << 20)
        self.assertIn(toolbox.markers(NONCE)["sb"], script)
        self.assertIn("write-tree", script)
        self.assertIn("diff-tree", script)


class StageHere(unittest.TestCase):
    def setUp(self):
        self.ws = make_repo({"a.txt": "one\n", "src/b.txt": "b\n"}) if HAVE_GIT else None

    def staged(self):
        return subprocess.run(["git", "-C", self.ws, "diff", "--cached", "--no-renames", "--name-only"], capture_output=True, text=True).stdout.split()

    @unittest.skipUnless(HAVE_GIT, "git needed")
    def test_the_named_paths_are_added_and_nothing_else(self):
        open(os.path.join(self.ws, "a.txt"), "w").write("two\n")
        open(os.path.join(self.ws, "new.txt"), "w").write("n\n")
        open(os.path.join(self.ws, "src", "b.txt"), "w").write("changed\n")
        self.assertEqual(toolbox.stage_paths(["new.txt", "a.txt"], self.ws), [])
        self.assertEqual(sorted(self.staged()), ["a.txt", "new.txt"])

    @unittest.skipUnless(HAVE_GIT, "git needed")
    def test_a_deleted_path_is_staged_as_a_delete(self):
        os.remove(os.path.join(self.ws, "a.txt"))
        self.assertEqual(toolbox.stage_paths(["a.txt"], self.ws), [])
        self.assertEqual(self.staged(), ["a.txt"])

    @unittest.skipUnless(HAVE_GIT, "git needed")
    def test_unsafe_names_are_refused_and_nothing_is_staged(self):
        open(os.path.join(self.ws, "new.txt"), "w").write("n\n")
        for bad in ("../x", "/etc/passwd", ".git/config", ".toolbox/x"):
            self.assertTrue(toolbox.stage_paths(["new.txt", bad], self.ws), bad)
        self.assertEqual(self.staged(), [])

    @unittest.skipUnless(HAVE_GIT, "git needed")
    def test_a_name_that_starts_with_a_dash_is_not_taken_as_an_option(self):
        open(os.path.join(self.ws, "-f"), "w").write("n\n")
        self.assertEqual(toolbox.stage_paths(["-f"], self.ws), [])
        self.assertEqual(self.staged(), ["-f"])


class JobManifest(unittest.TestCase):
    """F-SDK-8001: cargo through the toolbox: the Job carries the cargo home and target folder in the claim, so the second run is incremental."""

    def test_cargo_home_and_target_live_in_the_claim_and_the_run_is_quiet(self):
        m = toolbox.job_manifest("lenovo-ssd", "tb-1", "script", "claimx")
        env = {e["name"]: e["value"] for e in m[0]["spec"]["template"]["spec"]["containers"][0]["env"]}
        self.assertEqual(env["CARGO_TARGET_DIR"], "/w/target")
        self.assertEqual(env["CARGO_HOME"], "/w/home/.cargo")
        self.assertEqual(env["CARGO_TERM_COLOR"], "never")
        self.assertEqual(m[0]["spec"]["template"]["spec"]["volumes"][0]["persistentVolumeClaim"]["claimName"], "claimx")

    def test_the_job_may_not_escalate(self):
        c = toolbox.job_manifest("lenovo-ssd", "tb-1", "s", "c")[0]["spec"]["template"]["spec"]["containers"][0]
        self.assertFalse(c["securityContext"]["allowPrivilegeEscalation"])
        self.assertEqual(c["securityContext"]["capabilities"]["drop"], ["ALL"])


class WorkspaceManifest(unittest.TestCase):
    """D-TOOLBOX-MAP-1: one short-lived pod per workspace in the workspace's namespace; copy-in, patch-out; caches in their own claim; hardened;
    deny-all network unless the person allowed package mirrors; no secrets, no token, no host mounts."""

    def objs(self, **kw):
        return toolbox.workspace_manifest("lenovo-ssd", "tb-1", "script", "hp-check-dev", "caches-hp-check", **kw)

    def pod(self, **kw):
        job = [o for o in self.objs(**kw) if o["kind"] == "Job"][0]
        return job["spec"]["template"]["spec"]

    def test_the_job_is_in_the_workspace_namespace_and_ends_by_itself_with_limits(self):
        job = [o for o in self.objs() if o["kind"] == "Job"][0]
        self.assertEqual(job["metadata"]["namespace"], "hp-check-dev")
        self.assertLessEqual(job["spec"]["ttlSecondsAfterFinished"], 300)
        self.assertGreater(job["spec"]["activeDeadlineSeconds"], 0)
        c = self.pod()["containers"][0]
        self.assertIn("cpu", c["resources"]["limits"])
        self.assertIn("memory", c["resources"]["limits"])

    def test_no_host_mount_no_host_namespaces_no_device_and_no_service_account_token(self):
        p = self.pod()
        for v in p["volumes"]:
            self.assertNotIn("hostPath", v)
        for k in ("hostNetwork", "hostPID", "hostIPC"):
            self.assertFalse(p.get(k, False), k)
        self.assertIs(p["automountServiceAccountToken"], False)
        c = p["containers"][0]
        self.assertFalse(c["securityContext"].get("privileged", False))
        self.assertNotIn("devices", c)
        self.assertNotIn("volumeDevices", c)

    def test_hardened_non_root_read_only_root_caps_dropped_seccomp(self):
        p = self.pod()
        c = p["containers"][0]
        self.assertTrue(p["securityContext"]["runAsNonRoot"])
        self.assertGreater(p["securityContext"]["runAsUser"], 0)
        sc = c["securityContext"]
        self.assertTrue(sc["readOnlyRootFilesystem"])
        self.assertFalse(sc["allowPrivilegeEscalation"])
        self.assertEqual(sc["capabilities"]["drop"], ["ALL"])
        self.assertEqual(sc["seccompProfile"]["type"], "RuntimeDefault")
        mounts = {m["mountPath"] for m in c["volumeMounts"]}
        self.assertTrue({"/work", "/tmp"} <= mounts)
        vols = {v["name"]: v for v in p["volumes"]}
        self.assertIn("emptyDir", vols["work"])
        self.assertIn("emptyDir", vols["tmp"])

    def test_source_is_a_copy_in_an_empty_dir_and_the_claim_holds_caches_only(self):
        p = self.pod()
        c = p["containers"][0]
        by = {m["name"]: m["mountPath"] for m in c["volumeMounts"]}
        self.assertEqual(by["caches"], "/caches")
        claims = [v["persistentVolumeClaim"]["claimName"] for v in p["volumes"] if "persistentVolumeClaim" in v]
        self.assertEqual(claims, ["caches-hp-check"])
        env = {e["name"]: e["value"] for e in c["env"]}
        for k in ("npm_config_cache", "PIP_CACHE_DIR", "CARGO_HOME"):
            self.assertTrue(env[k].startswith("/caches"), k)
        self.assertEqual(c["workingDir"], "/work")

    def test_no_secret_or_host_environment_reaches_the_container(self):
        c = self.pod()["containers"][0]
        names = {e["name"] for e in c["env"]}
        self.assertNotIn("envFrom", c)
        for e in c["env"]:
            self.assertNotIn("valueFrom", e)
        for bad in ("TOKEN", "SECRET", "PASSWORD", "SSH_AUTH_SOCK", "KUBECONFIG"):
            self.assertFalse([n for n in names if bad in n.upper()], bad)
        for v in self.pod()["volumes"]:
            self.assertNotIn("secret", v)

    def test_a_deny_all_network_policy_is_there_by_default_and_mirrors_only_when_allowed(self):
        pols = [o for o in self.objs() if o["kind"] == "NetworkPolicy"]
        self.assertEqual(len(pols), 1)
        self.assertEqual(pols[0]["metadata"]["namespace"], "hp-check-dev")
        sp = pols[0]["spec"]
        self.assertEqual(sp["podSelector"], {})
        self.assertEqual(sorted(sp["policyTypes"]), ["Egress", "Ingress"])
        self.assertFalse(sp.get("ingress"))
        self.assertFalse(sp.get("egress"))
        allowed = [o for o in self.objs(mirrors=["10.43.0.20/32"]) if o["kind"] == "NetworkPolicy"]
        self.assertEqual(len(allowed), 2, "the deny-all stays and a second policy lets only the named mirrors through")
        eg = [p for p in allowed if p["spec"].get("egress")][0]["spec"]["egress"]
        self.assertEqual(eg[0]["to"], [{"ipBlock": {"cidr": "10.43.0.20/32"}}])
        with self.assertRaises(ValueError):
            self.objs(mirrors=["0.0.0.0/0"])

    def test_a_bad_namespace_or_claim_name_is_refused(self):
        for ns in ("", "kube-system", "default", "Bad_NS", "iyakki-core"):
            with self.assertRaises(ValueError, msg=ns):
                toolbox.workspace_manifest("lenovo-ssd", "tb-1", "s", ns, "c")


class Commits(unittest.TestCase):
    def test_a_mailbox_is_split_into_one_file_per_commit(self):
        sha = "a" * 40
        mbox = f"From {sha} Mon Sep 17 00:00:00 2001\nSubject: one\n\nx\nFrom {sha} Mon Sep 17 00:00:00 2001\nSubject: two\n\ny\n"
        parts = toolbox.split_mailbox(mbox)
        self.assertEqual(len(parts), 2)
        self.assertIn("Subject: two", parts[1])

    def test_commits_are_written_under_toolbox_patches_with_our_own_names(self):
        ws = tempfile.mkdtemp(prefix="tbws")
        sha = "b" * 40
        names = toolbox.save_commits(f"From {sha} Mon Sep 17 00:00:00 2001\nSubject: s\n\nbody\n", ws, stamp="20260101-000000")
        self.assertEqual(names, [".toolbox/patches/20260101-000000-0001.patch"])
        self.assertTrue(os.path.isfile(os.path.join(ws, names[0])))


@unittest.skipUnless(HAVE_GIT, "git needed")
class Selection(unittest.TestCase):
    def test_tracked_untracked_yes_ignored_and_toolbox_no_deleted_skipped(self):
        ws = make_repo({"a.txt": "a", "gone.txt": "g", ".gitignore": "ignored.txt\n"})
        open(os.path.join(ws, "new.txt"), "w").write("n")
        open(os.path.join(ws, "ignored.txt"), "w").write("i")
        os.makedirs(os.path.join(ws, ".toolbox", "patches"))
        open(os.path.join(ws, ".toolbox", "patches", "x.patch"), "w").write("p")
        os.unlink(os.path.join(ws, "gone.txt"))
        sel = toolbox.select_files(ws)
        self.assertIn("a.txt", sel.files)
        self.assertIn("new.txt", sel.files)
        self.assertNotIn("ignored.txt", sel.files)
        self.assertNotIn("gone.txt", sel.files)
        self.assertFalse([f for f in sel.files if f.startswith(".toolbox")])
        self.assertTrue(sel.with_git)
        self.assertGreater(sel.git_bytes, 0)

    def test_a_cap_that_the_git_folder_breaks_drops_it_and_says_so(self):
        ws = make_repo({"a.txt": "a" * 100})
        sel = toolbox.select_files(ws)
        full = sel.work_bytes + sel.git_bytes
        small = toolbox.plan_size(sel, cap_bytes=sel.work_bytes + 1)
        self.assertFalse(small.with_git)
        self.assertIn(".git", small.note)
        big = toolbox.plan_size(sel, cap_bytes=full + 10)
        self.assertTrue(big.with_git)

    def test_a_cap_that_the_files_alone_break_is_a_refusal(self):
        ws = make_repo({"a.txt": "a" * 1000})
        sel = toolbox.select_files(ws)
        with self.assertRaises(toolbox.Refused) as e:
            toolbox.plan_size(sel, cap_bytes=10)
        self.assertIn("too big", str(e.exception))

    def test_a_folder_that_is_not_a_git_repo_is_sent_whole_without_git(self):
        d = tempfile.mkdtemp(prefix="tbplain")
        open(os.path.join(d, "f.txt"), "w").write("x")
        sel = toolbox.select_files(d)
        self.assertEqual(sel.files, ["f.txt"])
        self.assertFalse(sel.with_git)

    def test_make_tar_holds_the_files_and_the_git_folder_when_kept(self):
        import tarfile
        ws = make_repo({"a.txt": "a"})
        sel = toolbox.plan_size(toolbox.select_files(ws), cap_bytes=10 << 20)
        out = os.path.join(tempfile.mkdtemp(prefix="tbtar"), "x.tar")
        toolbox.make_tar(ws, sel, out)
        names = tarfile.open(out).getnames()
        self.assertIn("a.txt", names)
        self.assertTrue([n for n in names if n.startswith(".git/")])


class Quoting(unittest.TestCase):
    def test_every_argument_survives_the_shell(self):
        argv = ["bash", "-c", "echo 'a b' \"$HOME\" | head -n1; echo $(date)", "x y", "it's", "$(nope)", "new\nline", ""]
        line = toolbox.command_line(argv)
        out = subprocess.run(["bash", "-c", "set -- " + line + '; printf "%s\\n" "$#"; for a in "$@"; do printf "[%s]" "$a"; done'], capture_output=True, text=True).stdout
        self.assertTrue(out.startswith("8\n"), out)
        self.assertIn("[$(nope)]", out)
        self.assertIn("[it's]", out)
        self.assertIn("[new\nline]", out)


class Codes(unittest.TestCase):
    def test_the_command_code_is_kept_and_a_rejected_patch_wins(self):
        self.assertEqual(toolbox.final_code(0, patch_ok=True), 0)
        self.assertEqual(toolbox.final_code(101, patch_ok=True), 101)
        self.assertEqual(toolbox.final_code(0, patch_ok=False), toolbox.EXIT_PATCH)
        self.assertEqual(toolbox.final_code(101, patch_ok=False), toolbox.EXIT_PATCH)
        self.assertEqual(toolbox.final_code(None, patch_ok=True), toolbox.EXIT_RUN)

    def test_toolbox_codes_are_non_zero_and_apart(self):
        codes = (toolbox.EXIT_USAGE, toolbox.EXIT_RUN, toolbox.EXIT_PATCH, toolbox.EXIT_NOT_STARTED)
        self.assertEqual(len(set(codes)), 4)
        self.assertNotIn(0, codes)


class PodDiagnosis(unittest.TestCase):
    def test_image_pull_failure_is_named(self):
        t = "NAME READY STATUS RESTARTS AGE\ntb123-abcde 0/1 ImagePullBackOff 0 20s\n"
        self.assertIn("image", toolbox.diagnose_pods(t, "tb123", pending_s=5))

    def test_pending_is_only_a_problem_after_the_wait(self):
        t = "tb123-abcde 0/1 Pending 0 20s\n"
        self.assertIsNone(toolbox.diagnose_pods(t, "tb123", pending_s=5, waited=1))
        self.assertIn("Pending", toolbox.diagnose_pods(t, "tb123", pending_s=5, waited=100))

    def test_running_and_unknown_jobs_are_fine(self):
        self.assertIsNone(toolbox.diagnose_pods("tb123-abcde 1/1 Running 0 3s\n", "tb123", pending_s=5, waited=100))
        self.assertIsNone(toolbox.diagnose_pods("other-1 0/1 Pending 0 3s\n", "tb123", pending_s=5, waited=100))


class ScriptShape(unittest.TestCase):
    def test_scratch_files_are_not_written_to_the_claim_root(self):
        # found on the first real run: the claim root is not writable by the Job's user, only the loaded folder, home and /tmp are
        script = toolbox.job_script(["true"], "tb-1", NONCE, 60, 8 << 20)
        self.assertNotIn("/w/tbp", script)
        self.assertNotIn("/w/tbidx", script)

    def test_blocks_are_one_line_so_the_client_log_window_holds_them(self):
        script = toolbox.job_script(["true"], "tb-1", NONCE, 60, 8 << 20)
        self.assertIn("base64 -w 0", script)
        self.assertIn("fold -w 8", script)  # words with spaces: the client hides a long base64 line as a credential (found on the real run)


STUB = r'''#!/usr/bin/env python3
"""A stand-in for `iyakki dev ... --device NAME`: keeps state in $STUB_DIR and runs the Job's script on this machine."""
import json, os, re, subprocess, sys
S = os.environ["STUB_DIR"]; R = os.path.join(S, "root"); os.makedirs(R, exist_ok=True)
raw = sys.argv[1:]; a = []
i = 0
while i < len(raw):
    if raw[i] == "--device": i += 2; continue
    a.append(raw[i]); i += 1
assert a[0] == "dev"; a = a[1:]
mode = os.environ.get("STUB_MODE", "")
def say(t, code=0): sys.stdout.write(t); sys.exit(code)
if a[0] == "info": say("mount  /var/lib/iyakki  ext4  500.0 GB of 900.0 GB free\n")
if a[:3] == ["kube", "mine", "get"] and a[3] == "pvc": say("persistentvolumeclaim/build\n")
if a[:3] == ["kube", "mine", "get"] and a[3] == "pods": say("")
if a[:3] == ["kube", "mine", "get"] and a[3] == "jobs":
    j = open(os.path.join(S, "job")).read().strip() if os.path.exists(os.path.join(S, "job")) else ""
    say(f"{j} succeeded 1\n" if j else "")
if a[0] == "files" and a[1] == "push":
    os.makedirs(os.path.join(S, "up"), exist_ok=True); open(os.path.join(S, "up", "t.tar"), "wb").write(open(a[2], "rb").read()); say("")
if a[:2] == ["kube", "load"]:
    dest = os.path.join(R, a[a.index("--to") + 1]); os.makedirs(dest, exist_ok=True)
    subprocess.run(["tar", "-xf", os.path.join(S, "up", "t.tar"), "-C", dest], check=True); say("")
if a[:2] == ["kube", "apply"]:
    if mode == "apply-refused": say("refused: namespace quota\n", 1)
    m = json.load(open(a[3]))[0]; name = m["metadata"]["name"]
    c = m["spec"]["template"]["spec"]["containers"][0]
    script = re.sub(r"/w(?=[/ \"'\n]|$)", R, c["args"][0])
    p = subprocess.run(["bash", "-c", script], capture_output=True, text=True, cwd=R)
    open(os.path.join(S, "log"), "w").write(p.stdout + p.stderr); open(os.path.join(S, "job"), "w").write(name); say("")
if a[:3] == ["kube", "mine", "logs"]:
    # like the real client: the last --tail lines, at most 64 KiB of them taken from the START of that window, a note when cut
    lines = (open(os.path.join(S, "log")).read() if os.path.exists(os.path.join(S, "log")) else "").splitlines()
    n = int(a[a.index("--tail") + 1]) if "--tail" in a else 2000
    assert 0 <= n <= 2000, "--tail is 0 to 2000"
    lines = lines[-n:] if n else []
    out, size, cut = [], 0, False
    raw = "\n".join(lines)[:61440]  # kubectl --limit-bytes: cuts inside a line; then the client adds the newline
    lines = raw.split("\n") if raw else []
    for l in lines:
        l = "[line hidden: it looks like a credential]" if re.fullmatch(r"[A-Za-z0-9+/=]{40,}", l) else l
        if size + len(l) + 1 > 64 * 1024: cut = True; break
        out.append(l); size += len(l) + 1
    say("".join(l + "\n" for l in out) + ("[... cut: the answer is limited to 64 KiB]\n" if cut else ""))
if a[:2] == ["kube", "delete"]: say("")
say("stub: unknown " + " ".join(a) + "\n", 1)
'''


@unittest.skipUnless(HAVE_GIT, "git needed")
class WholeRun(unittest.TestCase):
    def setUp(self):
        self.stub_dir = tempfile.mkdtemp(prefix="tbstub")
        self.client = os.path.join(self.stub_dir, "iyakki")
        open(self.client, "w").write(STUB)
        os.chmod(self.client, os.stat(self.client).st_mode | stat.S_IXUSR)
        self.env = {"IYAKKI_CLIENT": self.client, "STUB_DIR": self.stub_dir, "TOOLBOX_HOST": "lenovo-ssd", "TOOLBOX_POLL": "0.05", "STUB_MODE": ""}
        self.ws = make_repo({"a.txt": "one\n", "src/b.txt": "b\n"})

    def run_tb(self, *cmd, env=None):
        import io, contextlib
        out, err = io.StringIO(), io.StringIO()
        e = dict(self.env, **(env or {}))
        old = {k: os.environ.get(k) for k in e}
        os.environ.update(e)
        try:
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
                code = toolbox.main([self.ws, "--", *cmd])
        finally:
            for k, v in old.items():
                if v is None:
                    os.environ.pop(k, None)
                else:
                    os.environ[k] = v
        return code, out.getvalue(), err.getvalue()

    def test_a_read_only_command_prints_its_output_and_exits_zero(self):
        code, out, err = self.run_tb("git", "status", "--short")
        self.assertEqual(code, 0, out + err)
        self.assertNotIn("TOOLBOX", out)

    def test_an_edit_comes_back_and_so_does_a_new_file_and_a_delete(self):
        code, out, err = self.run_tb("bash", "-c", "echo two >> a.txt; echo n > new.txt; rm src/b.txt; echo done")
        self.assertEqual(code, 0, out + err)
        self.assertIn("done", out)
        self.assertEqual(open(os.path.join(self.ws, "a.txt")).read(), "one\ntwo\n")
        self.assertEqual(open(os.path.join(self.ws, "new.txt")).read(), "n\n")
        self.assertFalse(os.path.exists(os.path.join(self.ws, "src", "b.txt")))

    def test_a_change_far_over_one_answer_of_the_client_comes_back_whole_in_pieces(self):
        # found on the real run: the client answers at most 64 KiB and hides long base64 lines; this patch is about 400 KB of text and 20 KB of binary
        code, out, err = self.run_tb("bash", "-c", "seq 1 60000 > big.txt; head -c 20000 /dev/urandom > blob.bin; cp blob.bin blob.copy; echo ok")
        self.assertEqual(code, 0, out + err)
        want = "".join(f"{i}\n" for i in range(1, 60001))
        self.assertEqual(open(os.path.join(self.ws, "big.txt")).read(), want)
        self.assertEqual(open(os.path.join(self.ws, "blob.bin"), "rb").read(), open(os.path.join(self.ws, "blob.copy"), "rb").read())
        self.assertEqual(len(open(os.path.join(self.ws, "blob.bin"), "rb").read()), 20000)

    def test_output_without_a_final_newline_is_shown_and_the_result_still_found(self):
        code, out, err = self.run_tb("bash", "-c", "printf 'no newline'; echo x > f.txt")
        self.assertEqual(code, 0, out + err)
        self.assertIn("no newline", out)
        self.assertTrue(os.path.exists(os.path.join(self.ws, "f.txt")))
        self.assertNotIn("TOOLBOX", out)

    def test_a_commit_comes_back_as_a_patch_file_and_the_files_too(self):
        code, out, err = self.run_tb("bash", "-c", "echo c > c.txt && git add c.txt && git commit -q -m 'add c'")
        self.assertEqual(code, 0, out + err)
        self.assertEqual(open(os.path.join(self.ws, "c.txt")).read(), "c\n")
        pdir = os.path.join(self.ws, ".toolbox", "patches")
        files = os.listdir(pdir)
        self.assertEqual(len(files), 1)
        self.assertIn("Subject: [PATCH] add c", open(os.path.join(pdir, files[0])).read())
        self.assertIn(".toolbox/patches", out + err)

    def staged_here(self):
        return sorted(subprocess.run(["git", "-C", self.ws, "diff", "--cached", "--no-renames", "--name-only"], capture_output=True, text=True).stdout.split())

    def test_git_add_in_the_container_comes_back_as_a_staged_path_here(self):
        code, out, err = self.run_tb("bash", "-c", "echo n > new.txt && echo m > other.txt && git add new.txt")
        self.assertEqual(code, 0, out + err)
        self.assertEqual(self.staged_here(), ["new.txt"], "only what the command added: other.txt stays untracked")
        self.assertTrue(os.path.exists(os.path.join(self.ws, "other.txt")))

    def test_git_rm_and_git_mv_come_back_staged(self):
        code, out, err = self.run_tb("bash", "-c", "git rm -q a.txt && git mv src/b.txt src/c.txt")
        self.assertEqual(code, 0, out + err)
        self.assertEqual(self.staged_here(), ["a.txt", "src/b.txt", "src/c.txt"])
        self.assertFalse(os.path.exists(os.path.join(self.ws, "a.txt")))

    def test_what_was_already_staged_here_is_not_staged_again_by_the_run(self):
        open(os.path.join(self.ws, "keep.txt"), "w").write("k\n")
        git(self.ws, "add", "keep.txt")
        open(os.path.join(self.ws, "keep.txt"), "w").write("k2\n")  # a change after the add stays unstaged
        code, out, err = self.run_tb("bash", "-c", "echo n > new.txt && git add new.txt")
        self.assertEqual(code, 0, out + err)
        self.assertEqual(self.staged_here(), ["keep.txt", "new.txt"])
        cached = subprocess.run(["git", "-C", self.ws, "show", ":keep.txt"], capture_output=True, text=True).stdout
        self.assertEqual(cached, "k\n", "the staged content of keep.txt is the one staged here, not the later edit")

    def test_a_run_that_stages_nothing_leaves_the_index_alone(self):
        code, out, err = self.run_tb("bash", "-c", "echo n > new.txt")
        self.assertEqual(code, 0, out + err)
        self.assertEqual(self.staged_here(), [])

    def test_a_cargo_command_runs_and_its_output_and_exit_code_come_back(self):
        fake = tempfile.mkdtemp(prefix="tbfakecargo")
        open(os.path.join(fake, "cargo"), "w").write('#!/bin/sh\necho "cargo $*"; mkdir -p target-note; echo built > target-note/x.txt; exit 3\n')
        os.chmod(os.path.join(fake, "cargo"), 0o755)
        code, out, err = self.run_tb("cargo", "test", "-p", "demo", "--lib", env={"PATH": fake + ":" + os.environ["PATH"]})
        self.assertEqual(code, 3, out + err)
        self.assertIn("cargo test -p demo --lib", out)
        self.assertEqual(open(os.path.join(self.ws, "target-note", "x.txt")).read(), "built\n")

    def test_a_failing_command_keeps_its_exit_code(self):
        code, out, err = self.run_tb("bash", "-c", "echo before; exit 7")
        self.assertEqual(code, 7, out + err)
        self.assertIn("before", out)

    def test_a_command_that_changes_nothing_says_so(self):
        code, out, err = self.run_tb("true")
        self.assertEqual(code, 0)
        self.assertIn("no file changed", out + err)

    def test_a_symlink_made_in_the_container_that_points_out_is_refused(self):
        code, out, err = self.run_tb("bash", "-c", "ln -s /etc/hostname evil")
        self.assertEqual(code, toolbox.EXIT_PATCH, out + err)
        self.assertFalse(os.path.islink(os.path.join(self.ws, "evil")))
        self.assertIn("patch", (out + err).lower())

    def test_no_job_started_is_said_in_words_and_is_not_zero(self):
        code, out, err = self.run_tb("true", env={"STUB_MODE": "apply-refused"})
        self.assertEqual(code, toolbox.EXIT_NOT_STARTED)
        self.assertIn("no Job was started", out + err)

    def test_a_missing_host_is_a_usage_error_in_words(self):
        code, out, err = self.run_tb("true", env={"TOOLBOX_HOST": ""})
        self.assertEqual(code, toolbox.EXIT_USAGE)
        self.assertIn("computer", err)

    def test_a_host_that_is_not_known_is_refused_before_anything_is_sent(self):
        code, out, err = self.run_tb("true", env={"TOOLBOX_HOST": "nonesuch"})
        self.assertEqual(code, toolbox.EXIT_USAGE)
        self.assertIn("nonesuch", err)

    def test_a_workspace_that_is_not_a_folder_is_refused(self):
        import io, contextlib
        os.environ.update(self.env)
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            code = toolbox.main(["/nonexistent-toolbox-ws", "--", "true"])
        self.assertEqual(code, toolbox.EXIT_USAGE)
        self.assertIn("not a folder", err.getvalue())


@unittest.skipUnless(HAVE_GIT and shutil.which("cargo"), "git and cargo needed")
class RealCargo(unittest.TestCase):
    """F-SDK-8001, lane sdk-70-amd-d19: the REAL cargo of this machine run through the toolbox (the stub client runs the Job's script here instead of a cluster).
    Offline, a crate without dependencies; the target folder is outside the workspace like the claim's."""

    run_tb = WholeRun.run_tb

    def edit(self, path, text):
        """An edit a person makes later: the file's time is moved 5 s on. The tar of the toolbox keeps whole seconds only, so an edit in the same second as the end of the last build
        can look unchanged to cargo in a target folder shared by jobs (found by this test as a flake, see KNOWN-ISSUES)."""
        with open(path, "w") as f:
            f.write(text)
        t = os.stat(path).st_mtime + 5
        os.utime(path, (t, t))

    def setUp(self):
        WholeRun.setUp(self)
        self.ws = make_repo({
            "Cargo.toml": '[package]\nname = "tbdemo"\nversion = "0.1.0"\nedition = "2021"\n',
            ".gitignore": "target\n",
            "src/lib.rs": "pub fn two() -> u32 { 2 }\n#[cfg(test)]\nmod t {\n    #[test]\n    fn adds() { assert_eq!(super::two() + 2, 4); }\n}\n",
        })
        self.tgt = tempfile.mkdtemp(prefix="tbtarget")
        self.cenv = {"CARGO_TARGET_DIR": self.tgt, "CARGO_NET_OFFLINE": "true", "CARGO_TERM_COLOR": "never",
                     # the Job's script moves HOME into the claim; the toolchain stays where it is installed here
                     "RUSTUP_HOME": os.environ.get("RUSTUP_HOME", os.path.expanduser("~/.rustup")), "CARGO_HOME": os.environ.get("CARGO_HOME", os.path.expanduser("~/.cargo"))}

    def test_a_real_cargo_test_passes_and_a_second_run_is_incremental(self):
        code, out, err = self.run_tb("cargo", "test", "--offline", env=self.cenv)
        self.assertEqual(code, 0, out + err)
        self.assertIn("test t::adds ... ok", out)
        self.assertIn("Compiling tbdemo", out + err)
        code, out, err = self.run_tb("cargo", "test", "--offline", env=self.cenv)
        self.assertEqual(code, 0, out + err)
        self.assertNotIn("Compiling tbdemo", out + err, "the second run reuses the target folder")
        self.assertIn("test t::adds ... ok", out)

    def test_a_real_failing_test_and_a_real_compile_error_keep_cargos_exit_code(self):
        lib = os.path.join(self.ws, "src", "lib.rs")
        with open(lib) as f:
            text = f.read()
        self.edit(lib, text.replace("+ 2, 4", "+ 2, 5"))
        code, out, err = self.run_tb("cargo", "test", "--offline", env=self.cenv)
        self.assertEqual(code, 101, out + err)
        self.assertIn("test t::adds ... FAILED", out)
        self.edit(lib, "pub fn two() -> u32 { missing() }\n")
        code, out, err = self.run_tb("cargo", "build", "--offline", env=self.cenv)
        self.assertEqual(code, 101, out + err)
        self.assertIn("cannot find function `missing`", out + err)

    def test_what_a_real_cargo_fix_rewrites_in_the_job_comes_back_to_the_workspace(self):
        lib = os.path.join(self.ws, "src", "lib.rs")
        with open(lib, "w") as f:
            f.write("use std::fmt;\npub fn two() -> u32 { 2 }\n")
        git(self.ws, "commit", "-q", "-am", "unused import")
        code, out, err = self.run_tb("cargo", "fix", "--offline", "--allow-no-vcs", env=self.cenv)
        self.assertEqual(code, 0, out + err)
        with open(lib) as f:
            self.assertEqual(f.read(), "pub fn two() -> u32 { 2 }\n")
        self.assertFalse(os.path.exists(os.path.join(self.ws, "target")), "nothing of the build came back into the workspace")


if __name__ == "__main__":
    unittest.main()
