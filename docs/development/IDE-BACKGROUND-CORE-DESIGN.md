# AI IDE workspace runs in the background, owned by the core (design, 2026-12-06)

Owner request (2026-12-06): *"if we make AI IDE workspace runs in background, even if it is closed, also if we can create multiple workspaces run them in
parallel, we move faster."*

This is the unbuilt half of slice 1 of `FLEET-WORK-DESIGN.md` (rows F-IDE-94, F-IDE-95; known issues KI-4060, KI-4061). Slice 1 as built gave the
ledger, the mirror and the reads. This document decides the rest. It is short on purpose: the item model, the ledger format and the fleet protocol are
those of `FLEET-WORK-DESIGN.md` and `FLEET-WORK-API.md` and are not changed.

## What was wrong (read from the code)

* `RealTasks::open_for` made a new `tasks::Manager` at every call. `Manager::open` marks every active task `interrupted` on disk, so a second open over
  the same folder (a UI reconnect, a second window) broke the first one's runs while their worker threads were still alive (KI-4060).
* Closing the AI IDE called `TaskMgr::shutdown`, which stops every running task. So "runs in the background" was false for agent tasks.
* The task runner is a closure made by the screen program. It cannot cross the UI socket (`rpc-unserved.txt`: `TaskMgr::set_runner`), so in the split
  image (the default) the manager in the core never had a runner and no task started (KI-1103).
* The work ledger had one executor for the whole person: with two workspaces the last manager opened received every `resume` and `halt`.
* The ledger guessed "answered yes" when a card disappeared (KI-4061).

## 1. Ownership

**One task manager per person and workspace folder, owned by the core.** Module `iyakki-agent/src/work_hub.rs` keeps the registry: key = (account,
canonical folder). The manager is made at the first use of that folder and lives as long as the core process. Nothing a screen does ends it.

| Event | What happens |
|---|---|
| The AI IDE closes, the UI program stops, crashes or reconnects | The handle is detached. Runs go on. |
| The screen is locked | Nothing (a lock stops capture only, D-SESSION-END). |
| The person signs out, session NOT marked Keep | The existing `work-ledger` hook: running items are stopped in words (paused, the reason kept) and the workspace is **held**: nothing queued starts ("you signed out and this session is not marked Keep"). A card that waits keeps waiting. |
| The person signs out, session marked Keep | Work that needs no secret and no card goes on, and queued tasks of that workspace still start. Work that reaches a card waits for the person. |
| Encrypted home, sign-out | Everything of that person pauses and is held: "home is locked". |
| The person signs in again | Holds end; what the sign-out paused goes on from its saved place. |
| The core restarts (live or reboot) | The ledger replays (unchanged). The hub remembers each person's workspaces in `<home>/.data/ide/work/workspaces.json` and opens their managers again at sign-in or at the first work call, so a resume needs no open IDE. Whether an item resumes by itself is still the person's switch (F-IDE-65/80); otherwise it waits on the restart card (unchanged). |

A person's runs stay that person's: the registry key carries the account, every read and change names the account, and the screen never sends one (the
served object acts for the connection's account).

**The runner is the core's.** The composition root gives the hub a runner maker (`work_hub::set_runner_maker`): the same Autopilot machinery, built
from the account's own session, policy, model and tool chain, as the IDE built it. The core refreshes it before every start, so a model chosen later
applies to the next task. A screen in the same process (developer build) may still hand in its runner; when the core has a maker, the core's wins. This
is what makes tasks start at all in the split image.

## 2. Attach and detach

* `TasksFacet::open_for(user, root, features)` returns an **attachment** to the running manager (never a second manager). The trait is unchanged.
* `TaskMgr::shutdown` on an attachment means **detach**. Dropping the handle (a connection that ends) also detaches. No call from a screen stops all runs
  of a workspace at once; stopping is per task (`stop`, `pause`), as before, with the approvals they had.
* The hub counts attachments per workspace; the count is shown ("open in the IDE" or "in the background").

## 3. Many workspaces at once, fair limits

* Each workspace has its own manager, its own queue and its own cap (`max_concurrency`, default 3, at most 6: unchanged).
* **A cap for the computer**: at most N agents run at once over all workspaces of all people (default 6, 1 to 16; file `<data>/work/limits.json`).
  The hub is the gate every manager asks before it starts a task; the count and the start happen under one lock, so two workspaces cannot both take the
  last place.
* **Fairness**: when a place frees, the hub nudges the workspaces in turn, starting after the one that started last, so one busy workspace cannot keep
  every place.
* **The queue says why**: a task that waits carries its reason in words (`waiting: 6 agents already run on this computer (the limit is 6)`; `waiting for
  memory`; `you signed out and this session is not marked Keep`). The ledger keeps the words of a queued item and `work_status` shows them as its reason.
* **Approvals are unchanged.** Anything that asked before asks now. A card of background work waits for a person; with the durable-cards switch on
  it is kept on disk and no timer answers it (owner decision; `work_cards_set`). Changing the computer's cap asks.

## 4. What the screen shows

* **Background line** (F-IDE-95): in the AI IDE's top bar, the digest of all the person's workspaces as one short line; a tap opens the Features tab.
* **Workspaces** on the Features tab: one chip per workspace that has work in the core, with its counts (`iyakki-src 2 running · site 1 waiting for
  you`) and whether it is open in the IDE; a tap opens that workspace.
* **Lock screen**: one short line with counts only (no names). It needs the shell's lock screen; split into its own row (planned).

## 5. How this uses the fleet master and host

On one computer the core is master and host of itself (host id `local` in `work_ledger`, role `local`). The hub is the **executor** behind that host
agent: `run`/`resume`, `halt`, `ask` are routed to the manager of the item's workspace (one executor per session, not one per person). Later the same
items can be leased to other computers by the fleet master (`fleet_hub::work_master`); nothing in the item model (`iyakki-work-model`) changes for
this slice. Still a mirror for the start: a task is started by the manager and mirrored as an item; `assign` from the ledger side is the fleet rows.

The verdict of a card (KI-4061): `Manager::answer` reports yes or no to the ledger (`WorkLedger::card_answered`), which records the model's own
`approval_answered`. Today's executor lets the agent go on after a refused tool call (the refusal is the tool's result), so after a "no" the item is
sent round again in the same write: the trail reads card, answered no, running again. Never "answered yes".

## API (additive only)

| Where | Added |
|---|---|
| `WorkApi` (agent-api) | `workspaces(user)`, `limits(user)`, `set_limits(user, computer, confirmed)`; all with refusing defaults |
| `CoreWork` (ui-rpc) | calls `workspaces`, `limits`, `set_limits` (acts for the connection's account; a change comes with `confirmed`) |
| Chat tools | `work_workspaces` (free), `work_limits` (free), `work_limits_set` (asks) |
| SDK `WorkPort` | `workspaces()` with a default; `MemWork` follows |

## Work from the ledger's side (F-IDE-100, 2026-12-06)

`Hub::assign(user, session, NewTask)` makes the item FIRST: the ledger gets a queued item named `task-<id>` (the id is reserved by the workspace's manager,
`Manager::reserve_id`), then the manager makes the task under that id (`Manager::spawn_as`) and starts it when a place is free, as the executor of the
item. A task that cannot be made (a board row that does not exist, too many open tasks) leaves the item cancelled with the reason, never a task without an
item. `cancel` stops the task, `pause` pauses it, `forget` drops a task that does not run (its tree is removed): each goes to the manager that holds the
task, for the account that asks. The facet (`WorkApi::assign`, `cancel`, `pause`, `forget`) asks first (the question, nothing changed) and the UI socket
serves the same four calls; chat tools `workspace_task_start`, `workspace_task_stop`, `workspace_task_pause`, `workspace_task_forget` (each asks). The names
`work_assign` and `work_cancel` belong to the fleet master's own ledger (F-FLEET-25).

Detached jobs are items too (F-IDE-103, `work_jobs.rs`): each visible job of the person is mirrored as `job-<id>` in the session of its workspace (`chat`
outside the IDE), read through `Hub::sync` wherever the ledger is read; `cancel` stops the job, `forget` removes a finished one, `pause` is refused in words
(a job is a plain command). A job already over when the ledger first looks is not entered; an item whose job left the list ends cancelled.

The runs as a list (F-IDE-104): `WorkApi::items(user, workspace, max)` (read only; the ones that wait for the person first), served as `CoreWork.items`, chat
tool `work_items`, SDK `WorkPort::runs`. The Board tab's own drawing of other workspaces' runs is F-IDE-108.

The workspace chat's own run is an item too (F-IDE-107, `work_chat.rs`): the run lives in the UI program, so it REPORTS itself to the core
(`WorkApi::chat_run_report`: running, needs_you with its card, paused, done, failed, stopped; served as `CoreWork.chat_run_report`), the core keeps one small
file per run (`<data>/chatruns/<person>/<run>.json`) and mirrors it as `chat-<run>` in the run's session, wherever the ledger is read. `cancel` and `pause`
(asked first) cannot stop another program's thread, so they become a request the run reads between its steps (`chat_run_control`: go, pause, stop) and
answers by reporting `paused` or `stopped`; until then the item says what is true (it still runs). `forget` drops a finished run. A run the core lost track of
(a restart) ends as failed in words. The SDK side is `ChatRunReporter` (iyakki-apps `chat_run_report.rs`). Not built yet: the AI IDE's chat loop does not call
the reporter (F-IDE-109).

The Board tab draws the runs of the person's other workspaces (F-IDE-108): `iyakki_ui_sdk::otherruns::OtherRuns` reads `WorkPort::runs`, leaves out the open
workspace, puts what waits for the person first, cuts to five rows and "and N more"; the IDE's Board tab draws the lines under the board (read only; the
SDK-board choice does not draw them yet).

Not yet: `assign` from another computer (the fleet rows).

## The agent inbox (F-IDE-130 to F-IDE-135, 2026-12-06)

Owner request (2026-12-06): *"for AI IDE, I can filter when agents are waiting for me and answer. Or I can pick any agent and interact. I can switch
workspace, find the progress."* It is the Agents pane of the AI IDE's Features tab (`iyakki_ui_sdk::agentinbox`, `agentinboxview`; hosted by
`ide_features_app.rs`); the tab carries the number of runs that wait for the person and the top bar's Background chip opens it when something waits.

| What the person does | How it goes through the core |
|---|---|
| Filter all runs of all workspaces: Waiting for me (approval, question, blocked), Working, Done, Failed, All, a count on each | `WorkApi::agents(user, max)`: a ledger row joined with what its task knows (steps, start, end, cost, agent, model, the workspace folder) and the core's clock; read only |
| Answer an approval card in the list or in the open agent | `WorkApi::answer_card(user, work, card, allow, confirmed)`: the card must be the one that waits NOW in the person's own item; `confirmed` is the person's own press on the card's button; answered once (`Approve` or `Deny`, never "always"); audited `work.answer` |
| Open any agent: read its conversation, send a message, pause, resume, stop, ask it to summarise | `talk` (the person's own screen only), `tell` (a working run re-plans with it, a stopped one starts again; the words are in no question and no audit line), `resume`, and the `pause` and `cancel` of F-IDE-100 |
| Switch workspace by a few letters, recent first, with a roll-up per workspace | the switcher hands the folder to the IDE (`ide.workspace`, the route of F-IDE-101); by chat `ask_open` keeps the request in the core and the IDE takes it on its slow tick (`take_open`) and opens it after the account's file rules |
| Pin, snooze, search, the last day in one line, cost and time per run | in the SDK model (memory of the session); nothing is written |
| Be told when a run starts to wait | the model makes ONE notice per new wait; the IDE says it in its notice line when the number that waits rises |

**The approval rule.** Nothing but the person answers an approval card. In the view `AgentsPort::answer` is called from one function, for the action of
the card's own Allow or Deny button: a pointer press, or Enter while that button has the focus ring. The keyboard starts in the reply box (Enter with no
words does nothing), the card's buttons are its LAST stops and the stops do not wrap round. The chat tool `answer_agent` sends a message only; any
argument that tries to answer a card (`approve`, `allow`, `deny`, `card`, `verdict`) is refused before the person is asked and again in the call
(`ANSWER_IS_THE_PERSONS`). Hands-off, Autopilot and the trusted-dev-computer switch do not reach `answer_card`: no code path calls it with `confirmed`
except the two person-pressed ones (the view's port and the UI socket's `answer_card`).

**Chat tools.** `list_waiting`, `progress` (free); `answer_agent` (a message; asks, the card shows the message), `switch_workspace` (asks),
`workspace_task_resume` (asks); beside the `work_*` and `workspace_task_*` tools above.

**Not built (each has a planned row or a known issue).** The count on the AI IDE tile and the Home chip (the shell's Home; F-IDE-136); a toast and the
attention sound for the notice (F-IDE-137); pins, snoozes and recent workspaces kept across a restart (F-IDE-138); search over the conversations of runs
the person did not open (F-IDE-139); handing a run to another model or computer (F-IDE-140); start templates per workspace (F-IDE-141); answering the
workspace chat's own run from the inbox, which needs its loop to read requests (F-IDE-142 after F-IDE-109); workspaces with no work in the core in the
switcher and in `switch_workspace` (F-IDE-143). "Last activity" is the time the core noticed a change at a read (KI-4930). Nothing here was seen on a
real screen.

## The inbox over time and the subtask level (F-IDE-138 to F-IDE-150, 2026-12-06)

All additive `WorkApi` methods (default: `WORK_UNAVAILABLE`), served by `iyakki_ui_rpc::served_work` for the connection's own account (the name a screen
sends is ignored), so the phone's Mobile view can read the same calls over the device RPC channel. Reads are free; a message asks on a card first
(`confirmed`); the person's words are never written to an audit line.

| Call | What it does | Chat tool | Row |
| --- | --- | --- | --- |
| `inbox_prefs(user)`, `set_inbox_prefs(user, prefs)` | the pins, snoozes (run id, second it wakes) and recent workspaces, one small file `inbox_prefs.json` in the person's work folder; bounded (200 runs, 20 workspaces, names of at most 128 characters) | `inbox_prefs` (free), `inbox_mark` (asks) | F-IDE-138, F-IDE-138a |
| `ide_workspaces(user)` | the person's AI IDE list joined to the workspaces that have a manager (empty ones with counts 0) | `switch_workspace` (asks) | F-IDE-143 |
| `search_talk(user, query, max)` | which of the person's OWN runs said all the words (their own workspaces' conversations; never another person's); at most 20 runs, snippets of 160 characters, credential-looking lines skipped | `search_agent_talk` (free) | F-IDE-139 |
| `start_templates(user)`, `set_start_templates(user, list)` | saved starts (workspace, title, goal): `start_templates.json`, at most 50; a start is the existing `assign` after its question | `inbox_templates` (free), `inbox_template_set` (asks) | F-IDE-141 |
| `subtasks(user, work)` | the subtasks of one run: the plan rows the task owns, each with `id`, `title`, `state` (`done`, `working`, `open`, `waiting`, `review`, `blocked`), `waits_for` and `owner` (the agent that works the run), plus the run's `agent` and `model`; names and states only, never the goal | `subtask_status` (free) | F-IDE-150 |
| `tell_subtask(user, work, subtask, text, confirmed)` | a message about one subtask to the agent that works the run, the way `tell` goes (a running agent stops at its next step and plans again with it; a stopped one starts again with it), led by the subtask's id and title; `subtask` must be one `subtasks` lists; without `confirmed` the answer is the question | `subtask_tell` (asks) | F-IDE-150 |
| `hand_on_model(user, work, model, confirmed)` | hand a stopped run (paused, interrupted, failed or finished) to another model on this computer: the same work item starts again with `model`; the goal and the working copy's changes as a patch move (the patch only when it fits 3,000 characters, else the run is told to read them with `git diff`), the conversation does not (D-IDE-151); a credential-looking goal or patch is refused; the plan state is dropped and the session renamed so no vendor session of the old model is picked up; without `confirmed` the answer is the question; audit lines carry the work id and the two model names only | `ide_hand_on_model` (asks) | F-IDE-151 |

The SDK side is `AgentsPort` in `iyakki-ui-sdk::agentinbox` (`prefs`, `set_prefs`, `search_talk`, `templates`, `start_template`, `subtasks`, `tell_subtask`, `hand_on_model`,
each with a refusing default and an in-memory fake in `MemAgents`). A subtask here is a plan row of the task (one agent works one run, so the owner is
that agent); a job and a workspace chat run have none. "Working" is the row the agent is on while the run is active (the next open row).

## Also built on top of this (F-IDE-101, F-IDE-102, F-IDE-96)

* The picker of the Features tab has an "Open <workspace> in the AI IDE" button for the picked workspace ("Switch to" when it is open): the Features app
  asks its host for the folder (request `ide.workspace`), the IDE opens or switches to it after the account's file rules.
* The lock screen draws one line, counts only (`WorkDigestView::lock_line`), read from the core's digest at the lock and every few seconds while locked.
* The AI IDE's top-bar menu has "Hands-off…", which opens the Features tab on its Hands-off pane.

## Not in this slice (rows say so)

* `assign`, `cancel`, `plan` from the ledger side and work on other computers (F-FLEET-25 and later).
* Task ids are unique per workspace only; two workspaces of one person can, rarely, make the same id (a known issue is written).
* A real device run: two workspaces running, the IDE closed and opened again, a UI program restart.
