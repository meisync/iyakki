# Round 5 run log, lenovo-105 (Legion Pro 5, AMD + NVIDIA, image alpha.12, 2560x1600), 2026-12-14

Client `target/debug/iyakki` of the main checkout, own dev home. UI program: `ui-6650f7b9ed83` at the start; another lane pushed `ui-be9377989f1f` (live restart, the screen restarted and the person was signed back in by itself) during the run; scenarios after that ran on `ui-be9377989f1f`. Runs are under `~/iyakki-work/devtest-runs/r5-lenovo-105-*`, screenshots under `~/iyakki-work/r5-lenovo-105-evidence/` (outside the repository). The AI IDE workspace shown is the machine's own `iyakki-lane`: scenarios only read it (no Stage, Commit, Clone or file change).

## Scenarios added (dist/devtest/scenarios)
| Scenario | Result on the device |
|---|---|
| r5-ide-tabs-walk | PASS: Editor, Board, Tasks, Context, Browser, K8s, Features tabs each draw (Tasks: `Tasks run in parallel`; Context: `Shared project context` and its filter chips; Browser: `The assistant's tab is not open`; K8s: `Workloads 0`; Features: `Features (29)`). The Board tab shows `No feature board yet: the features file is too large` (KI-15101) |
| r5-ide-git-tab-readonly | PASS: CHANGES 44, RECENT COMMITS, Clone, Stage all; Connections shows the amd-pc Gitea connection with `Could not read the repositories: only http and https addresses are used` (KI-15105) |
| r5-ide-panel-terminal-and-tabs | PASS: the panel terminal ran `echo r5-ide-terminal-ok` (printed, `exit 0 · 0.1 s`) and `pwd` (the workspace folder); PROBLEMS, SEARCH, ROUTER tabs draw; the panel is closed again if the scenario opened it |
| r5-ide-k8s-tab-nodes | RED on the old program: Nodes says 0 although `dev kube get nodes` lists one Ready control-plane node (KI-15103, fixed in code) |
| r5-chat-list-filter-groups-tools | PASS: toolbar switches and chips, Group chip cycles state, day, folder, state; the filter narrows the 35 completed chats to the lab_status ones, Clear brings them back; the Tools chip cycles all, read, none, pick, all (put back) |
| r5-browser-address-reader-tabs | PASS: address typed (ctrl+L), https://example.com loaded with the lock chip, Reader, Dev tools, a second tab, tab overview; closed again |
| r5-tales-write-idea-heading | PASS (KI-12103/12404 proven on the device) |
| r5-time-12-24-row-swipe-and-tap | PASS (KI-12406 half proven) |
| r5-cameras-no-source-no-add | PASS (KI-10705 proven) |
| r5-git-diff-view-buttons | PASS (KI-14301 proven: Side by side to One column redraws the diff in two columns; Keep long lines whole to Wrap long lines) |

Runner: new verb `click-unless-button WANTED | CLICK` (press a toggle only when it is off; undone at the end). Existing `ide-panel-and-terminal` now opens the Panel when it is closed (it failed on this machine before: the panel was closed).

Also run, existing scenarios (10 of 12 PASS): app-cli-terminal-echo, app-cli-tabs, edit-app-panes, files-app-navigation, chat-open, app-doctor-opens, app-doctor-check-again, ide-git-tab-actions, sample-edit-assistant, sample-media-pane. `chat-model-chooser` cannot start here (no button `Model: default`: with no model the chip says `Model: none`).

## Not provable with the dev client
* Files changes (New folder, Rename, Delete): the Files app shows a permission card (`files asks to see and change ALL your files`, Allow or Deny) that only the person may answer; nothing was pressed.
* KI-12701 (a tall form scrolls): the form fits at 2560x1600, so the fix is not exercised.
* A real page drag: `dev input swipe` does not scroll Settings pages, so the page-scrolls half of KI-12406 is not shown.

## Found
KI-15101 to KI-15105 (see KNOWN-ISSUES.md). Slip: once the password file's text was sent with `dev input text` while the device was already signed in again (Home, not the sign-in screen); nothing showed it on screen, the following Return only opened the MCP tile, and the session was left as found. Nothing was stored.
