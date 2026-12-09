//! The real command runner of fleet work (F-FLEET-28): what `layer_versions` answers. No process is started by these tests.

use std::sync::Arc;

use super::*;

fn runner(words: Option<Vec<String>>) -> ProcessRunner {
    ProcessRunner { cwd: std::path::PathBuf::from("."), tests: None, layers: words.map(|w| Arc::new(move || w.clone()) as Arc<dyn Fn() -> Vec<String> + Send + Sync>) }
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
    ProcessRunner { cwd: std::path::PathBuf::from("."), tests: Some(Arc::new(move || root.clone().map(|r| (r, program.clone(), args.clone())))), layers: None }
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
