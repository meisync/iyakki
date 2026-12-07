//! Tests of the project runner (F-SDK-6201, slice 1): only the project's own `test` and `coverage` commands, only after the person said yes to the exact line,
//! audited by name, no free text from the screen, the output bounded. They run over fakes (no program is started).

use super::*;
use std::sync::Mutex;

const CONFIG: &str = r#"{"name":"demo","commands":{"test":"cargo test --workspace","coverage":"cargo llvm-cov --lcov","deploy":"rm -rf /"}}"#;

struct Config(Result<String, String>);
impl ProjectConfig for Config {
    fn project_json(&self, _workspace: &str) -> Result<String, String> {
        self.0.clone()
    }
}

struct Asks {
    yes: bool,
    seen: Mutex<Vec<String>>,
}
impl Approver for Asks {
    fn approve(&self, _user: &str, workspace: &str, kind: Kind, line: &str) -> bool {
        self.seen.lock().unwrap().push(format!("{workspace} {} {line}", kind.name()));
        self.yes
    }
}

#[derive(Default)]
struct Ran {
    started: Mutex<Vec<(Vec<String>, String)>>,
    code: i32,
    text: String,
}
impl Exec for Ran {
    fn run(&self, argv: &[String], workspace: &str) -> Result<RunOutput, String> {
        self.started.lock().unwrap().push((argv.to_vec(), workspace.to_string()));
        Ok(RunOutput { code: self.code, text: self.text.clone() })
    }
}

type Lines = Arc<Mutex<Vec<String>>>;

fn runner(config: Result<String, String>, yes: bool, ran: Arc<Ran>) -> (AuditedRunner, Arc<Asks>, Lines) {
    let asks = Arc::new(Asks { yes, seen: Mutex::default() });
    let lines: Lines = Arc::default();
    let sink = lines.clone();
    let r = AuditedRunner::new("amy", Arc::new(Config(config)), asks.clone(), ran, Arc::new(move |who: &str, action: &str, subject: &str| sink.lock().unwrap().push(format!("{who} {action} {subject}"))));
    (r, asks, lines)
}

#[test]
fn only_the_test_and_coverage_commands_of_the_projects_own_config_are_read_and_as_plain_words() {
    let c = commands_from_config(CONFIG).unwrap();
    assert_eq!(c.iter().map(|c| (c.kind, c.argv.join(" "))).collect::<Vec<_>>(), vec![(Kind::Test, "cargo test --workspace".to_string()), (Kind::Coverage, "cargo llvm-cov --lcov".to_string())], "the `deploy` command must never be offered");
    for bad in ["cargo test; rm -rf /", "cargo test | tee x", "cargo test $(id)", "cargo test `id`", "cargo test > /etc/x", "sh -c 'cargo test'", "cargo test\nrm x", "cargo test && cargo build"] {
        let e = commands_from_config(&format!(r#"{{"commands":{{"test":{}}}}}"#, serde_json::to_string(bad).unwrap())).expect_err(bad);
        assert!(e.contains("plain program"), "{bad}: {e}");
    }
    assert!(commands_from_config(r#"{"commands":{"test":7}}"#).is_err(), "a command that is not text is refused");
    assert!(commands_from_config("not json").is_err());
    assert!(commands_from_config(r#"{"name":"x"}"#).unwrap().is_empty());
}

#[test]
fn a_name_that_is_not_test_or_coverage_is_never_a_kind_so_the_screen_cannot_send_a_command() {
    assert_eq!(Kind::parse("test"), Some(Kind::Test));
    assert_eq!(Kind::parse("coverage"), Some(Kind::Coverage));
    for free in ["rm -rf /", "Test", "deploy", "", "test ", "cargo test"] {
        assert_eq!(Kind::parse(free), None, "{free}");
    }
}

#[test]
fn the_person_is_asked_with_the_exact_line_and_the_program_starts_only_after_yes_then_one_audit_line_names_the_workspace_and_the_outcome() {
    let ran = Arc::new(Ran { code: 0, text: "all passed\n".into(), ..Ran::default() });
    let (r, asks, lines) = runner(Ok(CONFIG.into()), true, ran.clone());
    let out = r.run("demo", Kind::Test).unwrap();
    assert_eq!((out.code, out.text.as_str()), (0, "all passed\n"));
    assert_eq!(*asks.seen.lock().unwrap(), vec!["demo test cargo test --workspace".to_string()]);
    assert_eq!(*ran.started.lock().unwrap(), vec![(vec!["cargo".to_string(), "test".to_string(), "--workspace".to_string()], "demo".to_string())]);
    assert_eq!(*lines.lock().unwrap(), vec!["amy runner.test demo passed".to_string()]);
}

#[test]
fn a_no_from_the_person_starts_nothing_and_is_audited_as_denied() {
    let ran = Arc::new(Ran::default());
    let (r, _, lines) = runner(Ok(CONFIG.into()), false, ran.clone());
    let e = r.run("demo", Kind::Coverage).expect_err("the person said no");
    assert!(e.contains("not approved"), "{e}");
    assert!(ran.started.lock().unwrap().is_empty(), "a program started without a yes");
    assert_eq!(*lines.lock().unwrap(), vec!["amy runner.denied demo coverage".to_string()]);
}

#[test]
fn a_project_with_no_such_command_says_where_to_set_it_and_asks_and_starts_nothing() {
    let ran = Arc::new(Ran::default());
    let (r, asks, lines) = runner(Ok(r#"{"commands":{"coverage":"cargo llvm-cov"}}"#.into()), true, ran.clone());
    let e = r.run("demo", Kind::Test).expect_err("no test command");
    assert!(e.contains(".iyakki/project.json"), "{e}");
    assert!(asks.seen.lock().unwrap().is_empty() && ran.started.lock().unwrap().is_empty());
    assert_eq!(*lines.lock().unwrap(), vec!["amy runner.refused demo test".to_string()]);
    // a config that cannot be read is a sentence too, and changes nothing
    let (r, _, _) = runner(Err("no such workspace".into()), true, ran.clone());
    assert!(r.run("nope", Kind::Test).unwrap_err().contains("no such workspace"));
}

#[test]
fn a_failing_run_is_reported_with_its_code_and_audited_as_failed_and_the_audit_never_holds_the_line_or_the_output() {
    let ran = Arc::new(Ran { code: 101, text: "SECRET-TOKEN-in-output".into(), ..Ran::default() });
    let (r, _, lines) = runner(Ok(CONFIG.into()), true, ran);
    let out = r.run("demo", Kind::Test).unwrap();
    assert_eq!(out.code, 101);
    let all = lines.lock().unwrap().join("\n");
    assert_eq!(all, "amy runner.test demo failed");
    assert!(!all.contains("cargo") && !all.contains("SECRET"), "{all}");
}

#[test]
fn the_output_is_bounded_to_the_last_64_kib_so_a_noisy_run_cannot_fill_the_board() {
    let big = "x".repeat(200_000) + "THE-END";
    let ran = Arc::new(Ran { code: 0, text: big, ..Ran::default() });
    let (r, _, _) = runner(Ok(CONFIG.into()), true, ran);
    let out = r.run("demo", Kind::Test).unwrap();
    assert!(out.text.len() <= MAX_OUTPUT + 64, "{}", out.text.len());
    assert!(out.text.ends_with("THE-END"), "the end of the output is the part that is kept");
    assert!(out.text.starts_with("[output cut"), "the cut is said");
}
