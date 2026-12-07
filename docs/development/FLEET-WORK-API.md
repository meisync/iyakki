# Fleet work: the API (version 1, 2026-12-05)

The why is in `docs/development/FLEET-WORK-DESIGN.md`. This file is the reference: every type, message, field, error code and limit, with examples.

* The types are Rust in `crates/iyakki-work-model` (serde). JSON is the wire and ledger form.
* **Every JSON example below that follows an `example:` marker is parsed by a test** (`iyakki-work-model::api_examples::every_example_in_the_api_document_parses`),
  so the examples cannot drift from the types.
* Status: the model is built and tested (2026-12-06: fairness between hungry hosts, section 4; the `job` kind, section 2.2; `fleet_assign` through the master). Slice 1 (2026-12-05) added the core's local work ledger, the reading facet (`digest`, `status`, `watch`; sections 6 and 7
  here are what it serves, rendered as `WorkDigestView` / `WorkStatusView` / `WorkWatchView` with the same names and numbers), the chat tools and the Background line.
  **No real fleet channel exists yet**; section 9 lists what is specified here but not in the model.

Conventions: names are 1 to N bytes of ASCII letters, digits and `. _ / - :`; text is UTF-8 without control characters except a line break; a tick is one step
of the sender's own steady counter (the core: one second) and is never compared between machines; `0` in a limit field means "no limit of this kind".

---

## 1. Identifiers

| Type | JSON | Rule |
|---|---|---|
| `WorkId` | string | name, at most 64 bytes; unique in the fleet; never reused |
| `IdemKey` | string | name, at most 64 bytes; the maker's "same request" key |
| `HostId` | string | name, at most 64 bytes (the member's id in the fleet record) |
| `PlanId` | string | name, at most 64 bytes |
| `Digest` | string | `sha256:` and 64 lowercase hex digits |
| `Fence` | `{"term": u32, "n": u64}` | ordered by `term`, then `n`; every new lease gets a larger one |
| `Tick` | u64 | the caller's own steady counter |

## 2. The work item

<!-- example: WorkSpec -->
```json
{
  "id": "split-vault-7",
  "idem_key": "board:F-SDK-9400:attempt-1",
  "kind": "agent_task",
  "title": "Move the vault tree page to the SDK",
  "goal": "Move the page, keep the tests green, hand back a branch.",
  "inputs": {
    "workspace": "iyakki-src",
    "base_commit": "4aa4e1953",
    "branch": "release/alpha.14",
    "files": ["crates/iyakki-app-settings-account/src/lib.rs"],
    "rows": ["F-SDK-9400"],
    "context_digest": "c0ffee11",
    "bundle": "sha256:1111111111111111111111111111111111111111111111111111111111111111",
    "vault_names": ["gitea"]
  },
  "requires": { "cpus": 4, "mem_mb": 8000, "gpu": false, "images": [], "tools": ["cargo"], "models": ["large"], "trust": "trusted" },
  "priority": 120,
  "deadline_ticks": 86400,
  "retry": { "max_attempts": 3, "backoff_ticks": 5, "poison_after": 3 },
  "budget": { "max_run_ticks": 7200, "max_tokens": 2000000, "max_cost_cents": 500 },
  "deps": [ { "on": "split-vault-6", "kind": "required" }, { "on": "lint-pass", "kind": "optional" } ],
  "approval": "host_decides",
  "verify": "none",
  "ignore_quiet": false
}
```

| Field | Type | Default | Limit / rule |
|---|---|---|---|
| `id` | WorkId | required | |
| `idem_key` | IdemKey | required | the same key with the same content is the same item; with other content: `idem_conflict` |
| `kind` | `agent_task` \| `job` \| `command` \| `review` \| `plan` | `agent_task` | `command` needs `command`; no other kind may carry one |
| `title` | text | required | one line, 1 to 120 bytes |
| `goal` | text | empty | at most 4000 bytes; refused if it looks like a credential |
| `inputs.workspace`, `.base_commit`, `.branch`, `.context_digest` | name | empty | at most 128 bytes each |
| `inputs.files`, `.rows`, `.vault_names` | list of names | empty | at most 64 entries of at most 128 bytes |
| `inputs.bundle` | Digest | none | a bundle the host must hold before it starts |
| `requires.cpus`, `.mem_mb`, `.gpu` | u32, u64, bool | 0, 0, false | compared with the host's own words |
| `requires.images`, `.tools`, `.models` | list of names | empty | the host must list every one |
| `requires.trust` | `member` \| `trusted` \| `dev_computer` | `member` | compared with the **master's** record of the host |
| `priority` | u8 | 0 | 255 first |
| `deadline_ticks` | u64 | 0 | from the assign; then `expired` |
| `retry.max_attempts` | u32 | 3 | at least 1 |
| `retry.backoff_ticks` | u64 | 5 | wait `backoff × attempts` before the next run |
| `retry.poison_after` | u32 | 3 | at least 1; losses of the host while running before `poisoned` |
| `budget.max_run_ticks`, `.max_tokens`, `.max_cost_cents` | u64 | 0 | passing one: `failed(budget)` |
| `deps[].on`, `.kind` | WorkId, `required` \| `optional` \| `on_failure` | `required` | at most 64 edges; no edge to itself |
| `approval` | `host_decides` \| `always_ask` | `host_decides` | a `shell` command must be `always_ask` (else `needs_grant`) |
| `verify` | `none` \| `rerun` | `none` | |
| `command` | Command | none | section 2.1 |
| `job` | JobParams | none | kind `job` only (and a job needs it): section 2.2 |
| `pin` | HostId | none | push: only this host |
| `ignore_quiet` | bool | false | may be leased in quiet hours |

### 2.1 Commands

Tagged by `name`. Arguments are names (at most 128 bytes) and may not start with `-`.

<!-- example: Command -->
```json
{ "name": "run_tests", "profile": "quick" }
```
<!-- example: Command -->
```json
{ "name": "git_fetch", "remote": "origin", "branch": "release/alpha.14" }
```
<!-- example: Command -->
```json
{ "name": "shell", "line": "df -h /var/lib/iyakki" }
```

| `name` | Fields | Rule |
|---|---|---|
| `run_tests` | `profile` | |
| `build` | `target` | |
| `git_fetch` | `remote`, `branch` | a remote the workspace already has |
| `collect_logs` | `lines` | 1 to 400 |
| `layer_versions` | | |
| `shell` | `line` | one line, at most 8 KiB; never on an allow-list; the host must have fleet shell lines switched on, and the line asks on the host every time |

The host's allow-list is `HostPolicy { allowed: [names], shell_scope: bool }`, kept on the host. A command the host will not run is declined in words
(`not_allowed`, `needs_grant`).

### 2.2 Jobs

A `job` item is a build or a test in a container of the host's own developer namespace (the fleet jobs of F-FLEET-18, now a kind of the master's ledger).
It carries `job`:

| Field | Rule |
|---|---|
| `kind` | `build` or `test` |
| `image` | letters, digits and `. _ / - : @`, at most 200, no leading dash |
| `command` | 1 to 32 arguments of at most 512 bytes, a list (never a shell line), no control characters, nothing that looks like a credential |
| `cpu_m`, `mem_mb`, `timeout_s` | 100 to 32000 thousandths of a processor, 256 to 262144 MB, 1 to 21600 seconds |
| `gpu`, `source` | a flag; a commit or branch name of at most 64 plain characters |

The host's own quota (jobs at once, processors, memory, time) judges the job, and **a card asks the person on the host every time**: the host adds
`approval: always_ask` to a job lease whatever its accept setting, a trusted master or the trusted developer switch included. The host lists the tool
`job-runner` in `caps.tools` when it has a runner; a job item made by `fleet_assign` requires it. The result is `{digest, size, summary}` where `digest`
names the log (`sha256:` of the whole log), `size` is its length and `summary` is `done (exit 0, log 36 bytes)` and, if the log held something that looks
like a credential, `; log withheld: ...`. A non-zero exit is `fail(retryable: false)` with `the job ended with exit N`. The end of the log itself travels
by digest in chunks (section 7 of the design); that transfer is not wired yet, so the master has the hash and the size, not the bytes.

### 2.3 Plans and suggestions

<!-- example: Plan -->
```json
{
  "id": "plan-split-vault",
  "title": "Split the vault page in three steps",
  "items": [
    { "id": "sv-1", "idem_key": "sv-1", "title": "Model crate" },
    { "id": "sv-2", "idem_key": "sv-2", "title": "SDK view", "deps": [ { "on": "sv-1" } ] },
    { "id": "sv-3", "idem_key": "sv-3", "title": "Clean up if the view failed", "deps": [ { "on": "sv-2", "kind": "on_failure" } ] }
  ]
}
```

A plan has 1 to 256 items. `plan_propose` answers with the order the items could run in and makes no item; `plan_accept` makes them all in one record.

<!-- example: Suggestion -->
```json
{ "id": "s-41", "about": "sv-2", "text": "The golden files changed on purpose: bless them instead of editing the test." }
```

A suggestion: `id` a name, `text` 1 to 2000 bytes, at most 16 per item, refused if it looks like a credential. Repeating one (same id) changes nothing.

## 3. Hosts

<!-- example: HostCaps -->
```json
{ "slots": 2, "cpus": 16, "mem_mb": 16000, "gpu": true, "images": ["rust:1.99"], "tools": ["cargo", "kubectl", "claude-code"], "models": ["large", "vision"], "layers": ["core=0.1.0-alpha.14", "apps=0.1.0-alpha.14"] }
```

`slots` is required (0 to 64); the lists hold at most 64 names. These are the host's own words and decide only what fits. Trust is not among them.

Host states: `up`, `busy` (worked out: up with no free slot), `draining`, `silent`, `gone`.

## 4. Messages from a host

Every message is `{ "term": <the master term the host believes>, "host": <its id>, "msg": { "kind": ..., ... } }`.

<!-- example: FromHost -->
```json
{ "term": 1, "host": "h1", "msg": { "kind": "hello", "caps": { "slots": 2, "cpus": 8, "mem_mb": 16000 }, "versions": [1, 1] } }
```
<!-- example: FromHost -->
```json
{ "term": 1, "host": "h1", "msg": { "kind": "want_work", "free_slots": 2, "caps": { "slots": 2, "cpus": 8, "mem_mb": 16000 } } }
```
<!-- example: FromHost -->
```json
{ "term": 1, "host": "h1", "msg": { "kind": "start", "work": "w7", "fence": { "term": 1, "n": 12 } } }
```
<!-- example: FromHost -->
```json
{ "term": 1, "host": "h1", "msg": { "kind": "renew", "leases": [ ["w7", { "term": 1, "n": 12 }], ["w9", { "term": 1, "n": 14 }] ] } }
```
<!-- example: FromHost -->
```json
{ "term": 1, "host": "h1", "msg": { "kind": "progress", "work": "w7", "fence": { "term": 1, "n": 12 }, "host_seq": 3, "text": "42 of 96 tests run", "pct": 40, "cost_cents": 12, "tokens": 48000 } }
```
<!-- example: FromHost -->
```json
{ "term": 1, "host": "h1", "msg": { "kind": "needs_approval", "work": "w9", "fence": { "term": 1, "n": 14 }, "card": { "id": "c-3", "summary": "run cargo publish" } } }
```
<!-- example: FromHost -->
```json
{ "term": 1, "host": "h1", "msg": { "kind": "approval_answered", "work": "w9", "fence": { "term": 1, "n": 14 }, "card": "c-3", "approved": true } }
```
<!-- example: FromHost -->
```json
{ "term": 1, "host": "h1", "msg": { "kind": "complete", "work": "w7", "fence": { "term": 1, "n": 12 }, "result": { "digest": "sha256:abababababababababababababababababababababababababababababababab", "size": 48213, "summary": "96 passed, 0 failed" } } }
```
<!-- example: FromHost -->
```json
{ "term": 1, "host": "h1", "msg": { "kind": "fail", "work": "w7", "fence": { "term": 1, "n": 12 }, "words": "the build ran out of disk", "retryable": true } }
```
<!-- example: FromHost -->
```json
{ "term": 1, "host": "h1", "msg": { "kind": "decline", "work": "w8", "fence": { "term": 1, "n": 13 }, "words": "this computer does not run the command build for other members" } }
```
<!-- example: FromHost -->
```json
{ "term": 1, "host": "h1", "msg": { "kind": "drain", "on": true } }
```
<!-- example: FromHost -->
```json
{ "term": 1, "host": "h1", "msg": { "kind": "log_chunk", "work": "w7", "fence": { "term": 1, "n": 12 }, "digest": "sha256:abababababababababababababababababababababababababababababababab", "size": 48213, "chunk": 8192, "index": 0, "data": "6c696e6531" } }
```

| `kind` | Fields | The master does | Answer | Safe to repeat because |
|---|---|---|---|---|
| `hello` | `caps`, `versions: [lowest, highest]` | lists the host as `up` | `welcome`, or `refused(version_mismatch / too_large / bad_request)` | the same hello writes nothing |
| `want_work` | `free_slots`, `caps` | re-offers the host's unstarted leases, grants new ones (see Fairness below) | `offer` | re-offers carry the same fence |
| `start` | `work`, `fence` | `leased` → `running` | `ack(start)` | a second one is `duplicate` |
| `renew` | `leases: [[work, fence]]` | re-arms each live lease's timer | `renew_ack` | |
| `progress` | `work`, `fence`, `host_seq`, `text`, `pct`, `cost_cents`, `tokens` | stores the newest; checks the item's budget | none; `revoke` if the lease is stale or the budget is passed | `host_seq` must rise; totals, not deltas |
| `needs_approval` | `work`, `fence`, `card: {id, summary}` | `running` → `needs_approval` | none; `revoke` if stale | an answered card id is ignored |
| `approval_answered` | `work`, `fence`, `card` (its id), `approved` | yes: back to `running`; no: `failed(denied)` | `ack(approval)` | an answered card id is `duplicate` |
| `complete` | `work`, `fence`, `result: {digest, size, summary}` | `succeeded` (or the first vote of `verify: rerun`) | `ack(complete)` | same fence and digest: `duplicate` |
| `fail` | `work`, `fence`, `words`, `retryable` | requeue after backoff, or `failed` | `ack(fail)` | the fence is not current the second time: `stale` |
| `decline` | `work`, `fence`, `words` | back to the queue; never this host again | `ack(decline)` | as `fail` |
| `advise` | `work`, `fence`, `id`, `text` | recorded as a suggestion `<host>:<id>` (F-FLEET-28); changes no state; a credential is refused; an old fence is `stale` | `ack(advise)` | best effort: not repeated by the host |
| `drain` | `on` | host `draining` / `up` | none | asking for work also ends draining |
| `log_chunk` | `work`, `fence`, `digest`, `size`, `chunk`, `index`, `data` (hex) | after the `complete` was accepted: keeps chunk `index` of the log of a job item, only from the host that completed it, only for the digest and size the result named, at most 128 KiB; when the chunks are whole and their SHA-256 is the digest the log is kept beside the item. Nothing enters the ledger. A log the host found to hold a credential is never sent | `log_have` (`next`: the first chunk the master lacks; none: it has the whole log) or `refused` | a chunk that is there is not stored twice |

Limits: `text` is cut to 2000 bytes by the host and to `max_text` (512) by the master; `words` to 400 bytes; `summary` at most 400 bytes; a card id is a name of
at most 128 bytes and its summary one line of at most 120 bytes.

A host the master does not list (never said hello, or `gone`) gets `refused(unknown_host)` for `want_work` and `drain`, `stale` for everything about a lease,
and must say `hello` again.

**Fairness between hungry hosts.** A host that asks and gets less than it asked for is *hungry since* that ask. When another host asks, the items that
hosts which have been hungry longer (and asked within `steal_after` ticks, so they are still there) would be given by their own ask are left for them; the
asker takes the rest. A host that stopped asking loses its claim after `steal_after` ticks, so nobody waits for a host that is gone, and with `steal_after`
0 there are no claims. Priority still orders the items; waiting longer orders the hosts. An item a hungry host was given and never started is taken by
another hungry host after `steal_after` ticks under a higher fence (stealing), and the late `start` of the first one is `stale`.

## 5. Messages from the master

Every message carries `term`.

<!-- example: MasterMsg -->
```json
{ "kind": "welcome", "term": 1, "version": 1 }
```
<!-- example: MasterMsg -->
```json
{ "kind": "offer", "term": 1, "retry_after": 0, "leases": [ { "work": "w7", "fence": { "term": 1, "n": 12 }, "ttl": 30, "spec": { "id": "w7", "idem_key": "w7", "title": "Run the quick tests", "kind": "command", "command": { "name": "run_tests", "profile": "quick" } } } ] }
```
<!-- example: MasterMsg -->
```json
{ "kind": "renew_ack", "term": 1, "live": [ ["w7", { "term": 1, "n": 12 }, "continue"], ["w9", { "term": 1, "n": 14 }, "pause"] ], "stale": [ ["w3", { "term": 1, "n": 4 }] ], "suggestions": [ { "id": "s-41", "about": "w7", "text": "Try the smaller test set first." } ] }
```
<!-- example: MasterMsg -->
```json
{ "kind": "ack", "term": 1, "of": "complete", "work": "w7", "fence": { "term": 1, "n": 12 }, "verdict": "accepted" }
```
<!-- example: MasterMsg -->
```json
{ "kind": "revoke", "term": 1, "work": "w7", "fence": { "term": 1, "n": 12 } }
```
<!-- example: MasterMsg -->
```json
{ "kind": "refused", "term": 1, "error": { "code": "unknown_host", "words": "this master does not know that host: say hello first" } }
```
<!-- example: MasterMsg -->
```json
{ "kind": "log_have", "term": 1, "work": "w7", "digest": "sha256:abababababababababababababababababababababababababababababababab", "next": 3 }
```

| `kind` | Fields | The host does |
|---|---|---|
| `welcome` | `version` | speaks that version |
| `offer` | `leases: [{work, fence, ttl, spec}]`, `retry_after` | takes each lease it has room for (a command its policy refuses: `decline`); sends `start`; does not ask again before `retry_after` ticks |
| `renew_ack` | `live: [[work, fence, continue \| pause]]`, `stale: [[work, fence]]`, `suggestions` | resets its own lease clock for the live ones; halts on `pause`, resumes on `continue`; halts and forgets the stale ones; shows new suggestions once |
| `ack` | `of: start \| approval \| complete \| fail \| decline \| advise`, `work`, `fence`, `verdict: accepted \| duplicate \| stale` | `accepted` and `duplicate` are the same to the host (the master has it); `stale`: halt and forget that lease |
| `revoke` | `work`, `fence` | halt and forget that lease now |
| `refused` | `error` | on `unknown_host`: say `hello`; otherwise show the words |
| `log_have` | `work`, `digest`, `next` | sends chunk `next` and the ones after it; `next` none: stops, the master has the whole log |

A host ignores every message whose `term` is lower than the highest it has heard, and adopts a higher one.

## 6. Reading

<!-- example: WorkStatus -->
```json
{ "id": "w7", "state": "running", "reason": "none", "host": "h1", "fence": { "term": 1, "n": 12 }, "attempts": 1, "lost": 0, "pct": 40, "last_text": "42 of 96 tests run", "cost_cents": 12, "tokens": 48000, "seq": 5, "result": null, "card": null, "paused": false }
```
<!-- example: WorkStatus -->
```json
{ "id": "w8", "state": "blocked", "reason": { "upstream_failed": "w7" }, "host": null, "fence": null, "attempts": 0, "lost": 0, "pct": 0, "last_text": "", "cost_cents": 0, "tokens": 0, "seq": 2, "result": null, "card": null, "paused": false }
```

States: `queued`, `leased`, `running`, `needs_approval`, `blocked`, `succeeded`, `failed`, `cancelled`, `expired`, `poisoned`.

Reasons: `none`, `waiting_deps`, `{"upstream_failed": id}`, `{"upstream_cancelled": id}`, `not_needed`, `no_host_fits`, `budget`, `denied`, `retries`,
`verify_mismatch`, `by_person`, `deadline`, `host_lost`, `{"words": text}` (the host's own, at most 200 bytes).

<!-- example: WorkDigest -->
```json
{ "term": 1, "cursor": 214, "counts": { "queued": 3, "running": 2, "needs_approval": 1, "blocked": 2, "succeeded": 11 }, "needs_approval": ["w9"], "blocked": [ ["w8", { "upstream_failed": "w7" }], ["w12", "no_host_fits"] ], "hosts": [ ["h1", "busy", 2, 2], ["h2", "silent", 0, 4] ], "cost_cents": 431, "over_budget": false, "quiet": false, "killed": false }
```

`hosts` entries are `[id, state, leases held, slots]`. A digest holds names and numbers only: no goal, no progress text, no result.

<!-- example: Watch -->
```json
{ "events": [ { "cursor": 213, "work": "w7", "seq": 4, "at": 1042, "what": { "state": { "state": "running", "reason": "none", "host": "h1" } } }, { "cursor": 214, "work": "w7", "seq": 5, "at": 1050, "what": { "progress": { "text": "42 of 96 tests run", "pct": 40, "cut": false } } } ], "next": 214, "compacted": false }
```

`watch(cursor, max)`: events with a larger cursor, oldest first, at most `max`. Keep `next` as the new cursor. `compacted: true` means events between the cursor
and the first one returned were dropped: read `digest` (or `status`) for the present, then go on from `next`.

## 7. The ledger

One text file. Line 1: `{"ledger":"iyakki-work","v":1}`. Every other line: `<index> <crc32, 8 hex digits> <record as one JSON object>`; the checksum is the
CRC-32 (IEEE) of `<index> <json>`, written and read as exactly eight lower-case hex digits (an upper-case letter or a sign is damage); indexes start at 0 and have no gap. Write: append, `fsync`, then send. Read: a last line that is cut or fails its checksum
is dropped and reported; the same anywhere else, an index out of step, or a newer `v`, is refused (`corrupt`, `newer_schema`). Compaction: a new file whose
record 0 is a `snapshot`.

Records are tagged by `rec`; every record but `snapshot` carries `at` (the master's tick).

<!-- example: Record -->
```json
{ "rec": "master_started", "term": 1, "limits": { "max_events": 4096, "keep_progress": 8, "max_text": 512 }, "at": 0 }
```
<!-- example: Record -->
```json
{ "rec": "leased", "work": "w7", "host": "h1", "fence": { "term": 1, "n": 12 }, "layers": ["core=0.1.0-alpha.14"], "at": 1040 }
```
<!-- example: Record -->
```json
{ "rec": "completed", "work": "w7", "fence": { "term": 1, "n": 12 }, "result": { "digest": "sha256:abababababababababababababababababababababababababababababababab", "size": 48213, "summary": "96 passed, 0 failed" }, "at": 1100 }
```
<!-- example: Record -->
```json
{ "rec": "lease_ended", "work": "w7", "fence": { "term": 1, "n": 12 }, "why": "expired", "at": 1071 }
```

| `rec` | Fields | Meaning |
|---|---|---|
| `master_started` | `term`, `limits` | a (re)start; a higher term than before is a take-over |
| `host_seen` | `host`, `caps` | hello, or the host's words changed; `silent`/`gone` → `up` |
| `host_trust` | `host`, `trust` | the master's person set it |
| `host_state` | `host`, `state` | `up`, `draining`, `silent`, `gone` |
| `enqueued` | `spec` | one item |
| `plan_proposed` | `plan` | |
| `plan_decided` | `plan`, `accepted` | accepted: all its items arrive |
| `leased` | `work`, `host`, `fence`, `layers` | `layers` (`layer=version`, F-FLEET-40) are what the host said when it was leased; a record without the field (every file written before) is read as no versions and writes none back. The item's result is shown as built under them |
| `run_started` | `work`, `fence` | |
| `progress` | `work`, `fence`, `host_seq`, `text`, `pct`, `cost_cents`, `tokens` | |
| `needs_approval` | `work`, `fence`, `card` | |
| `approval_answered` | `work`, `fence`, `card`, `approved` | |
| `claimed` | `work`, `fence`, `result` | the first result of a `verify: rerun` item |
| `completed` | `work`, `fence`, `result` | |
| `failed` | `work`, `fence`, `words`, `retryable` | |
| `declined` | `work`, `fence`, `words` | |
| `lease_ended` | `work`, `fence`, `why: expired \| host_gone \| stolen \| killed` | |
| `cancelled`, `retried`, `deadline_passed`, `budget_passed` | `work` | |
| `paused` | `work`, `on` | |
| `quiet`, `kill` | `on` | |
| `suggested` | `suggestion` | |
| `deposed` | `by` | a higher term was heard |
| `snapshot` | `state` | the whole state (compaction) |

A reader that meets a `rec` it does not know refuses the ledger: a ledger is written by one program, and a downgrade must not guess.

### 7.1 What starts it, and what keeps going (the wiring, 2026-12-05)

* The person's part is kept in `fleet/work/role.json` of the data folder: `{"master": <fleet id>, "host": {"fleet", "master": <member id>, "slots"}}`. The calls
  `work_role_master_on/off` and `work_role_host_on/off` write it; the chat tool `work_role` makes them (each asks once; restoring asks nobody).
* When the fleet channel starts (the core's start-up, `iyakki_core::fleetboot::start`, for a computer that is in a fleet) the saved roles start again: the master
  replays its ledger, the host reads its saved state and says it restarted. A role that cannot start (the fleet or the master member is gone) is written to
  the audit log (`work.role.restore_failed`) and stays in the file.
* The channel's own timers call the master's tick about every second and the host's tick about every ten seconds, on the computer's steady clock. A tick that
  fails is audited once per change of the error (`work.tick.failed`, then `work.tick.recovered`).
* An `agent_task` lease offered to a member, pinned or granted to a host that asked, gets an entry in the master's outbox, so the hand-back bundle is accepted;
  when the item is offered to another member the entry moves.
* A host that runs an `agent_task` reports the task's percent of rows done, cost in cents and tokens with its progress.

## 8. Error codes

<!-- example: WorkError -->
```json
{ "code": "idem_conflict", "words": "another item already has the id w7" }
```

A code is never renamed or reused. A reader that meets a code it does not know reads `unknown`.

| Code | When |
|---|---|
| `bad_request` | a field breaks its rule (characters, emptiness, a command on a non-command item, a credential in the words, an unknown message kind) |
| `too_large` | a field or list is over its limit |
| `unknown_work`, `unknown_host`, `unknown_plan` | no such item, host or plan |
| `idem_conflict` | the id or the idempotency key is taken by other content |
| `cycle` | the edges make a cycle (the words name its path), or an item waits for itself |
| `unknown_dep` | an edge to an item that does not exist |
| `queue_full` | the master holds `max_queue` items that are not final |
| `stale_fence`, `stale_term` | reserved for the facet (the messages say `verdict: stale`; a lower term is ignored) |
| `wrong_state` | the call does not fit the state (retry of an item that did not fail, accept of a rejected plan, finish of an incomplete bundle) |
| `not_allowed` | the command is not on the host's allow-list |
| `needs_grant` | a shell line without `always_ask`, or shell lines are off on the host |
| `rate_limited` | reserved for the facet (the message form is `offer.retry_after`) |
| `version_mismatch` | no common protocol version |
| `deposed` | this master was replaced by a higher term |
| `corrupt`, `newer_schema` | the ledger (or a bundle's digest) is not what it must be |
| `unknown` | a code from a newer version |

## 9. Limits and defaults

| What | Value |
|---|---|
| Protocol versions spoken | 1 to 1 |
| `lease_ttl` | 30 ticks |
| `silent_after` / `gone_after` | 60 / 600 ticks |
| `max_queue` | 10,000 items that are not final |
| `aging_step` | 50 ticks per priority step |
| `steal_after` | 10 ticks (0: never) |
| `want_min_interval` | 0 ticks |
| `max_grant` | 4 new leases per answer |
| `fleet_cost_cap_cents` | 0 (none) |
| Events kept / progress per item / progress text | 4096 / 8 / 512 bytes |
| Slots per host | at most 64 |
| Bundle chunk | at most 64 KiB (today's hand-back uses 32 KiB) |
| Host restarts on one item before it is given back | 2 |

### Compatibility with the old fleet messages (`fleet_assign`)

The chat tool `fleet_assign` keeps its arguments. On a computer that is the fleet's work master it now makes a **lease over the ledger** (kind
`agent_task`, or `job` for an argument `job`) when the named member (or, for a job with nobody named, some member) **said `hello`** to the master and is
not `gone`: that is the version check, a member on a build without the work protocol never says hello, so it is never in the master's list. The old
`assign` / `handback` messages then do not travel; the master still notes an outbox entry, so a hand-back bundle of an `agent_task` is accepted by the
old path. Everyone else gets what they got before: the old `assign` message (and the old `job` message). A task with an `after` list or a `model_class`
also stays on the old message (the ledger's edges are work ids, and the hosts' model lists are not carried yet). An item's id is `w-` and the first 16
characters of the old assignment's id, and its idempotency key is the whole old id, so asking twice makes one item. The versions a hello carries are
checked with `negotiate`; a range with nothing in common is `refused(version_mismatch)`.

### Specified here, not in the model yet

* A host reading `status` and `watch` for the items it holds (design 3.7).
* The master and the term as fields of the signed fleet record; the hourly snapshot to a standby (design questions 1 and 2).
* Recording a lease's layer versions with the result (design 5.12): `HostCaps.layers` exists and a hello carries the versions of the host's layers (F-FLEET-37); the master does not yet record them with a lease or a result (F-FLEET-40).
* The bytes of a job log in chunks (design 7, transfer): the master has the hash and the size (F-FLEET-39).
* The sealed envelope kind `work`, the core facet `WorkApi`, the chat tools, the SDK port and view, `iyakki dev work` (design 7).
