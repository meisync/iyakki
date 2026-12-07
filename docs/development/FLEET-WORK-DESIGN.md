# Fleet work: background sessions, a master that sends work, hosts that ask for it (design, 2026-12-05)

Status: **design, with the core of it proved in code** (crate `crates/iyakki-work-model`, pure, 68 tests and a seeded simulation). Slice 1 (2026-12-05, branch
`alpha.14/lane-work-s1`, rows F-IDE-92 and F-IDE-93) is wired in on one computer: see "Slice 1 as built" at the end of section 9. Everything else is still design.
The owner reviews this document; the slices in section 9 are the work after that.

The exact messages, fields, error codes and limits are in `docs/development/FLEET-WORK-API.md`.

Owner request (2026-12-05): *"Can the AI IDE keep working in the background and check the workspace session in the background? Direction from MASTER to HOSTS:
the master sends work; hosts report progress; hosts get suggestions / plan / commands / a DAG; hosts that are hungry for tasks can ASK for more work; the master
can check status. Can we build a ROCK SOLID design and API for this?"*

---

## One page for the owner

**Yes to both.** And it is one thing, not two: a computer that works in the background by itself is a fleet of one, where the same computer hands out the work
and does it. So we build one mechanism and use it on one computer first, then between computers.

**What you get**

1. **Background work.** A workspace session (the agent runs and the tasks on the board) belongs to the IYAKKI core, not to the screen. Close the IDE, sign out,
   restart the screen program: the work goes on. Restart the whole computer: the work is picked up from a written record. Later you ask "how is it going?" and
   get a short answer (how many done, what waits for you, what is stuck and why, what it cost), or the list of what happened since you last looked.
2. **A master and hosts.** One computer of the pair group is the master. It keeps the list of work. It can **push** an item to a host, and a host with free
   hands can **ask** for work. Hosts report progress and hand back results. The master can cancel, pause, change its mind, and look at any time.
3. **Plans, suggestions, commands.** A *plan* is a drawing of work items and which waits for which; nothing in it runs until it is accepted. A *suggestion* is
   advice in words; it never runs anything. A *command* is one of a short list of named actions the host's person has allowed; a free shell line from another
   computer always asks the person at that computer, each time.

**The three promises that make it solid**

* **Nothing is done twice with effect.** Every hand-out of an item gets a number that only ever rises (a *fence*). A result is accepted only with the newest
  number. A computer that was cut off and comes back with an old number is told "too late", whatever it did meanwhile.
* **Nothing is forgotten.** The master writes every decision to a file before it acts on it. After a crash or a power cut it reads the file and is exactly where
  it was. A host keeps its own small record the same way.
* **Nobody answers for you.** If a piece of work needs your yes and you are not there, it waits with its card. The master cannot say yes on a host. Time passing
  cannot say yes. Only the person at that computer (or the modes that person switched on there) can.

**The picture**

```
                    the person at the master                     the person at a host
                 (assign, plan, cancel, status)                (answers that host's cards)
                              |                                           |
                    +---------v----------+     sealed fleet channel     +-v-----------------+
                    |      MASTER        |  ---- offer (leases) ----->  |       HOST        |
                    |  list of work      |  <--- want work ("hungry") - |  takes leases     |
                    |  who holds what    |  <--- start / progress ----- |  runs the work    |
                    |  the fence counter |  <--- renew (heartbeat) ---- |  (agent, job,     |
                    |  +--------------+  |  ---- still yours / stale -> |   command)        |
                    |  |   LEDGER     |  |  <--- complete (digest) ---- |  +-------------+  |
                    |  | (file, every |  |  ---- accepted / too late -> |  | host record |  |
                    |  |  decision)   |  |  ---- cancel, pause, advice->|  | (file)      |  |
                    |  +--------------+  |                              |  +-------------+  |
                    +--------------------+                              +-------------------+
        one computer alone = the same two boxes in one core: background work with no network
```

**What is proved today** (section 10): the rules above run as code with no network and no clock in it, and a simulation plays 2000 different bad days in a
minute or two (messages lost, repeated and late, hosts crashing, the master restarting from its file, cables pulled) and checks after every single message that no
promise broke. While it was being written the simulation found two real mistakes in my first protocol; both are fixed and have their own tests.

**What is not built**: everything outside that crate. No core method, no chat tool, no screen, no message on the real fleet channel. That is slices 1 to 7
(section 9), about 11 to 14 lane-days, plus one run on two real machines.

**What I need from you**: the nine questions just below. Each has my recommendation; if you say nothing I build to the recommendation.

---

## Open questions for the owner (with my recommendation each)

| # | Question | Recommendation | Why |
|---|---|---|---|
| 1 | **Who is the master?** | One master per fleet, named in the fleet's signed record by an administrator (a hard ask on that administrator's computer). No automatic election in version 1. | Automatic election needs a majority of computers to be safe; a fleet of two or three mini PCs with one switched off has no majority. A named master is simple to reason about and matches "the master PC with the display" of the switcher plan. |
| 2 | **If the master is lost (disk dead)?** | Work waits. An administrator promotes another member from the newest copy of the ledger it has (the master sends a snapshot to one standby member every hour); the work of the lost tail runs again. | Promised honestly: no result is accepted twice in one ledger, but an item whose completion was only in the lost tail runs a second time. A live copy on every write (a replicated ledger) is a much bigger build; I would not start with it. |
| 3 | **Does background work go on after you sign out?** | Only for a session you marked "keep working when I sign out" (the same idea as a job's Keep), and only for what needs no secret and no card. Everything else waits as `needs approval`. Default: off. | Sign-out is a privacy line. Today sign-out stops task runs on purpose (D-SESSION-END). |
| 4 | **A workspace inside an encrypted home, after sign-out?** | The session pauses with the reason "home is locked" and goes on at the next sign-in. | Keeping an encrypted home open with nobody signed in defeats the encryption. |
| 5 | **After a host restarts, may master-sent work resume by itself?** | Yes when that host has "resume automatically" on for that agent (F-IDE-80) or is a trusted developer computer; otherwise the host keeps the item for 10 minutes on its restart card and then gives it back to the master. | Keeps today's rule that a restart never starts an agent unasked, without leaving the master waiting for ever. |
| 6 | **May a host take work from the master without its person saying yes each time?** | Keep today's accept setting per host (`Ask` default, `Members`: trusted members' work starts at once, `Never`). "Hungry" hosts (pull) exist only where the person chose `Members` or the host is a trusted developer computer. | A host that asks for work has, by asking, said it will take it; that must be a setting its person made. |
| 7 | **Trust but verify: which items are run twice?** | Off by default; on per item (`verify: rerun`) for test runs and builds whose result is a verdict. Not for agent tasks. | Two agent runs never produce the same bytes, so "same digest" only works for deterministic verdicts. A lying host is otherwise limited by the review and the integration test on the master, which exist today. |
| 8 | **Money: one budget per fleet, or per member?** | Both: each item has its own cap; the fleet has one cap that stops new hand-outs; each host keeps its own local cap (today's task budgets) that the master cannot raise. | The host's cap is the one that protects the host's person; the master's cap protects the master's person. |
| 9 | **Quiet hours: whose?** | Each computer's own. The master's quiet hours stop new hand-outs (except items marked urgent); a host's quiet hours make it stop asking and finish what it has (`draining`). | The noise and the electricity bill are at the host. |

Smaller decisions I made and wrote down (say so if you disagree): ticks are seconds; a lease is 30 s and is renewed every 10 s (the heartbeat pace of today); a
host is `silent` after 60 s and `gone` after 10 minutes; an item is `poisoned` after its host vanished three times while it ran; at most 10,000 open items per
master; a shell line is at most 8 KiB.

---

## What is decided, what is open, what is deliberately not built

| Decided (and proved in the model) | Open (the table above) | Deliberately NOT built |
|---|---|---|
| The ledger is the truth; record first, then act | Master choice and loss (1, 2) | Automatic leader election, a replicated ledger |
| Leases with heartbeats; fencing tokens `(term, counter)` | Sign-out and encrypted homes (3, 4) | Joining k3s nodes into one cluster (owner decision 2026-11-25 stays: share at the Job level) |
| At-least-once delivery, idempotent acceptance | Resume after restart (5), accept mode (6) | A general remote shell. A shell line is one item, one card, one command |
| Push and pull in one protocol; fairness by priority plus age | Verify (7), budgets (8), quiet hours (9) | Secrets in work items, events or results. Vault names only |
| DAG: required, optional and on-failure edges; cancel runs down required edges | | Signed results (digests and re-runs instead; see 5.9) |
| Approvals are answered on the host only | | Cross-fleet work, work for tenants of the cloud mode |
| Commands from an allow-list; shell asks every time | | Any change to an existing fleet message |
| No wall clock crosses a machine | | |

---

## 0. Words

* **Fleet**: the pair group that exists today (F-FLEET-01): members, a signed record, a group key.
* **Master**: the one member that hands out work and keeps the work ledger. Today's "planner" is whoever calls `fleet_assign`; the master is that role made single
  and durable.
* **Host**: a member that takes work. The master can be a host too. A computer alone is master and host of itself.
* **Work item**: one unit of work with an id. **Lease**: "this item is yours until you stop renewing". **Fence**: the lease's number.
* **Tick**: one step of a computer's own steady counter (the core uses a second). Ticks of two computers are never compared.

---

## 1. Background sessions

### 1.1 What is there today (read from the code)

* The task manager (`iyakki-agent/src/tasks.rs`, `Manager`) lives in whichever program holds the agent services; the UI program links them, and the board's
  message queue says so itself: "the run lives in the chat's process". Its worker threads end with that program.
* `Manager::open` turns every task that was active into `interrupted`; the feature ledger (`featureledger*.rs`, one fsynced JSON line per event under the
  person's home) detects the restart by boot id and offers the restart card; resume is by plan step or by the agent's own session id (`--resume`, F-IDE-81);
  automatic resume is a per-agent setting, off by default (F-IDE-80).
* Detached jobs (`jobs.rs`) are real processes with their state on disk; "it keeps going if this chat ends" is true for them; sign-out stops them unless Keep is
  set; a reboot makes them `lost`.
* A waiting approval card lives in memory (`RunStore.live`), times out after 600 s and is then decided `by: system`. After a restart it is gone.
* The pending-work ledger (F-AI-16) wakes a chat when something it waits for ends.

So: a job survives a closed screen; an agent run does not; a card does not survive anything.

### 1.2 The design

**A session is work items in the local core's own work ledger.** The core runs a master and a host agent for itself (the fleet of one). An IDE action that
starts an agent run, a board task or a job creates a work item (`assign`, pinned to this computer) instead of starting a thread in the screen program. The
executor is today's code (`tasks::Manager` for agent tasks, `Jobs` for jobs), moved behind the host agent's four requests: run, halt, forget, ask.

* **Owner**: the core process. The UI program is a reader (`status`, `watch`) and a sender of requests (`assign`, `cancel`, `pause`). It can stop, crash or be
  replaced without the session noticing. This needs the task manager to run on the core side of the UI split; that move is the main cost of slice 1.
* **After a core restart**: the master replays its ledger (section 5.3). The host agent reads its own record and reports `restarted`; nothing runs until the
  master (itself, here) has confirmed each lease. Then the executor resumes: an agent task by the place the feature ledger kept (plan step, or the CLI session id
  for Claude Code and Copilot: `--resume <id>`), a job by its pid and start time if the process is still there, otherwise the item goes round again. A second
  restart while the same item runs gives the item back as a retryable failure instead of looping (proved: `host_protocol::after_a_reboot_...`).
* **Checking later**: `status` (one item), `digest` (counts by state, who waits for a person, what is blocked and why, hosts, cost; names and numbers only, so it
  is cheap enough for the top bar, the lock screen and a chat tool), `watch(cursor)` (what happened since the cursor; section 3.7).
* **Limits**: a budget per item (run time, tokens, money); a cap for the whole session; quiet hours; the kill switch (one press ends every lease, with no black
  mark on the items, and nothing new starts until it is released).
* **Approvals with nobody there**: the card is written to the host's record, the item is `needs_approval`, the lease is kept alive by the host's renewals, the
  clock of the item's run budget stops. No timeout answers it. The item's deadline, if it has one, can expire it (state `expired`, never "approved"). At the next
  sign-in the card is shown again (the host agent re-issues `ask` after a restart; proved). This replaces "times out after 600 s and the system decides" for work
  items only; an interactive chat keeps today's behaviour.
* **Sign-out**: open question 3. In the recommended form the session has a `keep` switch like a job; without it the session's items are paused at sign-out
  (state stays, reason says so) and go on at sign-in.

### 1.3 What the feature ledger and the restart card become

They stay. The feature ledger is the history for people (decisions, commits, test runs, merge state), per feature. The work ledger is the machine's truth about
who holds what. A work item names its feature (`task-<id>` today); the executor keeps writing the feature events it writes today. The restart card stays for
work a person started by hand; for work in a session, "resume" is what the lease protocol does, under the rule of open question 5.

---

## 2. Work items

Types: `crates/iyakki-work-model/src/spec.rs`. Every field with its limit is in the API document.

* **Identity**: `id` (unique in the fleet, chosen by the maker) and `idem_key` (the maker's "this is the same request"). Assigning the same item twice writes
  nothing and returns the first id; the same id or key with other content is refused (`idem_conflict`), never silently replaced.
* **Kind**: `agent_task`, `job` (a build or test run: a Job in the host's developer namespace, F-K8S-32, or a detached job), `command`, `review`, `plan` (the
  result of a `plan` item is a plan *proposal*).
* **Inputs**: a workspace name, base commit and branch, files, board rows, the digest of the shared Context, a base bundle by digest, and the *names* of vault
  entries the work may ask its own host for. Never a secret value: `check` refuses words that look like a credential.
* **Requirements**: CPUs, memory, GPU, images, tools, models, and the least trust the host must have. Trust is the master's own record about a host; a host
  cannot claim it.
* **Priority** 0 to 255, **deadline** (ticks from the assign; `expired` after it), **retry policy** (attempts, backoff, poison count), **budget** (run ticks,
  tokens, cents; 0 = no limit).
* **Edges**: `deps`, each `required`, `optional` or `on_failure` (section 2.1).
* **Approval policy**: `host_decides` (the host's own settings say what asks) or `always_ask` (a card on the host before the item starts). There is no value
  that means "approved by the master".
* **Verify**: `none` or `rerun` (a second, different host must report the same digest).
* **Pin**: only this host may take it (that is what "push" is); none: any host that fits.

### 2.1 The DAG

* Adding items is checked as a whole: an id twice, an edge to something unknown, or a cycle is refused, and a cycle is named with its path. Existing items never
  gain edges, so a cycle cannot be made later.
* `required`: the upstream must have **succeeded**. If it fails (failed, expired, poisoned) the item is **blocked** with the reason `upstream_failed(id)`; a
  person can retry the upstream and the item wakes up. If the upstream is **cancelled**, the item is cancelled too (cancellation runs down required edges).
* `optional`: the upstream must have **ended**, however.
* `on_failure`: the item runs only if the upstream failed (a clean-up, a fallback). If the upstream succeeds or is cancelled, the item is cancelled as
  `not_needed`.
* Fan-out and fan-in need nothing special: three items with the same upstream are ready together; an item with three upstreams waits for all three.
* Partial failure: a failed branch blocks only what needs it. Sibling branches go on. An item behind a blocked item is `blocked(waiting_deps)`, not failed.

### 2.2 Plans, suggestions, commands

* A **plan** is a list of specs with edges. `plan_propose` checks it (sizes, clashes with existing items, cycles) and stores it; **no item exists yet**.
  `plan_accept` makes all its items in one ledger record (all or nothing). `plan_reject` ends it. A host can send a plan upward as the result of a `plan` item;
  it is still only a proposal until the master's person (or their approval mode) accepts it.
* A **suggestion** is text about one item (at most 2000 bytes, 16 per item). It reaches the item's host with the next renewal and is shown to the agent as
  guidance (today's `task_answer` and the board message queue are this) and to the person. It changes no state. Proved: after a suggestion the item table is
  byte for byte the same.
* A **command** is one of: `run_tests(profile)`, `build(target)`, `git_fetch(remote, branch)`, `collect_logs(lines)`, `layer_versions`, `shell(line)`.
  Arguments are names (no flags, no shell characters). A host runs a command only if **its own** allow-list names it; the list is the host person's setting.
  `shell` cannot be put on the list: a shell item must be `always_ask`, the host must have shell lines from the fleet switched on at all, and then each line
  still asks on that host (the rule of `dev shell`: one command per approval). A host that will not run a command declines **in words**, and the item goes to
  another host or is `blocked(no_host_fits)`.

---

## 3. The protocol

Messages ride inside the fleet's existing envelope as one new kind (`work`): signed by the sender, sealed with the group key of the current generation, bound to
the fleet, the kind, the generation and a nonce that is never accepted twice. **No existing message changes.** A member that does not know the kind answers "a
message kind this system does not know", as today, and the master then treats it as a host that takes no work.

### 3.1 The rules every message follows

1. Any message may be lost, repeated, or arrive late. Each one is safe to repeat.
2. Every message from the master carries its **term**. A host ignores a lower term than the highest it has heard.
3. Every message about a lease carries the item and the **fence**. The master acts only if `(host, fence)` is the item's current lease; otherwise the answer is
   `stale` and the host throws that lease's work away.
4. The master writes the record and syncs it **before** it sends the answer. An answer that was never sent is the same as a lost one.
5. No timestamp in any message is used for a decision.

### 3.2 Push and pull

* **Pull**: a host with free slots sends `want_work(free_slots, caps)`. The master answers `offer` with 0 to n leases: first the leases it believes that host
  already holds but has not started (the earlier offer may have been lost; same fence, nothing written), then new ones.
* **Push**: an item pinned to a host is offered to it by the master's own timer as soon as the host is up and has a free slot.
* **How many**: never more than the host's slots as the **master** counts them (a host cannot talk its capacity up), never more than `free_slots`, and at most
  `max_grant` per answer so one large host does not empty the queue while others are about to ask.
* **Which**: the items the host may take (needs, trust, pin, not declined by it, not its own result to verify), ranked by priority plus age, then arrival.
* **Fairness and starvation**: rank = priority + waited / `aging_step`. An item of the lowest priority outranks a brand-new item of the highest after
  `255 × aging_step` ticks; with the default (50 s) that is about 3.5 hours. Proved with a stream of urgent items that never stops.
* **Back-pressure**: `queue_full` to whoever assigns beyond the limit; `retry_after` to a host that asks too often.
* **Work stealing**: a hungry host that got less than it could take is given items another host has held longer than `steal_after` without starting them. The
  old lease ends (`stolen`, no mark against the item), a new fence is issued, and the slow host's late `start` is answered `stale`.
* **Declining**: `decline(words)`. The item goes back to the queue and is never offered to that host again. If nobody is left, it is
  `blocked(no_host_fits)`; a new host that fits unblocks it.

### 3.3 Leases, heartbeats, fences

* A lease lasts `lease_ttl` of the **master's** ticks and is extended by `start`, `renew` and `progress`. The master's timer is the only one that ends a lease.
* The fence is `(term, n)`: the master's term and a counter that rises with every lease of every item. Comparing two fences is all it takes to know the newer.
* A host counts its **own** ticks since the master last answered about a lease. Past `ttl` it stops the work by itself (it cannot know whether it still holds
  the lease) and keeps renewing; if the master answers "still yours" it goes on where it was, if "stale" it forgets the job.
* Stopping late is safe, because of the fence: the result of a stale lease is refused. Stopping is still right, because unaccepted work is waste and may touch
  things. For work with effects outside the workspace see 5.10.

### 3.4 At-least-once delivery, exactly-once acceptance

* A host repeats `start`, the answer to a card, `complete`, `fail` and `decline` on every tick until the master has answered each.
* The master answers `accepted` the first time, `duplicate` every other time (same lease, same result digest), and writes nothing for a duplicate.
* The same lease with **another** digest is refused (`stale`); the first result stays.
* An item is completed at most once in a ledger. The simulation checks this after every message.

### 3.5 Progress

* `progress(host_seq, text, pct, cost, tokens)`: `host_seq` rises by one per message of a lease; the master drops anything not newer than what it has. Cost and
  tokens are totals of the lease, so a lost message loses nothing.
* The master gives every event a **cursor** (rising over all items) and a **per-item number**. Text is cut to `max_text` bytes and marked `cut`.
* **Compaction**: of one item's progress events only the newest `keep_progress` are kept; state changes are kept until the total passes `max_events`, then the
  oldest go and a **floor** rises.
* `watch(cursor, max)` returns the events after the cursor and `next`. If the cursor is below the floor it says `compacted`: read `digest` for the present, then
  go on from `next`. A watcher never has to guess whether it missed something.

### 3.6 Results

* `complete` carries a **result reference**: digest (`sha256:…`), size, one line. The bytes (a Git bundle, a log, a test report) travel apart, in chunks, by that
  digest, with resume from the first missing chunk and a check of the whole against the digest (`transfer.rs`; it is the bookkeeping that the hand-back of
  F-FLEET-05/13 already does, with the digest added). The same bundle is never sent twice.
* The existing rule stays: what a task wrote is scanned for credentials before it travels; a hit is reported as a failure, the bundle stays on the host.

### 3.7 Status for both sides

* Master: `status(item)`, `digest(workspace?)`, `watch(cursor)`.
* Host: the renew answer says for each lease `continue`, `pause` or stale, and carries the suggestions; `revoke` says "stop now" without waiting for the next
  renewal (cancel, deadline, budget, kill switch). A host can ask for its own view through the same `status` and `watch` (limited to items it holds or held).

### 3.8 Cancel, pause, resume

* `cancel`: the item is `cancelled`, the lease ends, the host gets `revoke`, required dependents are cancelled. Safe to repeat.
* `pause`: a queued item is not offered; a running one is told `pause` with the next renewal, stops working and keeps its lease. `resume` lets it go on.
* `retry`: a person sends a failed, expired or poisoned item round again with fresh attempts; items blocked behind it wake up.

### 3.9 Versions and old members

* `hello(versions: lowest, highest)`; the master answers with the highest common version or refuses with `version_mismatch` and does not list the host.
* Unknown message kinds and unknown error codes read as `unknown`; unknown fields are ignored; missing optional fields have defaults (proved for all three).
* **Schema rules**: a field is only ever added, with a default; a field is never renamed or re-typed; an enum only gains values, and every enum a newer member
  may send has an `unknown` value; a behaviour change is a new version number, and both sides keep speaking the old one for one release line.
* **With today's fleet messages**: `assign`, `assign_reply`, `task_status`, `task_answer`, `handback`, `base_*` and `context` stay exactly as they are. Slice 2
  makes the master speak both: to a member that answered `hello` it speaks work messages; to an older member it keeps sending `assign` and reads `task_status`
  and `handback` as progress and completion of a lease it tracks itself (section 8).

---

## 4. State machines

### 4.1 Work item

States: `queued`, `leased`, `running`, `needs_approval`, `blocked`; final: `succeeded`, `failed`, `cancelled`, `expired`, `poisoned`.

| From | Event (ledger record) | To | Notes |
|---|---|---|---|
| (new) | `enqueued` / `plan_decided(accepted)` | `queued`, or `blocked(waiting_deps / no_host_fits)`, or `cancelled(not_needed)` | by its edges and the hosts there are |
| `blocked(waiting_deps)` | an upstream ended and every edge is satisfied | `queued` | |
| `blocked(waiting_deps)` | a required upstream failed | `blocked(upstream_failed)` | |
| `blocked(*)`, `queued` | a required upstream cancelled | `cancelled(upstream_cancelled)` | cancellation propagates |
| `blocked(*)`, `queued` | an `on_failure` upstream succeeded or was cancelled | `cancelled(not_needed)` | |
| `queued` | no host of the fleet could take it (needs, trust, pin, all declined, verifier missing) | `blocked(no_host_fits)` | re-checked whenever a host or its trust changes |
| `blocked(no_host_fits)` | a host that fits appears | `queued` | |
| `queued` | `leased(host, fence)` | `leased` | only if the master is active, not killed, under the fleet's budget, not quiet (or the item is urgent), the item is not paused and its backoff is over |
| `leased` | `run_started(fence)` | `running` | attempts + 1 |
| `leased` | `declined(fence, words)` | `queued` / `blocked(no_host_fits)` | that host is never offered the item again |
| `leased` | `lease_ended(expired / stolen / killed / host_gone)` | `queued` | no mark against the item |
| `running` | `progress` | `running` | cost, tokens, percent, text |
| `running` | `needs_approval(card)` | `needs_approval` | the run clock stops |
| `needs_approval` | `approval_answered(card, yes)` by the lease holder | `running` | nobody else's message can do this |
| `needs_approval`, `running` | `approval_answered(card, no)` | `failed(denied)` | |
| `running` | `completed(fence, result)` | `succeeded` | or, with `verify: rerun`: first `claimed` → `queued` for another host; then `completed` → `succeeded` if the digests agree, `failed(verify_mismatch)` if not |
| any leased state | `failed(fence, retryable)` and attempts left | `queued` after backoff | |
| any leased state | `failed(fence, …)` otherwise | `failed(retries / the host's words)` | |
| `running`, `needs_approval` | `lease_ended(expired / host_gone)` | `queued` after backoff, lost + 1; at `poison_after`: `poisoned` | |
| any not final | `cancelled` | `cancelled(by_person)` | |
| any not final | `deadline_passed` | `expired` | |
| any not final | `budget_passed` | `failed(budget)` | |
| `failed`, `expired`, `poisoned` | `retried` (a person) | as (new), counters reset | the only way out of a final state |

Invariants (each is a check in the simulation):

1. An item has a lease exactly in `leased`, `running`, `needs_approval`.
2. An item has at most one lease; a new lease's fence is larger than every fence before it.
3. `completed` is recorded at most once per item, and only under the current lease's fence.
4. A final state is left only by `retried`.
5. An item is leased only when every edge allows it.
6. A host never holds more leases than it has slots.
7. `needs_approval` is left only by a message of the lease holder, by the lease ending, or by cancel, deadline or budget; never by time alone and never by a
   call on the master.

### 4.2 Lease

| State | Event | Next |
|---|---|---|
| (none) | master grants `(host, fence)`, timer = now + ttl | offered |
| offered | `start` with that fence | active (timer re-armed) |
| offered | no `start` within ttl; or stolen; or declined | ended (no mark) |
| active | `renew` / `progress` with that fence | active (timer re-armed) |
| active | timer runs out | ended (item lost + 1) |
| active | complete / fail / denied / cancel / deadline / budget / kill / host gone | ended |
| ended | any message with that fence | answered `stale` (or `duplicate` for the exact completion that ended it) |

The timer is the master's and is not in the ledger. After a master restart every live lease gets a full new ttl: a lease can only get longer by a restart, so
two hosts can never hold the same item.

### 4.3 Host (as the master sees it)

| State | Meaning | In | Out |
|---|---|---|---|
| `up` | takes work | `hello`; any message after `silent`; `want_work` after `draining` | |
| `busy` | `up` with every slot leased (worked out, not stored) | | |
| `draining` | finishes what it has, takes nothing new | the host said `drain` (before an update, in its quiet hours, before shutdown) | `drain(off)` or simply asking for work again (the "off" may be lost) |
| `silent` | no message for `silent_after`; its leases run out by their own timers | timer | any message |
| `gone` | silent for `gone_after`, or removed from the fleet: its leases end at once | timer; `host_remove` | `hello` only |

### 4.4 Master role

| State | Meaning | In | Out |
|---|---|---|---|
| `active(term)` | hands out leases, accepts results | started; took over | hears a higher term |
| `deposed(by)` | refuses every change with `deposed`; reads still work; its timers do nothing | a message with a higher term | only by taking over again with a term above `by` (an administrator's act) |

A deposed master stays deposed across its own restarts (it is a ledger record).

---

## 5. Failure modes and what is promised

| # | What happens | What the design does | Promise | Proved by |
|---|---|---|---|---|
| 5.1 | A host crashes and never returns | Its leases run out on the master's timer; the items go to other hosts with new fences. After `gone_after` the host is `gone`. Three losses while running poison an item | The item ends: done elsewhere, or `poisoned` with a reason | simulation; `item_machine::expiry_…poisons` |
| 5.2 | A host reboots and its lease is still good | The host agent reads its record, runs nothing, says hello and renews; on "still yours" it resumes (CLI session id / plan step), on "stale" it forgets. A second reboot on the same item gives it back | No second attempt is counted for a resume; no loop | `host_protocol::after_a_reboot_…` |
| 5.3 | The master crashes and restarts | It replays the ledger. Persistence: one text file, one record per line with index and CRC-32; append, `fsync`, then send. A cut last line is a write the power interrupted: dropped and reported; damage anywhere else is refused with the line number. Timers start afresh with a full ttl | The state after restart is exactly the state of the last synced record; hosts notice nothing | `ledger::*` (every prefix of a run replays; every cut point of the last line); simulation restarts the master 2995 times in 2000 seeds, 2242 of them with a torn or lost last record |
| 5.4 | The network splits; two masters | One master per fleet, named in the signed fleet record with a **term**. A new master starts from the old one's ledger with term + 1; its fences outrank all old ones. Hosts follow the highest term they have heard; the old master steps down the moment it hears of it | In one ledger no item completes twice. A cut-off old master can still hand out and accept work **among the hosts on its side** until it hears the new term; that work is not in the new ledger and those items run again under the new master (at-least-once execution, by design; question 2) | `ledger::one_master_per_fleet_…` |
| 5.5 | Clock skew | No decision uses a wall clock or compares two machines' ticks: lease timers are the master's own ticks, a host's self-stop is its own ticks, order is by fence and sequence number | Skew cannot hand an item to two hosts or accept a stale result. (The fleet envelope itself still refuses messages more than 5 minutes off; with more skew than that two members cannot talk at all. That limit exists today and is listed as a risk) | by construction: the crate has no clock; `host_protocol::no_answer_…` drives the two sides with unrelated ticks |
| 5.6 | Duplicate and reordered messages | Every message is idempotent (fence + digest, `host_seq`, card id); an answer that overtakes its own card is understood, a late copy of an answered card is not a new card | No state change happens twice | simulation (142 thousand repeats, 291 thousand late deliveries in 2000 seeds); `item_machine::an_answer_that_overtakes_its_card_…` |
| 5.7 | Poison tasks | `poison_after` losses while running → `poisoned`; never offered again without a person's retry. A host that restarts twice on one item gives it back as failed | A bad item cannot take the fleet down in a loop | simulation (items that crash their host every time) |
| 5.8 | Runaway cost | Per item: tokens, cents, run ticks → `failed(budget)` and `revoke`. Per fleet: a cap that stops new leases (items wait, they are not failed). The host's own budgets still apply and the master cannot raise them. Kill switch | Spending stops within one progress message of the limit | `item_machine::a_runaway_item_…`, `…fleet_cost_cap…`, `…kill_switch…` |
| 5.9 | A host that lies | A result is a digest; the master can fetch the bundle and check it. `verify: rerun` sends the item to a second, different host and succeeds only if the digests agree. The master's integration run (apply bundles in order, run the tests) stays as today. Results are not signed beyond the fleet envelope (which already proves **which member** sent them) | A lie about a deterministic verdict is caught when the item asks for it; a lie about an agent's work is caught by review and by the tests on the master, as today | `item_machine::trust_but_verify_…` |
| 5.10 | Work with outside effects (a push, a deploy) runs on a stale lease | Such steps must be staged: the host returns a bundle and the **master** applies it; or the step carries `id/fence` to the outside system as its own idempotency key | The design does not promise exactly-once for effects a host makes behind the master's back; it gives the two tools to get it | design rule; not code |
| 5.11 | Disk full | A record that cannot be written and synced has not happened: the master answers `refused` and sends nothing; the host keeps its result and repeats it. Reads still work. The core raises its disk alarm | No acknowledged result is ever lost; no lease is given that is not on disk | design rule for the slice-2 writer; the model already separates "record" from "send" |
| 5.12 | A host is updated in the middle of an item | Before an update the host says `drain`, finishes or gives back, updates, says `hello` with its new layer versions (F-UPD-32). Each lease records the layer versions it was given under; a result says what built it. An item can require versions through `tools`/`images` | No item silently spans two versions of a host | `drain` proved; the layer check is slice 6 |
| 5.13 | The ledger grows | Compaction: a new file whose first record is a snapshot of the whole state, written beside the old one, synced, renamed over it | Replay of snapshot + tail equals replay of the whole history | `ledger::a_snapshot_and_its_tail_…`; the simulation compacts at random |

---

## 6. Security

* **Scopes.** Every call goes through the core's fleet gate that exists today (`iyakki_core_api::fleet::Fleet`: `read`, `assign`, `receive`, `manage`).
  Reading status needs `fleet.read`; assigning, cancelling, pausing, plans and suggestions need `fleet.assign`; a host taking work needs `fleet.receive`;
  naming the master, removing a host, setting trust, the kill switch need `fleet.manage`.
* **Approvals per item class** (chat tools and screens alike):

  | Action | Asks? |
  |---|---|
  | `work_status`, `work_digest`, `work_watch`, `work_plan_show` | no (reads) |
  | `work_assign`, `work_plan_propose` | yes, on the master |
  | `work_plan_accept` | **hard ask** on the master (it starts many items at once) |
  | `work_cancel`, `work_pause`, `work_resume`, `work_retry`, `work_suggest` | yes, on the master |
  | `work_kill` (on) | no card: stopping is always allowed; (off) asks |
  | a command item, a shell item | a card **on the host**; shell is a hard ask every time |
  | a host takes work at all | the host's accept setting (question 6) |
  | naming or changing the master | **hard ask** on an administrator's computer |

* **A master can never grant itself an approval on a host.** There is no message that carries an approval or a capability to a host. The only message that
  moves an item out of `needs_approval` is the lease holder's own `approval_answered`, and the host agent only produces it from a local call (`approval`). The
  existing rule of `fleet_work.rs` stays word for word: "Nothing the planner sent carries an approval or a capability."
* **Secrets.** Work items, events, suggestions, results and audit lines carry vault **names**, never values. The model refuses specs and suggestions whose
  words look like a credential; the real scanner (`credguard`) runs in the core on the way out, as it does on hand-back bundles today.
* **Commands.** Typed, from an allow-list kept on the host; arguments are plain names. Shell: section 2.2.
* **Audit.** One line per state change on both ends, names only: `work.assign id kind host`, `work.lease id host fence`, `work.complete id digest`,
  `work.command id name` (never the arguments of a shell line; the card shows them to the person and the host's own shell audit keeps what it keeps today),
  `work.approval id card yes/no by`. Never a goal text, a progress text or a result.
* **Least privilege per message.** A host can only speak about leases it holds (everything else is `stale`); it cannot set its trust, its slots are capped at
  64, its words about itself are used only to decide what fits. A member that is not listed as a host gets `unknown_host`.
* **The term cannot be forged.** A master steps down when it hears a higher term, so a term must not be something a member can simply claim. The term is a
  field of the fleet's signed record (slice F-FLEET-30); the core checks a message's term against the record it holds before the model sees it. Until that
  slice exists, the term is fixed at 1 and the core drops any work message with another term. The model itself believes the term it is given, and says so.
* **A host's figures are its own words.** Cost, tokens and percent come from the host. The master's sums cannot overflow on them (proved), but a lying host
  can under-report its cost; the bill for a host's models is on that host's own accounts, and its own local budget still stops it.
* **Rate limits.** `want_min_interval` per host; `max_queue` per master; the fleet channel's own limits (frame size, connections, bad-code lockout) stay.

---

## 7. API surface (all additive; none of it built)

### 7.1 Core facet `WorkApi`

In `iyakki-core-api` (contract style: `CallContext`, `CallResult`, the open `ErrorCode`), with a fake in `iyakki-core-fake` that wraps the model's `Master`
and `HostAgent` directly (so app tests run the real rules):

```
trait WorkApi {
    // the master's side
    fn assign(&self, ctx, spec: WorkSpec) -> CallResult<WorkId>;
    fn plan_propose(&self, ctx, plan: Plan) -> CallResult<Vec<WorkId>>;
    fn plan_accept(&self, ctx, plan: &PlanId) -> CallResult<Vec<WorkId>>;
    fn plan_reject(&self, ctx, plan: &PlanId) -> CallResult<()>;
    fn cancel(&self, ctx, work: &WorkId) -> CallResult<()>;
    fn pause(&self, ctx, work: &WorkId) -> CallResult<()>;
    fn resume(&self, ctx, work: &WorkId) -> CallResult<()>;
    fn retry(&self, ctx, work: &WorkId) -> CallResult<()>;
    fn suggest(&self, ctx, s: Suggestion) -> CallResult<()>;
    fn kill(&self, ctx, on: bool) -> CallResult<()>;
    // reading (master and host)
    fn status(&self, ctx, work: &WorkId) -> CallResult<WorkStatus>;
    fn digest(&self, ctx, workspace: Option<&str>) -> CallResult<WorkDigest>;
    fn watch(&self, ctx, cursor: u64, max: usize) -> CallResult<Watch>;
    // the host's side (called by the executor inside the core, never by an app)
    fn want_work(&self, ctx, free_slots: u32) -> CallResult<()>;
    fn lease_renew(&self, ctx) -> CallResult<()>;
    fn report_progress(&self, ctx, work: &WorkId, text: &str, pct: u8, cost_cents: u64, tokens: u64) -> CallResult<()>;
    fn complete(&self, ctx, work: &WorkId, result: ResultRef) -> CallResult<()>;
    fn fail(&self, ctx, work: &WorkId, words: &str, retryable: bool) -> CallResult<()>;
    // the host's person
    fn approval(&self, seat: &LocalSeat, work: &WorkId, card: &str, approved: bool) -> CallResult<()>;
}
```

`approval` takes a `LocalSeat` (a person at this computer), like `Vault::unlock`: it cannot be reached from the network or from another member.

### 7.2 Chat tools (every state change has one, with its approval; table in section 6)

`work_status`, `work_digest`, `work_watch`, `work_assign`, `work_cancel`, `work_pause`, `work_resume`, `work_retry`, `work_suggest`, `work_plan_propose`,
`work_plan_show`, `work_plan_accept`, `work_plan_reject`, `work_kill`. Group `Machine` (with `fleet_*`). `fleet_assign` and `fleet_work` stay and become thin
callers of the same facet.

### 7.3 SDK

A `WorkPort` (list, detail, digest, watch, the changes) with the in-memory `MemWork` that wraps the model; a `WorkView` (the Work pane of the AI IDE: items by
state, the DAG drawn with the existing `featureledger_dag` layout, the card list "waits for you", cost) at the usual sizes; the Machines switcher
(`machinesview.rs`) gains a line per machine from `digest.hosts`: state, leases held of slots, what it runs. The SAMPLE pane and the shell adapter as the
component skill prescribes.

### 7.4 `iyakki dev` client

`iyakki dev work status [ID]`, `work digest`, `work watch [--since CURSOR]`, `work assign FILE.json`, `work cancel ID`, `work pause|resume ID`,
`work plan propose|accept|reject`, `work kill on|off`. Reads need the read scope; changes need a new scope `work` granted on the device.

### 7.5 What is served to the UI program

Reads only come ready-made: `digest`, `status`, `watch` pages. The UI never holds the ledger, a lease or a timer, and never talks to another member.

---

## 8. How it maps onto what exists

| Exists today | Where | Becomes |
|---|---|---|
| Pair group, signed record, group key, sealed envelope with nonce | `fleet.rs`, `fleet_hub.rs` | **Unchanged.** Work messages are one new sealed kind. The record gains two fields later (master, term; slice F-FLEET-30) |
| Heartbeat (disk, load, memory, tasks, models, battery) | `fleetview.rs` | **Stays.** `HostCaps` is made from it plus slots, tools, images, GPU, layer versions; `renew` is the lease heartbeat beside it |
| `AssignBody` and the `assign` / `assign_reply` messages | `fleetview.rs`, `fleet_hub.rs` | **Stays on the wire.** In the core it is read as a `WorkSpec` of kind `agent_task`: `id`, `title`, `goal`, `base_branch` → `inputs.branch`, `base_commit`, `rows` → `inputs.rows`, `context_digest`, `budget_tokens` → `budget.max_tokens`, `model_class` → `requires.models`, `after` → required edges |
| Accept modes `Ask` / `Never` / `Members`, the inbox | `fleetview.rs`, `fleet_hub.rs` | **Stays**: it is the host's rule for taking a lease (`Ask` = a start card, `Members` = start at once for trusted members, `Never` = decline in words) |
| Inbox / outbox states (`accepted`, `running`, `needs_you`, `paused`, `handed_back`, `failed`, `returned`, `question`, `requeued`, `declined`, `lost`) | `fleet_hub/work.rs` | **Extended by** the item states: `accepted` → `leased`; `running`; `needs_you` → `needs_approval` (a card) or a progress line (a question); `paused`; `handed_back`/`returned` → `succeeded`; `failed`; `declined` → back to `queued` for another host; `requeued`/`lost` → what a lease ending does by itself |
| `task_status`, `task_answer` | `fleet_hub/work.rs` | `task_status` → `progress` / `needs_approval`; `task_answer` (the planner answers the agent's question) → a **suggestion** |
| Hand-back bundles in 32 KiB chunks with resume, up to 512 MiB; base bundles | `fleet_hub/work.rs` | **Stays** as the transport of result bundles; `complete` names the bundle by digest (`transfer.rs` is the same bookkeeping) |
| `pick_member`, `Want`, `requeue_lost`, auto-requeue | `fleet_work.rs`, `fleettools.rs` | **Replaced by** the scheduler (`Master::eligible`, leases). `pick_member` stays as the fallback for members that do not speak work messages; `requeue_lost` becomes a report of what lease expiry did |
| `Worker` (`start`, `follow`, `finish`), `secret_in_changes` | `fleet_work.rs` | **Becomes the executor** behind the host agent: `run` → `Manager::spawn` / `resume`; `halt` → pause; `forget` → discard; the task ending → `done` / `failed`. The credential scan stays where it is, before `done` |
| `fleet_integrate` (order by `after`, integration branch, follow-ups) | `fleet_integrate.rs` | **Stays**, fed by `completed` events; `order` is `dag::validate`; a follow-up is a new item with an edge |
| Shared Context | `fleet_context.rs` | Unchanged; an item names the digest it was planned against |
| Fleet display, Machines switcher | `fleet_display.rs`, `machines*.rs` (lane fleet-core, not touched here) | Unchanged; slice 7 adds the work line per machine |
| The fleet gate `Fleet::{read, join, manage, assign, receive}` | `iyakki-core-api/src/fleet.rs` | **Reused** as the capability check of `WorkApi` |
| Task manager, `Task`, `Status`, `Budgets`; Autopilot state | `iyakki-shared/src/tasks.rs`, `iyakki-agent/src/tasks.rs`, `autopilot.rs` | **The local executor.** `Queued/Running/NeedsYou/Paused/Failed/Done/Merged/Discarded/Interrupted` are its own states and are reported upward as progress, card, completion or failure. Slice 1 moves its owner to the core |
| Feature ledger, restart card, resume modes, auto-resume switch, CLI session ids | `featureledger*.rs`, `ideledger.rs`, `extsessions.rs` | **Stays** as the person's history and as the "place" a resume continues from. `detect_restart` and the host agent's `restarted` are fed by the same boot id |
| Pending-work ledger and waker (F-AI-16) | `pending.rs` | **Stays**; gains a source kind `work` that watches an item by `watch(cursor)` and wakes the chat when it ends. This is how "I will report back" is kept for fleet work |
| Detached jobs, Keep, sign-out hooks | `jobs.rs`, `sessionend_hooks.rs` | **The executor** for `job` and `command` items on the host; the session's `keep` uses the same sign-out hook |
| Approval cards in memory with a 600 s timeout | `runs.rs` | **Extended**: for a work item the card is written to the host's record and has no timeout (section 1.2). Interactive chats unchanged |
| Hard-ask list, Hands-off, trusted developer computer | `toolpolicy.rs`, `devmode/` | **Reused**: they answer cards on the host where their person switched them on; `work_*` tools join the list as in section 6 |
| `dev shell` grants | `devmode/grants.rs`, `shellexec.rs` | **The rule** for `command: shell` |
| Layer versions | `layerrecord.rs` | `HostCaps.layers`; section 5.12 |
| Quiet hours, usage log, budgets | `notifyhub_rules.rs`, `appevent_feed.rs`, `usagelog.rs`, `iyakki-sec/policy.rs` | The core works out "quiet now" and tells the master; cost in `progress` comes from the usage log |
| `iyakki-ledger` (hash-chained replay log of a run) | `crates/iyakki-ledger` | **Not used** for the work ledger (another purpose). Chaining the work ledger's lines by hash for tamper evidence is a possible later step |
| F-FLEET-18 "fleet jobs", F-K8S-32 developer namespace | rows | F-FLEET-18 is delivered by slices 2 and 3 with kind `job` |

**Migration, in the order that keeps everything working**

1. Slice 1 adds the local work ledger beside the task manager: tasks are *mirrored* into items first (read-only digest and watch), then the manager is moved
   behind the executor requests. `fleet_work.rs` is not touched.
2. Slice 2 makes `fleet_assign` create an item and a lease in the master's ledger and still send today's `assign`; `task_status` and `handback` close the lease.
   Old and new members interoperate; the fleet tests of today stay green unchanged.
3. Slice 3 adds the work messages for members that say `hello`; `pick_member` is used only for the others.
4. Nothing is removed until a release line has shipped with both; then `requeue_lost` and the inbox states are parked as views over the ledger.

---

## 9. Slices, rows, cost

Each slice is test first, ends with a chat tool for what it adds, and keeps the fleet and IDE tests of today green. "Days" are lane-days of one agent lane with
the lead's review; they are estimates, and slice 1 is the least certain.

| # | Slice | Row | What you get | Cost | Depends on |
|---|---|---|---|---|---|
| 0 | The model (this lane) | F-FLEET-24 (partial 100/50) | The rules as a pure crate, the ledger format, the simulation | done | |
| 1 | Background session: status and digest | F-IDE-92, F-IDE-93 | Work survives a closed or restarted screen program; `work_digest`, `work_status`, `work_watch` on one computer; cards that wait | 3 to 4 days | the task manager on the core side of the UI split |
| 2 | Assign, progress, complete with leases | F-FLEET-25 | The master's ledger file with fsync; `fleet_assign` through it; old `assign` / `handback` as lease messages; restart of the master proved on a real file | 2 days | slice 0 |
| 3 | Pull: `want_work` | F-FLEET-26 | Hungry hosts; fairness; stealing; fleet jobs (F-FLEET-18) | 1 to 1.5 days | slice 2, question 6 |
| 4 | DAG and plans | F-FLEET-27 | Edges, plans proposed and accepted, the planner's `task_plan` as a plan | 1.5 days | slice 2 |
| 5 | Suggestions and commands | F-FLEET-28 | Advice; the command allow-list on each host; shell with its card | 1.5 days | slice 2 |
| 6 | Budgets, quiet hours, kill switch, drain before update | F-FLEET-29 | The limits end to end | 1 day | slice 2 |
| 7 | Screens and the client | F-SDK-9995, F-DEV-20 | Work pane in the AI IDE, work line in the Machines switcher, `iyakki dev work` | 2 days | slices 1 to 4 |
| later | Master named in the fleet record, hand-over, standby snapshot | F-FLEET-30 | Questions 1 and 2 | 1.5 days | owner answers |
| later | A real run on two machines (push, pull, pull the cable, restart the master) | part of each row's Manual | Test above 50 | half a day and the owner's machines | slices 2 and 3 |

### Slice 1 as built (2026-12-05)

* **The service**: `crates/iyakki-agent/src/work_ledger.rs`, `WorkLedger`, one per person (their own home, `.data/ide/work/`, so an encrypted home keeps it
  encrypted). It owns a model `Master` and a `HostAgent` (host id `local`), writes the model's own ledger lines to `work.ledger` with `fsync` before it returns
  (`LedgerFile`: open, cut a torn tail, append, rewrite as a snapshot), keeps the host's record in `work-host.json` and what the person chose (Keep sessions, why an
  item was paused, the durable-card switch) in `work-side.json`. Leases of the one computer never run out by a timer (there is no cable to pull).
* **Mirror, not move (migration step 1)**: `tasks::Manager` still runs the work in the program that opens the workspace. `work_mirror.rs` turns each task into a
  snapshot (`work_sync` in `pump` and `list`); queued tasks are items that are paused so nobody leases them; a running task is leased to `local` and started.
  A ledger failure is audited and never touches a task. **What is NOT done**: in the UI split `tasks_facet` is a served object, so `open_for` and the manager already run
  in the core process, but there is one manager per UI connection (opened and closed with the screen's session; the workers hold their own clones, so a crash of the
  UI program does not stop a running task by itself, while a reconnect opens a second manager over the same folder and marks the first one's tasks interrupted). I did
  not trace every place the IDE calls `shutdown`. A core-owned manager per workspace that outlives the connection, with the ledger's `run`, `halt`, `forget`, `ask` as
  its requests, is the rest of F-IDE-92 (planned row F-IDE-94). What survives today is the ledger, the digest, the Keep rule and the resume path.
* **After a core restart**: `open` replays the file (a torn last line is cut, damage anywhere else refuses to open). Items that were running are `Suspended` on the host
  until the lease is confirmed; the executor is asked to resume (`ManagerExec` -> `Manager::resume`, which continues from the saved place or the CLI session id,
  F-IDE-81) only where the person's automatic-resume setting (F-IDE-80) is on; otherwise the item waits on the restart card and is given back after 10 minutes.
* **Cards**: today's behaviour is unchanged by default (a card that lived in memory does not survive a restart; the item is given back in words). With the
  durable-card switch on (`work_cards_set`, asks, OFF until the owner says yes) the card is kept on disk, the item stays `needs_approval` and the executor is asked to
  show it again. No timer and no master call answers it (proved: ten days later it still waits).
* **Sign-out** (`sessionend_hooks`, kind `work-ledger`): a session marked Keep (`work_keep_set`, asks, default off) goes on for work that needs no secret and no card;
  every other item is paused and the words are kept (`paused_why`); a card keeps waiting; an encrypted home pauses everything with "home is locked". At the next
  sign-in (`Services::on_login`) what was paused goes on by the saved place.
* **Reading**: facet `WorkApi` (`iyakki-agent-api::facets_work`): `digest`, `status`, `watch`, `keep`, `set_keep`, `durable_cards`, `set_durable_cards`; served to the UI
  program as `CoreWork` (`iyakki-ui-rpc::served_work`, acts for the connection's account, a change comes with `confirmed`); chat tools `work_digest`,
  `work_status`, `work_watch` (free), `work_keep_set`, `work_cards_set` (ask); the AI IDE's Features tab shows the compact line `Background: 2 running, 1 waiting for you`
  (`iyakki-ui-sdk::workview::BackgroundView` over `WorkPort`, in-memory `MemWork`).
* **Not in this slice**: the pending-work source `work` of F-AI-16, the line in the top bar, the full Work pane (slice 7), assign/cancel/plan, the fleet.
* **The rest of slice 1 (2026-12-06, F-IDE-94, F-IDE-95)**: the core now owns one task manager per person and workspace folder (`work_hub.rs`), a screen attaches
  and detaches, several workspaces run at once under a cap for the computer, each manager is the executor of its own session's items, and the manager reports the
  verdict of a card (KI-4060 and KI-4061 are fixed). The decisions and what is still open are in `docs/development/IDE-BACKGROUND-CORE-DESIGN.md`.

### Hosts, schedules, the runner and the update seam as built (2026-12-06, lane alpha.14/lane-plan-fleet)

* **The real job runner** (F-FLEET-31): `fleet_job_kube.rs`, `KubeJobRunner` over `KubeAccess` (a seam that hands out a `devmode::kubedev::KubeRunner`). `start` checks the planner's Job manifest with `kubecheck::check` and creates it (`create_only`) in `dev-<computer>`; `poll` reads the Job status (succeeded, failed, a past deadline in words, a vanished Job as a failure); `log` reads the last 400 lines once, keeps them for a repeat and deletes the finished Job; `stop` deletes it. Only handles of the shape `fleet-<dns label>` reach the cluster. Tested over an in-memory cluster only. Not built: the `KubeAccess` over the device's services at start-up and the source delivery (F-FLEET-41).
* **What a host says** (F-FLEET-37): `fleet_machine.rs`, `MachineFacts::read` (processors and memory through `Os::sysinfo`, never a file of its own), `apply` into `HostCaps` (lists cleaned to what the master's check accepts: one bad name would refuse the whole hello), `layer_words` (`layer=version` from the layer record of F-UPD-32). `Hub::set_work_facts` is asked each time a host role starts; a job runner adds its images and GPU. The master keeps them (`Hub::work_host_caps`). The bytes of a job log do not travel yet (F-FLEET-39).
* **Schedules** (F-FLEET-35): `fleet_hub/work_schedule.rs`. A window like `mon-fri 22:00-06:30` (a window belongs to the day it starts on) switches the master's quiet hours on and off at its edges, and a host's own window makes it drain and take work again. Only edges act, so a hand switch is not overruled; a drain a person started is never ended by the schedule. Kept in `fleet/work/schedule.json`; the local clock is a closure (`Hub::set_work_wall`, minutes since Sunday 00:00); the timer calls `work_schedule_step`. Chat: `work_limits` set with `schedule`, `schedule_rule`, `host_schedule` (asks, hard ask like the other limits).
* **The update seam** (F-FLEET-36): `devmode::centre::UpdateDrain` (`begin`, `release`), `Centre::with_drain`; `install` drains before writing, refuses in words while items run, releases when the install fails and keeps the drain until `release_drain` after the restart. `Hub` implements it with the existing `work_drain_for_update` and `work_drain_release`. The hello carries the layer versions (F-FLEET-37 words). Not built: results recording the versions (F-FLEET-40) and attaching the hub to the Centre the real flow builds (F-FLEET-41).
* **Plans from `task_plan`** (F-FLEET-34): `tasktools::PlanSink`, `TaskTools::with_plan_sink`; while the sink says this computer is a work master, `task_plan` offers the steps as a proposed plan (id from the steps, so twice is once) and starts no local task. The hub is the sink; attaching it where the lead's tools are wrapped is F-FLEET-41.


Total for slices 1 to 7: about 11 to 14 lane-days. Value comes early: slice 1 alone answers the first half of the owner's question on one computer.

---

## 10. What is proved, and how to run it

Crate `crates/iyakki-work-model` (dependencies: `serde`, `serde_json`; no file, socket, clock or OS call; one seeded generator in `sim`).

| File | Tests | What they prove |
|---|---|---|
| `tests/item_machine.rs` | 26 | The item states, leases and fences, idempotent assign and complete, retries, poison, cards, cancel, pause, deadline, budgets, kill switch, quiet hours, decline, progress and watch, verify, commands, suggestions, host states, versions |
| `tests/dag.rs` | 7 | Cycle refusal with the path, order, 500 random DAGs and 500 random cycles, fan-out and fan-in, partial failure, cancellation, plans |
| `tests/scheduler.rs` | 9 | What fits, slots, priority and arrival, the starvation bound, 300 random queues against the ranked list, pin and push, the lost offer, stealing, back-pressure |
| `tests/ledger.rs` | 6 | The text format, every cut point of a torn last line, damage in the middle, snapshots, a restart at every prefix of a run, hand-over and stepping down |
| `tests/host_protocol.rs` | 9 | The host agent against the real master: pull, run, report, repeats, self-stop, reboot, term, allow-list, cards, pause, revoke, drain |
| `tests/transfer.rs` | 2 | Chunks, resume, limits, digest check |
| `tests/sim.rs` | 7 (+1 long, ignored) | The simulation, and that its checker catches each kind of forged history |
| `tests/api_examples.rs` | 2 | Every JSON example of the API document parses as its type; the document lists every code, state, reason, record kind and default |

The simulation (`src/sim.rs`): one master, 1 to 5 hosts, 4 to 29 items with random edges, needs, pins, deadlines, budgets, cards, commands and natures (flaky,
broken, poisonous); messages lost (up to 20 %), repeated (up to 15 %), delayed out of order (up to 30 %); hosts crash and return; the master restarts from the
**text** of its ledger, sometimes with a torn last line, sometimes losing the record of the message it was handling; partitions; a person who cancels, pauses,
retries, flips quiet hours and the kill switch, changes trust, compacts the ledger and repeats assigns. After **every message the master handles** it checks:

1. no item is completed twice, and never under a fence that is not its current lease's;
2. no lease message is accepted with a stale fence; fences only rise;
3. at most one lease per item; never more leases than a host has slots;
4. an item is leased only when its edges allow it; a final item never moves (except by a person's retry);
5. the master's state equals the state its ledger replays to, at every step, and through the text form at the end;
6. new leases are exactly the top of the ranked list for the host that asked;
7. after the faults stop, every item ends: final, or blocked with a reason behind something that cannot move by itself.

Run of 2026-12-05 on the build host, 2000 seeds in 65 s and, on a busier host, 104 s (debug build): 904 thousand steps, 32,770 items, 2.16 million messages delivered, 269 thousand lost,
142 thousand repeated, 291 thousand late, 7245 host crashes, 2995 master restarts (2242 with a torn or lost record), 3099 partitions, 69,694 stale messages
refused, 66,053 duplicates absorbed, 1213 items stolen, 3591 approvals. Items ended: 11,418 succeeded, 9274 blocked with a reason, 5708 cancelled, 4100
failed, 1261 expired, 1009 poisoned. The same seed gives the same ledger, byte for byte.

The long sweep (the ignored test, seeds 2000 to 21,999, 11.5 minutes): 20,000 more runs, 8.9 million steps, 328,284 items, 21.1 million messages delivered, 2.66
million lost, 1.35 million repeated, 66,726 host crashes, 29,411 master restarts, no broken invariant. (It ran just before the last small hardening of the
sums against overflow, which changes no behaviour the simulation reaches; the 2000-seed run above is from the final code.)

**What the simulation found while it was written** (both fixed, both with a unit test):

* An approval answer could overtake its own card on the network; the late card then put a running item back into `needs_approval` for ever. Fix: the answer
  names its card; an answered card is never a new card.
* A lost "I take work again" left a host `draining` for ever in the master's eyes, and items only that host could take stayed queued. Fix: asking for work ends
  draining.

**Limits of the proof, said plainly**

* It is a model. The real channel, the real file with `fsync`, the real task manager and the real cards are slices 1 to 7. Test level of the row is 50, not more.
* Invariant 4's "did the upstream end, and how" and invariant 5 use a second copy of the state built from the records by the same `apply` code; leases, fences,
  completions and slots are tracked by separate code in the checker.
* "No starvation" is proved as a bound for the ranking rule and by "everything ends when faults stop", not as a bound under endless faults (no system can
  promise that).
* Split-brain (5.4) is proved for one ledger handed over; two masters each with hosts on its side is described, not simulated.

Commands: `cargo test -p iyakki-work-model` (through `dist/buildhost/rcargo WORKTREE` on this project's hosts); the long sweep:
`cargo test -p iyakki-work-model --test sim -- --ignored`; other seeds: `IYAKKI_WORK_SIM_FROM=K IYAKKI_WORK_SIM_SEEDS=N`.

---

## 11. Sequence diagrams

### 11.1 Pull: a hungry host takes an item and finishes it

```
 HOST h1                                MASTER (term 1)                         LEDGER
   | -- hello(caps, versions 1..1) ------> |                                     host_seen h1
   | <------------- welcome(term 1, v1) -- |
   | -- want_work(free 2, caps) ----------> | rank what h1 may take               leased w7 h1 (1,12)
   | <-- offer[ w7 fence (1,12) ttl 30 ] -- |   (record synced, then sent)
   | -- start(w7,(1,12)) -----------------> |                                     run_started w7
   | <------ ack(start, accepted) --------- |
   |    ...works...
   | -- progress(w7,(1,12), seq 1, 40%) --> |                                     progress w7
   | -- renew[ (w7,(1,12)) ] -------------> | timer of w7 re-armed
   | <-- renew_ack live[ w7 continue ] ---- |
   | -- complete(w7,(1,12), sha256:ab..) -> |                                     completed w7
   | <------ ack(complete, accepted) ------ |   dependents of w7 become queued
   |    (answer lost? the host repeats:)
   | -- complete(w7,(1,12), sha256:ab..) -> | same lease, same digest: nothing written
   | <------ ack(complete, duplicate) ----- |
```

### 11.2 Push: an item pinned to a host

```
 PERSON at master        MASTER                                  HOST h2
   | assign(w3, pin h2) --> | enqueued w3
   |                        | (timer) h2 is up and has a free slot: leased w3 h2 (1,13)
   |                        | -- offer[ w3 (1,13) ] ---------------> |
   |                        | <-------------- start(w3,(1,13)) ----- |
   |                        |   ... as above
   |  (h2's person set accept = ask: h2 shows a start card first; w3 is needs_approval until that person says yes)
```

### 11.3 A host is cut off, the item is re-leased, the stale result is refused

```
 HOST h1                  MASTER                                   HOST h2
   | running w7 (1,12)       |
   X  network cut            | no renew for 30 ticks: lease_ended w7 (1,12) expired, lost 1
   | (own ticks > ttl:       | <------------------- want_work ------- |
   |  h1 halts by itself)    | leased w7 h2 (1,19)
   |                         | -- offer[ w7 (1,19) ] ---------------> |
   |  network back           | <------------- start, ..., complete -- |   completed w7 under (1,19)
   | -- complete(w7,(1,12)) -> | (1,12) is not w7's lease: nothing written
   | <-- ack(complete, stale) - |
   | forgets w7's work
```

### 11.4 The master restarts

```
 HOST h1                         MASTER process A        disk            MASTER process B
   | running w7 (1,12)              | ...                  ledger: ... leased w7, run_started w7
   | -- complete(w7,(1,12)) ------> | append "completed w7"  X power cut before fsync
   |   (no answer)                                          last line torn
   |                                                        read: torn line dropped; state = w7 running under (1,12)
   |                                                        master_started (same term 1); every lease timer = now + ttl
   | -- renew[ w7 (1,12) ] ---------------------------------------------> | still yours
   | <--------------------------------------------- renew_ack live ------ |
   | -- complete(w7,(1,12)) (repeat) -----------------------------------> | completed w7 (synced)
   | <--------------------------------------------- ack(accepted) ------- |
```

### 11.5 A card with nobody signed in

```
 HOST h1 (nobody signed in)                 MASTER                         PERSON at master
   | running w9: the agent wants to run `cargo publish`
   | card c1 written to the host's record
   | -- needs_approval(w9, fence, c1) ------> | w9 needs_approval            digest: "1 waits for a person on h1"
   | -- renew ... (for hours) --------------> | lease kept; run clock stopped
   |                                          | <---- suggest(w9, "approve it") -- |   advice only: nothing changes
   |                                          | (no call exists that answers c1 from here)
   |  the host's person signs in; the card is shown again; yes
   | -- approval_answered(w9, fence, c1, yes) -> | w9 running
   | <-------- ack(approval, accepted) ------ |
```

### 11.6 A planned hand-over of the master role

```
 OLD MASTER m1 (term 1)                    NEW MASTER m2                        HOSTS
   | administrator: "m2 is the master now" (hard ask; the fleet record gets master m2, term 2)
   | stops leasing; sends its ledger (a snapshot) ---> | replay; master_started term 2
   |                                                   | -- any message, term 2 ----------> | adopt term 2
   | <-------------- a host's message with term 2 ---- |                                    |
   | deposed(by 2): refuses every change               | honours the leases in the ledger;  |
   |                                                   | new leases get fences (2, n) > all (1, *)
```

### Slices 4 and 6 as built (2026-12-06, lane alpha.14/lane-fleet-dag-limits)

* **Plans** (F-FLEET-27): `Plan::from_steps` draws a plan from a planner's steps (required, optional, on-failure edges; item `n` of plan `p` is `p-n`); `Master::plan_status`, `Master::explain` and the plans line of the digest say in words what a plan and a blocked item are doing. Hub: `work_plan_propose/show/accept/reject`. Tools: `work_plan_propose` (never asks), `work_plan_show`, `work_plan_accept` (asks, Auto never approves), `work_plan_reject`.
* **Limits** (F-FLEET-29): `Master::set_fleet_cap` (kept in the ledger), `Master::set_quiet_with(on, QuietRule::{Finish, PauseRunning})`, `Master::limits_words` (also in the digest). Kill switch: `Hub::work_kill`, free to switch on, audited with the lease count, asks to switch off. Tools: `work_kill`, `work_limits`, `work_drain`.
* **Update hook**: the update flow calls `Hub::work_drain_for_update`, waits until `DrainState::ready`, and calls `Hub::work_drain_release` afterwards. The update centre now asks through the `UpdateDrain` seam (see the next section); the call site in the real update flow is F-FLEET-41.
