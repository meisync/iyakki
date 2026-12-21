//! The Copilot cloud route against the fake GitHub (a real local HTTP server): F-SDK-5950.

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

use super::fake_github::{FakeGh, DIFF, MIRROR, PR_NUMBER, TOKEN};
use super::*;
use iyakki_extagentx::CloudState;

const SECRET: &str = "vault-secret-value-4711";

struct T {
    gh: FakeGh,
    env: Env,
    clock: Arc<AtomicI64>,
    dir: PathBuf,
}

fn setup() -> T {
    let gh = FakeGh::start();
    // a counter in the name: on a Mac the clock ticks in microseconds, so two tests that start together got the same folder and shared one task book (seen once on the M6, 2026-12-20)
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!("cc-{}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)));
    std::fs::create_dir_all(&dir).unwrap();
    let clock = Arc::new(AtomicI64::new(1_000));
    let c2 = clock.clone();
    let env = Env {
        http: Arc::new(crate::gitnet::NetGit::default()),
        base: gh.base.clone(),
        mirror: MIRROR.into(),
        token: Arc::new(|| Ok(Zeroizing::new(TOKEN.to_string()))),
        book: dir.join("cloud-tasks.json"),
        now: Arc::new(move || c2.load(Ordering::SeqCst)),
        private: Arc::new(|t| t.contains("ZZPRIVATE")),
        secrets: Arc::new(|| vec![SECRET.to_string()]),
    };
    T { gh, env, clock, dir }
}

fn rows() -> Vec<String> {
    vec!["F-X-1".to_string()]
}

fn start(t: &T) -> CloudTask {
    assign(&t.env, &rows(), "Row F-X-1: add the thing\nTests: a::b", &[]).unwrap()
}

fn advance(t: &T, s: i64) {
    t.clock.fetch_add(s, Ordering::SeqCst);
}

#[test]
fn not_ready_says_why_in_words_and_ready_needs_a_mirror_and_a_sign_in() {
    let mut t = setup();
    t.env.mirror = String::new();
    let e = readiness(&t.env).unwrap_err();
    assert!(e.contains("mirror") && e.contains("agent.mirror_repo"), "{e}");
    t.env.mirror = "not a repo".into();
    assert!(readiness(&t.env).unwrap_err().contains("OWNER/NAME"));
    t.env.mirror = MIRROR.into();
    t.env.token = Arc::new(|| Err("no token".into()));
    assert!(readiness(&t.env).unwrap_err().contains("GitHub"));
    t.env.token = Arc::new(|| Ok(Zeroizing::new(TOKEN.to_string())));
    assert!(readiness(&t.env).is_ok());
    assert!(t.gh.lines().is_empty(), "readiness asks nothing of GitHub");
}

#[test]
fn assign_makes_an_issue_assigns_copilot_and_writes_the_task_book() {
    let t = setup();
    let task = start(&t);
    assert_eq!((task.issue_number, task.state), (1, CloudState::Queued));
    assert!(task.issue_url.contains("/issues/1"));
    let (title, body, assignees) = t.gh.with(|s| (s.issues[0].1.clone(), s.issues[0].2.clone(), s.issues[0].3.clone()));
    assert!(title.contains("F-X-1"), "{title}");
    assert!(body.starts_with("Sent from IYAKKI"), "{body}");
    assert!(body.contains("Row F-X-1: add the thing") && body.contains("Tests: a::b"));
    assert_eq!(assignees, vec!["copilot-swe-agent[bot]".to_string()]);
    let aa = t.gh.with(|s| s.agent_assignment[0].clone());
    assert_eq!(aa["target_repo"], MIRROR);
    assert!(aa.get("model").is_none(), "the model is chosen in Copilot's own settings, never by the app");
    let again = tasks(&t.env);
    assert_eq!(again.len(), 1);
    assert_eq!((again[0].issue_number, again[0].rows.clone()), (1, rows()));
    // the token goes in the Authorization header only: it is not in a body or in the book
    assert!(t.gh.with(|s| s.bodies.iter().all(|b| !b.contains(TOKEN))));
    assert!(!std::fs::read_to_string(&t.env.book).unwrap().contains(TOKEN));
}

#[test]
fn file_contents_go_only_when_given_and_are_labelled() {
    let t = setup();
    assign(&t.env, &rows(), "Row F-X-1: x", &[("src/a.rs".into(), "fn a() {}".into())]).unwrap();
    let body = t.gh.with(|s| s.issues[0].2.clone());
    assert!(body.contains("src/a.rs") && body.contains("fn a() {}"));
    let t2 = setup();
    start(&t2);
    assert!(!t2.gh.with(|s| s.issues[0].2.clone()).contains("fn a()"));
}

#[test]
fn something_private_is_refused_before_any_request_and_never_printed() {
    let t = setup();
    let e = assign(&t.env, &rows(), "Row F-X-1: see ZZPRIVATE here", &[]).unwrap_err();
    assert_eq!(e, "Not sent: it contains something private.");
    assert!(!e.contains("ZZPRIVATE"));
    // the same check covers file contents
    let e2 = assign(&t.env, &rows(), "fine", &[("a.txt".into(), "ZZPRIVATE".into())]).unwrap_err();
    assert!(e2.starts_with("Not sent"));
    assert!(t.gh.lines().is_empty(), "nothing reached GitHub");
}

#[test]
fn a_vault_secret_or_a_token_is_never_sent_and_the_refusal_does_not_repeat_it() {
    let t = setup();
    let e = assign(&t.env, &rows(), &format!("key is {SECRET}"), &[]).unwrap_err();
    assert!(e.starts_with("Not sent") && e.contains("secret") && !e.contains(SECRET), "{e}");
    let e = assign(&t.env, &rows(), "x", &[("env".into(), format!("T={TOKEN}"))]).unwrap_err();
    assert!(e.contains("secret") && !e.contains(TOKEN));
    let e = assign(&t.env, &rows(), "a ghp_abcdefghijklmnopqrstuvwxyz0123456789 b", &[]).unwrap_err();
    assert!(e.contains("secret"));
    let e = assign(&t.env, &rows(), "sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123", &[]).unwrap_err();
    assert!(e.contains("secret"));
    assert!(t.gh.lines().is_empty());
}

#[test]
fn github_answers_become_plain_sentences_and_nothing_is_recorded_for_a_refusal() {
    for (path, code, word) in [("/issues", 401, "sign-in"), ("/issues", 403, "permission"), ("/issues", 404, "was not found"), ("/issues", 422, "turned down"), ("/issues", 500, "GitHub had a problem")] {
        let t = setup();
        t.gh.with(|s| s.force.push((path.into(), code)));
        let e = assign(&t.env, &rows(), "x", &[]).unwrap_err();
        assert!(e.contains(word), "{code}: {e}");
        assert!(tasks(&t.env).is_empty(), "{code}");
    }
    let mut t = setup();
    t.env.base = "http://127.0.0.1:1".into();
    assert!(assign(&t.env, &rows(), "x", &[]).unwrap_err().contains("reach GitHub"));
}

#[test]
fn an_issue_copilot_could_not_take_is_kept_as_failed_and_says_to_enable_the_agent() {
    let t = setup();
    t.gh.with(|s| s.copilot_enabled = false);
    let e = assign(&t.env, &rows(), "x", &[]).unwrap_err();
    assert!(e.contains("#1") && e.contains("coding agent"), "{e}");
    let book = tasks(&t.env);
    assert_eq!((book.len(), book[0].state), (1, CloudState::Failed));
}

#[test]
fn status_walks_queued_working_pr_opened_with_numbers_ci_and_time() {
    let t = setup();
    let task = start(&t);
    advance(&t, 31);
    let s1 = status(&t.env, &task.id).unwrap();
    assert_eq!(s1.state, CloudState::Working);
    advance(&t, 31);
    let s2 = status(&t.env, &task.id).unwrap();
    // a draft pull request exists, Copilot is still working
    assert_eq!(s2.state, CloudState::Working);
    assert_eq!(s2.pr.as_ref().map(|p| (p.number, p.draft)), Some((PR_NUMBER, true)));
    advance(&t, 31);
    let s3 = status(&t.env, &task.id).unwrap();
    assert_eq!(s3.state, CloudState::PrOpened);
    let p = s3.pr.clone().unwrap();
    assert_eq!((p.number, p.branch.as_str(), p.additions, p.deletions, p.ci.as_str(), p.state.as_str()), (PR_NUMBER, "copilot/fix-1", 12, 3, "passing", "open"));
    let line = s3.line(t.clock.load(Ordering::SeqCst));
    assert!(line.contains("PR opened") && line.contains("+12 -3") && line.contains("1 min so far"), "{line}");
    assert!(line.contains("premium requests: not shown by GitHub"), "never an invented cost: {line}");
}

#[test]
fn a_task_is_looked_at_at_most_every_30_seconds() {
    let t = setup();
    let task = start(&t);
    advance(&t, 31);
    status(&t.env, &task.id).unwrap();
    let n = t.gh.lines().len();
    advance(&t, 10);
    let again = status(&t.env, &task.id).unwrap();
    assert_eq!(t.gh.lines().len(), n, "no request inside 30 seconds");
    assert_eq!(again.state, CloudState::Working);
    advance(&t, 25);
    status(&t.env, &task.id).unwrap();
    assert!(t.gh.lines().len() > n);
}

#[test]
fn an_unchanged_timeline_answers_304_and_costs_nothing_new() {
    let t = setup();
    t.gh.with(|s| {
        s.pr_after = 99;
        s.finish_after = 99;
    });
    let task = start(&t);
    advance(&t, 31);
    status(&t.env, &task.id).unwrap();
    advance(&t, 31);
    let s = status(&t.env, &task.id).unwrap();
    assert_eq!(t.gh.with(|s| s.conditional_hits), 1, "second look sent If-None-Match");
    assert_eq!(s.state, CloudState::Working);
}

#[test]
fn a_rate_limit_waits_and_is_not_a_failure() {
    let t = setup();
    let task = start(&t);
    t.gh.with(|s| s.rate_remaining = 0);
    advance(&t, 31);
    let s = status(&t.env, &task.id).unwrap();
    assert_ne!(s.state, CloudState::Failed);
    assert!(s.note.contains("rate limit"), "{}", s.note);
    assert!(s.next_poll > t.clock.load(Ordering::SeqCst) + 3600, "waits for the reset GitHub named");
    let n = t.gh.lines().len();
    advance(&t, 100);
    status(&t.env, &task.id).unwrap();
    assert_eq!(t.gh.lines().len(), n, "no request while waiting");
}

#[test]
fn a_failed_copilot_run_is_failed_and_polling_ends() {
    let t = setup();
    t.gh.with(|s| s.fail_after = Some(1));
    let task = start(&t);
    advance(&t, 31);
    let s = status(&t.env, &task.id).unwrap();
    assert_eq!(s.state, CloudState::Failed);
    let n = t.gh.lines().len();
    advance(&t, 100);
    status(&t.env, &task.id).unwrap();
    assert_eq!(t.gh.lines().len(), n, "a finished task is not polled");
}

#[test]
fn premium_requests_are_shown_only_when_github_gives_them() {
    let t = setup();
    t.gh.with(|s| s.usage = Some(("premium_requests", 3.0)));
    let task = start(&t);
    for _ in 0..3 {
        advance(&t, 31);
        status(&t.env, &task.id).unwrap();
    }
    let s = status(&t.env, &task.id).unwrap();
    assert!(s.usage.contains("3 premium requests"), "{}", s.usage);
}

#[test]
fn stop_comments_unassigns_closes_the_issue_and_the_open_pull_request() {
    let t = setup();
    let task = start(&t);
    for _ in 0..3 {
        advance(&t, 31);
        status(&t.env, &task.id).unwrap();
    }
    let said = stop(&t.env, &task.id).unwrap();
    assert!(said.contains("closed"), "{said}");
    t.gh.with(|s| {
        assert!(s.comments.iter().any(|c| c.1.contains("IYAKKI") && c.1.to_lowercase().contains("stop")));
        assert!(s.issues[0].3.is_empty() && s.issues[0].4, "unassigned and closed");
        assert!(s.pr_closed);
    });
    assert_eq!(tasks(&t.env)[0].state, CloudState::Stopped);
    assert!(stop(&t.env, &task.id).unwrap().contains("already"));
    assert!(stop(&t.env, "nope").is_err());
}

#[test]
fn an_unknown_task_is_an_error_in_words() {
    let t = setup();
    assert!(status(&t.env, "cc-99").unwrap_err().contains("no Copilot cloud task"));
    assert!(diff(&t.env, "cc-99").is_err());
}

fn git(dir: &std::path::Path, a: &[&str]) -> String {
    let o = std::process::Command::new("git").args(a).current_dir(dir).output().unwrap();
    assert!(o.status.success(), "{a:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

fn repo(t: &T) -> PathBuf {
    let r = t.dir.join("repo");
    std::fs::create_dir_all(&r).unwrap();
    git(&r, &["init", "-q", "-b", "main"]);
    std::fs::write(r.join("keep.txt"), "keep\n").unwrap();
    git(&r, &["add", "."]);
    git(&r, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "base"]);
    r
}

fn to_pr(t: &T) -> CloudTask {
    let task = start(t);
    for _ in 0..3 {
        advance(t, 31);
        status(&t.env, &task.id).unwrap();
    }
    task
}

#[test]
fn the_diff_is_fetched_with_the_diff_accept_header_and_kept_read_only() {
    let t = setup();
    let task = to_pr(&t);
    assert_eq!(diff(&t.env, &task.id).unwrap(), DIFF);
    let kept = t.env.book.parent().unwrap().join("cloud-diffs").join(format!("{}.patch", task.id));
    assert!(kept.is_file() && std::fs::metadata(&kept).unwrap().permissions().readonly());
    let early = start(&t);
    assert!(diff(&t.env, &early.id).unwrap_err().contains("no pull request"));
}

#[test]
fn apply_puts_the_patch_on_a_new_local_branch_and_leaves_the_current_one_and_pushes_nothing() {
    let t = setup();
    let task = to_pr(&t);
    let r = repo(&t);
    let said = apply(&t.env, &task.id, &r).unwrap();
    assert!(said.contains("copilot/pr-7") && said.contains("nothing was pushed"), "{said}");
    assert_eq!(git(&r, &["rev-parse", "--abbrev-ref", "HEAD"]), "main", "the person's branch is where it was");
    assert_eq!(git(&r, &["show", "copilot/pr-7:src/new.txt"]), "from copilot");
    assert!(!r.join("src/new.txt").exists(), "the working folder is untouched");
    assert_eq!(git(&r, &["remote"]), "");
}

#[test]
fn a_patch_that_does_not_fit_leaves_no_branch_and_says_so() {
    let t = setup();
    let task = to_pr(&t);
    let r = repo(&t);
    std::fs::create_dir_all(r.join("src")).unwrap();
    std::fs::write(r.join("src/new.txt"), "mine\n").unwrap();
    git(&r, &["add", "."]);
    git(&r, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "mine"]);
    let e = apply(&t.env, &task.id, &r).unwrap_err();
    assert!(e.contains("does not fit"), "{e}");
    assert_eq!(git(&r, &["branch", "--list", "copilot/*"]), "");
    assert!(apply(&t.env, &task.id, &t.dir.join("not-a-repo")).is_err());
}
