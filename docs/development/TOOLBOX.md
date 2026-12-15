# Toolbox: shell, git and cargo for a coding agent that has none

Row F-SDK-8000. Script: `dist/buildhost/toolbox.py`. Tests: `python3 -m unittest dist/buildhost/test_toolbox.py`.

## Why

A coding agent in the AI IDE (Claude Code with Haiku on the Lenovo, Copilot on the Mac mini) works in a plain workspace folder. Its Bash tool can report "no POSIX shell is found", and it has no git or cargo it can use. The developer namespace `dev-<computer>` of the paired computer allows only Jobs (no kube exec, no hostPath), so the toolbox carries the folder into a Job and the result back.

## How an agent calls it

Through its job or shell tool, one command per call:

```
python3 dist/buildhost/toolbox.py WORKSPACE_DIR -- COMMAND [ARG...]
python3 dist/buildhost/toolbox.py . -- git status
python3 dist/buildhost/toolbox.py . -- bash -c 'grep -rn foo crates | head'
python3 dist/buildhost/toolbox.py . -- cargo test -p iyakki-ui-sdk --lib
```

The computer is `TOOLBOX_HOST` (or `--host NAME`), a name `iyakki dev devices` shows; the client is `IYAKKI_CLIENT`. The image is the `rust:1.99` of `devbuild.py` (bash, git, grep, sed, awk, cargo). The claim, resource sizes and the free-space guard are those of `devbuild.py`, so `target` and the cargo home stay in the claim and the second cargo run is incremental.

## What comes back

* The command's output, line by line while it runs (polled every 5 s), on stdout. The toolbox's own sentences start with `toolbox:` and go to stderr.
* The command's exit code. Own codes: 2 wrong use, 3 the run did not finish, 4 the patch was refused, 5 nothing was started (guard, no Job, image pull failed, pod pending).
* Changed files: the working tree after the command against the working tree before it, as a patch (`git diff --binary`), applied to the local folder. New files and deletions come too.
* Commits made in the container: saved as text, one file per commit, in `.toolbox/patches/` of the workspace. Their files are already applied; `git am` records them if the person wants the commits.
* The index (F-SDK-8001): the paths that the command put in the container's git index (`git add`, `git rm`, `git mv`) come back as a list of names and are staged here with `git add -A -- NAMES` after the same path checks as a patch (no `..`, no absolute path, nothing in `.git` or `.toolbox`, nothing through a link). What was already staged here is not touched. Only the paths are carried: the staged content here is the content the files have after the patch. The branch and commit state of the container copy is thrown away after the run.
* Cargo (F-SDK-8001): `python3 dist/buildhost/toolbox.py . -- cargo test -p CRATE` runs in the Job with `CARGO_HOME` and `CARGO_TARGET_DIR` inside the claim (`job_manifest`), so the second run is incremental; the exit code of cargo is the exit code of the toolbox. Proven on the stub with a fake cargo and on the manifest; a real cargo run through a paired computer has not been done (Manual needed on the row).

## Safety of what comes back

The patch is text that came out of a container. Before it is applied every path is checked: no absolute path, no `..`, nothing in `.git` or `.toolbox`, nothing through a symbolic link that already exists in the workspace, no new symbolic link that points outside. `git apply --check` runs before `git apply`, so a patch is applied whole or not at all. A refused patch is saved as `.toolbox/rejected-<time>.patch`, nothing is changed and the exit code is 4. The markers of the log carry a random per-run word, so the command's own output cannot fake a patch.

## Limits

* No input to the command (stdin is empty); not an interactive shell; no network promise beyond what the namespace gives.
* The source tar is capped (`TOOLBOX_TAR_CAP_MB`, 600): over it `.git` is left out and the toolbox says so (git then starts from a fresh start commit); over it without `.git` the run is refused.
* The change that comes back is capped (`TOOLBOX_PATCH_CAP_MB`, 2) because the Job's log is the carrier. Found on the real run: the client answers at most 64 KiB per call, cuts inside a line, and hides any line that looks like a credential (long base64 or a hex checksum), so the patch is printed as words of 8 characters, fetched from the end of the log in pieces, and checked against a SHA-256 before it is applied. Over the cap nothing is applied, the output stays, and the exit is 4.
* Only the last 2000 lines of the command's output can be read back (the client's limit); a longer output is shown at the end, cut to its last lines, and says so.
* A run longer than `TOOLBOX_TIMEOUT` (1800 s) is deleted.
* Ignored files (`target`, `node_modules`) are not sent; they live in the claim.
* The folder `.toolbox/` is the toolbox's own: add it to `.git/info/exclude`.

## Rule for the instructions of a workspace

> For any shell, git or cargo command, run `python3 dist/buildhost/toolbox.py . -- COMMAND` instead of the local shell; read its output and exit code, and look in `.toolbox/patches/` for commits it made.

## To remove it

Delete `dist/buildhost/toolbox.py`, `dist/buildhost/test_toolbox.py`, this file and the row F-SDK-8000. Nothing else refers to them.

## Mapped to a workspace (D-TOOLBOX-MAP-1, rows F-IDE-152 and F-IDE-153)

One short-lived pod per workspace in the workspace's own namespace (`workspace_manifest`): source copied in to an emptyDir at `/work`, only caches in the per-workspace claim at `/caches`, non-root, read-only root, all capabilities dropped, seccomp RuntimeDefault, no token, no host mount, no secret, a deny-all NetworkPolicy (package mirrors only when the person allows them). With the workspace mapped (`toolbox_map_set`, or Hands-off on) a NodeJS, Python or shell line sent through `toolbox_run` needs no card; every command is audited with its exit code. The decisions are in docs/development/ALPHA-8-DECISIONS.md.

## Chat tool `toolbox_job` (F-SDK-8001a, D-TOOLBOX-JOB-1)

`toolbox_job command=LINE [to=NAME]` sends one line through the paired-computer job channel (a Job of the other computer's own developer namespace, `bash -c LINE`, the pinned image). The core asks the person first every time and shows the line; the other computer's person answers the card of the job. `toolbox_job action=result id=FIRST_LETTERS` gives the exit code and the end of the output. Patches and staged paths do not come back through this tool yet (KI-6140): use the script for that.
