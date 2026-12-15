//! The chat tools for the clones of a workspace, over REAL git and local bare repositories as the remotes (nothing here uses a network).

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_sec::policy::{App, Policy, Role};
use serde_json::{json, Value};

use crate::agent::{hard_ask, Risk, Tools};
use crate::assign::tests_support::NoTools;
use crate::gitjobs::Ctx;
use crate::gitkeys::{GitKeys, MemStore, Session, Who};
use crate::gitworktools::*;
use crate::wsclonetools::*;

const TOKEN: &str = "ghp_abcdefghijklmnopqrstuvwxyz0123456789";

fn have_git() -> bool {
    Command::new("git").arg("--version").output().is_ok()
}

fn git(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git").args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "init.defaultBranch=main", "-c", "protocol.file.allow=always"]).args(args).current_dir(dir).env("GIT_CONFIG_NOSYSTEM", "1").output().unwrap();
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).to_string()
}

/// A bare repository with one commit on `main` and a second branch `dev`.
fn bare(base: &Path, name: &str) -> PathBuf {
    let work = base.join(format!("{name}-work"));
    std::fs::create_dir_all(&work).unwrap();
    git(&work, &["init", "-q"]);
    std::fs::write(work.join("README.md"), format!("# {name}\n")).unwrap();
    git(&work, &["add", "."]);
    git(&work, &["commit", "-q", "-m", "first"]);
    git(&work, &["branch", "dev"]);
    let b = base.join(format!("{name}.git"));
    git(base, &["clone", "-q", "--bare", work.to_str().unwrap(), b.to_str().unwrap()]);
    b
}

struct Rig {
    base: PathBuf,
    /// The workspace folder.
    ws: PathBuf,
    tools: GitWorkTools,
    policy: Policy,
    audit: Arc<Mutex<Vec<String>>>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn rig(tag: &str, allow_local: bool, edit: impl FnOnce(&mut Policy)) -> Rig {
    let base = std::fs::canonicalize(crate::testdir::short("wc", tag)).unwrap();
    let home = base.join("home");
    let ws = home.join("shop");
    let env_dir = base.join("svc");
    std::fs::create_dir_all(&ws).unwrap();
    std::fs::create_dir_all(&env_dir).unwrap();
    let mut policy = Role::Admin.template();
    policy.fs_read = vec![base.to_string_lossy().into_owned()];
    policy.fs_write = vec![base.to_string_lossy().into_owned()];
    edit(&mut policy);
    let audit = Arc::new(Mutex::new(Vec::<String>::new()));
    let a2 = audit.clone();
    let audit_fn: crate::gitkeys::AuditFn = Arc::new(move |a, b| a2.lock().unwrap().push(format!("{a} {b}")));
    let jobs = Arc::new(crate::jobs::Jobs::new(&base.join("jobs")));
    let gitp = crate::ssh::find_program("git", &std::env::var("PATH").unwrap()).unwrap_or_else(|| PathBuf::from("git"));
    let store = Arc::new(MemStore::default());
    let (b2, p2, af2) = (base.clone(), policy.clone(), audit_fn.clone());
    let make_ctx: Arc<dyn Fn(&Path, &str) -> Result<Ctx, String> + Send + Sync> = Arc::new(move |root, name| {
        let keys = Arc::new(GitKeys::new(&b2.join("ssh"), store.clone(), af2.clone(), Arc::new(Session::default())));
        let (pol, user) = (p2.clone(), "alice".to_string());
        Ok(Ctx {
            keys,
            tools: crate::gitjobs::Tools { git: gitp.clone(), ssh: Err("no ssh in tests".into()), allow_local },
            owner: "alice".into(),
            workspace: name.to_string(),
            root: std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf()),
            ws_keys: Default::default(),
            who: Who::Assistant,
            run_dir: b2.join("run"),
            probe: Arc::new(|_, _| Err("no network in tests".into())),
            scope: Arc::new(move |p: &Path| crate::scope::check_write(&pol, &user, p)),
        })
    });
    let env = GitWorkEnv {
        user: "alice".into(),
        policy: policy.clone(),
        audit: audit_fn,
        dir: env_dir.clone(),
        home: home.clone(),
        repos_root: home.join("Repositories"),
        extra_write: None,
        make_ctx,
        tick: Arc::new(move |b| b.tick(&jobs)),
        runner: Arc::new(crate::wsexec::System),
        wait: Duration::from_secs(60),
    };
    crate::workspace::Registry::load(&env_dir, "alice").add("Shop", &ws).unwrap();
    Rig { base, ws: std::fs::canonicalize(&ws).unwrap(), tools: GitWorkTools::new(Arc::new(NoTools), env), policy, audit }
}

fn add(r: &Rig, url: &Path, branch: &str) -> Result<String, String> {
    r.tools.call("ws_clone_add", &json!({"workspace": "Shop", "url": format!("file://{}", url.display()), "branch": branch}))
}

fn text(r: &Rig, name: &str, args: Value) -> String {
    r.tools.call(name, &args).unwrap_or_else(|e| panic!("{name}: {e}"))
}

// ------------------------------------------------------------------------------------------------ risk and roles

#[test]
fn the_changing_tools_ask_every_time_and_the_reading_ones_are_free() {
    let r = rig("risk", true, |_| {});
    let defs = r.tools.defs();
    let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).unwrap_or_else(|| panic!("{n} missing")).risk;
    for t in WS_WRITE {
        assert_eq!(risk(t), Risk::Ask, "{t}");
        assert!(hard_ask(t, &json!({})).is_some(), "{t} asks even in Auto mode");
        assert!(!r.tools.approved_always(t), "{t}");
        assert!(r.tools.grant_blocker(t, &json!({})).is_some(), "{t}");
        assert!(WRITE_TOOLS.contains(&t) && is_gitwork_tool(t));
        assert_eq!(crate::toolblock::group_of(t), crate::toolblock::Group::Workspace);
    }
    for t in WS_READ {
        assert_eq!(risk(t), Risk::Safe, "{t}");
        assert!(hard_ask(t, &json!({})).is_none() && r.tools.grant_blocker(t, &json!({})).is_none(), "{t}");
        assert!(READ_TOOLS.contains(&t) && is_gitwork_tool(t));
        assert_eq!(crate::toolblock::group_of(t), crate::toolblock::Group::Workspace);
    }
    assert!(PROMPT_RULE.contains("ws_clone_add"));
}

#[test]
fn an_account_without_the_ide_or_git_is_not_offered_the_clone_tools_and_is_refused_if_they_are_called() {
    let r = rig("role", true, |p| {
        p.apps.remove(&App::Ide);
    });
    let names: Vec<String> = r.tools.defs().iter().map(|d| d.spec.name.clone()).collect();
    assert!(!names.iter().any(|n| n.starts_with("ws_clone")), "{names:?}");
    assert!(r.tools.call("ws_clones_list", &json!({})).is_err());
    assert!(r.tools.refusal("ws_clone_add", &json!({"url": "https://git.example.org/o/r.git"})).is_some());
}

// ------------------------------------------------------------------------------------------------ the old workspaces

#[test]
fn a_workspace_with_an_old_project_json_and_no_clones_list_is_one_clone_at_the_root() {
    let r = rig("old", true, |_| {});
    // the file an older IYAKKI wrote: no `repos` at all
    std::fs::create_dir_all(r.ws.join(".iyakki")).unwrap();
    std::fs::write(r.ws.join(".iyakki/project.json"), "{\n  \"name\": \"Shop\",\n  \"features_file\": \"FEATURES.md\"\n}\n").unwrap();
    let cfg = crate::workspace::ProjectConfig::load(&r.ws).unwrap();
    assert!(cfg.repos.is_empty());
    let out = text(&r, "ws_clones_list", json!({"workspace": "Shop"}));
    assert!(out.contains("1 clone"), "{out}");
    assert!(out.lines().any(|l| l.starts_with(".") || l.contains("(root)")), "{out}");
    // a file of the workspace belongs to that one clone
    let out = text(&r, "ws_clone_for_path", json!({"workspace": "Shop", "path": "src/main.rs"}));
    assert!(out.contains("(root)"), "{out}");
}

// ------------------------------------------------------------------------------------------------ add

#[test]
fn two_branches_of_one_remote_and_a_second_remote_land_in_their_own_folders_and_project_json_lists_them() {
    if !iyakki_testkit::require_or_skip("git", have_git()) {
        return;
    }
    let r = rig("add", true, |_| {});
    let one = bare(&r.base, "one");
    let two = bare(&r.base, "two");
    let o1 = add(&r, &one, "main").unwrap();
    assert!(o1.contains("Cloned") && o1.contains("one"), "{o1}");
    add(&r, &one, "dev").unwrap();
    add(&r, &two, "").unwrap();
    assert!(r.ws.join("one/README.md").is_file() && r.ws.join("one-2/README.md").is_file() && r.ws.join("two/README.md").is_file());
    // the second folder really is the other branch
    assert_eq!(git(&r.ws.join("one-2"), &["rev-parse", "--abbrev-ref", "HEAD"]).trim(), "dev");
    assert_eq!(git(&r.ws.join("one"), &["rev-parse", "--abbrev-ref", "HEAD"]).trim(), "main");
    let cfg = crate::workspace::ProjectConfig::load(&r.ws).unwrap();
    assert_eq!(cfg.repos.iter().map(|c| (c.path.as_str(), c.branch.as_str(), c.state.as_str())).collect::<Vec<_>>(), [("one", "main", "cloned"), ("one-2", "dev", "cloned"), ("two", "", "cloned")]);
    let list = text(&r, "ws_clones_list", json!({"workspace": "Shop"}));
    assert!(list.contains("3 clone") && list.contains("one-2") && list.contains("dev"), "{list}");
    assert!(r.audit.lock().unwrap().iter().any(|a| a.starts_with("assistant.ws.clone.add")), "{:?}", r.audit.lock().unwrap());
    // a path belongs to the clone it is in
    assert!(text(&r, "ws_clone_for_path", json!({"workspace": "Shop", "path": "one-2/src/a.rs"})).contains("one-2"));
}

#[test]
fn the_add_card_names_the_workspace_folder_branch_and_sign_in_and_every_refusal_says_why() {
    let r = rig("card", false, |_| {});
    let c = r.tools.preview("ws_clone_add", &json!({"workspace": "Shop", "url": "https://git.example.org/ops/infra.git", "branch": "dev"})).unwrap();
    for w in ["Shop", "infra", "dev", "git.example.org"] {
        assert!(c.contains(w), "{w} in {c}");
    }
    let no = |a: Value| r.tools.refusal("ws_clone_add", &a).unwrap_or_else(|| panic!("{a} was not refused"));
    let base = json!({"workspace": "Shop"});
    let with = |k: &str, v: &str| {
        let mut b = base.clone();
        b["url"] = json!("https://git.example.org/ops/infra.git");
        b[k] = json!(v);
        b
    };
    let e = no(json!({"workspace": "Shop", "url": format!("https://user:{TOKEN}@git.example.org/o/r.git")}));
    assert!(!e.contains(TOKEN), "a token is never echoed: {e}");
    assert!(!no(json!({"workspace": "Shop", "url": "https://git.example.org/o/r.git?access_token=abc"})).is_empty());
    assert!(no(json!({"workspace": "Shop", "url": "file:///srv/x.git"})).len() > 5, "file:// is refused where local clones are not allowed");
    assert!(!no(json!({"workspace": "Shop", "url": "/srv/x.git"})).is_empty());
    assert!(!no(json!({"workspace": "Shop", "url": "http://git.example.org/o/r.git"})).is_empty());
    assert!(!no(with("folder", "../out")).is_empty());
    assert!(!no(with("folder", "a/b")).is_empty());
    assert!(no(json!({"workspace": "Nope", "url": "https://git.example.org/o/r.git"})).contains("Shop"), "the unknown workspace names the known ones");
    assert!(r.tools.call("ws_clone_add", &json!({"workspace": "Shop", "url": format!("https://{TOKEN}@git.example.org/o/r.git")})).is_err());
    assert!(!r.ws.join(".iyakki/project.json").exists() || crate::workspace::ProjectConfig::load(&r.ws).unwrap().repos.is_empty(), "nothing was recorded");
    assert!(r.policy.allows_app(App::Ide));
}

#[test]
fn a_clone_into_a_folder_with_files_and_too_many_clones_are_refused() {
    let r = rig("cap", true, |_| {});
    std::fs::create_dir_all(r.ws.join("api")).unwrap();
    std::fs::write(r.ws.join("api/keep.txt"), "mine").unwrap();
    let e = r.tools.refusal("ws_clone_add", &json!({"workspace": "Shop", "url": "https://git.example.org/o/api.git", "folder": "api"})).unwrap();
    assert!(e.contains("files in it"), "{e}");
    assert_eq!(std::fs::read_to_string(r.ws.join("api/keep.txt")).unwrap(), "mine");
    // a workspace already at the cap
    let mut cfg = crate::workspace::ProjectConfig::default();
    cfg.repos = (0..crate::wsclones::MAX_CLONES).map(|i| crate::gitsite::RepoEntry { url: format!("https://git.example.org/o/r{i}.git"), path: format!("r{i}"), state: "cloned".into(), ..Default::default() }).collect();
    cfg.save(&r.ws).unwrap();
    let e = r.tools.refusal("ws_clone_add", &json!({"workspace": "Shop", "url": "https://git.example.org/o/new.git"})).unwrap();
    assert!(e.contains("20"), "{e}");
}

#[test]
fn a_failed_clone_is_shown_with_git_s_own_words_and_leaves_no_folder_or_entry() {
    if !iyakki_testkit::require_or_skip("git", have_git()) {
        return;
    }
    let r = rig("fail", true, |_| {});
    let missing = r.base.join("not-here.git");
    let e = add(&r, &missing, "").unwrap_err();
    assert!(e.contains("failed") && e.len() > 20, "{e}");
    assert!(!r.ws.join("not-here").exists());
    assert!(crate::workspace::ProjectConfig::load(&r.ws).map(|c| c.repos.is_empty()).unwrap_or(true));
}

// ------------------------------------------------------------------------------------------------ status, fetch, pull

#[test]
fn status_names_the_branch_and_the_changed_files_of_each_clone_and_pull_asks_when_files_changed() {
    if !iyakki_testkit::require_or_skip("git", have_git()) {
        return;
    }
    let r = rig("status", true, |_| {});
    let one = bare(&r.base, "one");
    let two = bare(&r.base, "two");
    add(&r, &one, "main").unwrap();
    add(&r, &two, "dev").unwrap();
    std::fs::write(r.ws.join("one/README.md"), "changed\n").unwrap();
    std::fs::write(r.ws.join("one/new.txt"), "n").unwrap();
    let s = text(&r, "ws_clone_status", json!({"workspace": "Shop", "path": "one"}));
    assert!(s.contains("main") && s.contains("README.md") && s.contains("new.txt"), "{s}");
    let s2 = text(&r, "ws_clone_status", json!({"workspace": "Shop", "path": "two"}));
    assert!(s2.contains("dev") && !s2.contains("README.md"), "{s2}");
    let list = text(&r, "ws_clones_list", json!({"workspace": "Shop"}));
    assert!(list.lines().any(|l| l.contains("one") && l.contains("✎")) || list.contains("changed"), "{list}");
    // the upstream moves on in `two`; fetch shows it, pull brings it
    let pusher = r.base.join("pusher");
    git(&r.base, &["clone", "-q", two.to_str().unwrap(), pusher.to_str().unwrap()]);
    git(&pusher, &["checkout", "-q", "dev"]);
    std::fs::write(pusher.join("up.txt"), "up").unwrap();
    git(&pusher, &["add", "."]);
    git(&pusher, &["commit", "-q", "-m", "upstream"]);
    git(&pusher, &["push", "-q", "origin", "dev"]);
    let card = r.tools.preview("ws_clone_update", &json!({"workspace": "Shop", "op": "pull"})).unwrap();
    assert!(card.contains("one") && card.contains("local changes"), "the card names the clone with local changes: {card}");
    let f = text(&r, "ws_clone_update", json!({"workspace": "Shop", "path": "two", "op": "fetch"}));
    assert!(f.contains("two"), "{f}");
    assert!(!r.ws.join("two/up.txt").exists(), "fetch changes no file");
    assert!(text(&r, "ws_clone_status", json!({"workspace": "Shop", "path": "two"})).contains("behind"));
    let p = text(&r, "ws_clone_update", json!({"workspace": "Shop", "path": "two", "op": "pull"}));
    assert!(p.contains("two"), "{p}");
    assert!(r.ws.join("two/up.txt").is_file());
    // a diverged branch cannot be pulled: the failure is shown, the local commit stays
    git(&r.ws.join("two"), &["reset", "-q", "--hard", "HEAD~1"]);
    std::fs::write(r.ws.join("two/local.txt"), "l").unwrap();
    git(&r.ws.join("two"), &["add", "."]);
    git(&r.ws.join("two"), &["commit", "-q", "-m", "diverge"]);
    let e = r.tools.call("ws_clone_update", &json!({"workspace": "Shop", "path": "two", "op": "pull"})).unwrap_err();
    assert!(e.contains("two") && e.len() > 15, "{e}");
    assert!(r.ws.join("two/local.txt").is_file());
    assert!(r.tools.refusal("ws_clone_update", &json!({"workspace": "Shop", "path": "ghost", "op": "pull"})).unwrap().contains("ghost"));
    assert!(r.tools.refusal("ws_clone_update", &json!({"workspace": "Shop", "op": "rebase"})).is_some());
}

// ------------------------------------------------------------------------------------------------ remove

#[test]
fn a_remove_forgets_the_clone_and_keeps_its_files_or_deletes_them_when_asked_and_says_what_would_be_lost() {
    if !iyakki_testkit::require_or_skip("git", have_git()) {
        return;
    }
    let r = rig("rm", true, |_| {});
    let one = bare(&r.base, "one");
    let two = bare(&r.base, "two");
    add(&r, &one, "main").unwrap();
    add(&r, &two, "main").unwrap();
    std::fs::write(r.ws.join("two/work.txt"), "unsaved").unwrap();
    // the card says which of the two and what it does to the files
    let keep = r.tools.preview("ws_clone_remove", &json!({"workspace": "Shop", "path": "one"})).unwrap();
    assert!(keep.contains("one") && keep.to_lowercase().contains("files stay"), "{keep}");
    let del = r.tools.preview("ws_clone_remove", &json!({"workspace": "Shop", "path": "two", "delete_files": true})).unwrap();
    assert!(del.contains("DELETES") && del.contains("untracked"), "the card shows the risk: {del}");
    // forget only
    let o = text(&r, "ws_clone_remove", json!({"workspace": "Shop", "path": "one"}));
    assert!(o.contains("one") && o.to_lowercase().contains("kept"), "{o}");
    assert!(r.ws.join("one/README.md").is_file());
    assert_eq!(crate::workspace::ProjectConfig::load(&r.ws).unwrap().repos.iter().map(|c| c.path.clone()).collect::<Vec<_>>(), ["two"]);
    // delete the files
    text(&r, "ws_clone_remove", json!({"workspace": "Shop", "path": "two", "delete_files": true}));
    assert!(!r.ws.join("two").exists());
    assert!(crate::workspace::ProjectConfig::load(&r.ws).unwrap().repos.is_empty());
    assert!(r.audit.lock().unwrap().iter().any(|a| a.starts_with("assistant.ws.clone.remove")));
    // the root, an unknown clone and a path out of the workspace are refused
    for p in [".", "ghost", "../x", "/etc"] {
        assert!(r.tools.refusal("ws_clone_remove", &json!({"workspace": "Shop", "path": p, "delete_files": true})).is_some(), "{p}");
    }
}

#[test]
fn a_clone_folder_that_is_a_link_out_of_the_workspace_is_never_deleted() {
    if !iyakki_testkit::require_or_skip("git", have_git()) {
        return;
    }
    let r = rig("link", true, |_| {});
    let outside = r.base.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("precious.txt"), "p").unwrap();
    std::os::unix::fs::symlink(&outside, r.ws.join("lnk")).unwrap();
    let mut cfg = crate::workspace::ProjectConfig::default();
    cfg.repos = vec![crate::gitsite::RepoEntry { url: "https://git.example.org/o/lnk.git".into(), path: "lnk".into(), state: "cloned".into(), ..Default::default() }];
    cfg.save(&r.ws).unwrap();
    let e = r.tools.call("ws_clone_remove", &json!({"workspace": "Shop", "path": "lnk", "delete_files": true})).unwrap_err();
    assert!(e.contains("link"), "{e}");
    assert!(outside.join("precious.txt").is_file());
    let _ = std::fs::metadata(&r.base).map(|m| m.permissions().mode());
}
