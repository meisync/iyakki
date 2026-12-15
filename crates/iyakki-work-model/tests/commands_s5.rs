//! Slice 5 (F-FLEET-28), the model's part: advice from a host, and output that is fit to travel.

mod common;
use common::*;
use iyakki_work_model::command::bound_output;
use iyakki_work_model::*;

fn host_for(m: &Master, id: &str) -> HostAgent {
    let _ = m;
    HostAgent::new(hid(id), caps(2), HostPolicy::default())
}

/// A host agent that holds `w1` under the grant `g` (it got the offer and the master acknowledged the start).
fn holding(m: &mut Master, host: &str, g: &LeaseGrant) -> HostAgent {
    let mut a = host_for(m, host);
    a.on_msg(MasterMsg::Offer { term: 1, leases: vec![g.clone()], retry_after: 0 }, 1);
    a.on_msg(MasterMsg::Ack { term: 1, of: AckOf::Start, work: g.work.clone(), fence: g.fence, verdict: Verdict::Accepted }, 1);
    a
}

#[test]
fn advice_from_the_host_is_recorded_by_the_master_and_changes_no_state() {
    let mut m = master();
    join(&mut m, "a", 1, 0);
    m.assign(WorkSpec::simple("w1"), 0).unwrap();
    let g = run(&mut m, "a", "w1", 1);
    let mut a = holding(&mut m, "a", &g);
    let items = m.state().items.clone();
    let out = a.advise(&wid("w1"), "the flaky test is in tests/net.rs");
    assert_eq!(out.msgs.len(), 1);
    let sent = out.msgs[0].clone();
    assert!(matches!(&sent.msg, HostMsg::Advise { text, .. } if text.contains("flaky")));
    let answers = m.handle(sent.clone(), 2);
    assert_eq!(verdict(&answers), Some(Verdict::Accepted));
    let have = m.suggestions(&wid("w1"));
    assert_eq!(have.len(), 1);
    assert!(have[0].text.contains("flaky") && have[0].about == wid("w1"));
    assert_eq!(m.state().items, items, "advice changes no item");
    // the same message again records nothing more
    m.handle(sent, 3);
    assert_eq!(m.suggestions(&wid("w1")).len(), 1);
}

#[test]
fn advice_under_an_old_fence_or_about_a_credential_is_not_recorded() {
    let mut m = master();
    join(&mut m, "a", 1, 0);
    m.assign(WorkSpec::simple("w1"), 0).unwrap();
    let g = run(&mut m, "a", "w1", 1);
    let old = Fence { term: g.fence.term, n: g.fence.n + 50 };
    let stale = send(&mut m, "a", HostMsg::Advise { work: wid("w1"), fence: old, id: "x1".into(), text: "hello".into() }, 2);
    assert_eq!(verdict(&stale), Some(Verdict::Stale));
    let secret = send(&mut m, "a", HostMsg::Advise { work: wid("w1"), fence: g.fence, id: "x2".into(), text: "use password=hunter2hunter2hunter2".into() }, 2);
    assert!(matches!(&secret[0].1, MasterMsg::Refused { .. }), "{secret:?}");
    // a host the master does not know gets no advice recorded either
    let other = send(&mut m, "zz", HostMsg::Advise { work: wid("w1"), fence: g.fence, id: "x3".into(), text: "hi".into() }, 2);
    assert!(!matches!(verdict(&other), Some(Verdict::Accepted)));
    assert!(m.suggestions(&wid("w1")).is_empty());
}

#[test]
fn a_host_that_does_not_hold_the_lease_sends_no_advice() {
    let mut a = HostAgent::new(hid("a"), caps(1), HostPolicy::default());
    assert!(a.advise(&wid("nope"), "hello").msgs.is_empty());
}

#[test]
fn output_is_cut_to_the_last_lines_and_bytes_and_says_so() {
    let text: String = (1..=500).map(|i| format!("line {i}\n")).collect();
    let b = bound_output(&text, 20, 1000);
    assert!(b.len() <= 1100, "{}", b.len());
    assert!(b.contains("line 500") && !b.contains("line 1\n"), "the end is kept");
    assert!(b.contains("cut"), "it says it cut: {b}");
    // short output is left alone
    assert_eq!(bound_output("ok\n", 20, 1000), "ok\n");
    // a cut inside a multi-byte letter does not panic
    let wide = "é".repeat(2000);
    let _ = bound_output(&wide, 5, 333);
}

#[test]
fn a_line_that_looks_like_a_credential_never_leaves() {
    let text = "building\nexport API_KEY=sk-abcdefghijklmnopqrstuvwxyz0123\nTOKEN=abcdefghijklmnop\n-----BEGIN RSA PRIVATE KEY-----\ndone\n";
    let b = bound_output(text, 50, 4000);
    assert!(!b.contains("sk-abc") && !b.contains("abcdefghijklmnop") && !b.contains("BEGIN"), "{b}");
    assert!(b.contains("building") && b.contains("done"));
    assert!(b.contains("withheld"));
}
