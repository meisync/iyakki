//! Lane H (2026-12-11): F-CORE-30. The one-time link token spent by SEVERAL REAL PROCESSES at the same instant: the parent makes a token in a real
//! folder, starts six copies of this test program, lets them all go at once (a file appears) and counts the answers: exactly one spends it, the others
//! are told it was used. This is the cross-process lock of `clientlink` (a lock file made with `create_new`), run for real. No fake clock, no fake lock.

use super::*;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const CHILD: &str = "clientlink::lane_h_process_tests::a_child_process_spends_the_token_when_told_to";

/// Not a test of its own: the body of the child processes. Without the environment the parent sets, it does nothing and passes.
#[test]
fn a_child_process_spends_the_token_when_told_to() {
    let (Ok(data), Ok(token), Ok(go), Ok(out)) = (std::env::var("LANE_H_DATA"), std::env::var("LANE_H_TOKEN"), std::env::var("LANE_H_GO"), std::env::var("LANE_H_OUT")) else { return };
    let t = Instant::now();
    while !std::path::Path::new(&go).exists() && t.elapsed() < Duration::from_secs(30) {
        std::hint::spin_loop();
    }
    let r = match redeem_token(std::path::Path::new(&data), &token, 1_000) {
        Ok(by) => format!("ok:{by}"),
        Err(e) => format!("err:{e:?}"),
    };
    std::fs::write(&out, r).unwrap();
}

fn tmp(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-lane-h-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn six_real_processes_race_for_one_token_and_exactly_one_spends_it() {
    for round in 0..3 {
        let d = tmp(&format!("race{round}"));
        let token = create_token(&d, "alice", 1_000 - 10, 600).unwrap();
        let go = d.join("go");
        let exe = std::env::current_exe().unwrap();
        let mut kids = Vec::new();
        for i in 0..6 {
            let out = d.join(format!("out{i}"));
            let c = Command::new(&exe)
                .args(["--exact", CHILD, "--test-threads=1", "--nocapture"])
                .env("LANE_H_DATA", &d)
                .env("LANE_H_TOKEN", &token)
                .env("LANE_H_GO", &go)
                .env("LANE_H_OUT", &out)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            kids.push((c, out));
        }
        // let the children start up, then release them all at once
        std::thread::sleep(Duration::from_millis(1500));
        std::fs::write(&go, b"go").unwrap();
        let mut answers = Vec::new();
        for (mut c, out) in kids {
            assert!(c.wait().unwrap().success(), "a child did not finish");
            answers.push(std::fs::read_to_string(out).expect("a child wrote its answer"));
        }
        let ok = answers.iter().filter(|a| a.starts_with("ok:")).count();
        assert_eq!(ok, 1, "exactly one process spent the token: {answers:?}");
        assert!(answers.iter().filter(|a| !a.starts_with("ok:")).all(|a| a == "err:Used"), "the others were told it was used: {answers:?}");
        assert!(answers.contains(&"ok:alice".to_string()));
        // and it stays spent for a seventh, later caller
        assert_eq!(redeem_token(&d, &token, 1_000), Err(TokenError::Used));
        assert_eq!(open_tokens(&d, 1_000), 0);
        let _ = std::fs::remove_dir_all(d);
    }
}
