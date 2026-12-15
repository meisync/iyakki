#!/usr/bin/env python3
"""TOOLBOX (F-SDK-8000): run one command in a container that has the developer tools (bash, git, grep, sed, awk, cargo) against a copy of a
local workspace, and bring the changes back.

  toolbox.py [--host NAME] WORKSPACE_DIR -- COMMAND [ARG...]
  toolbox.py ~/Workspaces/demo -- git status
  toolbox.py ~/Workspaces/demo -- bash -c 'grep -rn foo crates | head'
  toolbox.py ~/Workspaces/demo -- cargo test -p iyakki-ui-sdk --lib

WHAT   Packs the workspace (tracked and untracked files that are not ignored, plus the `.git` folder so git works) as a tar, loads it into the
       claim of the paired computer's developer namespace, runs COMMAND there as a Job in the pinned `rust` image (the same image, sizes and space
       guard as devbuild.py), streams the Job's log back as this command's output, exits with the command's exit code, and then applies the
       changes the command made (as a patch between markers in the log) to the local workspace. Commits made in the container come back as
       `git format-patch` text in `.toolbox/patches/` of the workspace.
WHY    The coding agents on the paired computers have no POSIX shell, git or cargo of their own. The developer namespace allows only Jobs (no kube
       exec, no hostPath), so the folder is carried in as a tar and the result carried out through the log.
HOW    Everything goes through the `iyakki dev ...` client (IYAKKI_CLIENT names it); nothing else touches the cluster. The computer is TOOLBOX_HOST or
       --host (a name `iyakki dev devices` shows).
LIMITS Not an interactive shell: the command gets no input. The index (`git add`) and commits stay in the claim copy; files come back, commits come
       back as patch text. Binary files come back through `git diff --binary`. A change over the patch cap (TOOLBOX_PATCH_CAP_MB, default 2) is
       refused with a sentence. The source tar is capped (TOOLBOX_TAR_CAP_MB, default 600); over the cap `.git` is left out and said so.
EXIT   The command's own exit code. Otherwise: 2 wrong use, 3 the run did not finish, 4 the patch was refused, 5 nothing was started (guards, no Job,
       image pull failed, pod pending). Every one of them prints a sentence that starts `toolbox:` on stderr.
REMOVE Delete this file, test_toolbox.py and docs/development/TOOLBOX.md (nothing imports them). It reuses constants and helpers of devbuild.py.
"""
import base64, binascii, hashlib, json, os, re, shlex, subprocess, sys, tempfile, time
from types import SimpleNamespace

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import devbuild  # noqa: E402  (the pinned image, the sizes, the space guard, the claim helpers: one place for them)

EXIT_USAGE, EXIT_RUN, EXIT_PATCH, EXIT_NOT_STARTED = 2, 3, 4, 5
LOG_TAIL = 2000                     # the most lines the client returns for a log (`--tail` is 0 to 2000): blocks are written as ONE line so they always fit
LIMIT_NEAR = 56000                  # an answer of the client this long (its byte limit is about 61000) may have been cut inside its last line; our lines are 3000 or shorter
PATCH_DIR = ".toolbox/patches"    # new commits of a run, as text, in the workspace
WORK_DIR = ".toolbox"               # our own folder in the workspace: never sent into the container, never written by a patch


class Refused(Exception):
    """A refusal with a sentence for the person; the caller prints it and exits non-zero."""


def say(msg):
    print("toolbox: " + msg, file=sys.stderr, flush=True)


def mib(name, default):
    try:
        return int(float(os.environ.get(name, default)) * (1 << 20))
    except ValueError:
        return int(default * (1 << 20))


# ---------------------------------------------------------------- the log markers (the way the result leaves the container)

def markers(nonce):
    """The marker lines of one run. A random nonce is part of each, so output of the command cannot fake a patch block."""
    b = f"TOOLBOX-{nonce}-"
    return {"base": b, "run": b + "RUN", "exit": b + "EXIT", "pb": b + "PATCH-BEGIN", "pe": b + "PATCH-END", "cb": b + "COMMITS-BEGIN",
            "ce": b + "COMMITS-END", "sb": b + "STAGED-BEGIN", "se": b + "STAGED-END", "big": b + "TOOBIG", "err": b + "ERROR", "done": b + "DONE"}


def _scan(text, nonce, final):
    """Walk the log once: the command's output lines, the exit code, the two blocks and the problems."""
    m = markers(nonce)
    out, problems, blocks, code = [], [], {"p": None, "c": None, "s": None}, None
    lines = text.split("\n")
    if not final and lines:
        lines = lines[:-1]  # the last line may still be growing
    elif final and lines and lines[-1] == "":
        lines = lines[:-1]
    cur = None
    for line in lines:
        i = line.find(m["base"])
        if i > 0 and cur is None:  # output with no newline at its end, then a marker on the same line
            out.append(line[:i])
            line = line[i:]
        elif i != 0 and cur is None:
            out.append(line)
            continue
        if cur is not None:
            if line == m["pe"] and cur == "p" or line == m["ce"] and cur == "c" or line == m["se"] and cur == "s":
                blocks[cur] = "".join(blocks[cur + "_buf"]) if (cur + "_buf") in blocks else ""
                cur = None
            else:
                blocks[cur + "_buf"].append("".join(line.split()))
            continue
        if line == m["run"]:
            continue
        if line.startswith(m["exit"] + " ") and code is None:
            if i == 0 and out and out[-1] == "":
                out.pop()  # the one empty line the script prints so the marker always starts its own line
            try:
                code = int(line.split()[1])
            except ValueError:
                problems.append("the exit marker of the run could not be read")
        elif line == m["pb"] or line.startswith(m["pb"] + " "):  # the begin line may carry the sha256 of what follows
            cur = "p"
            blocks["p_buf"] = []
            blocks["p_sum"] = "".join(line[len(m["pb"]):].split())
        elif line == m["cb"] or line.startswith(m["cb"] + " "):
            cur = "c"
            blocks["c_buf"] = []
            blocks["c_sum"] = "".join(line[len(m["cb"]):].split())
        elif line == m["sb"] or line.startswith(m["sb"] + " "):
            cur = "s"
            blocks["s_buf"] = []
            blocks["s_sum"] = "".join(line[len(m["sb"]):].split())
        elif line.startswith(m["big"]):
            problems.append(f"the change is too big to bring back ({line.split()[-1]} bytes, the cap is {mib('TOOLBOX_PATCH_CAP_MB', 2) >> 20} MiB): nothing was applied")
        elif line.startswith(m["err"]):
            problems.append(line[len(m["err"]):].strip() or "the Job reported an error")
        # any other marker line is dropped from the output
    if cur is not None:
        problems.append("a block in the log has no end (the log was cut): nothing was applied from it")
    return out, code, blocks, problems


def visible_lines(text, nonce, final):
    """The lines of the command's output to show now: complete lines only (all of them when final), nothing after the exit marker."""
    out, code, blocks, _ = _scan(text, nonce, final)
    return out


def split_log(text, nonce):
    """The whole log of a finished run: SimpleNamespace(output, exit, patch, commits, staged, problems). exit is None when the run did not finish."""
    out, code, blocks, problems = _scan(text, nonce, True)
    res = {}
    for key, name in (("p", "patch"), ("c", "commits"), ("s", "staged")):
        res[name] = None
        if blocks.get(key) is not None:
            try:
                res[name] = base64.b64decode(blocks[key], validate=True)
            except (binascii.Error, ValueError):
                problems.append(f"the {name} block of the log is not valid base64 (a line may have been hidden by the client's credential filter): nothing was applied from it")
            want = blocks.get(key + "_sum")
            if res[name] is not None and want and hashlib.sha256(res[name]).hexdigest() != want:
                res[name] = None
                problems.append(f"the {name} block of the log does not match its checksum (a piece of the log was lost): nothing was applied from it")
    staged = res["staged"]
    if staged is not None:
        staged = [n.decode("utf-8", "surrogateescape") for n in staged.split(b"\0") if n]
    return SimpleNamespace(output="\n".join(out), exit=code, patch=res["patch"], commits=res["commits"], staged=staged, problems=problems)


# ---------------------------------------------------------------- the patch coming back: path safety, then git apply

def _unquote(tok):
    """Undo git's C-style quoting of a path in a diff header."""
    if not (len(tok) >= 2 and tok[0] == '"' and tok[-1] == '"'):
        return tok
    s, out, i = tok[1:-1], bytearray(), 0
    simple = {"a": 7, "b": 8, "f": 12, "n": 10, "r": 13, "t": 9, "v": 11, "\\": 92, '"': 34}
    while i < len(s):
        c = s[i]
        if c == "\\" and i + 1 < len(s):
            n = s[i + 1]
            if n in "01234567":
                j = i + 1
                while j < len(s) and j < i + 4 and s[j] in "01234567":
                    j += 1
                out.append(int(s[i + 1:j], 8) & 255)
                i = j
                continue
            out.append(simple.get(n, ord(n) & 255))
            i += 2
            continue
        out += c.encode("utf-8", "surrogateescape")
        i += 1
    return out.decode("utf-8", "surrogateescape")


def _path_problem(name, ws):
    """Why this path from a patch must not be written (None when it is fine). name has no a/ or b/ prefix."""
    if name == "":
        return "an empty path"
    if "\x00" in name or "\\" in name:
        return f"a path with a backslash or NUL ({name!r})"
    if name.startswith("/"):
        return f"an absolute path ({name})"
    parts = name.split("/")
    if ".." in parts:
        return f"a path with `..` ({name})"
    if any(p.lower() in (".git", WORK_DIR) for p in parts):
        return f"a path inside .git or {WORK_DIR} ({name})"
    cur = ws
    for p in parts:
        cur = os.path.join(cur, p)
        if os.path.islink(cur):
            return f"a path through a symbolic link of the workspace ({name})"
    return None


def _strip_ab(tok):
    tok = _unquote(tok)
    return tok[2:] if tok[:2] in ("a/", "b/") else tok


def patch_problems(patch, ws):
    """Every reason this patch must not be applied to the workspace `ws` (an empty list means the paths are fine). Conservative: it reads every line
    that looks like a header, in a hunk or not, so a header hidden in a hunk cannot slip past; git apply is a second line of defence."""
    if isinstance(patch, bytes):
        patch = patch.decode("utf-8", "surrogateescape")
    problems, symlink_section = [], False

    def check(name, shown=None):
        why = _path_problem(name, ws)
        if why:
            problems.append(why)

    for line in patch.split("\n"):
        if line.startswith("diff --git "):
            symlink_section = False
            rest = line[len("diff --git "):]
            if '"' in rest:
                toks = re.findall(r'"(?:[^"\\]|\\.)*"|\S+', rest)
                if len(toks) != 2:
                    problems.append("a diff header that cannot be read: " + line[:80])
                for t in toks:
                    check(_strip_ab(t))
            else:
                cands = [m.start() for m in re.finditer(r" b/", rest)]
                if not cands or not rest.startswith("a/"):
                    problems.append("a diff header that cannot be read: " + line[:80])
                for i in cands:
                    check(rest[2:i])
                    check(rest[i + 3:])
        elif line.startswith(("--- ", "+++ ")) and not line.startswith(("--- /dev/null", "+++ /dev/null")):
            tok = line[4:].split("\t")[0]
            check(_strip_ab(tok))
        elif line.startswith(("rename from ", "rename to ", "copy from ", "copy to ")):
            check(_unquote(line.split(" ", 2)[2]))
        elif line.startswith(("new file mode 120000", "new mode 120000", "old mode 120000")):
            symlink_section = True
        elif symlink_section and line.startswith("+") and not line.startswith("+++"):
            target = line[1:]
            if target.startswith("/") or ".." in target.split("/"):
                problems.append(f"a symbolic link that points outside the workspace ({target})")
    return list(dict.fromkeys(problems))


def apply_patch(patch, ws, stamp=None):
    """Apply the patch bytes to the workspace. Returns the list of problems ([] when applied or when there was nothing to apply). A refused patch is
    saved to .toolbox/rejected-<stamp>.patch and nothing in the workspace is changed (git apply checks the whole patch first)."""
    if not patch.strip():
        return []
    stamp = stamp or time.strftime("%Y%m%d-%H%M%S")
    problems = patch_problems(patch, ws)

    def keep():
        os.makedirs(os.path.join(ws, WORK_DIR), exist_ok=True)
        path = os.path.join(ws, WORK_DIR, f"rejected-{stamp}.patch")
        open(path, "wb").write(patch)
        return f"{WORK_DIR}/rejected-{stamp}.patch"

    if problems:
        return problems + [f"the patch is saved as {keep()} and nothing was changed"]
    pre = subprocess.run(["git", "-C", ws, "rev-parse", "--show-prefix"], capture_output=True, text=True)
    args = ["git", "-C", ws, "apply", "--whitespace=nowarn"]
    if pre.returncode == 0 and pre.stdout.strip():
        args.append("--directory=" + pre.stdout.strip().rstrip("/"))
    chk = subprocess.run(args + ["--check", "-"], input=patch, capture_output=True)
    if chk.returncode != 0:
        return [f"git apply refused the patch: {chk.stderr.decode('utf-8', 'replace').strip()[-300:]} (the workspace changed meanwhile?)", f"the patch is saved as {keep()} and nothing was changed"]
    run = subprocess.run(args + ["-"], input=patch, capture_output=True)
    if run.returncode != 0:
        return [f"git apply failed: {run.stderr.decode('utf-8', 'replace').strip()[-300:]}", f"the patch is saved as {keep()}"]
    return []


def stage_paths(names, ws):
    """Run `git add -A` here for the paths the command staged in the container (F-SDK-8001). Every name is checked like a patch path first; one bad
    name refuses all of them. Returns the problems ([] when staged). `--` keeps a name that starts with a dash from being an option; `-A` stages a
    deletion too. The files themselves came back with the patch, so this only records them in the index."""
    names = [n for n in names if n]
    if not names:
        return []
    bad = [w for w in (_path_problem(n, ws) for n in names) if w]
    if bad:
        return list(dict.fromkeys(bad)) + ["nothing was staged"]
    run = subprocess.run(["git", "-C", ws, "add", "-A", "--"] + names, capture_output=True)
    if run.returncode != 0:
        return [f"git add failed: {run.stderr.decode('utf-8', 'replace').strip()[-300:]}"]
    return []


def split_mailbox(text):
    """A `git format-patch --stdout` text as one string per commit."""
    parts = re.split(r"(?m)^(?=From [0-9a-f]{40} Mon Sep 17 00:00:00 2001$)", text)
    return [p for p in parts if p.strip()]


def save_commits(text, ws, stamp=None):
    """Write each commit of the run to .toolbox/patches/<stamp>-<n>.patch (names made here, never taken from the text). Returns the relative names."""
    stamp = stamp or time.strftime("%Y%m%d-%H%M%S")
    os.makedirs(os.path.join(ws, PATCH_DIR), exist_ok=True)
    names = []
    for n, part in enumerate(split_mailbox(text), 1):
        rel = f"{PATCH_DIR}/{stamp}-{n:04d}.patch"
        open(os.path.join(ws, rel), "w", encoding="utf-8", errors="surrogateescape").write(part)
        names.append(rel)
    return names


# ---------------------------------------------------------------- the workspace going in: selection, size cap, tar

def _du(path):
    total = 0
    for root, dirs, files in os.walk(path):
        for f in files:
            try:
                total += os.lstat(os.path.join(root, f)).st_size
            except OSError:
                pass
    return total


def select_files(ws):
    """What goes in: tracked and untracked files that are not ignored (a git workspace) or every file (a plain folder), never `.toolbox/`, nothing
    that no longer exists. with_git is true when the workspace has its own .git folder (it is sent so git works there)."""
    git_dir = os.path.join(ws, ".git")
    p = subprocess.run(["git", "-C", ws, "ls-files", "-co", "--exclude-standard", "-z"], capture_output=True)
    if p.returncode == 0:
        names = [n for n in p.stdout.decode("utf-8", "surrogateescape").split("\0") if n]
    else:
        names = []
        for root, dirs, files in os.walk(ws):
            dirs[:] = [d for d in dirs if d not in (".git", WORK_DIR)]
            names += [os.path.relpath(os.path.join(root, f), ws) for f in files]
    files, work = [], 0
    for n in sorted(set(names)):
        if n == WORK_DIR or n.startswith(WORK_DIR + "/"):
            continue
        full = os.path.join(ws, n)
        if not os.path.lexists(full) or (os.path.isdir(full) and not os.path.islink(full)):
            continue
        files.append(n)
        work += os.lstat(full).st_size
    with_git = os.path.isdir(git_dir)
    return SimpleNamespace(files=files, work_bytes=work, git_bytes=_du(git_dir) if with_git else 0, with_git=with_git, note="")


def plan_size(sel, cap_bytes):
    """Check the size against the cap. Over it with .git: leave .git out and say so (git then starts from a fresh start state in the container).
    Over it without: refuse."""
    if sel.work_bytes > cap_bytes:
        raise Refused(f"the workspace files are too big to send ({sel.work_bytes >> 20} MiB, the cap is {cap_bytes >> 20} MiB; TOOLBOX_TAR_CAP_MB changes it): not starting")
    if sel.with_git and sel.work_bytes + sel.git_bytes > cap_bytes:
        return SimpleNamespace(**{**vars(sel), "with_git": False, "note": f"the .git folder ({sel.git_bytes >> 20} MiB) is too big to send with the files (cap {cap_bytes >> 20} MiB): .git is left out; git in the container starts from a fresh start commit, so history and branches are not there"})
    return sel


def make_tar(ws, sel, out):
    names = list(sel.files) + ([".git"] if sel.with_git else [])
    subprocess.run(["tar", "-C", ws, "--null", "-T", "-", "-cf", out], input="\0".join(names).encode("utf-8", "surrogateescape") + b"\0", check=True)


# ---------------------------------------------------------------- the Job

def command_line(argv):
    """The command as one shell-safe line: every argument quoted, so spaces, quotes, `$` and newlines reach the program as they were."""
    return " ".join(shlex.quote(a) for a in argv)


def job_script(argv, dirname, nonce, cap_gb, patch_cap_bytes, root="/w"):
    """The bash script of the Job: start state, the command, then the exit code and the two blocks between markers."""
    m = markers(nonce)
    W = f"{root}/{dirname}"
    # The client that reads the Job's log hides any line that looks like a credential, and a long base64 line does (found on the first real run). Words
    # of 8 characters with spaces between them pass; the reader removes the spaces. The client also returns at most 64 KiB per call, so the blocks are many
    # lines of about 3000 characters and a last line `DONE n` says how many lines follow (and include) the exit marker: the reader fetches that end of
    # the log in pieces with `--tail`.
    enc = "base64 -w 0 /tmp/tb-" + nonce + "-patch | fold -w 8 | paste -sd' ' | fold -s -w 3000"
    diff = "git diff --binary --no-renames --no-color --no-ext-diff"
    post = f"/tmp/tb-{nonce}-post"
    return f"""set -u
export HOME={root}/home
mkdir -p "$HOME"
find {root} -maxdepth 1 -name 'tb-*' -mtime +1 -exec rm -rf {{}} + 2>/dev/null
if [ -d {root}/target ] && [ "$(du -sm {root}/target | cut -f1)" -gt {cap_gb * 1024} ]; then echo "target above {cap_gb} GB: removed"; rm -rf {root}/target; fi
cd {W} || {{ echo "{m['err']} the workspace folder is missing in the claim"; exit 0; }}
export GIT_AUTHOR_NAME=toolbox GIT_AUTHOR_EMAIL=toolbox@localhost GIT_COMMITTER_NAME=toolbox GIT_COMMITTER_EMAIL=toolbox@localhost
git config --global --add safe.directory '*' 2>/dev/null
if [ ! -d .git ]; then git init -q 2>/dev/null; git add -A >/dev/null 2>&1; git commit -q -m 'toolbox start state' >/dev/null 2>&1; fi
snap() {{ GIT_INDEX_FILE=/tmp/tb-{nonce}-idx-$1 git add -A -- . ':(exclude){WORK_DIR}' >/dev/null 2>&1; GIT_INDEX_FILE=/tmp/tb-{nonce}-idx-$1 git write-tree; rm -f /tmp/tb-{nonce}-idx-$1; }}
B=$(snap a)
H0=$(git rev-parse -q --verify HEAD || echo none)
T0=$(git write-tree 2>/dev/null)
echo {m['run']}
{command_line(argv)} </dev/null
rc=$?
after() {{
  echo "{m['exit']} $rc"
  E=$(snap b)
  if [ -z "$B" ] || [ -z "$E" ]; then echo "{m['err']} the start or end state of the workspace could not be recorded"; return; fi
  {diff} $B $E > /tmp/tb-{nonce}-patch 2>/dev/null
  n=$(wc -c < /tmp/tb-{nonce}-patch)
  if [ "$n" -gt {patch_cap_bytes} ]; then echo "{m['big']} $n"; else echo {m['pb']} $(sha256sum < /tmp/tb-{nonce}-patch | cut -c1-64 | fold -w 8 | paste -sd" "); {enc}; echo {m['pe']}; fi
  T1=$(git write-tree 2>/dev/null)
  if [ -n "$T0" ] && [ -n "$T1" ]; then
    git diff-tree -r --no-renames --name-only -z "$T0" "$T1" > /tmp/tb-{nonce}-staged 2>/dev/null
    echo {m['sb']} $(sha256sum < /tmp/tb-{nonce}-staged | cut -c1-64 | fold -w 8 | paste -sd" "); base64 -w 0 /tmp/tb-{nonce}-staged | fold -w 8 | paste -sd' ' | fold -s -w 3000; echo {m['se']}
  fi
  H1=$(git rev-parse -q --verify HEAD || echo none)
  if [ "$H0" != none ] && [ "$H1" != none ] && [ "$H0" != "$H1" ]; then
    git format-patch --stdout --binary "$H0..HEAD" > /tmp/tb-{nonce}-patch 2>/dev/null
    echo {m['cb']} $(sha256sum < /tmp/tb-{nonce}-patch | cut -c1-64 | fold -w 8 | paste -sd" "); {enc}; echo {m['ce']}
  fi
}}
after > {post}
echo
cat {post}
echo "{m['done']} $(wc -l < {post})"
rm -rf {W} /tmp/tb-{nonce}-patch /tmp/tb-{nonce}-staged {post}
exit 0
"""


def job_manifest(host, job, script, claim):
    """The Job as kube objects: the pinned image, the claim at /w, cargo home and target folder inside the claim (so the second cargo run is
    incremental), a quiet cargo, no privilege escalation (F-SDK-8001: cargo through the toolbox)."""
    req, lim, jobs, _ = devbuild.SIZES[host]
    dirname = job
    return [{"apiVersion": "batch/v1", "kind": "Job", "metadata": {"name": job}, "spec": {"backoffLimit": 0, "ttlSecondsAfterFinished": 3600, "template": {"spec": {
        "restartPolicy": "Never", "securityContext": {"runAsUser": 10001, "runAsGroup": 10001, "fsGroup": 10001},
        "containers": [{"name": "tool", "image": devbuild.IMAGE, "workingDir": f"/w/{dirname}", "command": ["/bin/bash", "-c"], "args": [script],
                        "env": [{"name": "HOME", "value": "/w/home"}, {"name": "CARGO_HOME", "value": "/w/home/.cargo"}, {"name": "CARGO_TARGET_DIR", "value": "/w/target"}, {"name": "CARGO_BUILD_JOBS", "value": jobs}, {"name": "CARGO_TERM_COLOR", "value": "never"}, {"name": "CARGO_INCREMENTAL", "value": "0"}, {"name": "CARGO_PROFILE_DEV_DEBUG", "value": "0"}, {"name": "CARGO_PROFILE_TEST_DEBUG", "value": "0"}],
                        "resources": {"requests": {"cpu": req, "memory": "6Gi"}, "limits": {"cpu": lim, "memory": "10Gi"}},
                        "securityContext": {"allowPrivilegeEscalation": False, "capabilities": {"drop": ["ALL"]}, "seccompProfile": {"type": "RuntimeDefault"}},
                        "volumeMounts": [{"name": "v", "mountPath": "/w"}]}],
        "volumes": [{"name": "v", "persistentVolumeClaim": {"claimName": claim}}]}}}}]


def _ns_ok(ns):
    import re
    if not re.fullmatch(r"[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?", ns or "") or ns == "default" or ns.startswith(("kube-", "iyakki")):
        raise ValueError(f"{ns!r} is not a workspace namespace")
    if not (ns.endswith("-dev") or ns.startswith("dev-")):
        raise ValueError(f"{ns!r} is not a developer namespace")


def workspace_manifest(host, job, script, namespace, caches_claim, mirrors=()):
    """D-TOOLBOX-MAP-1: the objects for one short-lived pod of a mapped workspace, in the workspace's own namespace.
    The source is a COPY in an emptyDir at /work (copy in, patch out; never a hostPath or a bind mount of the real folder); only caches (node_modules
    cache, pip, cargo) live in the per-workspace claim, never source or secrets. Hardened: non-root, read-only root file system with /work and /tmp
    writable, all capabilities dropped, no privilege escalation, seccomp RuntimeDefault, no host network/PID/IPC, no devices, no service-account token,
    no secret volume or environment. A deny-all NetworkPolicy always; `mirrors` (CIDRs of package mirrors the person allowed, never a wide range)
    add one egress policy for those only. A later hardening step is a gVisor/Kata RuntimeClass where the machine has one."""
    _ns_ok(namespace)
    for m in mirrors:
        import ipaddress
        net = ipaddress.ip_network(m, strict=True)
        if net.prefixlen < 16 if net.version == 4 else net.prefixlen < 48:
            raise ValueError(f"{m} is too wide to be a package mirror")
    req, lim, jobs, _ = devbuild.SIZES[host]
    env = [{"name": "HOME", "value": "/caches/home"}, {"name": "npm_config_cache", "value": "/caches/npm"}, {"name": "PIP_CACHE_DIR", "value": "/caches/pip"},
           {"name": "CARGO_HOME", "value": "/caches/cargo"}, {"name": "CARGO_TARGET_DIR", "value": "/caches/target"}, {"name": "CARGO_BUILD_JOBS", "value": jobs},
           {"name": "CARGO_TERM_COLOR", "value": "never"}, {"name": "CARGO_INCREMENTAL", "value": "0"}, {"name": "TMPDIR", "value": "/tmp"}]
    objs = [{"apiVersion": "batch/v1", "kind": "Job", "metadata": {"name": job, "namespace": namespace}, "spec": {
        "backoffLimit": 0, "ttlSecondsAfterFinished": 120, "activeDeadlineSeconds": 1800, "template": {"spec": {
            "restartPolicy": "Never", "automountServiceAccountToken": False, "hostNetwork": False, "hostPID": False, "hostIPC": False,
            "securityContext": {"runAsNonRoot": True, "runAsUser": 10001, "runAsGroup": 10001, "fsGroup": 10001},
            "containers": [{"name": "tool", "image": devbuild.IMAGE, "workingDir": "/work", "command": ["/bin/bash", "-c"], "args": [script], "env": env,
                            "resources": {"requests": {"cpu": req, "memory": "1Gi"}, "limits": {"cpu": lim, "memory": "10Gi", "ephemeral-storage": "10Gi"}},
                            "securityContext": {"allowPrivilegeEscalation": False, "readOnlyRootFilesystem": True, "privileged": False,
                                                "capabilities": {"drop": ["ALL"]}, "seccompProfile": {"type": "RuntimeDefault"}},
                            "volumeMounts": [{"name": "work", "mountPath": "/work"}, {"name": "tmp", "mountPath": "/tmp"}, {"name": "caches", "mountPath": "/caches"}]}],
            "volumes": [{"name": "work", "emptyDir": {}}, {"name": "tmp", "emptyDir": {}}, {"name": "caches", "persistentVolumeClaim": {"claimName": caches_claim}}]}}}},
        {"apiVersion": "networking.k8s.io/v1", "kind": "NetworkPolicy", "metadata": {"name": "toolbox-deny-all", "namespace": namespace},
         "spec": {"podSelector": {}, "policyTypes": ["Ingress", "Egress"]}}]
    if mirrors:
        objs.append({"apiVersion": "networking.k8s.io/v1", "kind": "NetworkPolicy", "metadata": {"name": "toolbox-mirrors", "namespace": namespace},
                     "spec": {"podSelector": {}, "policyTypes": ["Egress"], "egress": [{"to": [{"ipBlock": {"cidr": m}}]} for m in mirrors]}})
    return objs


def diagnose_pods(text, job, pending_s, waited=0):
    """A sentence when the Job's pod cannot start (None when all is well so far). `text` is `kube mine get pods`."""
    for line in text.splitlines():
        toks = line.split()
        if not toks or not (toks[0] == job or toks[0].startswith(job + "-")):
            continue
        for t in toks[1:]:
            if t in ("ImagePullBackOff", "ErrImagePull", "InvalidImageName"):
                return f"the image could not be pulled ({t}): the computer may be offline or the image name wrong; look at `iyakki dev kube events`"
            if t in ("CreateContainerError", "CreateContainerConfigError"):
                return f"the container could not be created ({t}); look at `iyakki dev kube events`"
            if t == "Pending" and waited >= pending_s:
                return f"the pod is still Pending after {int(waited)} s: the claim is not bound or no node has room; look at `iyakki dev kube events`"
    return None


def final_code(cmd_exit, patch_ok):
    if cmd_exit is None:
        return EXIT_RUN
    if not patch_ok:
        return EXIT_PATCH
    return cmd_exit


# ---------------------------------------------------------------- the run

def _dev(client, host, *args, timeout=900):
    try:
        p = subprocess.run([client, "dev", *args, "--device", host], capture_output=True, text=True, timeout=timeout)
    except (OSError, subprocess.TimeoutExpired) as e:
        return 1, f"the client could not be run: {e}"
    return p.returncode, p.stdout + p.stderr


def done_count(text, nonce):
    """The number n of the last `DONE n` line of the log text (the lines from the exit marker to just before it), or None."""
    key = markers(nonce)["done"] + " "
    for line in reversed(text.split("\n")):
        if line.startswith(key):
            try:
                return int(line[len(key):].split()[0])
            except (ValueError, IndexError):
                return None
    return None


def fetch_end(client, host, job, nonce):
    """The end of the Job's log, from the exit marker to the DONE line, fetched in pieces (the client answers at most 64 KiB per call and cuts at the
    start of the window it was asked for). None when the DONE line is not in the log yet or the pieces do not add up."""
    rc, last = _dev(client, host, "kube", "mine", "logs", f"job/{job}", "--tail", "1")
    k = done_count(last, nonce) if rc == 0 else None
    if k is None:
        return None
    remaining, got = k + 1, []  # the k lines of the result and the DONE line
    for _ in range(600):
        if remaining <= 0:
            break
        rc, part = _dev(client, host, "kube", "mine", "logs", f"job/{job}", "--tail", str(remaining))
        lines = part.split("\n")
        if lines and lines[-1] == "":
            lines.pop()
        if lines and lines[-1].startswith("[... cut"):
            lines.pop()
        # The client asks kubectl for at most ~60 KiB (`--limit-bytes`), which cuts in the MIDDLE of a line and then adds a newline: found on the real run
        # as a patch that lost a piece of every answer. An answer that long may end in a half line: that line is dropped and fetched again next time.
        if len(part.encode("utf-8", "replace")) >= LIMIT_NEAR and lines:
            lines.pop()
        if rc != 0 or not lines:
            return None
        lines = lines[:remaining]
        got += lines
        remaining -= len(lines)
    if remaining != 0:
        return None
    return "\n".join(got) + "\n"


def usage():
    print(__doc__.split("EXIT")[0].strip(), file=sys.stderr)
    return EXIT_USAGE


def main(argv):
    if "--" not in argv:
        say("usage: toolbox.py [--host NAME] WORKSPACE_DIR -- COMMAND [ARG...]")
        return EXIT_USAGE
    k = argv.index("--")
    head, cmd = argv[:k], argv[k + 1:]
    host = os.environ.get("TOOLBOX_HOST", "")
    if head[:1] == ["--host"] and len(head) >= 2:
        host, head = head[1], head[2:]
    if len(head) != 1 or not cmd:
        say("usage: toolbox.py [--host NAME] WORKSPACE_DIR -- COMMAND [ARG...] (a workspace and a command are both needed)")
        return EXIT_USAGE
    ws = os.path.realpath(head[0])
    if not os.path.isdir(ws):
        say(f"{head[0]} is not a folder")
        return EXIT_USAGE
    if not host:
        say("no computer named: set TOOLBOX_HOST or pass --host (a paired computer from `iyakki dev devices`)")
        return EXIT_USAGE
    if host not in devbuild.SIZES:
        say(f"{host} is not a computer this toolbox has sizes for; known: {', '.join(devbuild.SIZES)}")
        return EXIT_USAGE
    client = os.environ.get("IYAKKI_CLIENT", "iyakki")
    devbuild.CLIENT = client  # devbuild's helpers (space guard, claim) talk through the same client
    poll = float(os.environ.get("TOOLBOX_POLL", "5"))
    t0 = time.time()
    rc, info = _dev(client, host, "info")
    if rc != 0:
        say(f"the computer {host} could not be reached ({info.strip()[-200:]}): no Job was started")
        return EXIT_NOT_STARTED
    free = devbuild.free_gb(host)
    need = devbuild.FREE_MIN_GB.get(host, 40)
    if free is not None and free < need:
        say(f"{host}: only {free:.0f} GB free on the machine (the rule is at least {need} GB): no Job was started; free space first")
        return EXIT_NOT_STARTED
    devbuild.CLAIM = devbuild.pick_claim(os.environ, info)
    try:
        sel = plan_size(select_files(ws), mib("TOOLBOX_TAR_CAP_MB", 600))
    except Refused as e:
        say(str(e))
        return EXIT_NOT_STARTED
    except (OSError, subprocess.CalledProcessError) as e:
        say(f"the workspace could not be read: {e}")
        return EXIT_NOT_STARTED
    print(f"toolbox: {host}: {len(sel.files)} files, {sel.work_bytes >> 10} KiB" + (f" and .git ({sel.git_bytes >> 10} KiB)" if sel.with_git else ", no .git sent"), file=sys.stderr, flush=True)
    if sel.note:
        say(sel.note)
    fd, tar = tempfile.mkstemp(suffix=".tar", dir=os.environ.get("DEVBUILD_TMP") or None)
    os.close(fd)
    try:
        make_tar(ws, sel, tar)
        stamp = time.strftime("%Y%m%d-%H%M%S")
        jobid = f"{int(time.time())}-{os.getpid()}"
        job, dirname, nonce = f"tb-{jobid}", f"tb-{jobid}", base64.b32encode(os.urandom(8)).decode().lower().strip("=")
        devbuild.ensure_claim(host, devbuild.SIZES[host][0])
        remote = f"/tmp/iyakki-dev/{job}.tar"
        rc, out = _dev(client, host, "files", "push", tar, remote, "--force")
        if rc != 0:
            say(f"the source could not be copied to {host}: {out.strip()[-300:]}: no Job was started")
            return EXIT_NOT_STARTED
    finally:
        os.unlink(tar)
    for _ in range(30):
        rc, out = _dev(client, host, "kube", "load", devbuild.CLAIM, "--tar", remote, "--to", dirname)
        if rc == 0 or "still mounts" not in out:
            break
        time.sleep(poll)
    if rc != 0:
        say(f"the source could not be loaded into the claim {devbuild.CLAIM}: {out.strip()[-300:]}: no Job was started")
        return EXIT_NOT_STARTED
    script = job_script(cmd, dirname, nonce, devbuild.TARGET_CAP_GB.get(host, 25), mib("TOOLBOX_PATCH_CAP_MB", 2))
    manifest = job_manifest(host, job, script, devbuild.CLAIM)
    fd, mpath = tempfile.mkstemp(suffix=".json")
    with os.fdopen(fd, "w") as f:
        json.dump(manifest, f)
    rc, out = _dev(client, host, "kube", "apply", "-f", mpath)
    os.unlink(mpath)
    if rc != 0:
        say(f"no Job was started: {out.strip()[-300:]}")
        return EXIT_NOT_STARTED
    say(f"job {job} started after {int(time.time() - t0)} s (image {devbuild.IMAGE}, claim {devbuild.CLAIM})")
    limit = float(os.environ.get("TOOLBOX_TIMEOUT", "1800"))
    pending_s = float(os.environ.get("TOOLBOX_PENDING_S", "120"))
    printed, logs, n, done, cut = 0, "", 0, False, False
    while time.time() - t0 < limit:
        time.sleep(poll)
        n += 1
        if not logs:  # until the command has printed anything, watch the pod for a start problem
            pods = _dev(client, host, "kube", "mine", "get", "pods")[1]
            why = diagnose_pods(pods, job, pending_s, time.time() - t0)
            if why is None and n == 12 and job not in pods:
                why = "the Job has no pod after a minute (the namespace refused it: check `iyakki dev kube events` for FailedCreate)"
            if why:
                _dev(client, host, "kube", "delete", "job", job)
                say(f"the Job could not run: {why}")
                return EXIT_NOT_STARTED
        rc, logs = _dev(client, host, "kube", "mine", "logs", f"job/{job}", "--tail", str(LOG_TAIL))
        if rc != 0:
            logs = ""
        if logs.count("\n") >= LOG_TAIL - 10:  # the window slides: lines can no longer be told apart by position, so the rest is shown at the end
            cut = True
        else:
            lines = visible_lines(logs, nonce, final=False)
            for ln in lines[printed:]:
                print(ln, flush=True)
            printed = max(printed, len(lines))
        line = next((l for l in _dev(client, host, "kube", "mine", "get", "jobs")[1].splitlines() if job in l), "")
        if "succeeded 1" in line or "failed 1" in line:
            done = True
            break
    if not done:
        _dev(client, host, "kube", "delete", "job", job)
        say(f"the run did not finish within {int(limit)} s (TOOLBOX_TIMEOUT): the Job was deleted")
        return EXIT_RUN
    end = None
    for _ in range(5):  # the log can lag a moment behind the Job's end
        rc, logs = _dev(client, host, "kube", "mine", "logs", f"job/{job}", "--tail", str(LOG_TAIL))
        end = fetch_end(client, host, job, nonce)
        if end is not None:
            break
        time.sleep(poll)
    if cut:
        say(f"the output is longer than the {LOG_TAIL} lines the client returns; the last lines follow (some may repeat lines shown above)")
    for ln in visible_lines(logs, nonce, final=True)[0 if cut else printed:]:
        print(ln, flush=True)
    if os.environ.get("TOOLBOX_KEEP_LOG"):  # for finding out what a run really printed (the file is the raw log of the Job)
        open(os.environ["TOOLBOX_KEEP_LOG"], "w", encoding="utf-8", errors="replace").write(logs)
    res = split_log(end if end is not None else logs, nonce)  # the result comes from the fetched end of the log, the output from the window above
    _dev(client, host, "kube", "delete", "job", job)
    for p in res.problems:
        say(p)
    if res.exit is None:
        say("the run did not finish: the log has no exit marker (the Job crashed, was killed, or its log was cut); nothing was applied")
        return EXIT_RUN
    patch_ok = not res.problems
    if res.patch:
        bad = apply_patch(res.patch, ws, stamp)
        if bad:
            patch_ok = False
            for b in bad:
                say("patch refused: " + b)
        else:
            say(f"{len(re.findall(r'(?m)^diff --git ', res.patch.decode('utf-8', 'replace')))} file(s) changed by the command are now in {ws}")
    elif res.patch is not None:
        say("no file changed")
    if res.staged:
        bad = stage_paths(res.staged, ws)
        if bad:
            patch_ok = False
            for b in bad:
                say("staging refused: " + b)
        else:
            say(f"{len(res.staged)} path(s) the command staged (`git add`, `git rm`, `git mv`) are staged here too")
    if res.commits:
        try:
            names = save_commits(res.commits.decode("utf-8", "surrogateescape"), ws, stamp)
            say(f"{len(names)} commit(s) made in the container are saved as text in {PATCH_DIR}/ (their files are already applied; `git am` records them)")
        except OSError as e:
            say(f"the commits of the run could not be saved: {e}")
            patch_ok = False
    say(f"done in {int(time.time() - t0)} s, command exit {res.exit}")
    return final_code(res.exit, patch_ok)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
