# The feature ledger of the AI IDE (plan, 2026-12-01)

Owner, 2026-12-01: work must never be lost or done twice again ("such a thing should not happen in IYAKKI IDE; we have to track properly"). Each feature logs its **branch
name, merge status, the agent working on it, where it is at, the start and end time, and a summary of what it achieves**. The model is **extensible** and can live on the
person's profile disk or in a database. **Clicking a feature shows every decision made and how it was implemented.** This extends F-SDK-7411 (feature-to-task map) and the
Board and Tasks tabs (F-IDE-14, 15); it is the product answer to what happened on 2026-11-29 (four lanes stopped by the usage limit, their work never merged, the same code
written again; see LANE-LEDGER.txt, the interim safety net).

## 1. What is recorded (one feature = one stream of events)

A **feature** is a FEATURES.md row or a person-made goal (`feature id`, title). Everything about it is an **append-only list of events**. The screen, the chat tools and
the checks read the **fold** of the events; nothing edits a past event (a correction is a new event).

| Event | Carries | Written by |
|---|---|---|
| `opened` | the feature, the goal in one sentence, the summary of what it achieves | the person or the lead |
| `branch` | branch name, base commit, remote | the task manager when a task starts; the person for a hand-made branch |
| `agent` | who works on it: kind (person, Copilot, Claude Code, built-in, Haiku...), model, session id | the task manager |
| `state` | queued, running, needs you, stopped (and why: usage limit, crash, person), done | the task manager; a stop by the usage limit also **commits the work as WIP and records it here before anything else** |
| `progress` | what is done, what is left, in words and as numbers (Impl, tests written, tests run) | the agent's report; the core from the row |
| `decision` | what was decided, why, the alternatives considered, who decided (person or agent), links (commit, file, test, row, known issue) | the agent through `feature_decide`; the person in the screen |
| `implementation` | a commit (hash, subject, files), a test run (the exact command, red or green, counts, host), a row change (Impl/Test before and after) | the core, from git and from the test runner |
| `merge` | merge status: open, ahead (n commits not in the release by content), merged (how: merge, squash, cherry-pick, hash), superseded (by which feature), parked (why, who takes it), abandoned (why) | the core, computed from git by content (`git cherry`), never typed |
| `note` | free text | anyone |

**Start and end time** are the first `state: running` and the last `state: done/stopped` event; **summary** is the latest `opened` or `summary` event. Every event has `at`
(time), `by` (person or agent id), `v` (the event's schema version) and `extra` (a map of unknown fields).

## 2. Extensible by construction

* **Unknown stays.** An event kind the reader does not know is kept as it is (`kind` + the raw fields) and shown as a plain line; an unknown field in a known event goes
  to `extra` and is written back. A newer program's events are never lost by an older one.
* **New kinds are additions**: a plugin or a later version adds an event kind (for example `review`, `cost`, `deploy`) with no migration; the fold ignores what it does not know.
* **Versions**: the file header and each event carry a schema version; a reader refuses only a **higher major** version (it says so), never a lower one.
* **Per-feature custom fields**: the `opened` event has `fields` (a map), so a person can add their own (owner, client, priority) and the screen lists them.

## 3. Where it is stored: one port, many backends

The store is a small port (`FeatureStore`: `append(feature, event)`, `events(feature)`, `features()`, `watch()`), so the model never depends on where it lives.

1. **Files on the person's profile disk** (first): `<home>/.data/ide/ledger/<feature>.jsonl`, one JSON event per line, append-only, written with an atomic append and a
   `fsync`; plain text, so the person can read it, back it up with the home folder and move it with the person's data. It follows the encrypted-home rules (F-APPFS-*) when
   the person has one.
2. **A database** (later, behind the same port): the core's own database service, or a database the person added in STORE (Data services: PostgreSQL, DuckDB, SQLite file),
   one table of events (`feature, seq, at, by, kind, v, body JSON`); chosen in Settings, per person; a shared one lets paired computers see one ledger (the fleet, F-FLEET-*).
3. **Both**: a database as the master with the files as a local mirror, for a computer that is offline.
4. An in-memory store for tests and the browser preview.

Moving from files to a database is **replaying the events** into the new store; no data is lost and nothing is converted by hand.

## 4. What the person sees: click a feature, see everything

The Features tab of the AI IDE (beside Board and Tasks): a list with, per feature, a one-line state (branch, merge status, agent, where it is at, start, end). **Clicking a
feature opens its page**, a timeline from the first event to now:

* **Summary** (what it achieves) and its numbers (Impl, tests run, Test), with the row's own text beside it.
* **Decisions**: every decision in order, each with the reason, the alternatives that were not taken, who decided and when, and links to the commit or file it led to.
  ("Used the release's version of the GIT app, not the lane's: both built the same write-jobs; the release's is tested.")
* **How it was implemented**: the commits (subject, files, a diff button), the tests run (command, red then green, counts, which machine), the row changes, the files
  touched, the known issues found; each opens the real thing (diff, test log, row).
* **Branch and merge**: the branch, its base, the commits ahead by content, the merge status and how it was merged; a **Merge** or **Park** action for the person.
* **Agents**: who worked on it and when, with the model and the tokens where the agent says them, and why a run stopped.

The same data is reachable by chat (`feature_list`, `feature_show`, `feature_decide`, `feature_note`; reads are free, writes name the person or the agent and are audited
by names), so an assistant can read what was decided before it starts, and **record** a decision as it makes it. A lane that starts on a row is shown the row's whole
history first (the interim form: `python3 dist/scripts/lanes.py row F-SDK-nnn`).

## 5. How work is no longer lost

* A task cannot start on a feature without opening it in the ledger (branch name and agent are written at once).
* A stop (usage limit, crash, the person) writes `state: stopped` with the reason and makes a WIP commit, **before** the task ends; the feature stays `ahead` until merged.
* The core recomputes `merge` from git on every start of the IDE and every hour: a feature with commits ahead and no owner shows **orphaned** at the top of the list and
  in the status line; the check `lanes.py check` (and the gate) fails on a branch that holds work and has no ledger entry.
* The hourly status of the lead reads the ledger (running, stopped, ahead, orphaned) instead of the lead's memory.

## 7. A feature has many tasks: the DAG (owner, 2026-12-01)

A feature links to **several tasks** (assistant runs, Tasks tab jobs, branches, lane agents). Expanding the feature shows **a DAG of what it did**.

* New event `task`: the task id, its title, the agent, the branch, `depends_on` (task ids it waited for) and `parent` (the task that split it off). The fold builds the graph:
  nodes (a task with its state, agent, times, branch, merge status, summary) and edges (`depends_on`, `parent`). A cycle is refused in words ("task B waits for task A,
  which waits for B"); a missing id is shown as an unknown node, not dropped.
* The task manager already knows the order (a task waits for rows that are not done, `waiting_on`; the lead splits a plan into steps, `plan.rs`); the ledger records those
  edges as events the moment they are made, so the graph is the real order of the work, not a picture drawn afterwards.
* The screen: the feature page has an **Expand** that draws the graph left to right (a node is a task, its colour is its state: queued, running, needs you, interrupted,
  failed, done, merged), the critical path first, a node opens that task's own page (log, decisions, commits, tests), and a failed or interrupted node offers Resume or
  Retry. It works with keys and with a finger, and as a plain indented list when the window is too small.

## 8. After a machine restart: offer to resume

The core already marks a task that was running when the machine went down as `interrupted` (`Status::Interrupted`; "Resume continues from the saved place"). What the person
does not get today is **being asked**. So:

* The core keeps a **boot id** in each `state` event. At start it finds every feature whose last event says `running` or `needs you` under an **older boot id** and writes
  `state: interrupted (restart)`, with the place it stopped (the plan step, the last prompt, the session id of the agent, the branch and the last commit).
* After the person signs in (and again when the AI IDE opens) a **card** says: "N tasks were running when this computer restarted", lists them (feature, agent, where it
  was), and offers **Resume all**, **Resume the ones I tick**, **Leave stopped** and **Not now**. Nothing restarts an agent by itself: a resume asks the same approvals as a
  new start, and an agent that can continue its own session (Claude Code, Copilot, the built-in assistant) is continued from it; one that cannot **says so** ("cannot
  continue; starts again from the saved plan step") and the person chooses.
* A setting per person, **off by default**: "Resume interrupted work automatically after a restart" (only for the agents the person lists, each still bound by its approvals).
* The restart can be a power cut, a crash, an update or a person's reboot; the card says which when the core knows (the update and the reboot are logged by the core).
* The same card is reachable by chat (`feature_interrupted`, `feature_resume`), and the hourly status of a lead reads it.

## 6. Slices (test first; each its own row)

1. **F-IDE-26 the model**: events, the fold, unknown kinds and fields kept, versions, the `FeatureStore` port, the in-memory store (pure; Mac and Linux).
2. **F-IDE-27 the file store**: JSONL on the profile disk, atomic append, replay, encrypted-home aware, a real-folder test.
3. **F-IDE-28 the core's automation**: branch and merge status from git by content, agent and time from the task manager, the stop-by-limit WIP commit, orphan detection.
4. **F-IDE-29 decisions and the implementation trail**: `feature_decide`, commits and test runs recorded as events, row changes.
5. **F-IDE-30 the Features screen**: list, the feature page (summary, decisions, implementation, branch and merge, agents), Merge and Park actions, three sizes, touch.
6. **F-IDE-31 chat tools** `feature_list`, `feature_show`, `feature_decide`, `feature_note` (reads free, writes audited), offered to the external agents.
7. **F-IDE-32 the database store** behind the same port, chosen in Settings, replay from files.
8. **F-IDE-33 import**: LANE-LEDGER.txt and today's branches as events, so nothing from 2026-11-29 is lost.

Rows `planned` until built; Test only for what ran. Stopgap until slice 3: `docs/development/LANE-LEDGER.txt` and `dist/scripts/lanes.py` (a test fails a lane's branch without a state).
9. **F-IDE-34 the task graph**: the `task` event, the fold to nodes and edges, cycle and missing-id handling (pure, with slice 1).
10. **F-IDE-35 the DAG view**: Expand on the feature page, the graph left to right, node states and colours, a node opens its task, a plain list at small sizes, keys and touch.
11. **F-IDE-36 restart detection and the resume card**: boot id in state events, `interrupted (restart)` with the saved place, the card (Resume all, ticked, Leave, Not now), audited, no agent starts by itself.
12. **F-IDE-37 resume per agent**: continue the agent's own session where it can, say so where it cannot, the per-person automatic-resume setting (off by default), chat tools `feature_interrupted` and `feature_resume`.
