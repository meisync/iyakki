# Hand-off to the AI IDE: the rest of the UI/core split

Written 2026-11-30 for the coding agent in the AI IDE on the Mac mini 2018 (GitHub Copilot, later also Claude Code). Owner order: "give the remaining split work to the AI IDE".
Start only when the repository is cloned into the workspace (F-SDK-7403 makes the Git app clone; until then the owner or the lead copies it in).

## What the split is, in five lines

The screen program `iyakki-ui` is separate from the core (`iyakki`, process 1). It reaches the core over a socket. Anything the screen program must NOT do
itself (start a program, hold a key, read a folder, know a person's rights) is an *object of the core*: the screen sends words, the core binds the account of the
connection, checks the policy, does the work and writes an audit line of names. A page that calls an accessor of the facade `AgentFacets*` that the program leaves at the
quiet default shows a dead page and no error: that is the bug class of KI-1097. The golden test `crates/iyakki-ui-rpc/tests/agent_facets_quiet.rs` lists every accessor
still quiet and fails when a new one is left quiet unseen.

## The pattern (copy it, do not invent another)

Read these first, in this order: `crates/iyakki-ui-rpc/src/served_exec.rs` (the whole pattern in one file, with its rules in the header), `served_ntp.rs`,
`served_hwfirmware.rs`, `served_quickinstall.rs`. For one accessor:

1. A core object in `crates/iyakki-ui-rpc/src/served_<name>.rs`: `serve_<name>_root` (root call `core_<name>`), a `Served` object whose calls first run `acting(reg)?`
   (nobody signed in is refused in words), then the administrator or policy check where the page has one, then call the real facet. The screen never sends a folder, a
   path, a program or a time; the core takes those from its own services.
2. The program's end: `Remote<Name>` (calls the core) and `Refusing<Name>(reason)` (when the core serves none), wired in `agent_api.rs`.
3. The core's wiring: a field in `ServedParts` (`served.rs`), the root chain in `served_person.rs`, the real facet in `crates/iyakki-compose/src/rpc.rs`.
4. Take the name out of the golden list in `agent_facets_quiet.rs` (it only shrinks), and add the facet's methods to `dist/split/rpc-manual.txt` if they are hand written.
5. Tests: unit tests of the pure checks (a Mac or the pod can run them) and ONE real-socket test in `crates/iyakki-compose/tests/` modeled on `remote_exec_real.rs`
   (Linux only). Rows in `FEATURES.md` (skill `.claude/skills/iyakki-feature-rows`): Impl is code written, Test 30 for fakes, 50 the ceiling for fakes only, 70 against the
   real thing in part, 100 a real run. NEVER raise Test for something that was not run.

## The list (easy first). One accessor = one branch = one small commit = one report

Accessors still quiet (names as in the golden list; the reason of each is in the golden):
`workspace_locks`, `ai_profile`, `av_build`, `context_intent`, `kube_feed`, `scene`, `story`, `host_engines`, `profile_store`, `proc_owner`, `dict_fix`, `lemonade_compute`,
`tool_wraps`, `cluster_registry`, `profile_lock`, `avaddon`, `helpers_b4`, `helpers_b6`, `helpers_b7`, `direct_link_b8`; `tool_wraps_b3` and `computer_hooks` have no page that
calls them (delete or document, do not serve). Thirteen calls of `sound_probe` stay quiet on purpose (see `SOUND_PROBE_QUIET`); serve one only when a page needs it.
Also empty traits of the facade: `AgentChat`, `AgentSettings`, `AgentSound`, `AgentVault`, `AgentFacetsB4`, `B6`, `B7`, `B8` (their methods are all quiet).

**Owner decision 2026-11-30: the lead (Claude Code on the build PC) takes `startup_disk`; everything else is yours, including the two that were held back.**
Their design rules, because each is security-sensitive (stop and ask if one does not fit):
* `keyboard_apple`: the screen must NOT hand the core a folder (`apply_apple` takes a system path today). The core uses its own system folder and the account's rights;
  the screen sends the choice in words only. Administrator only, audited by names.
* `browser_headers`: the header values come from the vault. The core builds the headers for the account of the connection from the vault and sends the page only what the
  page may show (names, never a secret value); the screen never builds a header from a secret. Audit by header names only.

Suggested order: `workspace_locks`, `context_intent`, `host_engines`, `proc_owner`, `dict_fix`, `keyboard_apple`, `browser_headers`, then the rest in list order (not `startup_disk`). Before each one, say which page calls it
(`grep -rn "<accessor>()" crates/`) and what the page shows when it is dead.

## Rules that cannot bend

* Do not push. Do not merge. Commit on a branch named `split/<accessor>`; the lead reviews every diff before it enters the repository.
* The screen program must never start a process, hold a key, open a folder it names, or decide who is signed in. If a call needs one of those, stop and write what you found.
* Security-sensitive or cross-crate design decisions: stop and ask. Do not guess.
* Write the failing test first, then the fix. Report what ran and what did not run, honestly.
* Never put a personal name, a home path, a host address, a token or a key in a file or a commit.
* Build and test only what changed (`cargo test -p <crate>`, the golden `agent_facets_quiet`, the one real-socket test); one build at a time.

## Where to build and test

The workspace has its own k3s namespace on this machine (the `ns` pill at the top of the IDE). Run cargo in a Job there (the IDE's K8s and Tasks tabs) or through the terminal
with the full terminal level; the pod keeps the target folder, so the second run is incremental. The Linux-only socket tests run there too (a Mac cannot run them).
