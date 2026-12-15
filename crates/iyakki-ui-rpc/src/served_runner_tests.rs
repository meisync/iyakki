//! Unit tests of the board runner's pure parts (F-SDK-6201): the one-time token and the config reader. The whole object runs over a real socket in
//! `iyakki-compose/tests/runner_real.rs` (Linux only).

use super::*;

fn now() -> Instant {
    Instant::now()
}

#[test]
fn a_token_is_spent_by_the_first_answer_and_only_fits_its_own_account_workspace_kind_and_line() {
    let mut p = Pending::default();
    let t = p.add("ann", "Shop", Kind::Test, "cargo test", now()).unwrap();
    assert!(p.take("nope", "ann", "Shop", Kind::Test, "cargo test", now()).is_err(), "an unknown token");
    assert!(p.take(&t, "bob", "Shop", Kind::Test, "cargo test", now()).unwrap_err().contains("not for this run"), "another account");
    // a wrong try spent it: it cannot be tried again with the right words
    assert!(p.take(&t, "ann", "Shop", Kind::Test, "cargo test", now()).is_err());
    let t = p.add("ann", "Shop", Kind::Test, "cargo test", now()).unwrap();
    assert!(p.take(&t, "ann", "Other", Kind::Test, "cargo test", now()).is_err(), "another workspace");
    let t = p.add("ann", "Shop", Kind::Test, "cargo test", now()).unwrap();
    assert!(p.take(&t, "ann", "Shop", Kind::Coverage, "cargo test", now()).is_err(), "another kind");
    let t = p.add("ann", "Shop", Kind::Test, "cargo test", now()).unwrap();
    assert!(p.take(&t, "ann", "Shop", Kind::Test, "cargo test --all", now()).unwrap_err().contains("changed"), "another line");
    let t = p.add("ann", "Shop", Kind::Test, "cargo test", now()).unwrap();
    assert!(p.take(&t, "ann", "Shop", Kind::Test, "cargo test", now()).is_ok());
    assert!(p.take(&t, "ann", "Shop", Kind::Test, "cargo test", now()).unwrap_err().contains("already answered"), "spent");
}

#[test]
fn a_late_answer_is_refused_and_the_waiting_plans_are_few() {
    let mut p = Pending::default();
    let t = p.add("ann", "Shop", Kind::Test, "x", now()).unwrap();
    let late = now() + Duration::from_secs(TOKEN_SECONDS + 1);
    assert!(p.take(&t, "ann", "Shop", Kind::Test, "x", late).unwrap_err().contains("timed out"));
    let mut q = Pending::default();
    for _ in 0..MAX_PENDING {
        q.add("ann", "Shop", Kind::Test, "x", now()).unwrap();
    }
    assert!(q.add("ann", "Shop", Kind::Test, "x", now()).is_err(), "too many waiting");
    // plans that timed out make room
    assert!(q.add("ann", "Shop", Kind::Test, "x", now() + Duration::from_secs(TOKEN_SECONDS + 1)).is_ok());
}

#[test]
fn the_config_is_read_only_from_a_plain_bounded_file_inside_the_folder() {
    let d = std::env::temp_dir().join(format!("iyakki-runner-cfg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join(".iyakki")).unwrap();
    let cfg = FolderConfig(d.clone());
    assert!(cfg.project_json("w").unwrap_err().contains("no .iyakki/project.json"));
    std::fs::write(d.join(".iyakki/project.json"), r#"{"commands":{"test":"cargo test"}}"#).unwrap();
    assert!(cfg.project_json("w").unwrap().contains("cargo test"));
    std::fs::write(d.join(".iyakki/project.json"), "x".repeat(CONFIG_CAP as usize + 1)).unwrap();
    assert!(cfg.project_json("w").unwrap_err().contains("too big"));
    std::fs::remove_file(d.join(".iyakki/project.json")).unwrap();
    std::os::unix::fs::symlink("/etc/hostname", d.join(".iyakki/project.json")).unwrap();
    assert!(cfg.project_json("w").unwrap_err().contains("no .iyakki/project.json"), "a link is not followed");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_screen_sends_only_two_words_as_a_kind() {
    assert!(RunnerObj::kind("test").is_ok() && RunnerObj::kind("coverage").is_ok());
    for bad in ["deploy", "Test", "test ", "", "test; id", "/bin/sh"] {
        assert!(RunnerObj::kind(bad).is_err(), "{bad:?}");
    }
}
