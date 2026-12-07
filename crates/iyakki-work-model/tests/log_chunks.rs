//! F-FLEET-39: the messages that carry the bytes of a job's log, and the master's check of who may send them. The bytes, the files and the
//! hashing belong to the caller (the fleet hub); this crate keeps the rules: only the host that completed the item, only the digest and size
//! its result named, only up to the limit.

mod common;
use common::*;
use iyakki_work_model::*;

fn done(m: &mut Master, work: &str, d: Digest, size: u64) -> LeaseGrant {
    join(m, "a", 1, 0);
    m.assign(WorkSpec::simple(work), 1).unwrap();
    let g = want(m, "a", 1, 2).remove(0);
    start(m, "a", &g, 3);
    assert_eq!(complete(m, "a", &g, ResultRef { digest: d, size, summary: "done".into() }, 4), Some(Verdict::Accepted));
    g
}

#[test]
fn the_log_messages_are_plain_data_and_an_old_master_reads_them_as_unknown() {
    let m = HostMsg::LogChunk { work: wid("w1"), fence: Fence { term: 1, n: 1 }, digest: digest(1), size: 10, chunk: 8, index: 1, data: "6162".into() };
    let json = serde_json::to_string(&m).unwrap();
    assert!(json.contains("\"kind\":\"log_chunk\""), "{json}");
    assert_eq!(serde_json::from_str::<HostMsg>(&json).unwrap(), m);
    let h = MasterMsg::LogHave { term: 1, work: wid("w1"), digest: digest(1), next: Some(2) };
    assert_eq!(serde_json::from_str::<MasterMsg>(&serde_json::to_string(&h).unwrap()).unwrap(), h);
    assert_eq!(h.term(), Some(1));
    // a program from before this reads an unknown kind as `unknown` (the enums end in `#[serde(other)]`): shown here with a kind nobody has
    assert_eq!(serde_json::from_str::<HostMsg>(r#"{"kind":"log_chunk_from_the_future"}"#).unwrap(), HostMsg::Unknown);
}

#[test]
fn only_the_host_that_completed_may_send_the_log_the_result_named_and_never_more_than_the_limit() {
    let mut m = master();
    let g = done(&mut m, "w1", digest(7), 100);
    assert_eq!(m.log_accepts(&hid("a"), &wid("w1"), g.fence, &digest(7), 100), Ok(()));
    let code = |r: WorkResult<()>| r.unwrap_err().code;
    assert_eq!(code(m.log_accepts(&hid("b"), &wid("w1"), g.fence, &digest(7), 100)), ErrorCode::NotAllowed, "another host");
    assert_eq!(code(m.log_accepts(&hid("a"), &wid("w1"), g.fence, &digest(8), 100)), ErrorCode::BadRequest, "another digest");
    assert_eq!(code(m.log_accepts(&hid("a"), &wid("w1"), g.fence, &digest(7), 101)), ErrorCode::BadRequest, "another size");
    assert_eq!(code(m.log_accepts(&hid("a"), &wid("w1"), Fence { term: 1, n: 99 }, &digest(7), 100)), ErrorCode::StaleFence, "another lease");
    assert_eq!(code(m.log_accepts(&hid("a"), &wid("nope"), g.fence, &digest(7), 100)), ErrorCode::UnknownWork);
    // an item that did not succeed has no log to take
    m.assign(WorkSpec::simple("w2"), 10).unwrap();
    assert_eq!(code(m.log_accepts(&hid("a"), &wid("w2"), g.fence, &digest(7), 100)), ErrorCode::WrongState);
    // the limit
    let mut m2 = master();
    let g2 = done(&mut m2, "w1", digest(9), MAX_LOG_BYTES + 1);
    assert_eq!(code(m2.log_accepts(&hid("a"), &wid("w1"), g2.fence, &digest(9), MAX_LOG_BYTES + 1)), ErrorCode::TooLarge);
}

#[test]
fn a_log_chunk_that_reaches_the_state_machine_is_refused_because_the_hub_keeps_the_bytes() {
    let mut m = master();
    let g = done(&mut m, "w1", digest(7), 100);
    let outs = send(&mut m, "a", HostMsg::LogChunk { work: g.work.clone(), fence: g.fence, digest: digest(7), size: 100, chunk: 8, index: 0, data: "00".into() }, 9);
    assert!(outs.iter().any(|(_, o)| matches!(o, MasterMsg::Refused { .. })), "{outs:?}");
    assert!(matches!(m.ledger().last(), Some(Record::Completed { .. })), "nothing was written to the ledger for it");
}
