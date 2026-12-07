//! The log of a finished job item travels to the master in chunks and is kept there (F-FLEET-39). The rig is the one of `work_wire_tests`: a
//! master and a host over real loopback sockets, the runner a fake.

use std::sync::Arc;

use iyakki_work_model::*;

use crate::fleet_hub::work_wire_tests::{job_item, job_rig, offered, FakeJobs, Rig};
use super::*;
use crate::fleet_job::RunState;

fn finish(r: &Rig, fake: &Arc<FakeJobs>, id: &str, log: &str) {
    offered(r, job_item(id, &r.h1, 2000));
    r.h1.work_card_answer(id, true).unwrap();
    *fake.log.lock().unwrap() = log.to_string();
    *fake.state.lock().unwrap() = Some(RunState::Exited(0));
    r.h1.work_host_tick().unwrap();
    r.master.settle();
    r.h1.settle();
    *fake.state.lock().unwrap() = None;
}

fn done_fence(r: &Rig, id: &str) -> Fence {
    let (_, svc) = r.master.master_svc().unwrap();
    svc.run(|m, _| m.state().items[&WorkId::new(id)].done_fence.unwrap()).unwrap()
}

fn chunk(r: &Rig, id: &str, digest: &str, size: u64, index: u32, data: &[u8]) -> HostMsg {
    HostMsg::LogChunk { work: WorkId::new(id), fence: done_fence(r, id), digest: Digest(digest.into()), size, chunk: LOG_CHUNK, index, data: data.iter().map(|b| format!("{b:02x}")).collect() }
}

fn sha(b: &[u8]) -> String {
    use sha2::Digest as _;
    format!("sha256:{}", sha2::Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect::<String>())
}

fn said(r: &Rig, what: &str) -> bool {
    r.lines.lock().unwrap().iter().any(|l| l.contains(what))
}

#[test]
fn the_log_of_a_finished_job_reaches_the_master_whole_in_several_chunks_and_is_checked_by_its_digest() {
    let (r, fake) = job_rig("logok");
    // three chunks of the master's size: 2 whole ones and a short one
    let log: String = (0..(2 * LOG_CHUNK as usize + 1000)).map(|i| char::from(b'a' + (i % 26) as u8)).collect();
    assert!(r.master.work_log("j1").unwrap().is_none(), "before: nothing kept");
    finish(&r, &fake, "j1", &log);
    assert_eq!(r.master.work_status("j1").unwrap().state, ItemState::Succeeded);
    assert_eq!(r.master.work_log("j1").unwrap().as_deref(), Some(log.as_str()), "the master holds the bytes the host ran");
    assert!(said(&r, "work.log.kept") && said(&r, "work.log.sent"), "{:?}", r.lines.lock().unwrap());
    assert!(!r.lines.lock().unwrap().iter().any(|l| l.contains(&log[..40])), "no word of the log is in the audit log");
}

#[test]
fn a_repeat_changes_nothing_and_a_chunk_from_another_host_another_digest_or_another_size_is_refused_in_words() {
    let (r, fake) = job_rig("logref");
    finish(&r, &fake, "j1", "line one\nline two\n");
    let (_, svc) = r.master.master_svc().unwrap();
    let me = super::work_master::host_id_of(&r.h1.my_id());
    let text = b"line one\nline two\n";
    let d = sha(text);
    // the same chunk again: the master has the whole log
    let again = r.master.work_log_take(&svc, &me, &chunk(&r, "j1", &d, text.len() as u64, 0, text));
    assert!(matches!(again, MasterMsg::LogHave { next: None, .. }), "{again:?}");
    // someone else
    let other = r.master.work_log_take(&svc, &HostId::new("someone-else"), &chunk(&r, "j1", &d, text.len() as u64, 0, text));
    assert!(matches!(&other, MasterMsg::Refused { error, .. } if error.code == ErrorCode::NotAllowed), "{other:?}");
    // not the digest or the size the result named
    let bad_digest = r.master.work_log_take(&svc, &me, &chunk(&r, "j1", &sha(b"other"), text.len() as u64, 0, text));
    assert!(matches!(&bad_digest, MasterMsg::Refused { error, .. } if error.code == ErrorCode::BadRequest), "{bad_digest:?}");
    let bad_size = r.master.work_log_take(&svc, &me, &chunk(&r, "j1", &d, 3, 0, b"abc"));
    assert!(matches!(&bad_size, MasterMsg::Refused { error, .. } if error.code == ErrorCode::BadRequest), "{bad_size:?}");
    // an item that is not finished has no log to take
    r.master.work_assign(job_item("j2", &r.h1, 2000)).unwrap();
    let early = r.master.work_log_take(&svc, &me, &HostMsg::LogChunk { work: WorkId::new("j2"), fence: done_fence(&r, "j1"), digest: Digest(d.clone()), size: 4, chunk: LOG_CHUNK, index: 0, data: "61".into() });
    assert!(matches!(&early, MasterMsg::Refused { error, .. } if error.code == ErrorCode::WrongState), "{early:?}");
}

#[test]
fn a_log_that_does_not_match_its_digest_or_looks_like_a_credential_is_dropped_and_no_word_of_it_is_audited() {
    let (r, fake) = job_rig("logbad");
    // the host withholds a log with a credential itself: it never travels
    finish(&r, &fake, "j1", "token=abcdefghijklmnop0123456789\n");
    assert!(r.master.work_log("j1").unwrap().is_none(), "withheld on the host");
    // a forged send of the same bytes (a host that does not withhold): the master refuses it as well and says nothing of the content
    let (_, svc) = r.master.master_svc().unwrap();
    let me = super::work_master::host_id_of(&r.h1.my_id());
    let text = b"token=abcdefghijklmnop0123456789\n";
    let a = r.master.work_log_take(&svc, &me, &chunk(&r, "j1", &sha(text), text.len() as u64, 0, text));
    assert!(matches!(&a, MasterMsg::Refused { error, .. } if error.code == ErrorCode::NotAllowed), "{a:?}");
    assert!(r.master.work_log("j1").unwrap().is_none());
    assert!(said(&r, "work.log.withheld"));
    assert!(!r.lines.lock().unwrap().iter().any(|l| l.contains("abcdefghij")), "the audit log never holds the log");
}

#[test]
fn the_master_keeps_a_bounded_number_of_logs_and_a_log_over_the_limit_is_never_asked_for() {
    let (r, _fake) = job_rig("logcap");
    for i in 0..MAX_STORED + 5 {
        r.master.log_store(&format!("item-{i}"), "x").unwrap();
    }
    let kept = std::fs::read_dir(r.master.log_dir()).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "log")).count();
    assert_eq!(kept, MAX_STORED, "the oldest beyond the limit are removed");
    // a result that names a log bigger than the limit: the host sends nothing, the master would refuse (the model's rule)
    let mut m = Master::new(iyakki_work_model::Config::default(), Limits::default(), 1, 0);
    m.log_accepts(&HostId::new("a"), &WorkId::new("w"), Fence { term: 1, n: 1 }, &Digest(format!("sha256:{}", "0".repeat(64))), MAX_LOG_BYTES + 1).unwrap_err();
}

#[test]
fn a_log_kept_on_disk_is_offered_to_the_master_again_when_the_host_starts_again_and_then_forgotten() {
    use crate::fleet_host_logs::HostLogs;
    let r = crate::fleet_hub::work_wire_tests::rig_with("logrestart", false);
    let fake = Arc::new(FakeJobs::default());
    let dir = r.h1.fd().join("work").join("hostlogs-test");
    let start = |r: &Rig, fake: &Arc<FakeJobs>| {
        let exec: Arc<dyn crate::fleet_hub::WorkExecutor> = Arc::new(crate::fleet_work_exec::InboxExecutor::new(&r.h1, &r.fid, &r.master.my_id()).with_jobs(fake.clone(), crate::fleet_job::Quota::default()).with_log_dir(&dir));
        r.h1.work_host_start(&r.fid, "alpha", crate::fleet_hub::work_wire_tests::caps(2), exec, Arc::new(|| crate::fleet_hub::WorkGate::Direct), crate::fleet_hub::work_wire_tests::clock(&r.c1)).unwrap();
        r.h1.work_host_tick().unwrap();
    };
    start(&r, &fake);
    let log = "line one\nline two\n";
    finish(&r, &fake, "j1", log);
    assert_eq!(r.master.work_log("j1").unwrap().as_deref(), Some(log), "the normal path still sends the log");
    assert!(HostLogs::on_disk(&dir).get(&WorkId::new("j1")).is_none(), "the master has it: the copy went");
    // a host restart between the result and the last chunk: the master lacks the log, the host's disk still holds it with the fence of the result
    std::fs::remove_file(r.master.log_file("j1")).unwrap();
    let disk = HostLogs::on_disk(&dir);
    assert!(disk.keep(&WorkId::new("j1"), log));
    disk.note_fence(&WorkId::new("j1"), done_fence(&r, "j1"));
    assert!(r.master.work_log("j1").unwrap().is_none());
    start(&r, &fake);
    assert_eq!(r.master.work_log("j1").unwrap().as_deref(), Some(log), "the restarted host offered it again");
    assert!(disk.get(&WorkId::new("j1")).is_none(), "and forgot the copy when the master had all of it");
}
