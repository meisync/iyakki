//! The shell side of the third GIT slice (rows F-SDK-1522, F-SDK-1182, F-SDK-1184, F-SDK-1181): the reads that run on a thread and are kept for a moment, the branch, the amend,
//! the signed commit and the chosen parts through the model's own calls with no hook, the cards of a fetch, a pull, a push and a clone, and the hosts browsed through a scripted
//! host (`FakeGitHttp`) with the token never in an answer. The git program is scripted (`FakeRunner`); no real repository is read and no job runs against a network.

use super::*;
use crate::apps::tests::cx_with_admin_store;
use iyakki_git_model::gitconn::{self, Connection, FakeGitHttp, Kind};
use iyakki_k8s_model::wsexec::FakeRunner;
use iyakki_ui_sdk::git::GitOp;
use serde_json::{json, Value};

const TOK: &str = "tok_FAKEFAKEFAKEFAKE1234";
const BASE: &str = "GET https://git.example.org/api/v1";

fn cx_with_clones(tag: &str) -> AppCx {
    let mut cx = cx_with_admin_store(tag);
    cx.session.user = "amy".into();
    // the person's vault is open, as after signing in: the tokens of the connections live there
    cx.services.on_login("amy", "rootpass12", true);
    let (root, _) = iyakki_tile_git::GitPort::default_repos_root(&CxPort(&cx));
    for name in ["zeta", "alpha"] {
        std::fs::create_dir_all(root.join(name).join(".git")).unwrap();
    }
    cx
}

const STATUS: &str = "# branch.oid abc\n# branch.head main\n# branch.upstream origin/main\n# branch.ab +2 -1\n1 .M N... 100644 100644 100644 aaa bbb src/main.rs\n? notes.txt\n";

fn runner() -> Arc<FakeRunner> {
    runner_with(STATUS)
}

fn runner_with(status: &str) -> Arc<FakeRunner> {
    let r = FakeRunner::new(&["git"]);
    r.answer("symbolic-ref --short -q HEAD", "main\n");
    r.answer("remote get-url origin", "https://user:secret@git.example.org/team/alpha.git\n");
    r.answer("status --porcelain=v2 --branch", status);
    r.answer("add -A", "");
    r.answer("restore --staged", "");
    r.answer("for-each-ref", "main\u{1f}aaaa\u{1f}Fix the thing\u{1f}1791335444\ndev\u{1f}bbbb\u{1f}Start\u{1f}1791335000\n");
    r.answer("log --skip=0 -n2", "aaaaaaaa\u{1f}Amy\u{1f}1791335444\u{1f}Fix the thing\u{1e}");
    r.answer("log --skip=0 -n4", "aaaaaaaa\u{1f}Amy\u{1f}1791335444\u{1f}Fix the thing\u{1e}bbbbbbbb\u{1f}Ben\u{1f}1791335000\u{1f}Start\u{1e}");
    r.answer("rev-parse --short HEAD", "abc1234\n");
    r.answer("check-ref-format", "");
    r.answer("switch", "");
    r.answer("commit", "");
    r.answer("diff --no-color --no-ext-diff --no-textconv --", "diff --git a/src/main.rs b/src/main.rs\nindex 1..2 100644\n--- a/src/main.rs\n+++ b/src/main.rs\n@@ -1,2 +1,2 @@\n a\n-b\n+c\n@@ -9,2 +9,3 @@\n x\n+y\n z\n");
    r.answer("apply --cached", "");
    Arc::new(r)
}

fn until<T>(mut f: impl FnMut() -> Option<T>) -> T {
    iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || f().ok_or_else(|| "the answer is not there yet".to_string()))
}

fn audit_of(cx: &AppCx) -> Vec<String> {
    cx.audit.recent(100)
}

#[test]
fn the_reads_of_a_clone_never_block_are_kept_for_a_moment_and_a_write_makes_them_start_again() {
    let cx = cx_with_clones("git-sdk-async");
    let fake = runner();
    let mut p = CoreGitPort::with_runner(&cx, fake.clone());
    let list = until(|| match p.clones_load() {
        Load::Ready(v) => Some(v),
        Load::Failed(e) => panic!("{e}"),
        _ => None,
    });
    assert_eq!(list.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["alpha", "zeta"]);
    let id = list[0].id.clone();
    let w = until(|| match p.working_load(&id) {
        Load::Ready(w) => Some(w),
        Load::Failed(e) => panic!("{e}"),
        _ => None,
    });
    assert_eq!((w.branch.as_str(), w.ahead, w.behind), ("main", 2, 1));
    assert_eq!(w.branches, vec!["main".to_string(), "dev".to_string()], "the default branch first");
    assert_eq!(w.last.as_ref().map(|c| c.subject()), Some("Fix the thing".to_string()));
    let (commits, more) = until(|| match p.log_load(&id, 0, 3) {
        Load::Ready(v) => Some(v),
        Load::Failed(e) => panic!("{e}"),
        _ => None,
    });
    assert_eq!((commits.len(), more), (2, false));
    // asked again within a moment: the answer is the one already there, git is not asked again
    let before = fake.lines().len();
    assert!(matches!(p.working_load(&id), Load::Ready(_)) && matches!(p.log_load(&id, 0, 3), Load::Ready(_)));
    assert_eq!(fake.lines().len(), before);
    // a write forgets it
    p.run(&id, &GitOp::Stage(vec!["src/main.rs".into()])).unwrap();
    let before = fake.lines().len();
    let _ = p.working_load(&id);
    until(|| matches!(p.working_load(&id), Load::Ready(_)).then_some(()));
    assert!(fake.lines().len() > before, "after a write the status is read again");
    // giving up forgets it too
    p.cancel_reads();
    let n = fake.lines().len();
    let _ = p.working_load(&id);
    until(|| matches!(p.working_load(&id), Load::Ready(_)).then_some(()));
    assert!(fake.lines().len() > n);
    assert_eq!(p.working_load("/etc"), Load::Failed("That repository is not on this computer any more.".into()));
}

#[test]
fn a_branch_an_amend_and_a_signed_commit_run_the_models_calls_with_no_hook_and_an_audit_line_each() {
    let cx = cx_with_clones("git-sdk-local");
    let fake = runner();
    let mut p = CoreGitPort::with_runner(&cx, fake.clone());
    let id = p.clones().unwrap()[0].id.clone();
    assert_eq!(p.run(&id, &GitOp::CreateBranch("fix/title".into())).unwrap(), "Created fix/title and switched to it.");
    assert_eq!(p.run(&id, &GitOp::SwitchBranch("dev".into())).unwrap(), "Switched to dev.");
    assert!(p.run(&id, &GitOp::CreateBranch("dev".into())).unwrap_err().contains("already"), "the card's rule runs again before git");
    assert!(p.run(&id, &GitOp::SwitchBranch("nope".into())).unwrap_err().contains("no local branch"));
    let lines = fake.lines();
    let create = lines.iter().find(|l| l.contains("switch -c")).unwrap();
    assert!(create.contains("core.hooksPath=/dev/null") && create.ends_with("switch -c fix/title"), "{create}");
    assert!(lines.iter().any(|l| l.contains("check-ref-format --branch fix/title")));
    assert!(lines.iter().any(|l| l.ends_with("switch --no-guess dev")), "{lines:?}");
    // an amend: the staged files and the message stay unless a new one is given
    let staged = FakeRunner::new(&["git"]);
    staged.answer("symbolic-ref --short -q HEAD", "main\n");
    staged.answer("status --porcelain=v2 --branch", "# branch.oid abc\n# branch.head main\n# branch.upstream origin/main\n# branch.ab +1 -0\n1 M. N... 100644 100644 100644 aaa bbb src/main.rs\n");
    staged.answer("log --skip=0 -n2", "aaaaaaaa\u{1f}Amy\u{1f}1791335444\u{1f}Fix the thing\u{1e}");
    staged.answer("rev-parse --short HEAD", "def5678\n");
    staged.answer("commit", "");
    let staged = Arc::new(staged);
    let mut p = CoreGitPort::with_runner(&cx, staged.clone());
    let id = p.clones().unwrap()[0].id.clone();
    assert_eq!(p.run(&id, &GitOp::Amend { message: None, signoff: false }).unwrap(), "Amended: the last commit is now def5678 on main.");
    p.run(&id, &GitOp::Amend { message: Some("Reworded".into()), signoff: true }).unwrap();
    p.run(&id, &GitOp::CommitSigned("Fix\n\nbecause".into())).unwrap();
    let l = staged.lines();
    let amends: Vec<&String> = l.iter().filter(|x| x.contains("--amend")).collect();
    assert!(amends[0].contains("--no-verify") && amends[0].contains("core.hooksPath=/dev/null") && amends[0].ends_with("--no-edit"), "{amends:?}");
    assert!(amends[1].contains(" -s ") && amends[1].ends_with("-m Reworded"), "{amends:?}");
    let signed = l.iter().find(|x| x.contains("commit --no-verify -q -s")).unwrap();
    assert!(signed.ends_with("-m Fix\n\nbecause"), "{signed}");
    assert!(!l.iter().any(|x| ["push", "pull", "fetch", "reset", "clean"].iter().any(|w| x.contains(&format!(" {w} ")))), "{l:?}");
    let audit = audit_of(&cx);
    for want in ["git.amend local alpha 1 file", "git.commit local alpha 1 file signed off"] {
        assert!(audit.iter().any(|a| a.contains(want)), "{want} in {audit:?}");
    }
    // once the commit is on the host an amend is refused before git is asked
    let pushed = runner_with("# branch.head main\n# branch.upstream origin/main\n# branch.ab +0 -0\n1 M. N... 100644 100644 100644 aaa bbb a.rs\n");
    let mut p = CoreGitPort::with_runner(&cx, pushed.clone());
    let id = p.clones().unwrap()[0].id.clone();
    assert!(p.run(&id, &GitOp::Amend { message: None, signoff: false }).unwrap_err().contains("force-push"));
    assert!(!pushed.lines().iter().any(|x| x.contains("--amend")));
}

#[test]
fn chosen_parts_are_applied_to_the_index_alone_as_a_patch_of_just_those_parts() {
    let cx = cx_with_clones("git-sdk-parts");
    let fake = runner();
    let mut p = CoreGitPort::with_runner(&cx, fake.clone());
    let id = p.clones().unwrap()[0].id.clone();
    let d = p.unstaged_diff(&id, "src/main.rs").unwrap();
    assert_eq!(d.files.len(), 1);
    assert_eq!(d.files[0].lines.iter().filter(|l| l.kind == sdk::LineKind::Hunk).count(), 2);
    assert_eq!(p.run(&id, &GitOp::StageHunks { path: "src/main.rs".into(), hunks: vec![1] }).unwrap(), "Staged 1 part of src/main.rs.");
    let apply = fake.lines().into_iter().find(|l| l.contains("apply --cached")).expect("git apply ran");
    assert!(apply.contains("--recount") && !apply.contains("--index"), "{apply}");
    // a part that does not exist is refused before git is asked, and no patch file is left behind
    let n = fake.lines().iter().filter(|l| l.contains("apply --cached")).count();
    assert!(p.run(&id, &GitOp::StageHunks { path: "src/main.rs".into(), hunks: vec![5] }).unwrap_err().contains("Part 6 does not exist"));
    assert_eq!(fake.lines().iter().filter(|l| l.contains("apply --cached")).count(), n);
    let left: Vec<_> = std::fs::read_dir(std::env::temp_dir()).unwrap().filter_map(|e| e.ok()).filter(|e| e.file_name().to_string_lossy().starts_with("iyakki-parts-")).collect();
    assert!(left.is_empty(), "{left:?}");
    // a file that is not a changed file has no parts
    assert!(p.run(&id, &GitOp::StageHunks { path: "nope.rs".into(), hunks: vec![0] }).unwrap_err().contains("not a changed file"));
    assert!(p.unstaged_diff("/etc", "x").is_err() && p.unstaged_diff(&id, "../x").is_err());
    assert!(audit_of(&cx).iter().any(|a| a.contains("git.stage-hunks local alpha src/main.rs 1 part")));
}

#[test]
fn the_card_of_a_fetch_a_pull_and_a_push_is_the_old_tiles_rules_and_planning_sends_nothing() {
    let cx = cx_with_clones("git-sdk-net-card");
    let fake = runner();
    let mut p = CoreGitPort::with_runner(&cx, fake.clone());
    let id = p.clones().unwrap()[0].id.clone();
    let c = p.plan_net(&id, &sdk::NetOp::Fetch).unwrap();
    assert!(c.title == "Fetch alpha?" && c.text().contains("git.example.org/team/alpha.git") && !c.text().contains("secret"), "{}", c.text());
    let c = p.plan_net(&id, &sdk::NetOp::Pull).unwrap();
    assert_eq!((c.title.as_str(), c.confirm.as_str()), ("Pull over local changes?", "Pull, fast-forward only"));
    assert!(c.text().contains("2 files changed here are not committed") && c.text().contains("never merges and never rebases"), "{}", c.text());
    let c = p.plan_net(&id, &sdk::NetOp::Push).unwrap();
    assert!(c.text().contains("Branch main of alpha goes to https://user@git.example.org/team/alpha.git") && c.text().contains("2 commit(s) ahead, 1 behind origin/main") && c.text().contains("Nothing is forced"), "{}", c.text());
    // a clone with no origin has nothing to reach
    let bare = FakeRunner::new(&["git"]);
    bare.answer("symbolic-ref --short -q HEAD", "main\n");
    bare.answer("status --porcelain=v2 --branch", "# branch.head main\n");
    let mut q = CoreGitPort::with_runner(&cx, Arc::new(bare));
    let id2 = q.clones().unwrap()[0].id.clone();
    assert!(q.plan_net(&id2, &sdk::NetOp::Fetch).unwrap_err().contains("has no origin to fetch from"));
    assert!(q.plan_net(&id2, &sdk::NetOp::Push).unwrap_err().contains("has no origin to push to"));
    // nothing was sent: git saw reads only
    assert!(!fake.lines().iter().any(|l| ["fetch", "pull", "push", "clone"].iter().any(|w| l.contains(&format!(" {w} ")))), "{:?}", fake.lines());
    // an id the port did not give is refused for a job too
    assert!(p.plan_net("/etc", &sdk::NetOp::Fetch).is_err() && p.start_net("/etc", &sdk::NetOp::Fetch).is_err());
    assert!(matches!(p.job(), sdk::JobState::Idle));
}

fn gitea(h: &FakeGitHttp) {
    let repo = |n: &str, d: &str, private: bool| json!({"full_name": n, "description": d, "default_branch": "main", "private": private, "updated_at": "2026-11-01T10:00:00Z", "stars_count": 3, "size": 2048, "clone_url": format!("https://git.example.org/{n}.git"), "ssh_url": format!("git@git.example.org:{n}.git"), "html_url": format!("https://git.example.org/{n}")});
    h.answer(&format!("{BASE}/user/repos?limit=50&page=1"), 200, &[], &Value::Array(vec![repo("ops/infra", "Cluster files", true), repo("ops/web", "The public site", false)]).to_string());
    let entry = |name: &str, kind: &str, size: u64, path: &str| json!({"name": name, "path": path, "type": kind, "size": size});
    h.answer(&format!("{BASE}/repos/ops/infra/contents?ref=main"), 200, &[], &Value::Array(vec![entry("README.md", "file", 20, "README.md"), entry("logo.png", "file", 70, "logo.png")]).to_string());
    let file = |bytes: &[u8]| json!({"type": "file", "encoding": "base64", "size": bytes.len(), "content": iyakki_shared::story::base64_encode(bytes)}).to_string();
    h.answer(&format!("{BASE}/repos/ops/infra/contents/README.md?ref=main"), 200, &[], &file(b"# Infra\n\nCluster files.\n"));
    let mut pm = tiny_skia::Pixmap::new(4, 3).unwrap();
    pm.fill(tiny_skia::Color::from_rgba8(200, 40, 40, 255));
    h.answer(&format!("{BASE}/repos/ops/infra/contents/logo.png?ref=main"), 200, &[], &file(&pm.encode_png().unwrap()));
    h.answer(&format!("{BASE}/repos/ops/infra/branches"), 200, &[], &json!([{"name": "main", "commit": {"id": "a".repeat(40), "message": "Fix", "timestamp": "2026-11-01T10:00:00Z"}}]).to_string());
    h.answer(&format!("{BASE}/repos/ops/infra/tags"), 200, &[], &json!([{"name": "v1", "commit": {"sha": "b".repeat(40)}}]).to_string());
}

#[test]
fn the_hosts_are_listed_and_their_repositories_files_and_readme_are_read_without_the_token_reaching_an_answer() {
    let cx = cx_with_clones("git-sdk-hosts");
    let net = Arc::new(FakeGitHttp::default());
    gitea(&net);
    let mut p = CoreGitPort::with_parts(&cx, runner(), net.clone());
    let conns = iyakki_tile_git::GitPort::conns(&CxPort(&cx));
    let c = conns.add(Connection { name: "Lab".into(), kind: Kind::Gitea, url: "https://git.example.org".into(), account: "amy".into(), ..Default::default() }, Some(TOK)).unwrap();
    let ssh = conns.add(Connection { name: "Box".into(), kind: Kind::Other, url: "https://box.example.org".into(), method: gitconn::Method::Ssh, key: "k1".into(), ..Default::default() }, None).unwrap();
    let hosts = p.hosts();
    let lab = hosts.iter().find(|h| h.id == c.id).unwrap();
    assert_eq!((lab.name.as_str(), lab.kind.as_str(), lab.host.as_str(), lab.browsable), ("Lab", "Gitea / Forgejo", "git.example.org", true));
    assert!(lab.auth.contains("token in the vault"), "{}", lab.auth);
    assert!(!hosts.iter().find(|h| h.id == ssh.id).unwrap().browsable);
    // the repositories
    let page = until(|| match p.host_repos(&c.id, 1) {
        Load::Ready(v) => Some(v),
        Load::Failed(e) => panic!("{e}"),
        _ => None,
    });
    assert_eq!(page.rows.iter().map(|r| (r.full_name.as_str(), r.private)).collect::<Vec<_>>(), [("ops/infra", true), ("ops/web", false)]);
    assert!(!page.more);
    // a directory, the README, a picture, the branches and the tags
    let dir = until(|| match p.repo_dir(&c.id, "ops/infra", "main", "") {
        Load::Ready(v) => Some(v),
        Load::Failed(e) => panic!("{e}"),
        _ => None,
    });
    assert_eq!(dir.iter().map(|f| (f.name.as_str(), f.dir)).collect::<Vec<_>>(), [("logo.png", false), ("README.md", false)]);
    let readme = until(|| match p.repo_file(&c.id, "ops/infra", "main", "README.md", 20) {
        Load::Ready(v) => Some(v),
        Load::Failed(e) => panic!("{e}"),
        _ => None,
    });
    assert_eq!(readme, sdk::FileView::Text(vec!["# Infra".into(), "".into(), "Cluster files.".into()]));
    let pic = until(|| match p.repo_file(&c.id, "ops/infra", "main", "logo.png", 70) {
        Load::Ready(v) => Some(v),
        Load::Failed(e) => panic!("{e}"),
        _ => None,
    });
    // F-SDK-7484 (lane S3): a picture the leaf decoder can read is decoded to pixels now (this one is 4 by 3); bytes it cannot read stay "a picture"
    assert!(matches!(pic, sdk::FileView::Picture { original: (4, 3), .. }), "{pic:?}");
    let refs = until(|| match p.repo_refs(&c.id, "ops/infra") {
        Load::Ready(v) => Some(v),
        Load::Failed(e) => panic!("{e}"),
        _ => None,
    });
    assert_eq!((refs.branches.len(), refs.tags.len(), refs.branches[0].name.as_str()), (1, 1, "main"));
    // the token went to the host in the request and nowhere else: not in an answer, not in the audit log
    assert!(net.requests().iter().all(|r| r.token.as_deref() == Some(TOK)), "every call signs in with the vault's token");
    let log = audit_of(&cx).join("\n");
    assert!(!log.contains(TOK) && log.contains("git.browse.open Lab ops/infra"), "{log}");
    assert_eq!(log.matches("git.browse.open Lab ops/infra").count(), 1, "opened once, not at every read");
    // a connection without an API, an unknown connection and a path the host does not have say so in words
    assert!(matches!(p.host_repos(&ssh.id, 1), Load::Failed(e) if e.contains("has no API")));
    assert!(matches!(p.host_repos("nope", 1), Load::Failed(e) if e.contains("no such connection")));
    let gone = until(|| match p.repo_file(&c.id, "ops/infra", "main", "gone.txt", 1) {
        Load::Failed(e) => Some(e),
        Load::Ready(_) => panic!("a file the host does not have"),
        _ => None,
    });
    assert!(!gone.contains(TOK), "{gone}");
    assert!(matches!(conns.get(&c.id), Some(_)));
    let _ = gitconn::host_of("https://git.example.org");
}

#[test]
fn the_clone_card_names_the_connection_the_folder_and_how_it_signs_in_and_a_host_without_an_api_cannot_be_cloned_from() {
    let cx = cx_with_clones("git-sdk-clone-card");
    let mut p = CoreGitPort::with_runner(&cx, runner());
    let conns = iyakki_tile_git::GitPort::conns(&CxPort(&cx));
    let c = conns.add(Connection { name: "Lab".into(), kind: Kind::Gitea, url: "https://git.example.org".into(), ..Default::default() }, Some(TOK)).unwrap();
    let other = conns.add(Connection { name: "Box".into(), kind: Kind::Other, url: "https://box.example.org".into(), method: gitconn::Method::Ssh, key: "k1".into(), ..Default::default() }, None).unwrap();
    let card = p.plan_net("", &sdk::NetOp::Clone { host: c.id.clone(), full: "ops/infra".into(), submodules: true }).unwrap();
    let t = card.text();
    assert!(card.title == "Clone this repository?" && t.contains("ops/infra from Lab (Gitea / Forgejo,") && t.contains("/infra on this computer") && t.contains("Address: https://git.example.org/ops/infra.git") && t.contains("Signs in with: personal access token") && t.contains("submodules are copied too") && t.contains("nothing on the host changes"), "{t}");
    assert!(!t.contains(TOK));
    assert!(p.plan_net("", &sdk::NetOp::Clone { host: other.id, full: "a/b".into(), submodules: false }).unwrap_err().contains("has no API"));
    assert!(p.plan_net("", &sdk::NetOp::Clone { host: "nope".into(), full: "a/b".into(), submodules: false }).unwrap_err().contains("no such connection"));
    assert!(p.start_net("", &sdk::NetOp::Clone { host: "nope".into(), full: "a/b".into(), submodules: false }).is_err());
}

// ---- the real git program, in a repository made for the test (the first run of these calls against the thing itself)

fn real(dir: &std::path::Path, args: &[&str]) -> String {
    let o = std::process::Command::new("git").arg("-C").arg(dir).args(args).env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_SYSTEM", "/dev/null").output().expect("git runs");
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

#[test]
fn the_real_git_program_makes_a_branch_a_signed_commit_an_amend_and_stages_chosen_parts_and_no_hook_runs() {
    if !iyakki_shared::wsexec::git_available() {
        eprintln!("git is not on this machine: the real run is skipped");
        return;
    }
    let cx = cx_with_clones("git-sdk-real");
    let (root, _) = iyakki_tile_git::GitPort::default_repos_root(&CxPort(&cx));
    let dir = root.join("real");
    std::fs::create_dir_all(&dir).unwrap();
    real(&dir, &["init", "-q", "-b", "main"]);
    real(&dir, &["config", "user.name", "Test Person"]);
    real(&dir, &["config", "user.email", "test@example.org"]);
    real(&dir, &["config", "commit.gpgsign", "false"]);
    let lines: Vec<String> = (1..=40).map(|i| format!("line {i}")).collect();
    std::fs::write(dir.join("a.txt"), lines.join("\n") + "\n").unwrap();
    real(&dir, &["add", "a.txt"]);
    real(&dir, &["commit", "-q", "-m", "First"]);
    // hooks that would stop every commit and mark every switch: none of them may run
    let hook = dir.join(".git/hooks/pre-commit");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let post = dir.join(".git/hooks/post-checkout");
    std::fs::write(&post, "#!/bin/sh\ntouch hook-ran\nexit 1\n").unwrap();
    std::fs::set_permissions(&post, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    // two parts changed: line 2 and line 38
    let changed: Vec<String> = lines.iter().enumerate().map(|(i, l)| if i == 1 || i == 37 { format!("{l} changed") } else { l.clone() }).collect();
    std::fs::write(dir.join("a.txt"), changed.join("\n") + "\n").unwrap();

    let mut p = CoreGitPort::with_runner(&cx, Arc::new(iyakki_shared::wsexec::System));
    let id = p.clones().unwrap().into_iter().find(|c| c.name == "real").expect("the clone is listed").id;
    let w = p.working(&id).unwrap();
    assert_eq!((w.branch.as_str(), w.branches.clone(), w.last.as_ref().map(|c| c.subject())), ("main", vec!["main".to_string()], Some("First".to_string())));
    // only the second part is staged
    let d = p.unstaged_diff(&id, "a.txt").unwrap();
    assert_eq!(d.files[0].lines.iter().filter(|l| l.kind == sdk::LineKind::Hunk).count(), 2);
    assert_eq!(p.run(&id, &GitOp::StageHunks { path: "a.txt".into(), hunks: vec![1] }).unwrap(), "Staged 1 part of a.txt.");
    let staged = real(&dir, &["diff", "--cached"]);
    assert!(staged.contains("line 38 changed") && !staged.contains("line 2 changed"), "{staged}");
    let worktree = real(&dir, &["diff"]);
    assert!(worktree.contains("line 2 changed") && !worktree.contains("line 38 changed"), "the other part is still unstaged: {worktree}");
    assert!(p.run(&id, &GitOp::StageHunks { path: "a.txt".into(), hunks: vec![7] }).unwrap_err().contains("Part 8 does not exist"));
    // a branch carries the changed files, a switch back too, and the post-checkout hook never runs
    assert_eq!(p.run(&id, &GitOp::CreateBranch("fix/title".into())).unwrap(), "Created fix/title and switched to it.");
    assert_eq!(real(&dir, &["rev-parse", "--abbrev-ref", "HEAD"]), "fix/title");
    assert!(p.run(&id, &GitOp::CreateBranch("bad name".into())).is_err() && p.run(&id, &GitOp::CreateBranch("fix/title".into())).unwrap_err().contains("already"));
    assert_eq!(p.run(&id, &GitOp::SwitchBranch("main".into())).unwrap(), "Switched to main.");
    assert_eq!(real(&dir, &["rev-parse", "--abbrev-ref", "HEAD"]), "main");
    assert!(!dir.join("hook-ran").exists(), "no hook of the clone runs");
    // a signed commit with a paragraph: the pre-commit hook that says no is not run
    assert!(p.run(&id, &GitOp::CommitSigned("Second part\n\nIt was cut.".into())).unwrap().starts_with("Committed "));
    let body = real(&dir, &["log", "-1", "--format=%B"]);
    assert!(body.starts_with("Second part\n\nIt was cut.") && body.contains("Signed-off-by: Test Person <test@example.org>"), "{body}");
    // an amend with the first part staged and a new message
    p.run(&id, &GitOp::Stage(vec!["a.txt".into()])).unwrap();
    let r = p.run(&id, &GitOp::Amend { message: Some("Both parts".into()), signoff: false }).unwrap();
    assert!(r.starts_with("Amended: the last commit is now "), "{r}");
    assert_eq!(real(&dir, &["log", "--format=%s"]).lines().collect::<Vec<_>>(), ["Both parts", "First"], "one commit replaced, not added");
    assert!(real(&dir, &["show", "--format=", "HEAD"]).contains("line 2 changed"));
    let w = p.working(&id).unwrap();
    assert!(w.clean(), "{w:?}");
    assert_eq!(w.last.map(|c| c.subject()), Some("Both parts".to_string()));
    let log = audit_of(&cx).join("\n");
    for want in ["git.stage-hunks local real a.txt 1 part", "git.branch-create local real fix/title", "git.branch-switch local real main", "git.commit local real 1 file signed off", "git.amend local real 1 file"] {
        assert!(log.contains(want), "{want} in {log}");
    }
    // the branches page reads what git has
    let b = p.branches(&id).unwrap();
    assert_eq!(b.iter().map(|x| (x.name.as_str(), x.current)).collect::<Vec<_>>(), [("main", true), ("fix/title", false)]);
}

// ---- F-SDK-9975a (test first): the pictures a README shows ----

#[test]
fn a_readme_picture_path_stays_inside_the_repository_and_a_web_or_odd_address_has_none() {
    let p = readme_picture_path;
    assert_eq!(p("README.md", "logo.png").as_deref(), Some("logo.png"));
    assert_eq!(p("docs/README.md", "img/a.png").as_deref(), Some("docs/img/a.png"));
    assert_eq!(p("docs/README.md", "./img/a.png?raw=1#x").as_deref(), Some("docs/img/a.png"), "a query and a part are dropped");
    assert_eq!(p("docs/README.md", "/assets/x.png").as_deref(), Some("assets/x.png"), "from the root");
    assert_eq!(p("docs/guide/README.md", "../a/./b/../c.png").as_deref(), Some("docs/a/c.png"));
    assert_eq!(p("docs/README.md", ".github/logo.png").as_deref(), Some("docs/.github/logo.png"), "a hidden folder is a plain name");
    assert_eq!(p("docs/README.md", "../x.png").as_deref(), Some("x.png"), "one folder up is the root");
    assert_eq!(p("docs/README.md", "a/../../x.png").as_deref(), Some("x.png"), "up to the root and no further");
    for bad in ["", "   ", "../../x.png", "https://example.org/x.png", "http://example.org/x.png", "//cdn.example.org/x.png", "data:image/png;base64,AAAA", "a\\b.png", "a\u{0}b.png", "...", "C:/x.png", "#top", "?x=1"] {
        assert_eq!(p("docs/README.md", bad), None, "{bad:?}");
    }
    assert_eq!(p("README.md", "../x.png"), None, "a README at the root has nothing above it");
    assert_eq!(p("README.md", &"a/".repeat(300)), None, "a path that long is not a picture");
}

#[test]
fn a_web_address_of_a_readme_picture_must_be_https_on_a_named_public_host_with_no_sign_in_and_no_odd_port() {
    for ok in ["https://example.org/x.png", "https://raw.githubusercontent.com/o/r/main/logo.png?x=1", "https://img.shields.io/badge/a-b-green.svg", "https://Example.ORG:443/x.png"] {
        assert!(readme_web_address_ok(ok), "{ok}");
    }
    for bad in [
        "http://example.org/x.png",
        "ftp://example.org/x.png",
        "//example.org/x.png",
        "x.png",
        "https://127.0.0.1/x.png",
        "https://192.168.1.2/x.png",
        "https://10.0.0.5/x.png",
        "https://8.8.8.8/x.png",
        "https://2130706433/x.png",
        "https://[::1]/x.png",
        "https://localhost/x.png",
        "https://intranet/x.png",
        "https://printer.local/x.png",
        "https://nas.lan/x.png",
        "https://db.internal/x.png",
        "https://router.home.arpa/x.png",
        "https://user:pw@example.org/x.png",
        "https://example.org@evil.example/x.png",
        "https://example.org:8443/x.png",
        "https://example.org/a b.png",
        "https://exa mple.org/x.png",
        "https://",
    ] {
        assert!(!readme_web_address_ok(bad), "{bad}");
    }
}

/// The port reads a picture of the same repository through the host (the connection's token, the policy asked as for any read), decodes it to pixels, audits the path (not the bytes) and gives nothing for a
/// web address, a missing file, a file that is not a picture or one the host says is too big.
#[test]
fn the_port_gives_a_readme_picture_of_the_repository_as_pixels_and_nothing_for_a_web_address_a_missing_file_or_a_non_picture() {
    let cx = cx_with_clones("git-sdk-readme-pic");
    let net = Arc::new(FakeGitHttp::default());
    gitea(&net);
    let file = |bytes: &[u8]| json!({"type": "file", "encoding": "base64", "size": bytes.len(), "content": iyakki_shared::story::base64_encode(bytes)}).to_string();
    let mut pm = tiny_skia::Pixmap::new(5, 2).unwrap();
    pm.fill(tiny_skia::Color::from_rgba8(10, 120, 200, 255));
    net.answer(&format!("{BASE}/repos/ops/infra/contents/docs/img/a.png"), 200, &[], &file(&pm.encode_png().unwrap()));
    net.answer(&format!("{BASE}/repos/ops/infra/contents/docs/img/text.png"), 200, &[], &file(b"not a picture at all"));
    let mut p = CoreGitPort::with_parts(&cx, runner(), net.clone());
    let conns = iyakki_tile_git::GitPort::conns(&CxPort(&cx));
    let c = conns.add(Connection { name: "Lab".into(), kind: Kind::Gitea, url: "https://git.example.org".into(), account: "amy".into(), ..Default::default() }, Some(TOK)).unwrap();
    // F-SDK-9975c: the first ask starts the read on a thread and says none, busy; the answer comes on a later ask
    assert!(p.readme_picture(&c.id, "ops/infra", "docs/README.md", "img/a.png").is_none(), "the first ask does not wait for the host");
    // (whether it is still busy here is a race with the thread: the fake host answers at once; the app asks again until the answer is there)
    let img = until(|| p.readme_picture(&c.id, "ops/infra", "docs/README.md", "img/a.png"));
    assert!(!p.readme_picture_busy("img/a.png"), "nothing on its way any more");
    assert_eq!((img.width, img.height), (5, 2));
    assert!(img.check().is_ok());
    for gone in ["img/text.png", "img/gone.png"] {
        assert!(p.readme_picture(&c.id, "ops/infra", "docs/README.md", gone).is_none(), "{gone} first ask");
        iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || if p.readme_picture_busy(gone) { Err("still reading".to_string()) } else { Ok(()) });
        assert!(p.readme_picture(&c.id, "ops/infra", "docs/README.md", gone).is_none(), "{gone}: bytes that are not a picture, or a file the host does not have");
    }
    let before = net.requests().len();
    for web in ["https://example.org/x.png", "http://127.0.0.1/x.png", "data:image/png;base64,AAAA", "../../../etc/passwd"] {
        assert!(p.readme_picture(&c.id, "ops/infra", "docs/README.md", web).is_none(), "{web}");
    }
    assert_eq!(net.requests().len(), before, "no request left for a web address or a path outside the repository");
    assert!(p.readme_picture("nope", "ops/infra", "docs/README.md", "img/a.png").is_none(), "an unknown connection");
    assert!(net.requests().iter().all(|r| r.url.starts_with("https://git.example.org/api/v1/") && r.token.as_deref() == Some(TOK)), "only the host's own API, with the vault's token");
    let log = audit_of(&cx).join("\n");
    assert!(log.contains("git.readme.picture Lab ops/infra docs/img/a.png") && !log.contains(TOK), "{log}");
}

// ---- F-SDK-9975b (test first): a README picture at a web address, fetched on a thread through the person's own transport

/// A web that answers from a table and counts what it was asked: (the address, the range header that was sent).
#[derive(Default)]
struct ScriptedWeb {
    answers: std::sync::Mutex<Vec<(String, u16, Option<String>, Vec<u8>)>>,
    asked: std::sync::Mutex<Vec<(String, String, String)>>,
}

impl ScriptedWeb {
    fn answer(&self, url: &str, status: u16, location: Option<&str>, body: &[u8]) {
        self.answers.lock().unwrap().push((url.to_string(), status, location.map(String::from), body.to_vec()));
    }
    fn asked(&self) -> Vec<(String, String, String)> {
        self.asked.lock().unwrap().clone()
    }
}

impl iyakki_web::Fetch for ScriptedWeb {
    fn get(&self, url: &iyakki_web::Url) -> Result<iyakki_web::Response, String> {
        self.send(&iyakki_web::Request::get(url))
    }
    fn send(&self, req: &iyakki_web::Request) -> Result<iyakki_web::Response, String> {
        let u = req.url.to_string();
        self.asked.lock().unwrap().push((u.clone(), req.range.clone(), req.cookie.clone()));
        let a = self.answers.lock().unwrap();
        let (_, status, location, body) = a.iter().find(|(k, ..)| *k == u).ok_or_else(|| format!("no answer for {u}"))?;
        Ok(iyakki_web::Response { status: *status, location: location.clone(), body: body.clone(), content_type: "image/png".into(), ..Default::default() })
    }
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let mut pm = tiny_skia::Pixmap::new(w, h).unwrap();
    pm.fill(tiny_skia::Color::from_rgba8(200, 30, 60, 255));
    pm.encode_png().unwrap()
}

fn port_with_web(tag: &str, web: Arc<ScriptedWeb>) -> (CoreGitPort, AppCx) {
    let cx = cx_with_clones(tag);
    let p = CoreGitPort::with_parts(&cx, runner(), Arc::new(FakeGitHttp::default())).with_web(web);
    (p, cx)
}

#[test]
fn a_web_picture_is_fetched_on_a_thread_through_the_persons_transport_decoded_and_audited_by_host_only() {
    let web = Arc::new(ScriptedWeb::default());
    web.answer("https://img.example.org/badge.png?token=SECRETQUERY", 200, None, &png(6, 3));
    let (mut p, cx) = port_with_web("git-sdk-webpic", web.clone());
    let a = "https://img.example.org/badge.png?token=SECRETQUERY";
    assert!(p.readme_picture("h", "ops/infra", "README.md", a).is_none(), "the first ask starts the fetch and does not wait for it");
    let img = until(|| p.readme_picture("h", "ops/infra", "README.md", a));
    assert_eq!((img.width, img.height), (6, 3));
    assert!(!p.readme_picture_busy(a), "nothing on its way any more");
    let asked = web.asked();
    assert_eq!(asked.len(), 1, "fetched once: {asked:?}");
    assert!(asked[0].1.starts_with("bytes=0-") && asked[0].2.is_empty(), "a range for the bounded size and no cookie: {asked:?}");
    let log = audit_of(&cx).join("\n");
    assert!(log.contains("git.readme.web_picture") && log.contains("img.example.org"), "{log}");
    assert!(!log.contains("SECRETQUERY") && !log.contains("badge.png"), "the audit line has the host only: {log}");
}

#[test]
fn a_web_picture_that_breaks_a_rule_is_never_fetched_or_never_kept() {
    let web = Arc::new(ScriptedWeb::default());
    let big = vec![0u8; MAX_PICTURE_BYTES + 1];
    web.answer("https://img.example.org/big.png", 200, None, &big);
    web.answer("https://img.example.org/text.png", 200, None, b"not a picture at all");
    web.answer("https://img.example.org/gone.png", 404, None, b"");
    web.answer("https://img.example.org/hop.png", 302, Some("http://img.example.org/plain.png"), b"");
    web.answer("http://img.example.org/plain.png", 200, None, &png(2, 2));
    web.answer("https://img.example.org/inward.png", 302, Some("https://intranet.corp.local/x.png"), b"");
    web.answer("https://intranet.corp.local/x.png", 200, None, &png(2, 2));
    let allow = |_: &str| true;
    for a in ["https://img.example.org/big.png", "https://img.example.org/text.png", "https://img.example.org/gone.png", "https://img.example.org/hop.png", "https://img.example.org/inward.png"] {
        assert!(fetch_readme_picture(web.as_ref(), &allow, a).is_none(), "{a}");
    }
    let before = web.asked().len();
    for a in ["http://img.example.org/x.png", "https://127.0.0.1/x.png", "https://localhost/x.png", "https://user:pw@img.example.org/x.png", "https://img.example.org:8443/x.png", "https://intranet/x.png", "data:image/png;base64,AAAA"] {
        assert!(fetch_readme_picture(web.as_ref(), &allow, a).is_none(), "{a}");
    }
    assert_eq!(web.asked().len(), before, "a refused address sends no request at all");
    // the account's own host rule
    web.answer("https://img.example.org/ok.png", 200, None, &png(2, 2));
    assert!(fetch_readme_picture(web.as_ref(), &|h: &str| h != "img.example.org", "https://img.example.org/ok.png").is_none());
    assert!(fetch_readme_picture(web.as_ref(), &allow, "https://img.example.org/ok.png").is_some());
    // through the port: a refused address is not busy and starts nothing
    let (mut p, _cx) = port_with_web("git-sdk-webpic-refused", web.clone());
    assert!(p.readme_picture("h", "ops/infra", "README.md", "http://img.example.org/x.png").is_none());
    assert!(!p.readme_picture_busy("http://img.example.org/x.png"));
}
#[path = "git_sdk_more_tests/real_tests.rs"]
mod real;
