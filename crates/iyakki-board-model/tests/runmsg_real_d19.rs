//! F-SDK-6202, real run (lane sdk-70-amd-d19): the message queue file of a running agent on the real file system, with real concurrent senders (threads and separate
//! operating-system processes) and a reader that takes while they send. Every message must be read exactly once, and the order of one sender must stay.
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use iyakki_board_model::runmsg;
use iyakki_testkit::sync::Watch;
use iyakki_testkit::TestRoot;

const KEY: &str = "autopilot:s1";

fn send_all(root: &Path, who: &str, n: usize) {
    for i in 0..n {
        let text = format!("{who}-{i}");
        loop {
            match runmsg::send(root, KEY, &text, 1) {
                Ok(()) => break,
                // a full queue is said in words and nothing is dropped: the sender tries again once the reader took some
                Err(e) if e.contains("already wait") => std::thread::yield_now(),
                Err(e) => panic!("send {text}: {e}"),
            }
        }
    }
}

/// Reads as the Autopilot does (at the start of each step) until the senders are all done, then once more.
fn read_until_done(root: &Path, done: &Watch<usize>, senders: usize) -> Vec<String> {
    let mut got = Vec::new();
    while done.get() < senders {
        got.extend(runmsg::take(root, KEY));
        std::thread::yield_now();
    }
    got.extend(runmsg::take(root, KEY));
    got
}

fn check(got: &[String], senders: &[&str], n: usize) {
    let mut seen: HashMap<&str, Vec<usize>> = HashMap::new();
    for g in got {
        let (who, i) = g.rsplit_once('-').expect("a message of the shape who-n");
        seen.entry(who).or_default().push(i.parse().unwrap());
    }
    for who in senders {
        let list = seen.get(who).cloned().unwrap_or_default();
        assert_eq!(list, (0..n).collect::<Vec<_>>(), "{who}: every message exactly once and in the order typed");
    }
    assert_eq!(got.len(), senders.len() * n, "no message twice, none invented");
}

#[test]
fn messages_sent_by_four_threads_while_the_agent_reads_arrive_once_each_and_in_order() {
    let t = TestRoot::new("rmthreads");
    let root = Arc::new(t.dir("ws"));
    let done = Arc::new(Watch::new(0usize));
    let names = ["a", "b", "c", "d"];
    let mut hs = Vec::new();
    for who in names {
        let (r, d) = (root.clone(), done.clone());
        hs.push(std::thread::spawn(move || {
            send_all(&r, who, 60);
            d.update(|n| *n += 1);
        }));
    }
    let got = read_until_done(&root, &done, names.len());
    for h in hs {
        h.join().unwrap();
    }
    check(&got, &names, 60);
    assert_eq!(runmsg::waiting(&root, KEY), 0);
}

/// The sender of the next test: a separate process of this very test program (a real second process with its own file descriptors).
#[test]
fn the_child_sender() {
    let (Ok(root), Ok(who)) = (std::env::var("IYAKKI_RUNMSG_ROOT"), std::env::var("IYAKKI_RUNMSG_WHO")) else { return };
    send_all(Path::new(&root), &who, 60);
}

#[test]
fn messages_sent_by_three_other_processes_while_the_agent_reads_arrive_once_each_and_in_order() {
    let t = TestRoot::new("rmprocs");
    let root = t.dir("ws");
    let me = std::env::current_exe().unwrap();
    let names = ["p", "q", "r"];
    let done = Arc::new(Watch::new(0usize));
    let stop = Arc::new(AtomicBool::new(false));
    let mut waiters = Vec::new();
    for who in names {
        let mut child = std::process::Command::new(&me)
            .args(["--exact", "the_child_sender", "--test-threads", "1"])
            .env("IYAKKI_RUNMSG_ROOT", &root)
            .env("IYAKKI_RUNMSG_WHO", who)
            .stdout(std::process::Stdio::null())
            .spawn()
            .expect("the sender process starts");
        let d = done.clone();
        waiters.push(std::thread::spawn(move || {
            let ok = child.wait().unwrap().success();
            d.update(|n| *n += 1);
            ok
        }));
    }
    let got = read_until_done(&root, &done, names.len());
    stop.store(true, Ordering::SeqCst);
    for w in waiters {
        assert!(w.join().unwrap(), "a sender process failed");
    }
    check(&got, &names, 60);
}
