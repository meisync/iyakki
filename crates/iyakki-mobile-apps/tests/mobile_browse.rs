//! F-MOB-176..180 (written before the code; red, then green): the phone's WORKSPACE BROWSER. The computer serves `browse.dir`,
//! `browse.file` and `browse.runs` under `work.read`, over a port that checks the person's own rights; the phone only asks, keeps the last
//! answer and never touches a file itself. Path rules, the listing, the preview, bounds and audit are plain Rust here (a fake port).
use iyakki_mobile_apps::browse::{
    clean_path, crumbs, dir_read, is_secret_name, parent_of, serve_browse, BrowsePort, DirEntry, FilePreview, MemBrowse, MAX_PREVIEW,
};
use iyakki_mobile_apps::scope::{needed, Scope, ScopeSet};
use iyakki_mobile_apps::wire::Answer;
use iyakki_ui_sdk::agentinbox::AgentRun;
use iyakki_ui_sdk::work::WorkError;

fn entry(name: &str, dir: bool, size: u64) -> DirEntry {
    DirEntry { name: name.into(), dir, size, mtime: 1000 }
}

fn computer() -> MemBrowse {
    let mut m = MemBrowse::new();
    m.add_dir("shop", "", vec![entry("zeta.txt", false, 5), entry("src", true, 0), entry("Alpha.md", false, 12), entry(".env", false, 30), entry("docs", true, 0)]);
    m.add_dir("shop", "src", vec![entry("main.rs", false, 40)]);
    m.add_file("shop", "src/main.rs", "fn main() {}\n");
    m.add_file("shop", ".env", "TOKEN=SECRETVALUE\n");
    m.add_binary("shop", "logo.png");
    m.add_runs("shop", vec![AgentRun { id: "task-1".into(), workspace: "shop".into(), title: "Write the tests".into(), state: "running".into(), ..AgentRun::default() }]);
    m
}

fn ask(m: &mut MemBrowse, scopes: ScopeSet, line: &str, audit: &mut Vec<String>) -> Answer {
    Answer::parse(&serve_browse(m, scopes, line, &mut |a, d| audit.push(format!("{a} {d}")))).unwrap()
}

#[test]
fn paths_are_relative_clean_and_never_leave_the_workspace() {
    assert_eq!(clean_path(""), Ok(String::new()));
    assert_eq!(clean_path("src/./main.rs"), Ok("src/main.rs".into()));
    assert_eq!(clean_path("src//lib/"), Ok("src/lib".into()));
    for bad in ["/etc/passwd", "../x", "a/../../b", "a/..", "C:\\x", "a\\b", "a\0b", "a\nb"] {
        assert!(clean_path(bad).is_err(), "{bad:?} must be refused");
    }
    assert!(clean_path(&"a/".repeat(40)).is_err(), "too deep");
    assert!(clean_path(&"x".repeat(600)).is_err(), "too long");
    assert_eq!(parent_of("src/lib/a.rs"), "src/lib");
    assert_eq!(parent_of("src"), "");
    assert_eq!(parent_of(""), "");
    assert_eq!(crumbs("src/lib"), vec![("".to_string(), "shop".to_string()), ("src".into(), "src".into()), ("src/lib".into(), "lib".into())].into_iter().map(|(p, n)| (p, if n == "shop" { String::new() } else { n })).collect::<Vec<_>>());
}

#[test]
fn secret_looking_names_are_marked_so_a_preview_is_refused() {
    for n in [".env", ".env.local", "id_rsa", "id_ed25519", "server.pem", "my.key", "credentials.json", ".netrc"] {
        assert!(is_secret_name(n), "{n}");
    }
    for n in ["main.rs", "keyboard.rs", "environment.md", "README.md"] {
        assert!(!is_secret_name(n), "{n}");
    }
}

#[test]
fn the_call_names_need_the_read_scope_and_nothing_else() {
    for c in ["browse.dir", "browse.file", "browse.runs"] {
        assert_eq!(needed(c), Some(Scope::WorkRead), "{c}");
    }
}

#[test]
fn a_folder_lists_folders_first_then_names_without_case_and_the_phone_reads_it_back() {
    let mut m = computer();
    let mut audit = Vec::new();
    let a = ask(&mut m, ScopeSet::phone_default(), "call 1 browse.dir\tshop\t", &mut audit);
    let l = dir_read(&a.result.unwrap());
    assert_eq!(l.entries.iter().map(|e| (e.name.as_str(), e.dir)).collect::<Vec<_>>(), vec![("docs", true), ("src", true), (".env", false), ("Alpha.md", false), ("zeta.txt", false)]);
    assert!(!l.truncated);
    let a = ask(&mut m, ScopeSet::phone_default(), "call 2 browse.dir\tshop\tsrc", &mut audit);
    assert_eq!(dir_read(&a.result.unwrap()).entries[0].name, "main.rs");
    assert!(audit.is_empty(), "reads are not audited one by one: {audit:?}");
}

#[test]
fn a_huge_folder_is_cut_at_the_bound_and_says_so() {
    let mut m = MemBrowse::new();
    m.add_dir("big", "", (0..700).map(|i| entry(&format!("f{i:04}"), false, 1)).collect());
    let mut audit = Vec::new();
    let l = dir_read(&ask(&mut m, ScopeSet::phone_default(), "call 1 browse.dir\tbig\t", &mut audit).result.unwrap());
    assert_eq!(l.entries.len(), 500);
    assert!(l.truncated);
    assert_eq!(l.total, 700);
}

#[test]
fn a_bad_or_escaping_path_is_refused_before_the_port_is_touched() {
    let mut m = computer();
    let mut audit = Vec::new();
    for line in ["call 1 browse.dir\tshop\t../other", "call 2 browse.file\tshop\t/etc/passwd", "call 3 browse.dir\tshop", "call 4 browse.dir\t../x\t"] {
        let a = ask(&mut m, ScopeSet::phone_default(), line, &mut audit);
        assert_eq!(a.result.unwrap_err().0, "bad_request", "{line}");
    }
    assert_eq!(m.touched, 0, "the port must not be asked");
}

#[test]
fn without_the_read_scope_nothing_is_listed_and_the_refusal_is_audited_by_names() {
    let mut m = computer();
    let mut audit = Vec::new();
    let a = ask(&mut m, ScopeSet::none(), "call 1 browse.dir\tshop\tsrc", &mut audit);
    assert_eq!(a.result.unwrap_err().0, "scope");
    assert_eq!(m.touched, 0);
    assert_eq!(audit.len(), 1);
    assert!(audit[0].starts_with("mobile.call.refused browse.dir"), "{audit:?}");
}

#[test]
fn a_text_file_previews_and_a_secret_a_binary_or_a_missing_one_does_not() {
    let mut m = computer();
    let mut audit = Vec::new();
    let a = ask(&mut m, ScopeSet::phone_default(), "call 1 browse.file\tshop\tsrc/main.rs", &mut audit);
    let body = a.result.unwrap();
    assert_eq!(iyakki_mobile_apps::browse::file_read(&body).text, "fn main() {}\n");
    let e = ask(&mut m, ScopeSet::phone_default(), "call 2 browse.file\tshop\t.env", &mut audit).result.unwrap_err();
    assert_eq!(e.0, "refused");
    assert!(!e.1.contains("SECRETVALUE"));
    let e = ask(&mut m, ScopeSet::phone_default(), "call 3 browse.file\tshop\tlogo.png", &mut audit).result.unwrap_err();
    assert!(e.1.contains("not text"), "{}", e.1);
    let e = ask(&mut m, ScopeSet::phone_default(), "call 4 browse.file\tshop\tnone.txt", &mut audit).result.unwrap_err();
    assert_eq!(e.0, "refused");
    // opening a file is audited by the workspace and the path's name, never by the content
    assert!(audit.iter().any(|l| l.starts_with("mobile.call.file shop src/main.rs")), "{audit:?}");
    assert!(audit.iter().all(|l| !l.contains("fn main") && !l.contains("SECRETVALUE")), "{audit:?}");
}

#[test]
fn a_long_file_is_cut_at_the_preview_bound_on_a_character_edge_and_says_so() {
    let mut m = MemBrowse::new();
    m.add_file("w", "big.txt", &"é".repeat(MAX_PREVIEW));
    let mut audit = Vec::new();
    let p: FilePreview = iyakki_mobile_apps::browse::file_read(&ask(&mut m, ScopeSet::phone_default(), "call 1 browse.file\tw\tbig.txt", &mut audit).result.unwrap());
    assert!(p.truncated);
    assert!(p.text.len() <= MAX_PREVIEW);
    assert_eq!(p.size as usize, 2 * MAX_PREVIEW);
    assert!(p.text.chars().all(|c| c == 'é'));
}

#[test]
fn a_workspaces_runs_are_listed_by_its_name_and_a_port_that_cannot_says_so() {
    let mut m = computer();
    let mut audit = Vec::new();
    let a = ask(&mut m, ScopeSet::phone_default(), "call 1 browse.runs\tshop", &mut audit);
    let runs = iyakki_mobile_apps::wire::agents_read(&a.result.unwrap()).runs;
    assert_eq!((runs[0].id.as_str(), runs[0].title.as_str()), ("task-1", "Write the tests"));
    m.fail = Some(WorkError::Unavailable);
    let e = ask(&mut m, ScopeSet::phone_default(), "call 2 browse.runs\tshop", &mut audit).result.unwrap_err();
    assert_eq!(e.0, "unavailable");
    let _: &mut dyn BrowsePort = &mut m;
}
