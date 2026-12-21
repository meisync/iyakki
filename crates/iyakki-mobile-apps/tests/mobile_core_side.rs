//! F-MOB-182 (written before the code; red, then green): the computer's real side of the two browsers, over the SDK's own ports and no new scope.
//! `FilesBrowse` is a [`BrowsePort`] over the person's workspace list (`AgentsPort`) and the core's files port (`FilesPort`, which asks its own
//! permission); `FilesMatrix` is a [`FeaturePort`] that reads the FEATURES.md of a workspace through the same files port. Fakes stand for the core.
use iyakki_mobile_apps::browse::{dir_read, file_read, serve_browse};
use iyakki_mobile_apps::core_side::{FilesBrowse, FilesMatrix};
use iyakki_mobile_apps::features::{page_read, serve_features};
use iyakki_mobile_apps::scope::ScopeSet;
use iyakki_mobile_apps::wire::Answer;
use iyakki_ui_sdk::agentinbox::{AgentRun, MemAgents};
use iyakki_ui_sdk::files::MemFiles;
use iyakki_ui_sdk::work::WorkspaceRun;

fn space(name: &str, folder: &str) -> WorkspaceRun {
    WorkspaceRun { session: name.into(), folder: folder.into(), ..WorkspaceRun::default() }
}

fn core() -> (MemAgents, MemFiles) {
    let mut a = MemAgents::new();
    a.set_workspaces(vec![space("shop", "/home/ann/work/shop"), space("loose", ""), space("odd", "/home/ann/../root")]);
    a.set(vec![AgentRun { id: "t1".into(), workspace: "shop".into(), title: "Tests".into(), ..AgentRun::default() }, AgentRun { id: "t2".into(), workspace: "blog".into(), title: "Feed".into(), ..AgentRun::default() }], 1);
    let mut f = MemFiles::new();
    f.put("work/shop/src/main.rs", "fn main() {}\n");
    f.put("work/shop/README.md", "hello");
    f.put("work/shop/FEATURES.md", "| ID | Feature | Phase | Status | Pri | Impl/Test | Manual | Tests | Notes |\n|---|---|---|---|---|---|---|---|---|\n| F-A-1 | One | P1 | partial | P1 | 100/50 | needed | — | n |\n| F-A-2 | Two | P1 | done | P1 | 100/100 | none | `t::t` | n |\n");
    (a, f)
}

fn browse(a: &mut MemAgents, f: &mut MemFiles, line: &str, audit: &mut Vec<String>) -> Answer {
    let mut port = FilesBrowse::new(a, f, "/home/ann");
    Answer::parse(&serve_browse(&mut port, ScopeSet::phone_default(), line, &mut |x, y| audit.push(format!("{x} {y}")))).unwrap()
}

#[test]
fn a_workspace_name_becomes_its_folder_under_the_home_and_the_files_port_lists_and_reads_it() {
    let (mut a, mut f) = core();
    let mut audit = Vec::new();
    let l = dir_read(&browse(&mut a, &mut f, "call 1 browse.dir\tshop\t", &mut audit).result.unwrap());
    assert_eq!(l.entries.iter().map(|e| (e.name.as_str(), e.dir)).collect::<Vec<_>>(), vec![("src", true), ("FEATURES.md", false), ("README.md", false)]);
    let l = dir_read(&browse(&mut a, &mut f, "call 2 browse.dir\tshop\tsrc", &mut audit).result.unwrap());
    assert_eq!(l.entries[0].name, "main.rs");
    let p = file_read(&browse(&mut a, &mut f, "call 3 browse.file\tshop\tsrc/main.rs", &mut audit).result.unwrap());
    assert_eq!((p.text.as_str(), p.size), ("fn main() {}\n", 13));
}

#[test]
fn a_workspace_that_is_unknown_has_no_folder_or_a_folder_that_climbs_is_refused_in_words() {
    let (mut a, mut f) = core();
    let mut audit = Vec::new();
    for ws in ["nope", "loose", "odd"] {
        let e = browse(&mut a, &mut f, &format!("call 1 browse.dir\t{ws}\t"), &mut audit).result.unwrap_err();
        assert_eq!(e.0, "refused", "{ws}");
    }
    // a folder outside the home is not reached by cutting the prefix
    let mut a2 = MemAgents::new();
    a2.set_workspaces(vec![space("tmp", "/tmp/x")]);
    let e = browse(&mut a2, &mut f, "call 2 browse.dir\ttmp\t", &mut audit).result.unwrap_err();
    assert!(e.1.contains("outside"), "{}", e.1);
}

#[test]
fn the_files_ports_own_refusal_and_an_unavailable_files_port_come_back_in_its_words() {
    let (mut a, _) = core();
    let mut off = MemFiles::unavailable();
    let mut audit = Vec::new();
    assert_eq!(browse(&mut a, &mut off, "call 1 browse.dir\tshop\t", &mut audit).result.unwrap_err().0, "unavailable");
    let (mut a, mut f) = core();
    let e = browse(&mut a, &mut f, "call 2 browse.file\tshop\tnone.txt", &mut audit).result.unwrap_err();
    assert_eq!(e, ("refused".to_string(), "that file cannot be read".to_string()));
}

#[test]
fn the_runs_of_a_workspace_are_the_inbox_runs_of_that_workspace_only() {
    let (mut a, mut f) = core();
    let mut audit = Vec::new();
    let runs = iyakki_mobile_apps::wire::agents_read(&browse(&mut a, &mut f, "call 1 browse.runs\tshop", &mut audit).result.unwrap()).runs;
    assert_eq!(runs.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), vec!["t1"]);
}

#[test]
fn the_feature_matrix_is_read_from_the_first_workspace_that_holds_one_and_no_row_offers_a_call_yet() {
    let (mut a, mut f) = core();
    let mut m = FilesMatrix::new(&mut a, &mut f, "/home/ann");
    let line = "call 1 features.page\t\t\t\t0";
    let ans = Answer::parse(&serve_features(&mut m, ScopeSet::phone_default(), line, &mut |_, _| {})).unwrap();
    let p = page_read(&ans.result.unwrap());
    assert_eq!((p.total, p.rows[0].id.as_str()), (2, "F-A-1"));
    // the core offers no call for any row: Run is refused even with the control scope
    let ctl = ScopeSet::phone_default().with(iyakki_mobile_apps::scope::Scope::WorkControl);
    let e = Answer::parse(&serve_features(&mut m, ctl, "call 2 features.act\tF-A-1", &mut |_, _| {})).unwrap().result.unwrap_err();
    assert_eq!(e.0, "refused");
    // no workspace with a matrix: a sentence, not an empty list
    let mut a2 = MemAgents::new();
    a2.set_workspaces(vec![space("shop", "/home/ann/work/shop")]);
    let mut empty = MemFiles::new();
    let mut m2 = FilesMatrix::new(&mut a2, &mut empty, "/home/ann");
    let e = Answer::parse(&serve_features(&mut m2, ScopeSet::phone_default(), line, &mut |_, _| {})).unwrap().result.unwrap_err();
    assert_eq!(e.0, "refused");
    assert!(e.1.contains("feature matrix"), "{}", e.1);
}
