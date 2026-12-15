//! What the third slice of GIT adds (rows F-SDK-1522, F-SDK-1182, F-SDK-1184, F-SDK-1181): the commit with a paragraph and a sign-off line, the amend, the branches, the
//! parts of a file, fetch, pull, push and clone as jobs (with a host key to compare and Stop waiting), the reads of a clone that do not hold the screen, and the hosts with
//! their repositories and one repository's files, README, branches, tags, issues, pull requests and details. All over the in-memory port.

use iyakki_ui_sdk::app::UiApp;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::git::{FileRow, FileView, HostAsk, RepoRow};
use iyakki_ui_sdk::listview::swatch_color;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::table::SortDir;

use super::*;

const SIZES: [(&str, u32, u32); 3] = [("360x740", 360, 740), ("800x480", 800, 480), ("1280x720", 1280, 720)];

fn host_look(mem: &MemGit, look: Look, w: u32, h: u32) -> Host<GitApp> {
    Host::new(GitApp::new(Box::new(mem.clone())), Look { motion: iyakki_ui_sdk::look::Motion::Reduced, ..look }, Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn host(mem: &MemGit) -> Host<GitApp> {
    host_look(mem, Look::default(), 1280, 900)
}

fn key(h: &mut Host<GitApp>, c: char) {
    h.event(&UiEvent::Key(UiKey::Char(c)));
}

fn press(h: &mut Host<GitApp>, k: UiKey) {
    h.event(&UiEvent::Key(k));
}

fn typed(h: &mut Host<GitApp>, s: &str) {
    h.event(&UiEvent::Text(s.into()));
}

fn has_text(l: &DisplayList, part: &str) -> bool {
    l.texts().iter().any(|t| t.contains(part))
}

fn names(l: &DisplayList) -> Vec<String> {
    l.a11y().into_iter().map(|n| n.name).collect()
}

fn center_of(l: &DisplayList, part: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { hit.name.contains(part).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named like {part}: {:?}", names(l)))
}

fn tap(h: &mut Host<GitApp>, part: &str) {
    let l = h.record();
    let (x, y) = center_of(&l, part);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn open_website(h: &mut Host<GitApp>) {
    press(h, UiKey::Down);
    press(h, UiKey::Down);
    press(h, UiKey::Enter);
    assert_eq!(h.app.open_name(), Some("website"));
}

fn runs(mem: &MemGit) -> Vec<String> {
    mem.asked().into_iter().filter(|a| a.starts_with("run ")).collect()
}

fn nets(mem: &MemGit) -> Vec<String> {
    mem.asked().into_iter().filter(|a| a.starts_with("start-net ")).collect()
}

fn dialog_words(h: &mut Host<GitApp>) -> String {
    h.record().texts().join(" ")
}

/// Walk the clock forward so a job or a read that is on its way is asked about again.
fn wait(h: &mut Host<GitApp>, rounds: u64) {
    for i in 1..=rounds {
        h.tick(i * 500);
    }
}

fn demo_hosts() -> MemGit {
    let mem = MemGit::demo();
    mem.demo_hosts();
    mem
}

// ---- the commit with a paragraph and a sign-off line, the amend

#[test]
fn the_commit_form_takes_a_summary_a_paragraph_and_a_sign_off_and_the_card_says_so() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    open_website(&mut h);
    key(&mut h, 'c');
    assert!(has_text(&h.record(), "Summary") && has_text(&h.record(), "Details"), "{:?}", h.record().texts());
    typed(&mut h, "Fix the title");
    press(&mut h, UiKey::Tab);
    typed(&mut h, "It was cut at the end.");
    h.event(&UiEvent::KeyMod(UiKey::Enter, iyakki_ui_sdk::event::Mods::SHIFT));
    let t = dialog_words(&mut h);
    assert!(t.contains("Message: Fix the title") && t.contains("and 2 more lines below it") && t.contains("The second button adds a Signed-off-by line"), "{t}");
    assert!(runs(&mem).is_empty());
    tap(&mut h, "Commit and sign off");
    assert_eq!(runs(&mem), ["run commit website"]);
    press(&mut h, UiKey::Right);
    let l = h.record();
    assert!(has_text(&l, "Fix the title"), "{:?}", l.texts());
    let c = h.app.commits()[0].clone();
    assert!(c.message.starts_with("Fix the title\n\nIt was cut at the end.") && c.message.contains("Signed-off-by"), "{}", c.message);
}

#[test]
fn the_details_of_a_commit_take_several_free_lines_and_the_message_keeps_them() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    open_website(&mut h);
    key(&mut h, 'c');
    typed(&mut h, "Fix the title");
    press(&mut h, UiKey::Tab);
    typed(&mut h, "First reason.");
    press(&mut h, UiKey::Enter);
    typed(&mut h, "Second reason.");
    press(&mut h, UiKey::Enter);
    press(&mut h, UiKey::Enter);
    typed(&mut h, "A last paragraph.");
    assert_eq!(h.app.question().as_deref(), Some("Commit message"), "Enter in the details made lines, it did not save");
    h.event(&UiEvent::KeyMod(UiKey::Enter, iyakki_ui_sdk::event::Mods::SHIFT));
    let t = dialog_words(&mut h);
    assert!(t.contains("Message: Fix the title") && t.contains("and 5 more lines below it"), "{t}");
    press(&mut h, UiKey::Enter);
    let c = h.app.commits()[0].clone();
    assert!(c.message.starts_with("Fix the title\n\nFirst reason.\nSecond reason.\n\nA last paragraph."), "{:?}", c.message);
}

#[test]
fn a_summary_alone_commits_as_it_always_did_and_an_empty_one_is_not_sent_on() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    open_website(&mut h);
    key(&mut h, 'c');
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.question().as_deref(), Some("Commit message"), "the summary is required");
    typed(&mut h, "Only a line");
    press(&mut h, UiKey::Enter);
    assert!(!dialog_words(&mut h).contains("more line"));
    press(&mut h, UiKey::Enter);
    assert!(h.app.commits()[0].message == "Only a line", "the plain button commits without a sign-off: {:?}", h.app.commits()[0].message);
}

#[test]
fn amend_replaces_the_last_commit_after_a_card_and_is_refused_once_it_was_pushed() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    open_website(&mut h);
    key(&mut h, 'e');
    assert_eq!(h.app.question().as_deref(), Some("Amend the last commit"));
    // nothing typed: the staged files join the commit and the message stays
    press(&mut h, UiKey::Enter);
    let t = dialog_words(&mut h);
    assert!(t.contains("Replace the last commit") && t.contains("Change number 0") && t.contains("2 files join it") && t.contains("The message stays"), "{t}");
    assert!(runs(&mem).is_empty());
    press(&mut h, UiKey::Enter);
    assert_eq!(runs(&mem), ["run amend website"]);
    assert!(h.app.status().unwrap().0.starts_with("Amended: the last commit is now fed") && h.app.status().unwrap().1, "{:?}", h.app.status());
    // a new message and a sign-off
    key(&mut h, 'e');
    typed(&mut h, "Reworded");
    press(&mut h, UiKey::Enter);
    assert!(dialog_words(&mut h).contains("New message: Reworded"));
    tap(&mut h, "Amend and sign off");
    assert_eq!(runs(&mem).len(), 2);
    assert!(h.app.commits()[0].message.starts_with("Reworded") && h.app.commits()[0].message.contains("Signed-off-by"), "{:?}", h.app.commits()[0].message);
    // once it was pushed there is nothing to amend
    let mem2 = MemGit::demo();
    let mut w = mem2.clone();
    let mut now = iyakki_ui_sdk::git::GitPort::working(&mut w, "website").unwrap();
    now.ahead = 0;
    mem2.set_working("website", now);
    let mut h2 = host(&mem2);
    open_website(&mut h2);
    key(&mut h2, 'e');
    press(&mut h2, UiKey::Enter);
    assert_eq!(h2.app.question().as_deref(), Some("Amend the last commit"), "the form stays with the sentence");
    assert!(has_text(&h2.record(), "force-push"), "{:?}", h2.record().texts());
    assert!(runs(&mem2).is_empty());
}

// ---- the branches

#[test]
fn the_branches_page_lists_the_local_branches_and_a_switch_asks_first() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    open_website(&mut h);
    tap(&mut h, "More");
    assert_eq!(h.app.screen(), Screen::More);
    tap(&mut h, "Branches");
    assert_eq!(h.app.screen(), Screen::Branches);
    let l = h.record();
    assert!(has_text(&l, "main") && has_text(&l, "current") && has_text(&l, "feature/search") && has_text(&l, "Branches of website"), "{:?}", l.texts());
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Enter);
    let t = dialog_words(&mut h);
    assert!(t.contains("Switch from main to feature/search") && t.contains("changed") && runs(&mem).is_empty(), "{t}");
    press(&mut h, UiKey::Esc);
    assert!(runs(&mem).is_empty() && h.app.status().unwrap().0.contains("Nothing was changed"));
    tap(&mut h, "Switch");
    press(&mut h, UiKey::Enter);
    assert_eq!(runs(&mem), ["run branch-switch website"]);
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("Switched to feature/search."));
    press(&mut h, UiKey::Esc);
    assert!(has_text(&h.record(), "on feature/search"), "{:?}", h.record().texts());
}

#[test]
fn a_new_branch_is_named_checked_and_made_after_the_card() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    open_website(&mut h);
    key(&mut h, 'b');
    key(&mut h, 'n');
    assert_eq!(h.app.question().as_deref(), Some("New branch"));
    typed(&mut h, "bad name");
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.question().as_deref(), Some("New branch"), "a bad name keeps the form with its sentence");
    assert!(has_text(&h.record(), "not a name git takes"), "{:?}", h.record().texts());
    for _ in 0..8 {
        press(&mut h, UiKey::Backspace);
    }
    typed(&mut h, "main");
    press(&mut h, UiKey::Enter);
    assert!(has_text(&h.record(), "already"));
    for _ in 0..4 {
        press(&mut h, UiKey::Backspace);
    }
    typed(&mut h, "fix/title");
    press(&mut h, UiKey::Enter);
    let t = dialog_words(&mut h);
    assert!(t.contains("Make branch fix/title from main and switch to it") && t.contains("4 files come along unchanged"), "{t}");
    press(&mut h, UiKey::Enter);
    assert_eq!(runs(&mem), ["run branch-create website"]);
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("Created fix/title and switched to it."));
    assert!(h.app.branch_rows().iter().any(|b| b.name == "fix/title" && b.current) || h.app.screen() == Screen::Branches);
}

/// KI-10101: the Branches page is read again after a branch is made, and by Refresh.
#[test]
fn the_branches_page_shows_a_new_branch_at_once_and_after_refresh() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    open_website(&mut h);
    key(&mut h, 'b');
    key(&mut h, 'n');
    typed(&mut h, "fix/title");
    press(&mut h, UiKey::Enter);
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.screen(), Screen::Branches);
    assert!(h.app.branch_rows().iter().any(|b| b.name == "fix/title" && b.current), "{:?}", h.app.branch_rows());
    assert!(has_text(&h.record(), "fix/title"), "{:?}", h.record().texts());
    // a branch made behind the page's back shows after Refresh
    mem.set_branches("website", &["main", "later"]);
    tap(&mut h, "Refresh");
    assert!(h.app.branch_rows().iter().any(|b| b.name == "later"), "{:?}", h.app.branch_rows());
}

// ---- the parts of a file

#[test]
fn the_parts_of_a_file_are_listed_chosen_and_staged_after_the_card() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    open_website(&mut h);
    key(&mut h, 'x');
    assert_eq!(h.app.screen(), Screen::Parts);
    assert_eq!(h.app.part_count(), 2);
    let l = h.record();
    assert!(has_text(&l, "Parts of src/main.rs") && has_text(&l, "Part 1: @@ -1,4 +1,4 @@") && has_text(&l, "Part 2: @@ -20,3 +20,4 @@") && has_text(&l, "0 of 2 chosen"), "{:?}", l.texts());
    key(&mut h, 's');
    assert!(h.app.status().unwrap().0.contains("at least one") && runs(&mem).is_empty());
    press(&mut h, UiKey::Down);
    key(&mut h, ' ');
    assert!(has_text(&h.record(), "1 of 2 chosen"));
    key(&mut h, 's');
    let t = dialog_words(&mut h);
    assert!(t.contains("Stage 1 part of src/main.rs") && t.contains("part 2") && t.contains("rest of the file stays unstaged"), "{t}");
    press(&mut h, UiKey::Enter);
    assert_eq!(runs(&mem), ["run stage-hunks website"]);
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("Staged 1 part of src/main.rs."));
}

#[test]
fn a_file_without_parts_says_so_and_nothing_opens() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    open_website(&mut h);
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Down);
    key(&mut h, 'x');
    assert_eq!(h.app.screen(), Screen::Clone);
    assert!(h.app.status().unwrap().0.contains("no separate parts"), "{:?}", h.app.status());
}

// ---- jobs that need the network

#[test]
fn a_fetch_shows_its_card_runs_as_a_job_with_a_spinner_and_ends_with_a_sentence() {
    let mem = MemGit::demo();
    mem.set_job_slow(2);
    let mut h = host(&mem);
    open_website(&mut h);
    key(&mut h, 'f');
    assert_eq!(h.app.question().as_deref(), Some("fetch"));
    let t = dialog_words(&mut h);
    assert!(t.contains("Fetch website?") && t.contains("Nothing in the working copy changes"), "{t}");
    assert!(nets(&mem).is_empty(), "nothing is sent before the yes");
    press(&mut h, UiKey::Enter);
    assert_eq!(nets(&mem), ["start-net fetch website"]);
    assert!(h.app.job_active());
    let l = h.record();
    assert!(has_text(&l, "Fetch\u{2026}") || has_text(&l, "Fetch"), "{:?}", l.texts());
    assert!(names(&l).iter().any(|n| n == "Stop waiting"));
    wait(&mut h, 2);
    assert!(h.app.job_active(), "the job takes more asks");
    wait(&mut h, 8);
    assert!(!h.app.job_active());
    assert_eq!(h.app.status().map(|s| (s.0.as_str(), s.1)), Some(("Fetched website.", true)));
    assert!(!names(&h.record()).iter().any(|n| n == "Stop waiting"));
}

#[test]
fn a_pull_over_changes_warns_and_a_push_with_nothing_to_send_says_so() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    open_website(&mut h);
    key(&mut h, 'l');
    let t = dialog_words(&mut h);
    assert!(t.contains("Pull over local changes?") && t.contains("4 files changed here are not committed") && t.contains("never merges and never rebases") && t.contains("Pull, fast-forward only"), "{t}");
    press(&mut h, UiKey::Enter);
    wait(&mut h, 3);
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("Pulled website."));
    assert_eq!(h.app.working().unwrap().behind, 0);
    key(&mut h, 'p');
    let t = dialog_words(&mut h);
    assert!(t.contains("Branch main of website goes to") && t.contains("2 commit(s) ahead, 0 behind origin/main") && t.contains("Nothing is forced"), "{t}");
    press(&mut h, UiKey::Enter);
    wait(&mut h, 3);
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("Pushed website."));
    key(&mut h, 'p');
    assert!(!h.app.asking());
    assert!(h.app.status().unwrap().0.contains("Nothing to push") && !h.app.status().unwrap().1);
    assert_eq!(nets(&mem), ["start-net pull website", "start-net push website"]);
}

#[test]
fn a_clone_without_an_origin_cannot_be_fetched_and_says_why() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.open_name(), Some("notes"));
    key(&mut h, 'f');
    assert!(!h.app.asking() && h.app.status().unwrap().0.contains("has no origin to fetch from"), "{:?}", h.app.status());
    assert!(!names(&h.record()).iter().any(|n| n == "Fetch"), "More lists no network rows for a clone without origin");
}

#[test]
fn a_new_host_asks_for_its_key_first_and_a_no_stops_the_job() {
    let ask = || HostAsk { host: "git.example.org".into(), port: 22, fingerprints: vec!["ssh-ed25519 SHA256:abcd".into()] };
    // trust it: the job goes on
    let mem = MemGit::demo();
    mem.ask_host_key(ask());
    let mut h = host(&mem);
    open_website(&mut h);
    key(&mut h, 'f');
    press(&mut h, UiKey::Enter);
    wait(&mut h, 1);
    assert_eq!(h.app.question().as_deref(), Some("host key"));
    let t = dialog_words(&mut h);
    assert!(t.contains("A new host: git.example.org") && t.contains("SHA256:abcd") && t.contains("nothing is sent to the host before that"), "{t}");
    press(&mut h, UiKey::Enter);
    assert!(mem.asked().contains(&"decide trust".to_string()));
    wait(&mut h, 8);
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("Fetched website."));
    // do not trust it
    let mem = MemGit::demo();
    mem.ask_host_key(ask());
    let mut h = host(&mem);
    open_website(&mut h);
    key(&mut h, 'f');
    press(&mut h, UiKey::Enter);
    wait(&mut h, 1);
    press(&mut h, UiKey::Esc);
    assert!(mem.asked().contains(&"decide refuse".to_string()));
    wait(&mut h, 8);
    assert!(h.app.status().unwrap().0.contains("did not trust git.example.org") && !h.app.status().unwrap().1, "{:?}", h.app.status());
}

#[test]
fn a_failed_job_says_why_and_stop_waiting_lets_go_of_a_job_that_runs() {
    let mem = MemGit::demo();
    mem.fail_job("Permission denied (publickey).");
    let mut h = host(&mem);
    open_website(&mut h);
    key(&mut h, 'f');
    press(&mut h, UiKey::Enter);
    wait(&mut h, 4);
    assert!(h.app.status().unwrap().0.contains("Permission denied") && !h.app.status().unwrap().1);
    // a job that takes long: Esc stops waiting and says what that means
    mem.set_job_slow(50);
    key(&mut h, 'f');
    press(&mut h, UiKey::Enter);
    wait(&mut h, 2);
    assert!(h.app.job_active());
    press(&mut h, UiKey::Esc);
    assert!(!h.app.job_active() && h.app.status().unwrap().0.contains("may finish in the background"), "{:?}", h.app.status());
    assert!(mem.asked().contains(&"cancel job".to_string()));
    assert_eq!(h.app.screen(), Screen::Clone, "the first Esc stops waiting, it does not go back");
    // a second job cannot start while one runs
    mem.set_job_slow(50);
    key(&mut h, 'f');
    press(&mut h, UiKey::Enter);
    key(&mut h, 'l');
    assert!(!h.app.asking() && h.app.status().unwrap().0.contains("still running"), "{:?}", h.app.status());
}

// ---- reads that do not hold the screen

#[test]
fn the_clones_the_status_and_the_log_are_read_without_holding_the_screen_and_stop_waiting_gives_up() {
    let mem = MemGit::demo();
    mem.set_slow_local(3);
    let mut h = host(&mem);
    assert!(h.app.waiting_for_read() && h.app.shown().is_empty(), "the list is not there yet");
    let l = h.record();
    assert!(has_text(&l, "Reading") && names(&l).iter().any(|n| n == "Stop waiting"), "{:?}", l.texts());
    wait(&mut h, 4);
    assert!(!h.app.waiting_for_read());
    assert_eq!(h.app.clone_names(), ["notes", "tools", "website"]);
    // opening one: the status and the log are on their way
    mem.set_slow_local(3);
    open_website(&mut h);
    assert!(h.app.waiting_for_read() && h.app.working().is_none());
    assert!(has_text(&h.record(), "Reading this repository"));
    wait(&mut h, 6);
    assert!(h.app.working().is_some() && !h.app.commits().is_empty());
    // and the person gives up
    mem.set_slow_local(50);
    key(&mut h, 'r');
    assert!(h.app.waiting_for_read());
    tap(&mut h, "Stop waiting");
    assert!(!h.app.waiting_for_read() && mem.asked().contains(&"cancel reads".to_string()));
    assert!(h.app.status().unwrap().0.contains("Stopped waiting"));
}

// ---- the hosts

#[test]
fn the_hosts_are_listed_with_how_each_test_went_and_a_host_without_an_api_says_so() {
    let mem = demo_hosts();
    let mut h = host(&mem);
    tap(&mut h, "Hosts");
    assert_eq!(h.app.screen(), Screen::Hosts);
    let l = h.record();
    for t in ["Work GitHub", "GitHub \u{b7} worked", "Lab server", "GitLab \u{b7} did not work", "Backup box", "SSH \u{b7} not tested", "github.example.org \u{b7} token in the vault"] {
        assert!(has_text(&l, t), "{t} missing: {:?}", l.texts());
    }
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.screen(), Screen::Hosts);
    assert!(h.app.status().unwrap().0.contains("has no API to list repositories") && !h.app.status().unwrap().1);
    press(&mut h, UiKey::Esc);
    assert_eq!(h.app.screen(), Screen::Clones);
}

#[test]
fn no_connection_is_said_in_words() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    key(&mut h, 'h');
    assert!(has_text(&h.record(), "No git host is connected"));
}

#[test]
fn a_connections_repositories_are_a_table_that_sorts_by_a_header_and_filters_by_words() {
    let mem = demo_hosts();
    let mut h = host(&mem);
    key(&mut h, 'h');
    press(&mut h, UiKey::Enter);
    assert_eq!((h.app.screen(), h.app.open_host_name()), (Screen::Repos, Some("Work GitHub")));
    let l = h.record();
    for t in ["team/website", "team/tools (private)", "team/notes", "The public site", "4 repositories"] {
        assert!(has_text(&l, t), "{t} missing: {:?}", l.texts());
    }
    assert_eq!(mem.asked().iter().filter(|a| a.starts_with("repos gh")).count(), 1);
    assert!(h.app.sort_repos("Name", SortDir::Desc));
    assert_eq!(h.app.shown_repos()[0], "team/website");
    key(&mut h, '/');
    typed(&mut h, "small");
    assert_eq!(h.app.shown_repos(), ["team/tools"]);
    assert!(h.app.wants_keyboard());
    press(&mut h, UiKey::Esc);
    assert_eq!((h.app.repo_filter(), h.app.shown_repos().len()), ("", 4), "Esc clears the filter first");
    tap(&mut h, "team/notes");
    assert_eq!((h.app.screen(), h.app.repo_name()), (Screen::Repo, Some("team/notes")));
}

#[test]
fn more_repositories_come_a_page_at_a_time_and_a_slow_or_failing_host_is_said_without_holding_the_screen() {
    let mem = demo_hosts();
    let many: Vec<RepoRow> = (0..70).map(|i| RepoRow { full_name: format!("team/r{i:02}"), default_branch: "main".into(), ..RepoRow::default() }).collect();
    mem.set_host_repos("gh", many);
    mem.set_slow_reads(2);
    let mut h = host(&mem);
    key(&mut h, 'h');
    press(&mut h, UiKey::Enter);
    assert!(h.app.host_loading() && h.app.repo_rows().is_empty());
    let l = h.record();
    assert!(has_text(&l, "Reading the repositories") && has_text(&l, "Reading the host") && names(&l).iter().any(|n| n == "Back"), "{:?}", l.texts());
    wait(&mut h, 4);
    assert_eq!(h.app.repo_rows().len(), 30);
    assert!(has_text(&h.record(), "30 repositories so far") && names(&h.record()).iter().any(|n| n == "More repositories"));
    tap(&mut h, "More repositories");
    assert_eq!(h.app.repo_rows().len(), 60);
    key(&mut h, 'm');
    assert_eq!(h.app.repo_rows().len(), 70);
    assert!(!names(&h.record()).iter().any(|n| n == "More repositories"));
    // a host that answers with a failure
    let mem = demo_hosts();
    let mut h = host(&mem);
    key(&mut h, 'h');
    mem.fail_next("The host did not answer: 502.");
    press(&mut h, UiKey::Enter);
    assert!(h.app.status().unwrap().0.contains("did not answer") && !h.app.status().unwrap().1, "{:?}", h.app.status());
    assert!(has_text(&h.record(), "502"));
}

// ---- one repository

fn open_repo(h: &mut Host<GitApp>) {
    key(h, 'h');
    press(h, UiKey::Enter);
    tap(h, "team/website");
    assert_eq!(h.app.repo_name(), Some("team/website"));
}

#[test]
fn the_files_of_a_repository_are_walked_into_and_out_of_and_the_readme_and_a_file_open_on_a_text_page() {
    let mem = demo_hosts();
    let mut h = host(&mem);
    open_repo(&mut h);
    let l = h.record();
    for t in ["team/website", "public \u{b7} 12 stars \u{b7} Apache-2.0", "src/", "README.md", "logo.png", "8.8 KB"] {
        assert!(has_text(&l, t), "{t} missing: {:?}", l.texts());
    }
    assert!(names(&l).iter().any(|n| n == "README") && names(&l).iter().any(|n| n == "Clone"));
    // into a directory and back up
    tap(&mut h, "src/");
    assert_eq!(h.app.repo_path(), "src");
    assert!(has_text(&h.record(), "main.rs") && names(&h.record()).iter().any(|n| n == "Up"));
    tap(&mut h, "Up");
    assert_eq!(h.app.repo_path(), "");
    // the README and a source file
    tap(&mut h, "README");
    assert_eq!(h.app.screen(), Screen::Text);
    assert_eq!(h.app.text_title(), Some("README.md"));
    assert!(has_text(&h.record(), "Website") && !has_text(&h.record(), "# Website") && has_text(&h.record(), "team."), "the README is drawn as Markdown: {:?}", h.record().texts());
    press(&mut h, UiKey::Esc);
    assert_eq!(h.app.screen(), Screen::Repo);
    // Esc in a directory goes up before it leaves the repository
    tap(&mut h, "src/");
    press(&mut h, UiKey::Esc);
    assert_eq!((h.app.screen(), h.app.repo_path()), (Screen::Repo, ""));
    press(&mut h, UiKey::Esc);
    assert_eq!(h.app.screen(), Screen::Repos);
    press(&mut h, UiKey::Esc);
    assert_eq!(h.app.screen(), Screen::Hosts);
    press(&mut h, UiKey::Esc);
    assert_eq!(h.app.screen(), Screen::Clones);
}

#[test]
fn a_picture_a_missing_file_and_a_slow_read_are_said_in_words_on_the_text_page() {
    let mem = demo_hosts();
    mem.set_file("gh", "team/website", "big.bin", FileView::TooBig(5_000_000));
    mem.set_dir("gh", "team/website", "", vec![FileRow { name: "logo.png".into(), path: "logo.png".into(), dir: false, size: 9000 }, FileRow { name: "big.bin".into(), path: "big.bin".into(), dir: false, size: 5_000_000 }, FileRow { name: "gone.txt".into(), path: "gone.txt".into(), dir: false, size: 3 }]);
    let mut h = host(&mem);
    open_repo(&mut h);
    tap(&mut h, "logo.png");
    assert!(has_text(&h.record(), "This is a picture (8.8 KB): it is not shown as text."), "{:?}", h.record().texts());
    press(&mut h, UiKey::Esc);
    tap(&mut h, "big.bin");
    assert!(has_text(&h.record(), "4.8 MB and larger than the app reads"), "{:?}", h.record().texts());
    press(&mut h, UiKey::Esc);
    tap(&mut h, "gone.txt");
    assert!(has_text(&h.record(), "404") && h.app.status().is_some_and(|s| !s.1));
    press(&mut h, UiKey::Esc);
    mem.set_slow_reads(2);
    tap(&mut h, "logo.png");
    assert!(has_text(&h.record(), "Reading") && h.app.host_loading());
    wait(&mut h, 4);
    assert!(has_text(&h.record(), "This is a picture"));
}

#[test]
fn branches_tags_issues_pull_requests_and_details_are_read_only_pages_of_a_repository() {
    let mem = demo_hosts();
    let mut h = host(&mem);
    open_repo(&mut h);
    key(&mut h, '2');
    assert_eq!(h.app.repo_tab(), RepoTab::Branches);
    let l = h.record();
    assert!(has_text(&l, "feature/search") && has_text(&l, "default") && has_text(&l, "Add search"), "{:?}", l.texts());
    key(&mut h, '3');
    assert!(has_text(&h.record(), "v1.0") && has_text(&h.record(), "First release"));
    key(&mut h, '4');
    let l = h.record();
    assert!(has_text(&l, "#7 The header jumps") && has_text(&l, "open \u{b7} Amy") && has_text(&l, "#3 Dark mode") && has_text(&l, "closed"), "{:?}", l.texts());
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.screen(), Screen::Text);
    let lines = h.app.text_lines();
    assert_eq!(lines[0], "open \u{b7} Amy \u{b7} 2 comments");
    assert!(lines.contains(&"Labels: bug".to_string()) && lines.contains(&"Details of The header jumps.".to_string()), "{lines:?}");
    assert!(h.app.text_title().unwrap().starts_with("Issue #7"));
    press(&mut h, UiKey::Esc);
    key(&mut h, '5');
    assert!(has_text(&h.record(), "#9 Fix the header"));
    press(&mut h, UiKey::Enter);
    assert!(h.app.text_title().unwrap().starts_with("Pull request #9"));
    press(&mut h, UiKey::Esc);
    key(&mut h, '6');
    let l = h.record();
    for t in ["Default branch", "main", "License", "Apache-2.0", "The public site"] {
        assert!(has_text(&l, t), "{t} missing: {:?}", l.texts());
    }
    // the hosts are read, never written: every ask of the port was a read
    for a in mem.asked() {
        assert!(!a.starts_with("run ") && !a.starts_with("start-net"), "{a}");
    }
}

#[test]
fn a_repository_of_a_host_is_cloned_after_a_card_with_the_choice_of_submodules() {
    let mem = demo_hosts();
    mem.set_job_slow(1);
    let mut h = host(&mem);
    key(&mut h, 'h');
    press(&mut h, UiKey::Enter);
    tap(&mut h, "team/gadget");
    key(&mut h, 'C');
    assert_eq!(h.app.question().as_deref(), Some("clone"));
    let t = dialog_words(&mut h);
    assert!(t.contains("team/gadget from Work GitHub (GitHub, github.example.org)") && t.contains("Copied into Repositories/gadget") && t.contains("nothing on the host changes") && t.contains("Clone with submodules"), "{t}");
    assert!(nets(&mem).is_empty());
    press(&mut h, UiKey::Esc);
    assert!(nets(&mem).is_empty() && h.app.status().unwrap().0.contains("Nothing was copied"));
    tap(&mut h, "Clone");
    tap(&mut h, "Clone with submodules");
    assert_eq!(nets(&mem), ["start-net clone  submodules"]);
    assert!(h.app.job_active());
    wait(&mut h, 6);
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("Cloned team/gadget into Repositories/gadget."));
    assert!(h.app.clone_names().contains(&"gadget".to_string()), "the list of clones is read again: {:?}", h.app.clone_names());
}

// ---- layout, goldens, scroll

const NEW_SCREENS: [&str; 12] = ["more", "branches", "parts", "net-card", "clone-form", "host-key", "busy", "hosts", "repos", "repo-files", "repo-issues", "text"];

fn at_new(mem: &MemGit, look: Look, w: u32, hh: u32, screen: &str) -> Host<GitApp> {
    let mut h = host_look(mem, look, w, hh);
    match screen {
        "more" => {
            open_website(&mut h);
            key(&mut h, 'm');
        }
        "branches" => {
            open_website(&mut h);
            key(&mut h, 'b');
        }
        "parts" => {
            open_website(&mut h);
            key(&mut h, 'x');
        }
        "net-card" => {
            open_website(&mut h);
            key(&mut h, 'l');
        }
        "clone-form" => {
            key(&mut h, 'h');
            press(&mut h, UiKey::Enter);
            tap(&mut h, "team/gadget");
            key(&mut h, 'C');
        }
        "host-key" => {
            open_website(&mut h);
            key(&mut h, 'f');
            press(&mut h, UiKey::Enter);
            wait(&mut h, 1);
        }
        "busy" => {
            open_website(&mut h);
            key(&mut h, 'f');
            press(&mut h, UiKey::Enter);
            h.tick(100);
        }
        "hosts" => key(&mut h, 'h'),
        "repos" => {
            key(&mut h, 'h');
            press(&mut h, UiKey::Enter);
        }
        "repo-files" => open_repo(&mut h),
        "repo-issues" => {
            open_repo(&mut h);
            key(&mut h, '4');
        }
        "text" => {
            open_repo(&mut h);
            tap(&mut h, "README");
        }
        other => panic!("{other}"),
    }
    h
}

fn seeded() -> MemGit {
    let mem = demo_hosts();
    mem.ask_host_key(HostAsk { host: "git.example.org".into(), port: 22, fingerprints: vec!["ssh-ed25519 SHA256:abcd".into()] });
    mem.set_job_slow(30);
    mem
}

#[test]
fn every_new_screen_names_its_controls_keeps_them_inside_the_pane_and_big_enough_for_a_finger() {
    use iyakki_ui_sdk::canvas::Role;
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for screen in NEW_SCREENS {
                    let mut h = at_new(&seeded(), Look::default(), w, hh, screen);
                    h.touch = touch;
                    h.text_scale = scale;
                    let l = h.record();
                    for n in l.a11y() {
                        assert!(!n.name.is_empty(), "a control has no name at {screen} {w}x{hh}, text x{scale}");
                        assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5, "`{}` leaves the pane at {screen} {w}x{hh}, text x{scale}: {:?}", n.name, n.rect);
                        if touch && matches!(n.role, Role::Button | Role::ListItem | Role::Tab) && n.name != "Scroll bar" {
                            assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch at {screen} {w}x{hh}, text x{scale}", n.name, n.rect.h);
                        }
                    }
                }
            }
        }
    }
}

fn golden(dir: &std::path::Path, kind: &str, name: &str, got: &str) {
    let file = dir.join(format!("{kind}-{name}.txt"));
    // IYAKKI_GOLDEN_WRITE=1 re-writes the file (as the other app crates do); read the diff before committing it
    if std::env::var("IYAKKI_GOLDEN_WRITE").is_ok_and(|v| v == "1") {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(&file, got).unwrap();
        return;
    }
    let Ok(want) = std::fs::read_to_string(&file) else {
        // the first run makes the golden file; read it and commit it (a later run compares against it)
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(&file, got).unwrap();
        eprintln!("wrote {}: read it and commit it", file.display());
        return;
    };
    assert_eq!(got, want, "the {kind} {name} frame changed; if you meant it, run once with IYAKKI_GOLDEN_WRITE=1 and read the diff");
}

#[test]
fn the_new_screens_match_their_golden_files_at_three_sizes_and_on_the_material_skins() {
    use iyakki_ui_sdk::skins::shipped;
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (name, w, hh) in SIZES {
        for screen in NEW_SCREENS {
            golden(&dir, screen, name, &at_new(&seeded(), Look::default(), w, hh, screen).record().to_text());
        }
    }
    for key_name in ["material-light", "material-dark"] {
        let look = shipped().into_iter().find(|(k, _)| k == key_name).unwrap().1.unwrap_or_else(|p| panic!("{p:?}")).look;
        for screen in ["more", "repos", "repo-files", "net-card", "text"] {
            let got = at_new(&seeded(), look.clone(), 800, 480, screen).record().to_text();
            let classic = at_new(&seeded(), Look::default(), 800, 480, screen).record().to_text();
            golden(&dir, &format!("{screen}-{key_name}"), "800x480", &got);
            assert_ne!(classic, got, "{key_name} {screen}: the skin changes how the page is drawn");
        }
    }
}

#[test]
fn a_long_table_of_repositories_and_a_long_file_scroll_by_wheel_trackpad_and_keys() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = demo_hosts();
    let many: Vec<RepoRow> = (0..28).map(|i| RepoRow { full_name: format!("team/r{i:02}"), default_branch: "main".into(), ..RepoRow::default() }).collect();
    mem.set_host_repos("gh", many);
    let mut h = host_look(&mem, Look::default(), 800, 400);
    key(&mut h, 'h');
    press(&mut h, UiKey::Enter);
    let l = h.record();
    let s = check(&mut h, &Probe::new("the repositories", iyakki_ui_sdk::geom::Rect::new(0.0, l.height * 0.65, l.width, l.height * 0.25))).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
    let mem = demo_hosts();
    let long: Vec<String> = (0..300).map(|i| format!("line {i} of the file")).collect();
    mem.set_file("gh", "team/website", "README.md", FileView::Text(long));
    let mut h = host_look(&mem, Look::default(), 800, 400);
    open_repo(&mut h);
    tap(&mut h, "README");
    let l = h.record();
    let s = check(&mut h, &Probe::new("the file", iyakki_ui_sdk::geom::Rect::new(0.0, l.height * 0.65, l.width, l.height * 0.25)).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

#[test]
fn the_source_of_the_new_modules_keeps_the_sdk_rules() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for file in ["hosts.rs", "net.rs", "chat_tools.rs"] {
        let code = std::fs::read_to_string(dir.join(file)).unwrap();
        let bad = iyakki_ui_sdk::lint::style_literals(&code);
        assert!(bad.is_empty(), "{file} has styling numbers:\n{}", bad.join("\n"));
        let body = code.split("#[cfg(test)]").next().unwrap();
        for word in ["rgb(", "rgba(", "Color::new(", "std::fs", "std::net", "std::process", "std::thread", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_tile", "iyakki_shared", "iyakki_git_model", "\"/proc", "\"/sys", "\"/dev"] {
            assert!(!body.contains(word), "{file} contains `{word}`: colours come from cx.colors(), the machine only through a port");
        }
    }
}

// ---- F-SDK-4801: the test dot of a connection (the old tile drew one per connection; the card wears one too)

/// The test dots of the hosts page in card order: a small round mark (as wide as high, its radius half its width).
fn test_dots(l: &DisplayList) -> Vec<[u8; 4]> {
    l.ops
        .iter()
        .filter_map(|o| match o {
            Op::RoundRect(r, rad, c) if r.w == r.h && r.w < 20.0 && (*rad - r.w / 2.0).abs() < 0.01 => Some(*c),
            _ => None,
        })
        .collect()
}

fn dot_rect(l: &DisplayList) -> Rect {
    l.ops
        .iter()
        .find_map(|o| match o {
            Op::RoundRect(r, rad, _) if r.w == r.h && r.w < 20.0 && (*rad - r.w / 2.0).abs() < 0.01 => Some(*r),
            _ => None,
        })
        .expect("a test dot on the connection cards")
}

#[test]
fn each_connection_card_wears_a_test_dot_green_after_a_good_test_red_after_a_failed_one_and_muted_when_never_tested() {
    let mem = demo_hosts();
    let mut h = host(&mem);
    tap(&mut h, "Hosts");
    let th = Look::default().theme;
    assert_eq!(test_dots(&h.record()), vec![th.ok, th.err, swatch_color(&th, 8)], "worked, did not work, never tested: card order");
}

#[test]
fn the_connection_row_with_its_test_dot_is_drawn_at_three_sizes() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (name, w, hh) in SIZES {
        let mem = demo_hosts();
        let mut h = host_look(&mem, Look::default(), w, hh);
        tap(&mut h, "Hosts");
        let l = h.record();
        assert_eq!(test_dots(&l).len(), 3, "a dot on each of the three connection cards at {name}");
        crate::tests::golden(&dir, "connection-dot", name, &l.to_text());
    }
}

#[test]
fn a_finger_on_a_connections_test_dot_opens_the_connection_and_the_card_is_a_whole_finger_target() {
    let mem = demo_hosts();
    let mut h = host_look(&mem, Look::default(), 360, 740);
    h.touch = true;
    tap(&mut h, "Hosts");
    let l = h.record();
    let card = l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { hit.name.contains("Work").then_some(*r) } else { None }).expect("the first connection card");
    assert!(card.h >= iyakki_ui_sdk::size::MIN_TOUCH, "the card is {} high, a finger needs {}", card.h, iyakki_ui_sdk::size::MIN_TOUCH);
    let d = dot_rect(&l);
    assert!(d.x >= card.x && d.y >= card.y && d.right() <= card.right() && d.bottom() <= card.bottom(), "the dot sits on its card");
    h.mouse(d.x + d.w / 2.0, d.y + d.h / 2.0, Phase::Down, 0);
    h.mouse(d.x + d.w / 2.0, d.y + d.h / 2.0, Phase::Up, 60);
    assert_eq!(h.app.screen(), Screen::Repos, "a tap on the dot opens the connection's repositories");
}

// ---- F-SDK-2104: the writes as jobs that never hold the screen

fn runs_asked(mem: &MemGit) -> Vec<String> {
    mem.asked().into_iter().filter(|a| a.starts_with("run ")).collect()
}

#[test]
fn a_slow_write_shows_reading_and_stop_waiting_and_the_answer_comes_when_the_disk_is_done() {
    for (_, w, hh) in SIZES {
        let mem = MemGit::demo();
        let mut h = host_look(&mem, Look::default(), w, hh);
        open_website(&mut h);
        mem.set_slow_writes(3);
        key(&mut h, 's');
        press(&mut h, UiKey::Enter);
        assert!(h.app.waiting_for_read(), "the write is on its way, the screen is free");
        assert!(!h.app.working().unwrap().changes[0].staged, "nothing happened yet");
        let l = h.record();
        assert!(has_text(&l, "Reading") && names(&l).iter().any(|n| n == "Stop waiting"), "{:?}", l.texts());
        wait(&mut h, 8);
        assert!(!h.app.waiting_for_read());
        assert_eq!(runs_asked(&mem), ["run stage website"], "the write ran once");
        assert_eq!(h.app.status().map(|s| (s.0.as_str(), s.1)), Some(("Staged 1 file.", true)));
        assert!(h.app.working().unwrap().changes[0].staged);
    }
}

#[test]
fn stop_waiting_on_a_slow_write_drops_it_and_changes_nothing() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    open_website(&mut h);
    mem.set_slow_writes(50);
    key(&mut h, 's');
    press(&mut h, UiKey::Enter);
    assert!(h.app.waiting_for_read());
    tap(&mut h, "Stop waiting");
    assert!(!h.app.waiting_for_read());
    wait(&mut h, 60);
    assert!(runs_asked(&mem).is_empty(), "a dropped write never runs: {:?}", mem.asked());
    assert!(!h.app.working().unwrap().changes[0].staged);
    assert!(h.app.status().unwrap().0.contains("Stopped waiting"));
}

// F-SDK-7485: a repository of a connection opens its own page in the browser, after the person said yes. To remove: delete this test, the
// button "Open on the web", `Modal::OpenWeb`, `take_request` and the tool `git_repo_open_web`.
#[test]
fn open_on_the_web_asks_first_then_hands_the_address_to_the_browser_and_no_hands_nothing_over() {
    let mem = demo_hosts();
    let mut h = host(&mem);
    open_repo(&mut h);
    tap(&mut h, "Details");
    assert!(names(&h.record()).iter().any(|n| n == "Open on the web"), "{:?}", names(&h.record()));
    assert_eq!(UiApp::take_request(&mut h.app), None);
    tap(&mut h, "Open on the web");
    assert_eq!(h.app.question().as_deref(), Some("open on the web"));
    let t = dialog_words(&mut h);
    assert!(t.contains("https://github.example.org/team/website") && t.contains("browser"), "{t}");
    assert_eq!(UiApp::take_request(&mut h.app), None, "nothing is handed over before the yes");
    press(&mut h, UiKey::Esc);
    assert_eq!(UiApp::take_request(&mut h.app), None);
    assert!(h.app.status().unwrap().0.contains("Nothing was opened"), "{:?}", h.app.status());
    tap(&mut h, "Open on the web");
    tap(&mut h, "Open in the browser");
    assert_eq!(UiApp::take_request(&mut h.app), Some(("browser".to_string(), "newtab:https://github.example.org/team/website".to_string())));
    assert_eq!(UiApp::take_request(&mut h.app), None, "handed over once");
}

#[test]
fn the_open_on_the_web_tool_asks_the_person_through_the_approval_and_names_the_page() {
    let mem = demo_hosts();
    let mut a = GitApp::new(Box::new(mem.clone()));
    let spec = crate::chat_tools::tool_specs().into_iter().find(|s| s.name == "git_repo_open_web").expect("the tool exists");
    assert!(spec.ask, "the approval is the person's yes");
    let said = a.run_tool("git_repo_open_web", "{\"host\":\"gh\",\"repo\":\"team/website\"}").unwrap();
    assert!(said.contains("https://github.example.org/team/website"), "{said}");
    assert_eq!(UiApp::take_request(&mut a), Some(("browser".to_string(), "newtab:https://github.example.org/team/website".to_string())));
    assert!(a.run_tool("git_repo_open_web", "{\"host\":\"nope\",\"repo\":\"team/website\"}").is_err());
}

// F-SDK-7484 (the SSH clone address): a repository whose host gave an SSH address offers to copy it; one without offers nothing, and the tool
// says so in words. To remove: delete this test, `ssh_url` of `RepoRow`, the button and the `ssh` argument of `git_repo_copy_address`.
#[test]
fn a_repository_that_has_an_ssh_address_offers_to_copy_it_and_one_without_offers_nothing() {
    let mem = demo_hosts();
    let site = RepoRow { full_name: "team/website".into(), default_branch: "main".into(), ssh_url: "ssh://git@github.example.org:2222/team/website.git".into(), ..RepoRow::default() };
    let gadget = RepoRow { full_name: "team/gadget".into(), default_branch: "main".into(), ..RepoRow::default() };
    mem.set_host_repos("gh", vec![site, gadget]);
    let mut h = host(&mem);
    open_repo(&mut h);
    tap(&mut h, "Details");
    assert!(names(&h.record()).iter().any(|n| n == "Copy SSH address"), "{:?}", names(&h.record()));
    tap(&mut h, "Copy SSH address");
    assert_eq!(mem.copied().last().map(String::as_str), Some("ssh://git@github.example.org:2222/team/website.git"));
    assert!(h.app.status().unwrap().0.contains("Copied ssh://"), "{:?}", h.app.status());
    // a repository whose host gave none
    press(&mut h, UiKey::Esc);
    tap(&mut h, "team/gadget");
    assert_eq!(h.app.repo_name(), Some("team/gadget"));
    tap(&mut h, "Details");
    assert!(names(&h.record()).iter().any(|n| n == "Open on the web"), "the Details tab is shown");
    assert!(!names(&h.record()).iter().any(|n| n == "Copy SSH address"));
    // the tool
    let mut a = GitApp::new(Box::new(mem.clone()));
    let said = a.run_tool("git_repo_copy_address", "{\"host\":\"gh\",\"repo\":\"team/website\",\"ssh\":true}").unwrap();
    assert!(said.starts_with("Copied ssh://git@github.example.org:2222/"), "{said}");
    let none = a.run_tool("git_repo_copy_address", "{\"host\":\"gh\",\"repo\":\"team/gadget\",\"ssh\":true}").unwrap_err();
    assert!(none.contains("no SSH address"), "{none}");
}

#[path = "readme_comments_tests.rs"]
mod readme_comments;

// ---- F-SDK-7484 (lane S3): more pages of issues and pull requests

fn numbered(from: u64, n: u64, pr: bool) -> Vec<iyakki_ui_sdk::git::IssueRow> {
    (from..from + n).map(|i| iyakki_ui_sdk::git::IssueRow { number: i, title: format!("Thing {i}"), state: "open".into(), author: "Amy".into(), pr, ..Default::default() }).collect()
}

#[test]
fn more_issues_and_more_pull_requests_come_a_page_at_a_time_by_a_button_or_the_m_key_and_stop_when_the_host_has_no_more() {
    let mem = demo_hosts();
    mem.set_issues("gh", "team/website", false, numbered(1, 70, false));
    mem.set_issues("gh", "team/website", true, numbered(100, 55, true));
    let mut h = host(&mem);
    open_repo(&mut h);
    key(&mut h, '4');
    assert_eq!(h.app.issue_numbers().len(), iyakki_ui_sdk::git::ISSUE_PAGE, "the first page is a full page");
    assert!(names(&h.record()).iter().any(|n| n == "More issues"), "{:?}", names(&h.record()));
    tap(&mut h, "More issues");
    assert_eq!(h.app.issue_numbers().len(), 70, "the second page was added, nothing was read twice");
    assert_eq!(h.app.issue_numbers()[..3], [1, 2, 3]);
    assert!(!names(&h.record()).iter().any(|n| n == "More issues"), "a short page is the last one");
    let asked = mem.asked().len();
    key(&mut h, 'm');
    assert_eq!(mem.asked().len(), asked, "no more page: the host is not asked");
    // pull requests: the m key
    key(&mut h, '5');
    assert_eq!(h.app.pull_numbers().len(), iyakki_ui_sdk::git::ISSUE_PAGE);
    assert!(names(&h.record()).iter().any(|n| n == "More pull requests"));
    key(&mut h, 'm');
    assert_eq!(h.app.pull_numbers().len(), 55);
    assert!(mem.asked().iter().any(|a| a == "issues-page gh team/website 2") && mem.asked().iter().any(|a| a == "pulls-page gh team/website 2"), "{:?}", mem.asked());
    // a repository with a short first page offers nothing
    key(&mut h, '1');
    assert!(!names(&h.record()).iter().any(|n| n.starts_with("More ")), "{:?}", names(&h.record()));
}

#[test]
fn a_host_that_fails_on_the_second_page_is_said_in_words_and_the_first_page_stays() {
    let mem = demo_hosts();
    mem.set_issues("gh", "team/website", false, numbered(1, 60, false));
    let mut h = host(&mem);
    open_repo(&mut h);
    key(&mut h, '4');
    mem.fail_next("The host did not answer: 502.");
    tap(&mut h, "More issues");
    assert_eq!(h.app.issue_numbers().len(), iyakki_ui_sdk::git::ISSUE_PAGE, "the first page stays");
    assert!(h.app.status().unwrap().0.contains("502") && !h.app.status().unwrap().1, "{:?}", h.app.status());
    tap(&mut h, "More issues");
    assert_eq!(h.app.issue_numbers().len(), 60, "asking again works");
}

// ---- F-SDK-7484 (lane S3): a picture file of a repository is drawn

#[test]
fn a_picture_file_of_a_repository_is_drawn_on_its_page_with_its_size_and_a_file_that_is_not_a_picture_still_says_what_it_is() {
    use iyakki_ui_sdk::git::{FileView, Pic};
    let mem = demo_hosts();
    mem.set_dir("gh", "team/website", "", vec![FileRow { name: "photo.png".into(), path: "photo.png".into(), dir: false, size: 9000 }, FileRow { name: "logo.png".into(), path: "logo.png".into(), dir: false, size: 9000 }]);
    mem.set_file("gh", "team/website", "photo.png", FileView::Picture { pic: Pic(iyakki_ui_sdk::lab::sample_image(120, 80, 1, 40)), size: 9000, original: (1200, 800) });
    let mut h = host(&mem);
    open_repo(&mut h);
    tap(&mut h, "photo.png");
    assert_eq!(h.app.screen(), Screen::Text);
    let l = h.record();
    let drawn: Vec<_> = l.ops.iter().filter_map(|o| if let Op::Image(r, _) = o { Some(*r) } else { None }).collect();
    assert_eq!(drawn.len(), 1, "one picture is drawn: {:?}", l.texts());
    let r = drawn[0];
    assert!(r.w > 20.0 && r.h > 10.0 && ((r.w / r.h) - 1.5).abs() < 0.05, "it keeps its shape (120 by 80): {r:?}");
    assert!(r.x >= 0.0 && r.right() <= l.width + 0.5 && r.bottom() <= l.height + 0.5, "inside the pane: {r:?}");
    let lines = h.app.text_lines().join(" ");
    assert!(lines.contains("picture") && lines.contains("1200") && lines.contains("800") && lines.contains("8.8 KB"), "{lines}");
    assert!(has_text(&l, "1200"), "the size of the picture is said on the page: {:?}", l.texts());
    // the picture is inside the pane at the three sizes
    for (_, w, hh) in SIZES {
        let mut h2 = host_look(&mem, Look::default(), w, hh);
        open_repo(&mut h2);
        tap(&mut h2, "photo.png");
        let l2 = h2.record();
        for o in &l2.ops {
            if let Op::Image(r, _) = o {
                assert!(r.x >= -0.5 && r.right() <= w as f32 + 0.5 && r.bottom() <= hh as f32 + 0.5, "{w}x{hh}: {r:?}");
            }
        }
    }
    // a file that is not a picture says what it is, as before
    press(&mut h, UiKey::Esc);
    tap(&mut h, "logo.png");
    assert!(h.app.text_lines().join(" ").contains("not shown as text"), "{:?}", h.app.text_lines());
}

/// KI-10101 / KI-12104: on a real disk the reads and the write are slow (the screen is free meanwhile); the Branches page still ends up showing the
/// new branch as current, after the write and after Refresh.
#[test]
fn the_branches_page_follows_a_slow_write_and_a_slow_refresh() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    open_website(&mut h);
    key(&mut h, 'b');
    key(&mut h, 'n');
    typed(&mut h, "fix/title");
    press(&mut h, UiKey::Enter);
    mem.set_slow_writes(3);
    mem.set_slow_local(3);
    press(&mut h, UiKey::Enter);
    wait(&mut h, 12);
    assert!(!h.app.waiting_for_read());
    assert_eq!(h.app.screen(), Screen::Branches);
    let cur: Vec<&str> = h.app.branch_rows().iter().filter(|b| b.current).map(|b| b.name.as_str()).collect();
    assert_eq!(cur, ["fix/title"], "{:?}", h.app.branch_rows());
    // a change behind the page's back, then Refresh while the reads are slow
    mem.set_branches("website", &["main", "later", "fix/title"]);
    mem.set_slow_local(3);
    tap(&mut h, "Refresh");
    wait(&mut h, 12);
    assert!(!h.app.waiting_for_read());
    assert!(h.app.branch_rows().iter().any(|b| b.name == "later"), "{:?}", h.app.branch_rows());
}
