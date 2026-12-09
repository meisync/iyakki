//! The chat tools of the third GIT slice: which ask and which are free, and that each one calls the function the screen's control calls (the plan, the refusal and the sentence
//! are the screen's own), over the in-memory port.

use iyakki_ui_sdk::git::HostAsk;

use super::*;

fn app(mem: &MemGit) -> GitApp {
    GitApp::new(Box::new(mem.clone()))
}

fn hosts() -> MemGit {
    let m = MemGit::demo();
    m.demo_hosts();
    m
}

fn runs(m: &MemGit) -> Vec<String> {
    m.asked().into_iter().filter(|a| a.starts_with("run ")).collect()
}

fn nets(m: &MemGit) -> Vec<String> {
    m.asked().into_iter().filter(|a| a.starts_with("start-net ")).collect()
}

#[test]
fn the_reads_are_free_and_what_changes_a_clone_or_leaves_this_computer_asks() {
    let specs = tool_specs();
    let ask = |n: &str| specs.iter().find(|s| s.name == n).unwrap_or_else(|| panic!("no tool {n}")).ask;
    for free in ["git_hosts", "git_host_repos", "git_repo_files", "git_repo_file", "git_repo_refs", "git_repo_issues", "git_branches", "git_parts", "git_job", "git_diff_view", "git_copilot_results", "git_readme_pictures", "git_readme_links"] {
        assert!(!ask(free), "{free} only reads");
    }
    for asks in ["git_repo_copy_address", "git_repo_open_web", "git_branch_create", "git_branch_switch", "git_amend", "git_stage_parts", "git_fetch", "git_pull", "git_push", "git_clone", "git_host_trust", "git_stop_waiting", "git_copilot_apply", "git_readme_web_pictures"] {
        assert!(ask(asks), "{asks} changes something or sends something");
    }
    assert_eq!(specs.len(), 27);
    assert!(specs.iter().all(|s| s.name.starts_with("git_") && s.schema.starts_with('{')));
}

#[test]
fn the_hosts_and_a_connections_repositories_are_read_by_tool_and_a_slow_host_says_to_ask_again() {
    let mem = hosts();
    let mut a = app(&mem);
    let h = a.run_tool("git_hosts", "{}").unwrap();
    assert!(h.contains("gh: Work GitHub (GitHub, github.example.org) signs in with token in the vault; test: worked") && h.contains("gl: Lab server") && h.contains("did not work") && h.contains("ssh: Backup box") && h.contains("not tested"), "{h}");
    let r = a.run_tool("git_host_repos", "{\"host\":\"gh\"}").unwrap();
    assert!(r.contains("team/website: The public site") && r.contains("team/tools (private): Small tools"), "{r}");
    let f = a.run_tool("git_host_repos", "{\"host\":\"gh\",\"filter\":\"gadget\"}").unwrap();
    assert!(f.contains("team/gadget") && !f.contains("team/website"), "{f}");
    assert!(a.run_tool("git_host_repos", "{\"host\":\"ssh\"}").unwrap_err().contains("has no API"));
    assert!(a.run_tool("git_host_repos", "{\"host\":\"nope\"}").unwrap_err().contains("no such connection"));
    let mem = hosts();
    mem.set_slow_reads(1);
    let mut a = app(&mem);
    assert_eq!(a.run_tool("git_host_repos", "{\"host\":\"gh\"}").unwrap_err(), "Still reading: ask again in a moment.");
    assert!(a.run_tool("git_host_repos", "{\"host\":\"gh\"}").is_ok());
}

#[test]
fn a_repositorys_files_readme_refs_and_issues_are_read_by_tool() {
    let mem = hosts();
    let mut a = app(&mem);
    let files = a.run_tool("git_repo_files", "{\"host\":\"gh\",\"repo\":\"team/website\"}").unwrap();
    assert!(files.contains("src/") && files.contains("README.md (120 B)") && files.contains("logo.png (8.8 KB)"), "{files}");
    let sub = a.run_tool("git_repo_files", "{\"host\":\"gh\",\"repo\":\"team/website\",\"path\":\"src\"}").unwrap();
    assert!(sub.contains("src/main.rs"), "{sub}");
    let text = a.run_tool("git_repo_file", "{\"host\":\"gh\",\"repo\":\"team/website\",\"path\":\"README.md\"}").unwrap();
    assert!(text.contains("# Website") && text.contains("The public site of the team."), "{text}");
    let nested = a.run_tool("git_repo_file", "{\"host\":\"gh\",\"repo\":\"team/website\",\"path\":\"src/main.rs\"}").unwrap();
    assert!(nested.contains("fn main() {}"), "{nested}");
    assert!(a.run_tool("git_repo_file", "{\"host\":\"gh\",\"repo\":\"team/website\",\"path\":\"logo.png\"}").unwrap().contains("not shown as text"));
    assert!(a.run_tool("git_repo_file", "{\"host\":\"gh\",\"repo\":\"team/website\",\"path\":\"src\"}").unwrap_err().contains("not a file"));
    let refs = a.run_tool("git_repo_refs", "{\"host\":\"gh\",\"repo\":\"team/website\"}").unwrap();
    assert!(refs.contains("branch main (default): Fix the header") && refs.contains("branch feature/search") && refs.contains("tag v1.0: First release"), "{refs}");
    let issues = a.run_tool("git_repo_issues", "{\"host\":\"gh\",\"repo\":\"team/website\"}").unwrap();
    assert!(issues.contains("#7 The header jumps (open, Amy, 2 comments)") && issues.contains("#3 Dark mode"), "{issues}");
    let pulls = a.run_tool("git_repo_issues", "{\"host\":\"gh\",\"repo\":\"team/website\",\"pulls\":true}").unwrap();
    assert!(pulls.contains("#9 Fix the header"), "{pulls}");
    assert!(a.run_tool("git_repo_files", "{\"host\":\"gh\",\"repo\":\"team/nope\"}").unwrap_err().contains("not among the repositories"));
    assert!(a.run_tool("git_repo_files", "{\"host\":\"\",\"repo\":\"x\"}").unwrap_err().contains("Name the host"));
    // everything above was a read
    assert!(runs(&mem).is_empty() && nets(&mem).is_empty());
}

#[test]
fn a_branch_an_amend_and_chosen_parts_are_planned_and_run_by_tool_with_the_screens_sentences() {
    let mem = MemGit::demo();
    let mut a = app(&mem);
    let b = a.run_tool("git_branches", "{\"repo\":\"website\"}").unwrap();
    assert!(b.contains("main (current)") && b.contains("feature/search"), "{b}");
    assert!(a.run_tool("git_branch_create", "{\"repo\":\"website\",\"name\":\"bad name\"}").unwrap_err().contains("not a name git takes"));
    assert!(a.run_tool("git_branch_create", "{\"repo\":\"website\",\"name\":\"main\"}").unwrap_err().contains("already"));
    assert!(runs(&mem).is_empty(), "a refusal sends nothing");
    assert_eq!(a.run_tool("git_branch_create", "{\"repo\":\"website\",\"name\":\"fix/x\"}").unwrap(), "Created fix/x and switched to it.");
    assert_eq!(a.run_tool("git_branch_switch", "{\"repo\":\"website\",\"name\":\"main\"}").unwrap(), "Switched to main.");
    assert!(a.run_tool("git_branch_switch", "{\"repo\":\"website\",\"name\":\"nope\"}").unwrap_err().contains("no local branch"));
    let p = a.run_tool("git_parts", "{\"repo\":\"website\",\"path\":\"src/main.rs\"}").unwrap();
    assert!(p.starts_with("2 parts"), "{p}");
    assert!(a.run_tool("git_stage_parts", "{\"repo\":\"website\",\"path\":\"src/main.rs\",\"parts\":\"0\"}").unwrap_err().contains("at least one"));
    assert!(a.run_tool("git_stage_parts", "{\"repo\":\"website\",\"path\":\"src/main.rs\",\"parts\":\"9\"}").unwrap_err().contains("Part 9 does not exist"));
    assert_eq!(a.run_tool("git_stage_parts", "{\"repo\":\"website\",\"path\":\"src/main.rs\",\"parts\":\"1, 2\"}").unwrap(), "Staged 2 parts of src/main.rs.");
    let m = a.run_tool("git_amend", "{\"repo\":\"website\",\"message\":\"Reworded\",\"signoff\":true}").unwrap();
    assert!(m.starts_with("Amended"), "{m}");
    // the second stage-hunks is the part that does not exist: the card's rules pass (they cannot know how many parts the diff has), the port says no
    assert_eq!(runs(&mem), ["run branch-create website", "run branch-switch website", "run stage-hunks website", "run stage-hunks website", "run amend website"]);
    assert!(a.run_tool("git_branches", "{\"repo\":\"nope\"}").unwrap_err().contains("no repository named nope"));
}

#[test]
fn a_fetch_a_pull_a_push_and_a_clone_start_as_jobs_by_tool_and_git_job_says_how_they_go() {
    let mem = hosts();
    mem.set_job_slow(2);
    let mut a = app(&mem);
    assert_eq!(a.run_tool("git_job", "{}").unwrap(), "No job runs.");
    assert!(a.run_tool("git_fetch", "{\"repo\":\"website\"}").unwrap().contains("fetch started"));
    assert_eq!(nets(&mem), ["start-net fetch website"]);
    let s = a.run_tool("git_job", "{}").unwrap();
    assert!(s.contains("Fetch"), "{s}");
    assert!(a.run_tool("git_pull", "{\"repo\":\"website\"}").unwrap_err().contains("still running"));
    a.run_tool("git_job", "{}").unwrap();
    a.run_tool("git_job", "{}").unwrap();
    let done = a.run_tool("git_job", "{}").unwrap();
    assert!(done.contains("Fetched website."), "{done}");
    assert!(a.run_tool("git_pull", "{\"repo\":\"website\"}").unwrap().contains("pull started"));
    for _ in 0..4 {
        a.run_tool("git_job", "{}").unwrap();
    }
    assert!(a.run_tool("git_push", "{\"repo\":\"website\"}").unwrap().contains("push started"));
    for _ in 0..4 {
        a.run_tool("git_job", "{}").unwrap();
    }
    assert!(a.run_tool("git_push", "{\"repo\":\"website\"}").unwrap_err().contains("Nothing to push"));
    assert!(a.run_tool("git_fetch", "{\"repo\":\"notes\"}").unwrap_err().contains("no origin"));
    assert!(a.run_tool("git_clone", "{\"host\":\"gh\",\"repo\":\"team/gadget\",\"submodules\":true}").unwrap().contains("clone started"));
    assert_eq!(nets(&mem).last().unwrap(), "start-net clone  submodules");
    for _ in 0..4 {
        a.run_tool("git_job", "{}").unwrap();
    }
    assert!(a.run_tool("git_job", "{}").unwrap().contains("Cloned team/gadget into Repositories/gadget."));
    assert!(a.run_tool("git_clone", "{\"host\":\"ssh\",\"repo\":\"a/b\"}").unwrap_err().contains("has no API"));
}

#[test]
fn a_host_key_stops_a_job_until_the_assistant_or_the_person_answers_and_stop_waiting_lets_go() {
    let mem = hosts();
    mem.ask_host_key(HostAsk { host: "git.example.org".into(), port: 22, fingerprints: vec!["ssh-ed25519 SHA256:abcd".into()] });
    let mut a = app(&mem);
    a.run_tool("git_fetch", "{\"repo\":\"website\"}").unwrap();
    let s = a.run_tool("git_job", "{}").unwrap();
    assert!(s.contains("Waiting for the person to decide about the key of git.example.org") && s.contains("SHA256:abcd"), "{s}");
    assert!(a.run_tool("git_host_trust", "{\"trust\":false}").unwrap().contains("stops"));
    assert!(mem.asked().contains(&"decide refuse".to_string()));
    assert!(a.run_tool("git_job", "{}").unwrap().contains("did not trust git.example.org"));
    assert!(a.run_tool("git_host_trust", "{\"trust\":true}").unwrap_err().contains("No job waits"));
    mem.set_job_slow(40);
    a.run_tool("git_fetch", "{\"repo\":\"website\"}").unwrap();
    assert!(a.job_active());
    let said = a.run_tool("git_stop_waiting", "{}").unwrap();
    assert!(said.contains("may finish in the background") && !a.job_active(), "{said}");
    assert!(a.run_tool("nothing", "{}").unwrap_err().contains("not a tool of this app"));
    assert!(a.run_tool("git_branches", "not json").is_err());
}

#[test]
fn the_diff_layout_and_wrap_are_chosen_by_tool() {
    let mem = hosts();
    let mut a = app(&mem);
    let said = a.run_tool("git_diff_view", "{\"layout\":\"side\",\"wrap\":false}").unwrap();
    assert!(said.contains("side by side") && said.contains("kept whole"), "{said}");
    let said = a.run_tool("git_diff_view", "{}").unwrap();
    assert!(said.contains("side by side"), "nothing named changes nothing: {said}");
    let said = a.run_tool("git_diff_view", "{\"layout\":\"one\",\"wrap\":true}").unwrap();
    assert!(said.contains("one column") && said.contains("wrapped"), "{said}");
    assert!(a.run_tool("git_diff_view", "{\"layout\":\"diagonal\"}").unwrap_err().contains("side or one"));
}

#[test]
fn the_clone_and_web_addresses_of_a_repository_are_copied_by_tool_and_by_button_and_asked_for_by_name() {
    let mem = hosts();
    let mut a = app(&mem);
    let said = a.run_tool("git_repo_copy_address", "{\"host\":\"gh\",\"repo\":\"team/website\"}").unwrap();
    assert_eq!(said, "Copied https://github.example.org/team/website.git");
    let said = a.run_tool("git_repo_copy_address", "{\"host\":\"gh\",\"repo\":\"team/website\",\"web\":true}").unwrap();
    assert_eq!(said, "Copied https://github.example.org/team/website");
    assert_eq!(mem.copied(), ["https://github.example.org/team/website.git", "https://github.example.org/team/website"], "the copy slot got both, in order");
    assert!(a.run_tool("git_repo_copy_address", "{\"host\":\"nope\",\"repo\":\"team/website\"}").is_err());
}
