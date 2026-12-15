# GIT on the UI SDK: migration notes, first slice (2026-11-28)

Owner decision 2026-11-26: every app moves onto the UI SDK. GIT (`crates/iyakki-tile-git`, about 4500 lines: hosts, the repository table, a repository's files, README, commits, branches, issues, clone, fetch, pull, push) is large, so the first slice is the half that needs no network: **the clones on this computer, read only, with status, log and diffs**. Method: [SDK-MIGRATION-TEMPLATE.md](SDK-MIGRATION-TEMPLATE.md). Rows: F-SDK-947 (the slice), F-SDK-1180 (the diff widget), F-SDK-1181 to F-SDK-1184 (what is left). Known issue KI-1460.

## What the old tile does (the part read for this slice)

The connection selector lists every Git connection plus **Local clones**; the local list is the folders of the person's Repositories folder and of the AI IDE's workspaces that hold a `.git`, with branch and origin (credentials removed). Opening one is audited (`git.browse.open local <name>`). A clone is read with the git program only (`status --porcelain=v2 --branch`, `log`, `show`, `diff HEAD -- <file>`), never a host, never written, with no hook, pager, external diff or text filter of the repository run. The AI IDE's Git tab draws the same tile (F-GIT-11 to F-GIT-15). Clone, Fetch, Pull and Push are batch jobs that review first and run on the engine's own threads.

## What was built

| Piece | Where |
|---|---|
| The app `GitApp: UiApp`: three levels (the clones, one clone with Changes and History, one diff), search after `/`, Back, Refresh, Older commits, Copy diff | `crates/iyakki-app-git/src/lib.rs` |
| The port `GitPort` (clones, working, log, commit_diff, change_diff, copy), its plain data, a unified-diff reader and the in-memory port `MemGit` (records every ask) | `crates/iyakki-ui-sdk/src/git.rs` |
| The widget `DiffView` (additive; one `ScrollArea`, bands from the Look's ok and err, code font, wrapped lines) | `crates/iyakki-ui-sdk/src/diffview.rs` |
| The shell's port over the old tile's own reads (`LocalRepo`, `find_clones`), the tile `GitSdkTile`, the person's choice `git` (the 25th id of `iyakki_shared::sdkapps`) | `crates/iyakki-apps/src/apps/git_sdk.rs`, `sdk_apps.rs` |
| The browser preview `iyakki-ui-preview --app git` over three made-up repositories | `crates/iyakki-ui-preview/src/bin/iyakki-ui-preview.rs` |

The old tile, its adapter (`git_tile.rs`), the AI IDE's Git tab and the chat tools `git_clone_repo` and `git_clones_list` are untouched; the usual screen stays the default.

## Rules kept

* The app depends on `iyakki-ui-sdk` only and names no `std::fs`, process, thread, colour literal or styling number (tests over `src/lib.rs` and `diffview.rs`).
* "Everything through the core": the port names a clone by the id it gave when it listed them (the folder); an id it did not give is refused (`an_id_the_port_did_not_give_is_refused...`), so the app cannot point git at another folder. The git calls of the port are all reads (checked on the scripted runner: no `commit`, `push`, `pull`, `fetch`, `checkout`, `reset`, `add`, `clean`) and the port has no call that writes.
* Colours, sizes and shapes come from the Look and the metrics; the Material skins draw the same screens (golden frames at 800x480 for light and dark).
* The wheel goes to the list or the diff under the pointer (`ScrollRoute`), a finger's drag to the one it began in; the scroll harness drives the diff and the log by wheel, trackpad, keys and finger.

## Differences from the old tile (all listed)

| Difference | Why | Open? |
|---|---|---|
| Hosts, the repository table, a repository's files, README, branches, tags, issues and pull requests are not in the SDK app. | First slice. | F-SDK-1181 |
| Clone, Fetch, Pull, Push, Open in AI IDE are not in the SDK app; nothing writes. | First slice; the writing port asks on a dialog. | F-SDK-1182 |
| No chat tool for the new screen beyond the existing `git_clones_list`. | Not written. | F-SDK-1183 |
| Reads run on the drawing thread (the old tile used a job per read). | The SDK port is a call. | KI-1460, F-SDK-1184 |
| The diff of a commit is the whole `git show` of the engine, shown unified; the old tile showed the same lines in its own scroll view. Diffs of pictures and of binary files say "Binary file". | The old picture preview needs the picture tools. | Cosmetic |
| The state is read when a clone is opened, on Refresh and on `r`; the old tile read it again at its own pace. | No polling in the slice. | Closed (decided) |
| A phone-width pane shows one level at a time with Back; the old tile drew past the pane. | The SDK size class. | Improvement |

## Tests (all in the same commit as the code)

`iyakki-app-git`: 20 in `src/tests.rs` and 1 in `tests/touch.rs` (behaviour, touch targets at three sizes and text 1x and 3x on every screen, source rules, golden frames at three sizes and two Material skins, two scroll tests). `iyakki-ui-sdk`: `git` (3) and `diffview` (2). `iyakki-apps::apps::git_sdk` (5: the port over a scripted git program, refused ids and the audit line, no git program, the tile, the choice). The old tile's own tests were not changed.

## Not run

A real clone through the real git program (the shell port's tests script it), the browser tile host and a WASM tile (`--features tile` not added: the port has no `CoreGit` in `iyakki-sdk-tile`), a real screen, the picture comparison with the old tile (the old tile draws pixels and the new one a display list; compare by eye with `iyakki-ui-preview --app git` against the usual screen).


## Second slice: the writes that stay on this computer (2026-11-29, lane A; rows F-SDK-1520, F-SDK-1521, F-SDK-1522)

Stage, unstage and commit, in the app and by chat. Clone, fetch, pull and push are still F-SDK-1182 (they need jobs, credentials and host-key questions); branch create and switch are F-SDK-1522.

### What was added

| Piece | Where |
|---|---|
| `GitOp` (`Stage`, `StageAll`, `Unstage`, `Commit`), `GitPlan` (title, the lines of the card, the label of the confirming button), the one planning rule `plan_for(working, op)` (refusals are sentences: nothing chosen, not a changed file, already staged, not staged, a conflict, no message, a message with control characters, no branch, nothing staged), and two additive trait methods `GitPort::plan` and `GitPort::run` whose defaults refuse in words ("This computer does not change repositories from here."), so no other port had to change | `crates/iyakki-ui-sdk/src/git.rs` |
| `MemGit::plan` and `run` (the fake changes its own status and log, records `plan <verb> <id>` and `run <verb> <id>`) | same file |
| App: keys `s` (stage the chosen file), `u` (unstage), `a` (stage all), `c` (commit) on the Changes list, and buttons that follow the chosen row (`Stage` or `Unstage`, `Stage all`, `Commit`); `c` first opens a form for the message (`ModalForm`, a required field), the Review button asks the port for the plan, a refusal stays on the form as its error line; every plan is shown on a Material confirm dialog (`Dialog::confirm`, main button named by the plan); only the dialog's yes calls `run_op`, the one place that calls `GitPort::run` (a source test checks it); the clone is read again and the answer is the status line | `crates/iyakki-app-git/src/lib.rs` |
| Shell port: `CoreGitPort::plan` reads the clone and applies `plan_for`; `run` checks again against the clone as it is now, then calls the Git tile's own `LocalRepo` (new `stage`, `unstage`, `commit` in `iyakki-git-model`: `add -A -- paths`, `restore --staged -- paths`, `commit --no-verify -m`, run with `core.hooksPath=/dev/null` and `commit.gpgsign=false`, never a push) and writes `git.stage`, `git.unstage` or `git.commit` to the audit with the clone's name and the file count; git's "who are you" complaint is said with what to do | `crates/iyakki-apps/src/apps/git_sdk.rs`, `crates/iyakki-git-model/src/gitbrowse.rs` |
| Chat tools: free `git_status`, `git_log`, `git_diff`; asking `git_stage`, `git_unstage`, `git_commit` (hard-ask: Auto mode asks too, no session grant); the card is the same text as the app's; the rules and words in `gitwrite.rs`; `toolpolicy.rs`, `toolblock.rs` (group Workspace and the words "commit" and "staged changes") and the prompt rule extended | `crates/iyakki-agent/src/gitworktools.rs`, `gitwrite.rs`, `crates/iyakki-shared/src/toolpolicy.rs`, `toolblock.rs`, `gitworktools.rs` |

### Differences from the old tile

| Difference | Why | Open? |
|---|---|---|
| A stage asks as well, with the files on a card (the old tile staged on a click). | Owner rule: every write asks through the dialog, never inside the app. | Decided. |
| The message is one line in the app. | `ModalForm` fields are single line (KI-1708). The tool takes several. | Yes. |
| No hook of the clone runs on a commit and no signing program. | A clone's own configuration is not trusted when the core runs it for a person (KI-1709). | Yes. |
| The writes run on the drawing thread. | Same as the reads (KI-1460, KI-1710, F-SDK-1184). | Yes. |
| No amend, no hunks, no sign-off, no branch create or switch. | F-SDK-1522. | Yes. |

### Tests

* `iyakki-app-git` (Mac, `MemGit`): 29 lib tests (12 new: the card first and only a yes runs, unstage and stage all and why-nots, the commit in two steps, nothing staged and a cancelled message, a refusing port, the buttons and a tap on the dialog's own button, every control named and inside the pane for the card, the form and the commit card at three sizes, text 1x and 3x, touch and not, goldens of the form and the card at three sizes and of a stage card on Material light and dark, the source rule that one function calls `run`), 1 touch test; the five `changes-*` goldens were rewritten (the buttons are new).
* `iyakki-ui-sdk` (Mac): 3 new port tests; the lib suite (800) and the docs test pass; `docs/sdk/reference/runs.md` regenerated.
* `iyakki-apps` `git_sdk` (build host): the port plans without writing, runs with no hook and no push and one audit line each, refuses before git is asked, says git's identity complaint; and a test that gives the same clone to the app's `plan_for` and the assistant's `write_plan` and compares the cards line by line.
* `iyakki-agent` `gitworktools_tests` (build host): the tools and their risk, the reads, the cards and the runs, the refusals, and the real git program in a temporary repository (stage, unstage, commit, a deleted file, a failing pre-commit hook that did not run).
* **Not run:** a screen or a device, a real chat with a model asking for the tools, a clone with a signing key configured, a clone on a slow disk, the WASM tile or the browser preview with the new buttons.

## Third slice: branches, amend, parts, jobs, hosts, reads on threads (lane C1, 2026-11-29): rows F-SDK-1522, F-SDK-1182, F-SDK-1183, F-SDK-1184, F-SDK-1181 (split: F-SDK-2103, F-SDK-2104, F-SDK-2105, F-SDK-2106)

What was built. SDK port (`iyakki_ui_sdk::git`, additive): `GitOp` gained `CommitSigned`, `Amend`, `CreateBranch`, `SwitchBranch`, `StageHunks` (planned by `plan_for`, which now also knows the branch names and the last commit in `Working`), `NetOp` (`Fetch`, `Pull`, `Push`, `Clone`) with `plan_net`, `start_net`, `job` (`JobState`: running, a host key to compare, done), `decide_host`, `cancel_job`, `net_card` (one rule for the in-memory port and the shell's); `branches`, `unstaged_diff` with `split_hunks` and `hunk_patch`; `clones_load`, `working_load`, `log_load`, `cancel_reads` (defaults wrap the sync reads); `hosts`, `host_repos`, `repo_dir`, `repo_file`, `repo_refs`, `repo_issues` returning `Load`. `ModalForm::with_enter_submits` (additive). App (`crates/iyakki-app-git`): `net.rs` (the More page, branches, parts, the message form, jobs, Stop waiting), `hosts.rs` (the connections, the repository table, one repository, the text page), `chat_tools.rs` (19 tools). Shell port (`git_sdk.rs`): a `Cache` that runs each read on a thread and keeps the answer for two seconds (a write or a job forgets it); the writes call new `LocalRepo` methods in `iyakki-git-model` (`commit_with`, `amend`, `create_branch`, `switch_branch`, `diff_unstaged_text`, `stage_patch`, `branch_names`; no hook, `--no-guess`, `check-ref-format`); the jobs are the old tile's own batches (`plan_clone`, `plan_update`, `plan_push`) ticked on every `job()` ask with the old tile's audit lines; the host reads use the old tile's `browser_for` (the token is read from the vault inside the core's call).

Differences from the old tile. The actions that do not fit the top row of a clone are on a More page (KI-1983); the test of a connection is words, not a dot; the README is plain text; issues show their first page without comments (F-SDK-2103); a commit has a summary and one paragraph and the sign-off is the card's second button; Stop waiting cannot kill a started batch (KI-1980).

Decisions taken (owner delegated): an amend is refused once the commit is on the upstream (never a force-push); the Clone card is a dialog with a button for the clone and one with its submodules; the message is two fields until `ModalForm` has a field of several lines (F-SDK-2105); the chat tools plan with the screen's own rules before they run.

Tests: `iyakki-app-git` 60 lib tests (31 new: `more_tests.rs`, `chat_tests.rs`) and 2 touch tests; `iyakki-ui-sdk` 10 `git::` tests (5 new: branch names, hunk patches, the cards, the fake's runs); `iyakki-apps` `git_sdk` 14 tests (7 new, one against the REAL git program in a repository made for the test); all on Macs, the git program also on the Mac's own. Not run: a started clone, fetch, pull or push from the app against a real remote or host key (KI-1981); a real host's API with a real token; a browser.

## Lane U (2026-11-29): rows F-SDK-2103 (part), F-SDK-2105, F-SDK-2106

* The commit details are a field of several lines (`ModalForm::multiline`, F-SDK-2105): Enter makes a line there, Shift+Enter or the Review button goes on. KI-1708 is fixed.
* The diff has two buttons (Side by side or One column; Wrap or keep long lines whole), keys `v` and `w` and the chat tool `git_diff_view` (F-SDK-2106). Word marks and syntax colours are on.
* A repository of a connection can have its clone address and its page address copied (F-SDK-2103, tool `git_repo_copy_address`, which asks). The rest of what F-SDK-1181 left out is F-SDK-4801.
