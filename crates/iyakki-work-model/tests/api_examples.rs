//! The API document cannot drift from the types: every JSON example in docs/development/FLEET-WORK-API.md that follows an `example:` marker
//! is parsed as the type the marker names, and the document must list every error code, state and record kind there is.

use iyakki_work_model::*;

fn doc() -> String {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/development/FLEET-WORK-API.md");
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// `(type name, json)` for every marked example.
fn examples(doc: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    let mut lines = doc.lines();
    while let Some(l) = lines.next() {
        let Some(name) = l.trim().strip_prefix("<!-- example: ").and_then(|r| r.strip_suffix(" -->")) else { continue };
        assert_eq!(lines.next().map(str::trim), Some("```json"), "the example {name} is followed by a json block");
        let mut json = String::new();
        for b in lines.by_ref() {
            if b.trim() == "```" {
                break;
            }
            json.push_str(b);
            json.push('\n');
        }
        out.push((name.to_string(), json));
    }
    out
}

fn parse<T: serde::de::DeserializeOwned>(name: &str, json: &str) -> T {
    serde_json::from_str(json).unwrap_or_else(|e| panic!("the example of {name} does not parse: {e}\n{json}"))
}

#[test]
fn every_example_in_the_api_document_parses() {
    let doc = doc();
    let all = examples(&doc);
    let mut seen = std::collections::BTreeMap::new();
    for (name, json) in &all {
        *seen.entry(name.as_str()).or_insert(0) += 1;
        match name.as_str() {
            "WorkSpec" => {
                let s: WorkSpec = parse(name, json);
                s.check().unwrap_or_else(|e| panic!("the WorkSpec example is refused: {e}"));
            }
            "Command" => {
                let c: Command = parse(name, json);
                c.check().unwrap_or_else(|e| panic!("the Command example is refused: {e}"));
            }
            "Plan" => {
                let p: Plan = parse(name, json);
                for s in &p.items {
                    s.check().unwrap_or_else(|e| panic!("a plan item is refused: {e}"));
                }
                // and the master takes it
                let mut m = Master::new(Config::default(), Limits::default(), 1, 0);
                m.plan_propose(p, 0).unwrap_or_else(|e| panic!("the Plan example is refused: {e}"));
            }
            "Suggestion" => drop(parse::<Suggestion>(name, json)),
            "HostCaps" => drop(parse::<HostCaps>(name, json)),
            "FromHost" => {
                let m: FromHost = parse(name, json);
                assert_ne!(m.msg, HostMsg::Unknown, "the example is a message kind this version knows:\n{json}");
            }
            "MasterMsg" => {
                let m: MasterMsg = parse(name, json);
                assert_ne!(m, MasterMsg::Unknown, "the example is a message kind this version knows:\n{json}");
            }
            "WorkStatus" => drop(parse::<WorkStatus>(name, json)),
            "WorkDigest" => drop(parse::<WorkDigest>(name, json)),
            "Watch" => drop(parse::<Watch>(name, json)),
            "Record" => drop(parse::<Record>(name, json)),
            "WorkError" => {
                let e: WorkError = parse(name, json);
                assert_ne!(e.code, ErrorCode::Unknown);
            }
            other => panic!("the document has an example of {other}, which this test does not know"),
        }
    }
    // every message kind has an example
    assert_eq!(seen.get("FromHost"), Some(&12), "one example per host message kind");
    assert_eq!(seen.get("MasterMsg"), Some(&7), "one example per master message kind");
    for t in ["WorkSpec", "Command", "Plan", "Suggestion", "HostCaps", "WorkStatus", "WorkDigest", "Watch", "Record", "WorkError"] {
        assert!(seen.contains_key(t), "the document has no example of {t}");
    }
    let kinds: std::collections::BTreeSet<String> = all.iter().filter(|(n, _)| n == "FromHost" || n == "MasterMsg").map(|(_, j)| serde_json::from_str::<serde_json::Value>(j).unwrap()).map(|v| v.get("msg").unwrap_or(&v)["kind"].as_str().unwrap_or("").to_string()).collect();
    assert_eq!(kinds.len(), 19, "each example is another kind: {kinds:?}");
}

#[test]
fn the_api_document_lists_every_code_state_reason_and_record_kind() {
    let doc = doc();
    let word = |v: serde_json::Value| match v {
        serde_json::Value::String(s) => s,
        serde_json::Value::Object(m) => m.keys().next().cloned().unwrap_or_default(),
        other => other.to_string(),
    };
    use ErrorCode::*;
    for c in [BadRequest, TooLarge, UnknownWork, UnknownHost, UnknownPlan, IdemConflict, Cycle, UnknownDep, QueueFull, StaleFence, StaleTerm, WrongState, NotAllowed, NeedsGrant, RateLimited, VersionMismatch, Deposed, Corrupt, NewerSchema, Unknown] {
        let w = word(serde_json::to_value(c).unwrap());
        assert!(doc.contains(&format!("`{w}`")), "the error code {w} is not in the document");
    }
    use ItemState::*;
    for s in [Queued, Leased, Running, NeedsApproval, Blocked, Succeeded, Failed, Cancelled, Expired, Poisoned] {
        assert_eq!(word(serde_json::to_value(s).unwrap()), s.word());
        assert!(doc.contains(&format!("`{}`", s.word())), "the state {} is not in the document", s.word());
    }
    let w = WorkId::new("x");
    for r in [Reason::None, Reason::WaitingDeps, Reason::UpstreamFailed(w.clone()), Reason::UpstreamCancelled(w.clone()), Reason::NotNeeded, Reason::NoHostFits, Reason::Budget, Reason::Denied, Reason::Retries, Reason::VerifyMismatch, Reason::ByPerson, Reason::Deadline, Reason::HostLost, Reason::Words("x".into())] {
        let name = word(serde_json::to_value(&r).unwrap());
        assert!(doc.contains(&name), "the reason {name} is not in the document");
    }
    // every record kind: take them from a ledger that has seen everything the master can write, plus the ones only a person or a fault writes
    let f = Fence { term: 1, n: 1 };
    let res = ResultRef { digest: Digest(format!("sha256:{}", "0".repeat(64))), size: 0, summary: String::new() };
    let card = Card { id: "c".into(), summary: "s".into() };
    let h = HostId::new("h");
    let recs = vec![
        Record::MasterStarted { term: 1, limits: Limits::default(), at: 0 },
        Record::HostSeen { host: h.clone(), caps: HostCaps::default(), at: 0 },
        Record::HostTrust { host: h.clone(), trust: Trust::Trusted, at: 0 },
        Record::HostState { host: h.clone(), state: HostState::Silent, at: 0 },
        Record::Enqueued { spec: Box::new(WorkSpec::simple("x")), at: 0 },
        Record::PlanProposed { plan: Box::new(Plan::default()), at: 0 },
        Record::PlanDecided { plan: PlanId::new("p"), accepted: true, at: 0 },
        Record::Leased { work: w.clone(), host: h, fence: f, layers: vec![], at: 0 },
        Record::RunStarted { work: w.clone(), fence: f, at: 0 },
        Record::Progress { work: w.clone(), fence: f, host_seq: 1, text: String::new(), pct: 0, cost_cents: 0, tokens: 0, at: 0 },
        Record::NeedsApproval { work: w.clone(), fence: f, card, at: 0 },
        Record::ApprovalAnswered { work: w.clone(), fence: f, card: "c".into(), approved: true, at: 0 },
        Record::Claimed { work: w.clone(), fence: f, result: res.clone(), at: 0 },
        Record::Completed { work: w.clone(), fence: f, result: res, at: 0 },
        Record::Failed { work: w.clone(), fence: f, words: String::new(), retryable: false, at: 0 },
        Record::Declined { work: w.clone(), fence: f, words: String::new(), at: 0 },
        Record::LeaseEnded { work: w.clone(), fence: f, why: EndWhy::Stolen, at: 0 },
        Record::Cancelled { work: w.clone(), at: 0 },
        Record::Paused { work: w.clone(), on: true, at: 0 },
        Record::Retried { work: w.clone(), at: 0 },
        Record::DeadlinePassed { work: w.clone(), at: 0 },
        Record::BudgetPassed { work: w.clone(), at: 0 },
        Record::Quiet { on: true, at: 0 },
        Record::Kill { on: true, at: 0 },
        Record::Suggested { suggestion: Suggestion { id: "s".into(), about: w, text: "t".into() }, at: 0 },
        Record::Deposed { by: 2, at: 0 },
        Record::Snapshot { state: Box::new(State::new(1, Limits::default())) },
    ];
    for r in &recs {
        let v = serde_json::to_value(r).unwrap();
        let kind = v["rec"].as_str().unwrap();
        assert!(doc.contains(&format!("`{kind}`")), "the record kind {kind} is not in the document");
        // and each one survives its own text form
        let line = ledger::encode_record(0, r);
        let back = ledger::decode(&format!("{}{line}", ledger::header())).unwrap();
        assert_eq!(&back.records[0], r);
    }
    // the defaults the document states are the defaults
    let c = Config::default();
    assert_eq!((c.lease_ttl, c.silent_after, c.gone_after, c.max_queue, c.aging_step, c.steal_after, c.want_min_interval, c.max_grant, c.fleet_cost_cap_cents), (30, 60, 600, 10_000, 50, 10, 0, 4, 0));
    let l = Limits::default();
    assert_eq!((l.max_events, l.keep_progress, l.max_text), (4096, 8, 512));
    assert_eq!((PROTOCOL_VERSIONS, transfer::MAX_CHUNK, host::MAX_INTERRUPTIONS), ((1, 1), 64 * 1024, 2));
    assert_eq!((MAX_ID, MAX_TITLE, MAX_GOAL, MAX_DEPS, MAX_LIST, MAX_NAME, MAX_PLAN_ITEMS), (64, 120, 4000, 64, 64, 128, 256));
    assert_eq!((command::MAX_SHELL, command::MAX_LOG_LINES, command::MAX_SUGGESTION, command::MAX_SUGGESTIONS_PER_ITEM), (8 * 1024, 400, 2000, 16));
}
