//! The real command runner of fleet work (F-FLEET-28): what `layer_versions` answers. No process is started by these tests.

use std::sync::Arc;

use super::*;

fn runner(words: Option<Vec<String>>) -> ProcessRunner {
    ProcessRunner { cwd: std::path::PathBuf::from("."), tests: None, build: None, logs: None, layers: words.map(|w| Arc::new(move || w.clone()) as Arc<dyn Fn() -> Vec<String> + Send + Sync>) }
}

#[test]
fn layer_versions_answers_with_one_line_for_each_layer_in_force() {
    let r = runner(Some(vec!["core=0.1.0-alpha.15".into(), "apps=0.1.0-alpha.14".into()]));
    assert_eq!(r.run(&Command::LayerVersions).unwrap(), "core=0.1.0-alpha.15\napps=0.1.0-alpha.14");
}

#[test]
fn layer_versions_on_a_system_without_a_record_says_so_instead_of_answering_with_nothing() {
    for r in [runner(None), runner(Some(vec![]))] {
        let e = r.run(&Command::LayerVersions).unwrap_err();
        assert!(e.contains("no record"), "{e}");
    }
}

#[test]
fn the_commands_that_need_a_setup_still_say_so_in_words() {
    let e = runner(None).run(&Command::RunTests { profile: String::new() }).unwrap_err();
    assert!(e.contains("no setup") && e.contains("run_tests"), "{e}");
}

// F-FLEET-28: run_tests runs the open workspace's own test command, in its folder, and says what it printed
fn with_tests(root: Option<std::path::PathBuf>, program: &str, args: &[&str]) -> ProcessRunner {
    let (program, args) = (program.to_string(), args.iter().map(|a| a.to_string()).collect::<Vec<_>>());
    ProcessRunner { cwd: std::path::PathBuf::from("."), tests: Some(Arc::new(move || root.clone().map(|r| (r, program.clone(), args.clone())))), build: None, logs: None, layers: None }
}

#[test]
fn run_tests_runs_the_workspaces_test_command_in_its_folder_and_answers_with_what_it_printed() {
    let dir = crate::testdir::outside_project("fleetexec", "runtests");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("marker.txt"), "seen from the workspace\n").unwrap();
    let r = with_tests(Some(dir), "sh", &["-c", "cat marker.txt; echo 12 passed"]);
    let out = r.run(&Command::RunTests { profile: String::new() }).unwrap();
    assert!(out.contains("seen from the workspace") && out.contains("12 passed"), "{out}");
}

#[test]
fn a_failing_test_command_a_named_profile_and_no_open_workspace_each_end_in_words() {
    let dir = crate::testdir::outside_project("fleetexec", "runtests-bad");
    std::fs::create_dir_all(&dir).unwrap();
    let e = with_tests(Some(dir.clone()), "sh", &["-c", "echo 3 failed; exit 1"]).run(&Command::RunTests { profile: String::new() }).unwrap_err();
    assert!(e.contains("ended with") && e.contains("3 failed"), "{e}");
    let e = with_tests(Some(dir), "sh", &["-c", "exit 0"]).run(&Command::RunTests { profile: "slow".into() }).unwrap_err();
    assert!(e.contains("profile") && e.contains("slow"), "{e}");
    let e = with_tests(None, "sh", &["-c", "exit 0"]).run(&Command::RunTests { profile: String::new() }).unwrap_err();
    assert!(e.contains("no project is open"), "{e}");
}

// F-FLEET-28: build runs the workspace's build command for a named target; collect_logs answers with the last lines of the host's own log
fn with_build(root: Option<std::path::PathBuf>, program: &str, args: &[&str]) -> ProcessRunner {
    let (program, args) = (program.to_string(), args.iter().map(|a| a.to_string()).collect::<Vec<_>>());
    ProcessRunner {
        cwd: std::path::PathBuf::from("."),
        tests: None,
        build: Some(Arc::new(move |target: &str| {
            root.clone().map(|r| {
                let mut a = args.clone();
                a.push(target.to_string());
                (r, program.clone(), a)
            })
        })),
        logs: None,
        layers: None,
    }
}

fn with_logs(lines: &[&str]) -> ProcessRunner {
    let all: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    ProcessRunner {
        cwd: std::path::PathBuf::from("."),
        tests: None,
        build: None,
        logs: Some(Arc::new(move |n: u32| all[all.len().saturating_sub(n as usize)..].to_vec())),
        layers: None,
    }
}

#[test]
fn build_runs_the_workspaces_build_command_in_its_folder_with_the_target_as_the_last_argument() {
    let dir = crate::testdir::outside_project("fleetexec", "build");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("marker.txt"), "built here\n").unwrap();
    let r = with_build(Some(dir), "sh", &["-c", "cat marker.txt; echo target=$0", "x"]);
    let out = r.run(&Command::Build { target: "release".into() }).unwrap();
    assert!(out.contains("built here") && out.contains("target=x"), "{out}");
}

#[test]
fn build_without_a_setup_or_without_an_open_project_or_with_a_failing_build_ends_in_words() {
    let e = runner(None).run(&Command::Build { target: "all".into() }).unwrap_err();
    assert!(e.contains("no setup") && e.contains("build"), "{e}");
    let e = with_build(None, "sh", &["-c", "exit 0"]).run(&Command::Build { target: "all".into() }).unwrap_err();
    assert!(e.contains("no project is open"), "{e}");
    let dir = crate::testdir::outside_project("fleetexec", "build-bad");
    std::fs::create_dir_all(&dir).unwrap();
    let e = with_build(Some(dir), "sh", &["-c", "echo 2 errors; exit 1", "y"]).run(&Command::Build { target: "all".into() }).unwrap_err();
    assert!(e.contains("ended with") && e.contains("2 errors"), "{e}");
}

#[test]
fn collect_logs_answers_with_the_last_lines_asked_for_and_says_so_when_there_is_no_log() {
    let r = with_logs(&["one", "two", "three"]);
    assert_eq!(r.run(&Command::CollectLogs { lines: 2 }).unwrap(), "two\nthree");
    assert_eq!(r.run(&Command::CollectLogs { lines: 50 }).unwrap(), "one\ntwo\nthree");
    let e = with_logs(&[]).run(&Command::CollectLogs { lines: 5 }).unwrap_err();
    assert!(e.contains("no log lines"), "{e}");
    let e = runner(None).run(&Command::CollectLogs { lines: 5 }).unwrap_err();
    assert!(e.contains("no setup") && e.contains("collect_logs"), "{e}");
}

// D-SECR-9 (R-9): `git_fetch` reaches a remote the workspace already has, or a folder under the workspace; never an address the master names
fn git_in(dir: &std::path::Path, args: &[&str]) -> bool {
    { use std::process::Command as Proc; Proc::new("git") }.arg("-C").arg(dir).args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(args).output().is_ok_and(|o| o.status.success())
}

#[test]
fn git_fetch_takes_only_a_remote_the_workspace_has_or_a_folder_under_it_and_a_plain_branch() {
    let root = std::env::temp_dir().join(format!("iyakki-gitfetch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (work, outside, inside) = (root.join("work"), root.join("outside"), root.join("work/sub"));
    for d in [&work, &outside, &inside] {
        std::fs::create_dir_all(d).unwrap();
    }
    assert!(git_in(&outside, &["init", "-q", "-b", "main"]) && git_in(&outside, &["commit", "-q", "--allow-empty", "-m", "o"]));
    assert!(git_in(&inside, &["init", "-q", "-b", "main"]) && git_in(&inside, &["commit", "-q", "--allow-empty", "-m", "i"]));
    assert!(git_in(&work, &["init", "-q", "-b", "main"]) && git_in(&work, &["commit", "-q", "--allow-empty", "-m", "w"]));
    assert!(git_in(&work, &["remote", "add", "origin", outside.to_str().unwrap()]));
    let r = ProcessRunner { cwd: work.clone(), tests: None, build: None, logs: None, layers: None };
    let fetch = |remote: &str, branch: &str| r.run(&Command::GitFetch { remote: remote.into(), branch: branch.into() });
    // refused, and nothing is contacted
    for remote in [outside.to_str().unwrap(), "https://example.invalid/x.git", "file:///etc", "ssh://host/x", "../outside"] {
        let e = fetch(remote, "main").unwrap_err();
        assert!(e.contains("remote") && e.contains("refused"), "{remote}: {e}");
    }
    let e = fetch("origin", "main:refs/heads/planted").unwrap_err();
    assert!(e.contains("branch") && e.contains("refused"), "{e}");
    assert!(!git_in(&work, &["rev-parse", "--verify", "-q", "refs/heads/planted"]), "no ref was made");
    // allowed: a configured remote, and a folder inside the workspace
    assert!(fetch("origin", "main").is_ok());
    assert!(fetch(inside.to_str().unwrap(), "main").is_ok());
    let _ = std::fs::remove_dir_all(&root);
}
